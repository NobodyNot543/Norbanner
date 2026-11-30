import { useState } from "react";
import type { Config, DeskTheme, DeskWidget, Patch } from "./config";
import type { Texts } from "./i18n";

/** A widget as the presets write it: only what differs from the defaults. */
function w(kind: string, style: string, x: number, y: number, width: number, height: number, extra: Partial<DeskWidget> = {}): DeskWidget {
  return {
    kind, style, color: "primary", background: "glass", screen: 0, x, y, width, height,
    text: "", parts: [], font: "", tilt: 0, ...extra,
  };
}

type Preset = { id: string; theme: Omit<DeskTheme, "name"> };

/** Arrangements that ship with Norbanner, named by `presetName`. */
const PRESETS: Preset[] = [
  {
    id: "minimal",
    theme: {
      arrange: "free", hoverEffect: "lift",
      widgets: [
        w("clock", "digital", 0.33, 0.27, 560, 230, { background: "none", font: "Segoe UI Variable Display" }),
        w("music", "pill", 0.39, 0.66, 400, 86),
      ],
    },
  },
  {
    id: "studio",
    theme: {
      arrange: "categories", hoverEffect: "tile",
      widgets: [
        w("clock", "stacked", 0.04, 0.06, 240, 270, { background: "none", font: "Bahnschrift" }),
        w("calendar", "month", 0.04, 0.42, 300, 300),
        w("notes", "paper", 0.2, 0.06, 320, 270, { color: "tertiary" }),
        w("system", "bars", 0.2, 0.42, 320, 160),
        w("music", "crystal", 0.2, 0.6, 360, 170),
      ],
    },
  },
  {
    id: "music",
    theme: {
      arrange: "free", hoverEffect: "glow",
      widgets: [
        w("music", "vinyl", 0.3, 0.26, 600, 240),
        w("lyrics", "lines", 0.3, 0.52, 600, 140, { background: "none" }),
        w("clock", "digital", 0.72, 0.05, 300, 140, { background: "none" }),
      ],
    },
  },
  {
    id: "gamer",
    theme: {
      arrange: "categories", hoverEffect: "glow",
      widgets: [
        w("system", "rings", 0.03, 0.05, 340, 160, { color: "tertiary", tilt: 14 }),
        w("claude", "summary", 0.03, 0.24, 340, 180, { tilt: 14 }),
        w("music", "wave", 0.03, 0.45, 380, 170, { tilt: 14 }),
        w("clock", "stacked", 0.03, 0.67, 220, 240, { background: "none", font: "Impact" }),
      ],
    },
  },
  {
    id: "depth",
    theme: {
      arrange: "free", hoverEffect: "lift",
      widgets: [
        w("clock", "analog", 0.06, 0.1, 260, 260, { tilt: 22 }),
        w("music", "poster", 0.06, 0.45, 260, 330, { tilt: 22 }),
        w("calendar", "month", 0.74, 0.1, 280, 280, { tilt: -22 }),
        w("lyrics", "single", 0.7, 0.5, 360, 110, { tilt: -22, background: "none" }),
      ],
    },
  },
];

function presetName(t: Texts, id: string): [string, string] {
  return ({
    minimal: [t.themeMinimal, t.themeMinimalHint],
    studio: [t.themeStudio, t.themeStudioHint],
    music: [t.themeMusic, t.themeMusicHint],
    gamer: [t.themeGamer, t.themeGamerHint],
    depth: [t.themeDepth, t.themeDepthHint],
  } as Record<string, [string, string]>)[id] ?? [id, ""];
}

/** The screen in miniature: each widget as a rounded block where it sits. */
function Preview({ widgets }: { widgets: DeskWidget[] }) {
  // A 16:9 screen of 1920×1080 logical pixels.
  return (
    <div className="theme-preview" aria-hidden="true">
      {widgets.map((widget, i) => (
        <span key={i} className={`theme-block theme-${widget.kind}`} style={{
          left: `${widget.x * 100}%`, top: `${widget.y * 100}%`,
          width: `${(widget.width / 1920) * 100}%`, height: `${(widget.height / 1080) * 100}%`,
          transform: widget.tilt ? `perspective(160px) rotateY(${-widget.tilt}deg)` : undefined,
        }} />
      ))}
    </div>
  );
}

type Props = {
  t: Texts;
  config: Config;
  change: (patch: Patch<Config>) => void;
};

/** Desktop themes: arrangements of widgets to apply in one click, the
 * ones that ship and the user's own. */
export function DesktopThemes({ t, config, change }: Props) {
  const saved = config.desktop?.themes ?? [];
  const [name, setName] = useState("");
  const apply = (theme: Omit<DeskTheme, "name">) =>
    change({ desktop: { widgets: theme.widgets, arrange: theme.arrange, hoverEffect: theme.hoverEffect } });
  const saveCurrent = () => {
    const label = name.trim() || `${t.themeMine} ${saved.length + 1}`;
    const theme: DeskTheme = {
      name: label,
      widgets: config.desktop?.widgets ?? [],
      arrange: config.desktop?.arrange ?? "free",
      hoverEffect: config.desktop?.hoverEffect ?? "lift",
    };
    change({ desktop: { themes: [...saved.filter((s) => s.name !== label), theme] } });
    setName("");
  };
  const remove = (label: string) => change({ desktop: { themes: saved.filter((s) => s.name !== label) } });
  return (
    <div className="theme-section">
      <div className="theme-grid">
        {PRESETS.map((preset) => {
          const [title, hint] = presetName(t, preset.id);
          return (
            <div key={preset.id} className="theme-card">
              <Preview widgets={preset.theme.widgets} />
              <div className="theme-text"><strong>{title}</strong><span>{hint}</span></div>
              <button type="button" className="tonal-button" onClick={() => apply(preset.theme)}>{t.applyTheme}</button>
            </div>
          );
        })}
        {saved.map((theme) => (
          <div key={theme.name} className="theme-card mine">
            <Preview widgets={theme.widgets} />
            <div className="theme-text"><strong>{theme.name}</strong><span>{t.themeMineHint}</span></div>
            <div className="theme-actions">
              <button type="button" className="tonal-button" onClick={() => apply(theme)}>{t.applyTheme}</button>
              <button type="button" className="text-link" onClick={() => remove(theme.name)}>{t.deleteTheme}</button>
            </div>
          </div>
        ))}
      </div>
      <div className="theme-save">
        <input type="text" value={name} placeholder={t.themeNamePlaceholder} aria-label={t.themeNamePlaceholder}
          maxLength={40} onChange={(e) => setName(e.target.value)} />
        <button type="button" className="tonal-button" onClick={saveCurrent}>{t.saveTheme}</button>
      </div>
    </div>
  );
}
