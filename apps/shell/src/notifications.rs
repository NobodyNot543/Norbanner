//! Windows Action Center notification access.
//!
//! RequestAccessAsync is initiated on the shell's UI thread, as required by
//! Windows. Snapshot reads and mutations run on a dedicated MTA worker.
//! Unpackaged Windows 11 processes can read notifications after consent, but
//! NotificationChanged is not dependable for them, so this service polls:
//! frequently while the panel is visible and slowly while it is hidden.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};

use anyhow::{Context, Result};
use windows::{
    Foundation::TypedEventHandler,
    UI::Notifications::Management::{
        UserNotificationListener, UserNotificationListenerAccessStatus,
    },
    UI::Notifications::{
        KnownNotificationBindings, NotificationKinds, UserNotificationChangedEventArgs,
    },
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        UI::WindowsAndMessaging::PostMessageW,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationAccess {
    #[default]
    Unspecified,
    Requesting,
    Allowed,
    Denied,
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationItem {
    pub id: u32,
    pub application: String,
    pub title: String,
    pub body: String,
    /// Unix seconds in UTC, derived from Windows FILETIME-based DateTime.
    pub created_unix_seconds: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationState {
    pub access: NotificationAccess,
    pub items: Vec<NotificationItem>,
    pub refreshing: bool,
    pub error: Option<String>,
    /// Number of rows scrolled from the newest notification.
    pub scroll: usize,
}

#[derive(Clone, Debug)]
pub enum NotificationEvent {
    /// Passive status changes from the background listener poll.
    Access(NotificationAccess),
    /// The explicit RequestAccessAsync result, including a user-cancelled dialog.
    Permission(NotificationAccess),
    Items(Vec<NotificationItem>),
    Error(String),
}

enum Job {
    CheckAccess,
    Enable,
    SetVisible(bool),
    Refresh,
    Dismiss(u32),
    Clear,
    Stop,
}

pub struct NotificationService {
    jobs: Sender<Job>,
    events: Receiver<NotificationEvent>,
    events_tx: Sender<NotificationEvent>,
    worker: Option<JoinHandle<()>>,
    control_hwnd: isize,
}

impl NotificationService {
    pub fn start(control_hwnd: isize) -> Result<Self> {
        let (job_tx, job_rx) = mpsc::channel::<Job>();
        let (event_tx, event_rx) = mpsc::channel::<NotificationEvent>();
        let worker_event_tx = event_tx.clone();
        let worker_job_tx = job_tx.clone();

        let worker = thread::Builder::new()
            .name("norbanner-notifications".into())
            .spawn(move || {
                // SAFETY: COM initialization is scoped to this dedicated worker.
                let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
                if !com_initialized {
                    let _ = worker_event_tx
                        .send(NotificationEvent::Access(NotificationAccess::Unavailable));
                    let _ = worker_event_tx.send(NotificationEvent::Error(
                        "Windows COM could not be initialized for notification access".into(),
                    ));
                    notify(control_hwnd);
                    return;
                }
                let mut listener: Option<UserNotificationListener> = None;
                let mut visible = false;
                let mut last_access = NotificationAccess::Unspecified;
                let mut notification_changed_token = None;
                let mut notification_changed_attempted = false;

                let publish = |event: NotificationEvent| {
                    let _ = worker_event_tx.send(event);
                    notify(control_hwnd);
                };

                let check_listener = || UserNotificationListener::Current();

                let ensure_listener =
                    |listener: &mut Option<UserNotificationListener>| -> Result<()> {
                        if listener.is_none() {
                            *listener = Some(check_listener().context(
                                "Windows UserNotificationListener is unavailable in this session",
                            )?);
                        }
                        Ok(())
                    };

                let subscribe_changes = |listener: &UserNotificationListener,
                                          access: NotificationAccess,
                                          attempted: &mut bool,
                                          token: &mut Option<i64>| {
                    if access != NotificationAccess::Allowed || *attempted {
                        return;
                    }
                    *attempted = true;
                    match subscribe_notification_changes(
                        listener,
                        &worker_job_tx,
                        control_hwnd,
                    ) {
                        Ok(registered) => *token = Some(registered),
                        Err(error) => norbanner_shell::log::line(&format!(
                            "Windows notification event subscription unavailable; polling remains active: {error:#}"
                        )),
                    }
                };

                let poll = |listener: &UserNotificationListener,
                            last_access: &mut NotificationAccess| {
                    match listener.GetAccessStatus() {
                        Ok(status) if status == UserNotificationListenerAccessStatus::Allowed => {
                            if *last_access != NotificationAccess::Allowed {
                                *last_access = NotificationAccess::Allowed;
                                publish(NotificationEvent::Access(NotificationAccess::Allowed));
                            }
                            match read_snapshot(listener) {
                                Ok(items) => publish(NotificationEvent::Items(items)),
                                Err(error) => publish(NotificationEvent::Error(error.to_string())),
                            }
                        }
                        Ok(status) => {
                            let access = access_from_status(status);
                            if *last_access != access {
                                *last_access = access;
                                publish(NotificationEvent::Access(access));
                            }
                        }
                        Err(error) => publish(NotificationEvent::Error(format!(
                            "could not read notification access status: {error}"
                        ))),
                    }
                };

                publish(NotificationEvent::Access(NotificationAccess::Unspecified));
                let mut stop = false;
                while !stop {
                    let interval = if visible {
                        Duration::from_secs(2)
                    } else {
                        Duration::from_secs(5)
                    };

                    match job_rx.recv_timeout(interval) {
                        Ok(Job::Stop) => stop = true,
                        Ok(Job::CheckAccess | Job::Enable | Job::Refresh) => {
                            if let Err(error) = ensure_listener(&mut listener) {
                                last_access = NotificationAccess::Unavailable;
                                publish(NotificationEvent::Access(NotificationAccess::Unavailable));
                                publish(NotificationEvent::Error(format!("{error:#}")));
                            } else if let Some(current) = listener.as_ref() {
                                poll(current, &mut last_access);
                                subscribe_changes(
                                    current,
                                    last_access,
                                    &mut notification_changed_attempted,
                                    &mut notification_changed_token,
                                );
                            }
                        }
                        Ok(Job::SetVisible(is_visible)) => {
                            visible = is_visible;
                            if visible {
                                if let Err(error) = ensure_listener(&mut listener) {
                                    last_access = NotificationAccess::Unavailable;
                                    publish(NotificationEvent::Access(
                                        NotificationAccess::Unavailable,
                                    ));
                                    publish(NotificationEvent::Error(format!("{error:#}")));
                                } else if let Some(current) = listener.as_ref() {
                                    poll(current, &mut last_access);
                                    subscribe_changes(
                                        current,
                                        last_access,
                                        &mut notification_changed_attempted,
                                        &mut notification_changed_token,
                                    );
                                }
                            }
                        }
                        Ok(Job::Dismiss(id)) => {
                            if let Some(current) = listener.as_ref() {
                                match current.RemoveNotification(id) {
                                    Ok(()) => {
                                        poll(current, &mut last_access);
                                        subscribe_changes(
                                            current,
                                            last_access,
                                            &mut notification_changed_attempted,
                                            &mut notification_changed_token,
                                        );
                                    },
                                    Err(error) => publish(NotificationEvent::Error(format!(
                                        "could not dismiss notification {id}: {error}"
                                    ))),
                                }
                            }
                        }
                        Ok(Job::Clear) => {
                            if let Some(current) = listener.as_ref() {
                                match current.ClearNotifications() {
                                    Ok(()) => {
                                        poll(current, &mut last_access);
                                        subscribe_changes(
                                            current,
                                            last_access,
                                            &mut notification_changed_attempted,
                                            &mut notification_changed_token,
                                        );
                                    },
                                    Err(error) => publish(NotificationEvent::Error(format!(
                                        "could not clear Windows notifications: {error}"
                                    ))),
                                }
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            if let Some(current) = listener.as_ref() {
                                poll(current, &mut last_access);
                                subscribe_changes(
                                    current,
                                    last_access,
                                    &mut notification_changed_attempted,
                                    &mut notification_changed_token,
                                );
                            } else if let Err(error) = ensure_listener(&mut listener)
                                && last_access != NotificationAccess::Unavailable
                            {
                                last_access = NotificationAccess::Unavailable;
                                publish(NotificationEvent::Access(NotificationAccess::Unavailable));
                                publish(NotificationEvent::Error(format!("{error:#}")));
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => stop = true,
                    }
                }

                if let (Some(current), Some(token)) =
                    (listener.as_ref(), notification_changed_token)
                {
                    let _ = current.RemoveNotificationChanged(token);
                }

                if com_initialized {
                    // SAFETY: Balances CoInitializeEx on this worker thread.
                    unsafe { CoUninitialize() };
                }
            })
            .context("could not start Windows notification worker")?;

        let service = Self {
            jobs: job_tx,
            events: event_rx,
            events_tx: event_tx,
            worker: Some(worker),
            control_hwnd,
        };
        let _ = service.jobs.send(Job::CheckAccess);
        Ok(service)
    }

    /// Must be called on the shell UI thread. Windows displays the consent
    /// prompt from this asynchronous operation.
    pub fn request_access(&self) -> Result<()> {
        let listener = UserNotificationListener::Current()
            .context("Windows notification listener is unavailable")?;
        let operation = listener
            .RequestAccessAsync()
            .context("could not request notification access")?;

        let jobs = self.jobs.clone();
        let events = self.events_tx.clone();
        let control = self.control_hwnd;
        operation
            .when(move |result| {
                match result {
                    Ok(status) => {
                        let access = access_from_status(status);
                        let _ = events.send(NotificationEvent::Permission(access));
                        if access == NotificationAccess::Allowed {
                            let _ = jobs.send(Job::Enable);
                        }
                    }
                    Err(error) => {
                        let _ = events.send(NotificationEvent::Permission(
                            NotificationAccess::Unavailable,
                        ));
                        let _ = events.send(NotificationEvent::Error(format!(
                            "notification permission request failed: {error}"
                        )));
                        let _ = jobs.send(Job::CheckAccess);
                    }
                }
                notify(control);
            })
            .context("could not register Windows permission completion callback")?;
        Ok(())
    }

    pub fn set_visible(&self, visible: bool) {
        let _ = self.jobs.send(Job::SetVisible(visible));
    }

    pub fn refresh(&self) {
        let _ = self.jobs.send(Job::Refresh);
    }

    pub fn dismiss(&self, id: u32) {
        let _ = self.jobs.send(Job::Dismiss(id));
    }

    pub fn clear(&self) {
        let _ = self.jobs.send(Job::Clear);
    }

    pub fn drain_events(&self) -> Vec<NotificationEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Drop for NotificationService {
    fn drop(&mut self) {
        let _ = self.jobs.send(Job::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn subscribe_notification_changes(
    listener: &UserNotificationListener,
    jobs: &Sender<Job>,
    control_hwnd: isize,
) -> Result<i64> {
    let jobs = jobs.clone();
    let handler =
        TypedEventHandler::<UserNotificationListener, UserNotificationChangedEventArgs>::new(
            move |_, _| {
                // The event does not include the full toast payload. Re-read the
                // Action Center snapshot on the listener's MTA worker instead.
                let _ = jobs.send(Job::Refresh);
                notify(control_hwnd);
                Ok(())
            },
        );
    listener
        .NotificationChanged(&handler)
        .context("could not subscribe to Windows notification changes")
}

fn access_from_status(status: UserNotificationListenerAccessStatus) -> NotificationAccess {
    if status == UserNotificationListenerAccessStatus::Allowed {
        NotificationAccess::Allowed
    } else if status == UserNotificationListenerAccessStatus::Denied {
        NotificationAccess::Denied
    } else {
        NotificationAccess::Unspecified
    }
}

fn read_snapshot(listener: &UserNotificationListener) -> Result<Vec<NotificationItem>> {
    let notifications = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .context("could not request Windows notifications")?
        .join()
        .context("Windows notification query did not complete")?;

    let mut items = Vec::new();
    for index in 0..notifications.Size()? {
        let Ok(notification) = notifications.GetAt(index) else {
            continue;
        };
        let Ok(id) = notification.Id() else {
            continue;
        };
        let created_unix_seconds = notification
            .CreationTime()
            .map(|created| created.UniversalTime / 10_000_000 - 11_644_473_600)
            .unwrap_or_default();

        let application = notification
            .AppInfo()
            .and_then(|app| {
                app.DisplayInfo()
                    .and_then(|info| info.DisplayName())
                    .or_else(|_| app.AppUserModelId())
            })
            .map(|value| value.to_string())
            .unwrap_or_else(|_| "Windows app".to_string());

        let (title, body) = notification_text(&notification)
            .unwrap_or_else(|_| ("Notification".to_string(), String::new()));

        items.push(NotificationItem {
            id,
            application: bounded(application, 72),
            title: bounded(title, 180),
            body: bounded(body, 420),
            created_unix_seconds,
        });
    }

    items.sort_by(|left, right| {
        right
            .created_unix_seconds
            .cmp(&left.created_unix_seconds)
            .then_with(|| right.id.cmp(&left.id))
    });
    Ok(items)
}

fn notification_text(
    notification: &windows::UI::Notifications::UserNotification,
) -> Result<(String, String)> {
    let visual = notification.Notification()?.Visual()?;
    let bindings = visual.Bindings()?;
    let mut candidates = Vec::new();

    // ToastGeneric is the common shape, but browser and legacy desktop toasts
    // can expose another binding template. Try the preferred binding first,
    // then inspect the remaining visual bindings rather than dropping content.
    if let Ok(template) = KnownNotificationBindings::ToastGeneric()
        && let Ok(binding) = visual.GetBinding(&template)
    {
        candidates.push(binding);
    }
    for index in 0..bindings.Size()? {
        if let Ok(binding) = bindings.GetAt(index) {
            candidates.push(binding);
        }
    }

    for binding in candidates {
        let Ok(elements) = binding.GetTextElements() else {
            continue;
        };
        let Ok(size) = elements.Size() else {
            continue;
        };
        let mut parts = Vec::new();
        for index in 0..size.min(8) {
            let Ok(element) = elements.GetAt(index) else {
                continue;
            };
            let Ok(text) = element.Text() else {
                continue;
            };
            let text = text.to_string();
            let text = text.trim();
            if !text.is_empty() {
                parts.push(text.to_string());
            }
        }
        if let Some(title) = parts.first().cloned() {
            return Ok((
                title,
                parts.into_iter().skip(1).collect::<Vec<_>>().join("\n"),
            ));
        }
    }

    Ok(("Notification".to_string(), String::new()))
}

fn bounded(text: String, max_chars: usize) -> String {
    let mut chars = text.chars();
    let mut output = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        output.push('…');
    }
    output
}

fn notify(hwnd: isize) {
    // SAFETY: Posting to a possibly destroyed control window is harmless.
    unsafe {
        let _ = PostMessageW(
            Some(HWND(hwnd as *mut _)),
            crate::app::WM_WORKER,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_text_does_not_split_unicode_scalars() {
        assert_eq!(bounded("Привет".to_string(), 3), "При…");
        assert_eq!(bounded("OK".to_string(), 3), "OK");
    }

    #[test]
    fn access_mapping_keeps_unspecified_distinct_from_denied() {
        assert_eq!(
            access_from_status(UserNotificationListenerAccessStatus::Denied),
            NotificationAccess::Denied
        );
        assert_eq!(
            access_from_status(UserNotificationListenerAccessStatus::Unspecified),
            NotificationAccess::Unspecified
        );
    }
}
