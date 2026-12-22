//! Asynchronous Windows screen recording using Windows Graphics Capture and
//! the Media Foundation Sink Writer. All WinRT/COM and Media Foundation
//! objects are created, used, and released on the dedicated recorder thread.

use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, anyhow, bail};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Gdi::HMONITOR,
        Media::MediaFoundation::{
            IMFSinkWriter, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
            MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
            MF_VERSION, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
            MFCreateSinkWriterFromURL, MFMediaType_Video, MFSTARTUP_FULL, MFShutdown, MFStartup,
            MFVideoFormat_H264, MFVideoFormat_RGB32, MFVideoInterlace_Progressive,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::{PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_QUIT},
    },
    core::PCWSTR,
};

use crate::modules::area_picker;
use wgc::{PixelFormat, Wgc};

const FPS: u32 = 30;
const FRAME_DURATION_100NS: i64 = 10_000_000 / FPS as i64;
const VIDEO_BITRATE: u32 = 12_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecorderSource {
    #[default]
    Display,
    Window,
    Region,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecorderStatus {
    #[default]
    Idle,
    Starting,
    Recording,
    Paused,
    Finalizing,
    Completed,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecorderSnapshot {
    pub status: RecorderStatus,
    pub source: RecorderSource,
    pub elapsed: Duration,
    pub frames_written: u64,
    pub output: Option<PathBuf>,
    pub error: Option<String>,
}

impl Default for RecorderSnapshot {
    fn default() -> Self {
        Self {
            status: RecorderStatus::Idle,
            source: RecorderSource::Display,
            elapsed: Duration::ZERO,
            frames_written: 0,
            output: None,
            error: None,
        }
    }
}

#[derive(Default)]
struct PauseTimeline {
    paused_since: Option<Instant>,
    total_paused: Duration,
}

pub struct RecorderController {
    hwnd: isize,
    updates_tx: Sender<RecorderSnapshot>,
    updates_rx: Receiver<RecorderSnapshot>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    thread_id: Arc<AtomicU32>,
    timeline: Arc<Mutex<PauseTimeline>>,
    worker: Option<JoinHandle<()>>,
}

impl RecorderController {
    pub fn new(control_hwnd: isize) -> Self {
        let (updates_tx, updates_rx) = mpsc::channel();
        Self {
            hwnd: control_hwnd,
            updates_tx,
            updates_rx,
            paused: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(AtomicBool::new(false)),
            busy: Arc::new(AtomicBool::new(false)),
            thread_id: Arc::new(AtomicU32::new(0)),
            timeline: Arc::new(Mutex::new(PauseTimeline::default())),
            worker: None,
        }
    }

    pub fn start(&mut self, source: RecorderSource, target: isize) -> Result<PathBuf> {
        if self.busy.load(Ordering::Acquire) {
            bail!("a screen recording is already active");
        }
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| anyhow!("previous recorder worker panicked"))?;
        }

        let output = default_output_path()?;
        self.paused.store(false, Ordering::Release);
        self.stop.store(false, Ordering::Release);
        self.thread_id.store(0, Ordering::Release);
        if let Ok(mut timeline) = self.timeline.lock() {
            *timeline = PauseTimeline::default();
        }
        self.busy.store(true, Ordering::Release);

        let paused = Arc::clone(&self.paused);
        let stop = Arc::clone(&self.stop);
        let busy = Arc::clone(&self.busy);
        let thread_id = Arc::clone(&self.thread_id);
        let timeline = Arc::clone(&self.timeline);
        let updates = self.updates_tx.clone();
        let hwnd = self.hwnd;
        let output_for_thread = output.clone();

        let spawned = thread::Builder::new()
            .name("norbanner-screen-recorder".into())
            .spawn(move || {
                let com_status = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                if com_status.is_err() {
                    let _ = updates.send(RecorderSnapshot {
                        status: RecorderStatus::Failed,
                        source,
                        error: Some(format!(
                            "could not initialize recorder COM apartment: {com_status:?}"
                        )),
                        ..RecorderSnapshot::default()
                    });
                    busy.store(false, Ordering::Release);
                    thread_id.store(0, Ordering::Release);
                    // SAFETY: The control window is owned by the shell process.
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            Some(HWND(hwnd as *mut _)),
                            crate::app::WM_WORKER,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    return;
                }
                let id = unsafe { GetCurrentThreadId() };
                thread_id.store(id, Ordering::Release);

                // Force creation of this thread's message queue before the UI
                // can post WM_QUIT to interrupt WGC's blocking GetMessage loop.
                let mut message = windows::Win32::UI::WindowsAndMessaging::MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                }

                let notify = || {
                    // SAFETY: Posting to a possibly destroyed control window is harmless.
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            Some(HWND(hwnd as *mut _)),
                            crate::app::WM_WORKER,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                };
                let publish = |snapshot: RecorderSnapshot| {
                    let _ = updates.send(snapshot);
                    notify();
                };

                publish(RecorderSnapshot {
                    status: RecorderStatus::Starting,
                    source,
                    output: Some(output_for_thread.clone()),
                    ..RecorderSnapshot::default()
                });

                let result = run_recording(
                    source,
                    target,
                    &output_for_thread,
                    &paused,
                    &stop,
                    &timeline,
                    &publish,
                );

                match result {
                    Ok((elapsed, 0)) => {
                        // Cancelled before the first frame: do not leave an
                        // empty or misleading MP4 in the user's Videos folder.
                        let _ = std::fs::remove_file(&output_for_thread);
                        publish(RecorderSnapshot {
                            status: RecorderStatus::Cancelled,
                            source,
                            elapsed,
                            frames_written: 0,
                            output: None,
                            error: None,
                        });
                    }
                    Ok((elapsed, frames)) => publish(RecorderSnapshot {
                        status: RecorderStatus::Completed,
                        source,
                        elapsed,
                        frames_written: frames,
                        output: Some(output_for_thread.clone()),
                        error: None,
                    }),
                    Err(error) => publish(RecorderSnapshot {
                        status: RecorderStatus::Failed,
                        source,
                        elapsed: Duration::ZERO,
                        frames_written: 0,
                        output: Some(output_for_thread.clone()),
                        error: Some(format!("{error:#}")),
                    }),
                }

                busy.store(false, Ordering::Release);
                thread_id.store(0, Ordering::Release);
                // SAFETY: Balances the successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            });
        let spawned = match spawned {
            Ok(worker) => worker,
            Err(error) => {
                self.busy.store(false, Ordering::Release);
                return Err(error).context("could not start Screen Recorder worker");
            }
        };

        self.worker = Some(spawned);
        Ok(output)
    }

    pub fn pause(&self) {
        if !self.busy.load(Ordering::Acquire) || self.paused.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut timeline) = self.timeline.lock() {
            timeline.paused_since = Some(Instant::now());
        }
        self.paused.store(true, Ordering::Release);
    }

    pub fn resume(&self) {
        if !self.busy.load(Ordering::Acquire) || !self.paused.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut timeline) = self.timeline.lock()
            && let Some(started) = timeline.paused_since.take()
        {
            timeline.total_paused += started.elapsed();
        }
        self.paused.store(false, Ordering::Release);
    }

    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.busy.load(Ordering::Acquire) && self.stop.load(Ordering::Acquire)
    }

    /// Stops capture and waits for Media Foundation finalization before the
    /// shell begins restoring native Windows resources.
    pub fn shutdown(&mut self) {
        self.stop();
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            norbanner_shell::log::line("screen recorder worker panicked during shutdown");
        }
    }

    pub fn stop(&self) {
        if !self.busy.load(Ordering::Acquire) {
            return;
        }
        self.stop.store(true, Ordering::Release);
        let id = self.thread_id.load(Ordering::Acquire);
        if id != 0 {
            // WGC waits in GetMessageW. WM_QUIT wakes it so the worker can
            // finalize the MP4 sink writer and release COM resources.
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn drain_updates(&self) -> Vec<RecorderSnapshot> {
        let mut updates = Vec::new();
        while let Ok(update) = self.updates_rx.try_recv() {
            updates.push(update);
        }
        updates
    }
}

impl Drop for RecorderController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn default_output_path() -> Result<PathBuf> {
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .context("USERPROFILE is not available")?;
    let folder = profile.join("Videos").join("Norbanner");
    std::fs::create_dir_all(&folder)
        .with_context(|| format!("could not create recording folder {}", folder.display()))?;
    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    Ok(folder.join(format!("Norbanner-{timestamp_ms}.mp4")))
}

fn run_recording(
    source: RecorderSource,
    target: isize,
    output: &Path,
    paused: &AtomicBool,
    stop: &AtomicBool,
    timeline: &Mutex<PauseTimeline>,
    publish: &impl Fn(RecorderSnapshot),
) -> Result<(Duration, u64)> {
    if stop.load(Ordering::Acquire) {
        return Ok((Duration::ZERO, 0));
    }

    let mut crop: Option<(u32, u32, u32, u32)> = None;
    let mut capture = match source {
        RecorderSource::Display => {
            if target == 0 {
                bail!("no monitor was selected for recording");
            }
            let monitor = HMONITOR(target as *mut std::ffi::c_void);
            Wgc::new_from_monitor(monitor)?
                .pixel_format(PixelFormat::BGRA8)
                .frame_queue_length(2)
                .capture_cursor(true)
                .display_border(false)
                .build()?
        }
        RecorderSource::Window => {
            // Windows' picker lets the user choose a specific window. Closing
            // the picker is cancellation, not a recorder error.
            let builder = match Wgc::new_from_picker(None) {
                Ok(builder) => builder,
                Err(wgc::WgcError::NoItemSelected) => return Ok((Duration::ZERO, 0)),
                Err(_) if stop.load(Ordering::Acquire) => {
                    return Ok((Duration::ZERO, 0));
                }
                Err(error) => return Err(error.into()),
            };
            builder
                .pixel_format(PixelFormat::BGRA8)
                .frame_queue_length(2)
                .capture_cursor(true)
                .display_border(false)
                .build()?
        }
        RecorderSource::Region => {
            let Some(selected) = area_picker::select_region()? else {
                return Ok((Duration::ZERO, 0));
            };
            let monitor = HMONITOR(selected.monitor as *mut std::ffi::c_void);
            let left = (selected.rect.x - selected.monitor_rect.left as f32)
                .round()
                .max(0.0) as u32;
            let top = (selected.rect.y - selected.monitor_rect.top as f32)
                .round()
                .max(0.0) as u32;
            let width = selected.rect.w.round().max(0.0) as u32 & !1;
            let height = selected.rect.h.round().max(0.0) as u32 & !1;
            if width < 2 || height < 2 {
                bail!("the selected region is too small to encode");
            }
            crop = Some((left, top, width, height));
            Wgc::new_from_monitor(monitor)?
                .pixel_format(PixelFormat::BGRA8)
                .frame_queue_length(2)
                .capture_cursor(true)
                .display_border(false)
                .build()?
        }
    };

    if stop.load(Ordering::Acquire) {
        return Ok((Duration::ZERO, 0));
    }
    let first = match capture.next() {
        Some(Ok(frame)) => frame,
        Some(Err(error)) => return Err(error.into()),
        None if stop.load(Ordering::Acquire) => return Ok((Duration::ZERO, 0)),
        None => bail!("capture session ended before its first frame"),
    };
    let source_size = first.size()?;
    let (output_width, output_height) = crop.map_or(
        (source_size.width & !1, source_size.height & !1),
        |(_, _, width, height)| (width, height),
    );
    if output_width < 2 || output_height < 2 {
        bail!("capture source is too small for H.264 video");
    }

    let mut writer = SinkWriter::new(output, output_width, output_height)?;
    let mut first_frame = Some(first);
    let mut origin: Option<Instant> = None;
    let mut last_timestamp = -FRAME_DURATION_100NS;
    let mut frames_written = 0u64;
    let mut last_update = Instant::now();
    let mut final_elapsed = Duration::ZERO;

    loop {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let next = match first_frame.take() {
            Some(frame) => Some(Ok(frame)),
            None => capture.next(),
        };
        let Some(frame) = next else { break };
        let frame = frame?;

        if stop.load(Ordering::Acquire) {
            break;
        }
        if paused.load(Ordering::Acquire) {
            continue;
        }

        let timestamp = frame.render_time()?;
        let start = *origin.get_or_insert(timestamp);
        let total_paused = timeline
            .lock()
            .map(|state| state.total_paused)
            .unwrap_or_default();
        let active_elapsed = timestamp
            .saturating_duration_since(start)
            .saturating_sub(total_paused);
        let sample_time = i64::try_from(active_elapsed.as_nanos() / 100)
            .context("recording timestamp overflow")?;
        if sample_time < last_timestamp + FRAME_DURATION_100NS {
            continue;
        }

        let frame_size = frame.size()?;
        let mut pixels = if frame_size == source_size {
            frame.pixels()?
        } else {
            frame.pixels_fitted(source_size)?
        };
        let (left, top, width, height) = crop.unwrap_or((0, 0, output_width, output_height));
        pixels = crop_bgra(
            &pixels,
            source_size.width,
            source_size.height,
            left,
            top,
            width,
            height,
        )?;

        writer.write_frame(&pixels, sample_time)?;
        last_timestamp = sample_time;
        frames_written += 1;
        final_elapsed = active_elapsed;

        if last_update.elapsed() >= Duration::from_secs(1) {
            publish(RecorderSnapshot {
                status: if paused.load(Ordering::Acquire) {
                    RecorderStatus::Paused
                } else {
                    RecorderStatus::Recording
                },
                source,
                elapsed: active_elapsed,
                frames_written,
                output: Some(output.to_path_buf()),
                error: None,
            });
            last_update = Instant::now();
        }
    }

    let pause_state = timeline
        .lock()
        .map(|state| {
            state.total_paused
                + state
                    .paused_since
                    .map_or(Duration::ZERO, |started| started.elapsed())
        })
        .unwrap_or_default();
    if let Some(start) = origin {
        final_elapsed = Instant::now()
            .saturating_duration_since(start)
            .saturating_sub(pause_state);
    }
    publish(RecorderSnapshot {
        status: RecorderStatus::Finalizing,
        source,
        elapsed: final_elapsed,
        frames_written,
        output: Some(output.to_path_buf()),
        error: None,
    });
    writer.finalize()?;
    Ok((final_elapsed, frames_written))
}

fn crop_bgra(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
) -> Result<Vec<u8>> {
    if left
        .checked_add(width)
        .is_none_or(|right| right > source_width)
        || top
            .checked_add(height)
            .is_none_or(|bottom| bottom > source_height)
    {
        bail!("the selected region no longer fits the captured monitor");
    }
    let source_stride = (source_width as usize)
        .checked_mul(4)
        .context("source stride overflow")?;
    let output_stride = (width as usize)
        .checked_mul(4)
        .context("output stride overflow")?;
    let output_len = output_stride
        .checked_mul(height as usize)
        .context("cropped frame size overflow")?;
    if source.len() < source_stride.saturating_mul(source_height as usize) {
        bail!("capture returned an incomplete pixel buffer");
    }

    let mut cropped = vec![0; output_len];
    for row in 0..height as usize {
        let source_start = (top as usize + row) * source_stride + left as usize * 4;
        let source_end = source_start + output_stride;
        let output_start = row * output_stride;
        cropped[output_start..output_start + output_stride]
            .copy_from_slice(&source[source_start..source_end]);
    }
    Ok(cropped)
}

struct MediaFoundation;

impl MediaFoundation {
    fn start() -> Result<Self> {
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL)? };
        Ok(Self)
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

struct SinkWriter {
    _foundation: MediaFoundation,
    writer: Option<IMFSinkWriter>,
    stream: u32,
    frame_bytes: usize,
}

impl SinkWriter {
    fn new(path: &Path, width: u32, height: u32) -> Result<Self> {
        let foundation = MediaFoundation::start()?;
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let writer = unsafe { MFCreateSinkWriterFromURL(PCWSTR(wide.as_ptr()), None, None)? };

        let output_type = unsafe { MFCreateMediaType()? };
        unsafe {
            output_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            output_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            output_type.SetUINT32(&MF_MT_AVG_BITRATE, VIDEO_BITRATE)?;
            output_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            output_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_ratio(width, height))?;
            output_type.SetUINT64(&MF_MT_FRAME_RATE, pack_ratio(FPS, 1))?;
            output_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_ratio(1, 1))?;
        }
        let stream = unsafe { writer.AddStream(&output_type)? };

        let input_type = unsafe { MFCreateMediaType()? };
        unsafe {
            input_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            input_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            input_type.SetUINT64(&MF_MT_FRAME_SIZE, pack_ratio(width, height))?;
            input_type.SetUINT64(&MF_MT_FRAME_RATE, pack_ratio(FPS, 1))?;
            input_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_ratio(1, 1))?;
            writer.SetInputMediaType(stream, &input_type, None)?;
            writer.BeginWriting()?;
        }

        let frame_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|value| value.checked_mul(4))
            .context("encoded frame buffer size overflow")?;
        if frame_bytes > u32::MAX as usize {
            bail!("capture frame exceeds Media Foundation's buffer limit");
        }

        Ok(Self {
            _foundation: foundation,
            writer: Some(writer),
            stream,
            frame_bytes,
        })
    }

    fn write_frame(&mut self, pixels: &[u8], timestamp: i64) -> Result<()> {
        if pixels.len() != self.frame_bytes {
            bail!("pixel buffer size does not match the configured video frame size");
        }
        let writer = self.writer.as_ref().context("sink writer is finalized")?;
        let buffer = unsafe { MFCreateMemoryBuffer(self.frame_bytes as u32)? };
        let mut data = std::ptr::null_mut();
        unsafe { buffer.Lock(&mut data, None, None)? };
        if data.is_null() {
            let _ = unsafe { buffer.Unlock() };
            bail!("Media Foundation returned a null frame buffer");
        }
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), data, pixels.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(self.frame_bytes as u32)?;
        }

        let sample = unsafe { MFCreateSample()? };
        unsafe {
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(timestamp)?;
            sample.SetSampleDuration(FRAME_DURATION_100NS)?;
            writer.WriteSample(self.stream, &sample)?;
        }
        Ok(())
    }

    fn finalize(&mut self) -> Result<()> {
        if let Some(writer) = self.writer.take() {
            unsafe { writer.Finalize()? };
        }
        Ok(())
    }
}

impl Drop for SinkWriter {
    fn drop(&mut self) {
        let _ = self.finalize();
    }
}

fn pack_ratio(numerator: u32, denominator: u32) -> u64 {
    ((numerator as u64) << 32) | denominator as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_copies_only_the_selected_rectangle() -> Result<()> {
        // Two-by-two BGRA image with distinct pixels.
        let source: Vec<u8> = (0..16).collect();
        let cropped = crop_bgra(&source, 2, 2, 1, 0, 1, 2)?;
        assert_eq!(cropped, vec![4, 5, 6, 7, 12, 13, 14, 15]);
        Ok(())
    }

    #[test]
    fn packed_media_foundation_ratios_keep_numerator_and_denominator() {
        assert_eq!(pack_ratio(1920, 1080), (1920u64 << 32) | 1080);
        assert_eq!(pack_ratio(30, 1), (30u64 << 32) | 1);
    }
}
