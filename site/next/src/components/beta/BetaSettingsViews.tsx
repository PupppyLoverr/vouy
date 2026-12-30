"use client";

import React, { useMemo, useState } from "react";
import {
  DEFAULT_APPEARANCE,
  THEME_PRESETS,
  type AppearanceSettings,
  type CloudTask,
  type ColorMode,
  type ExtensionCategory,
  type ExtensionItem,
  type ProviderConfig,
  type ProviderId,
  type TideSchedule,
  type WasmStatus,
} from "./types";
import { BACKGROUND_PRESETS, build40WeekActivity } from "./sandbox-defaults";
import { IconCheck, IconPlus, IconSearch } from "./BetaIcons";
import { estimateCostUsdWithRust, searchWithZig } from "./wasm-bridge";

/* ---------------- Appearance View ---------------- */

interface AppearanceViewProps {
  appearance: AppearanceSettings;
  onChange: (next: AppearanceSettings) => void;
}

export function AppearanceView({ appearance, onChange }: AppearanceViewProps) {
  const update = (patch: Partial<AppearanceSettings>) =>
    onChange({ ...appearance, ...patch });

  const setMode = (mode: ColorMode) => {
    const presetKey =
      mode === "light" ? "light" : mode === "dark" ? "dark" : appearance.presetKey;
    const preset = THEME_PRESETS.find((p) => p.key === presetKey);
    update({
      mode,
      presetKey,
      useCustomColors: false,
      ...(preset
        ? {
            customMain: preset.accent,
            customBg: preset.bg,
            customText: preset.text,
          }
        : {}),
    });
  };

  return (
    <div className="vouy-page-scroll">
      <div className="vouy-page-inner">
        <header className="vouy-page-heading">
          <h1>Appearance</h1>
          <p>Theme polarity, custom colors, canvas geometry, and backdrop controls.</p>
        </header>

        <section className="vouy-section-group">
          <div className="vouy-section-label">Theme</div>
          <div className="vouy-setting-row">
            <div className="vouy-setting-copy">
              <span className="vouy-setting-title">Color mode</span>
              <span className="vouy-setting-sub">
                Choose light, dark, or match your system
              </span>
            </div>
            <div className="vouy-seg" role="radiogroup" aria-label="Color mode">
              {(["system", "light", "dark"] as ColorMode[]).map((m) => (
                <button
                  key={m}
                  type="button"
                  role="radio"
                  aria-checked={!appearance.useCustomColors && appearance.mode === m}
                  className={`vouy-seg-btn ${
                    !appearance.useCustomColors && appearance.mode === m ? "is-active" : ""
                  }`}
                  onClick={() => setMode(m)}
                >
                  {m[0].toUpperCase() + m.slice(1)}
                </button>
              ))}
            </div>
          </div>

          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fill, minmax(112px, 1fr))",
              gap: 8,
              paddingTop: 4,
            }}
          >
            {THEME_PRESETS.map((p) => {
              const active =
                !appearance.useCustomColors && appearance.presetKey === p.key;
              return (
                <button
                  key={p.key}
                  type="button"
                  onClick={() =>
                    update({
                      mode: p.dark ? "dark" : "light",
                      presetKey: p.key,
                      useCustomColors: false,
                      customMain: p.accent,
                      customBg: p.bg,
                      customText: p.text,
                    })
                  }
                  style={{
                    padding: "9px 12px",
                    borderRadius: 12,
                    background: active ? "var(--vouy-selected)" : "var(--vouy-field)",
                    color: "var(--vouy-text)",
                    display: "flex",
                    alignItems: "center",
                    gap: 8,
                    cursor: "pointer",
                    fontSize: 12.5,
                    fontWeight: 500,
                  }}
                >
                  <span
                    style={{
                      width: 16,
                      height: 16,
                      borderRadius: 9999,
                      background: p.bg,
                      display: "inline-flex",
                      alignItems: "center",
                      justifyContent: "center",
                      flex: "none",
                      outline: "1px solid var(--vouy-line-strong)",
                    }}
                  >
                    <span
                      style={{
                        width: 6,
                        height: 6,
                        borderRadius: 9999,
                        background: p.accent,
                      }}
                    />
                  </span>
                  <span>{p.label}</span>
                </button>
              );
            })}
          </div>
        </section>

        <section className="vouy-section-group">
          <div className="vouy-section-label">Colors</div>
          {(
            [
              ["Main", "customMain", "Accent color for primary actions and active toggles"],
              ["Background", "customBg", "Base canvas luminance surface"],
              ["Text", "customText", "Primary foreground ink"],
            ] as const
          ).map(([label, key, sub]) => (
            <div className="vouy-setting-row" key={key}>
              <div className="vouy-setting-copy">
                <span className="vouy-setting-title">{label}</span>
                <span className="vouy-setting-sub">{sub}</span>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <div className="vouy-search-pill" style={{ width: 108, height: 30, padding: "0 10px" }}>
                  <input
                    type="text"
                    value={appearance[key]}
                    onChange={(e) =>
                      update({ [key]: e.target.value, useCustomColors: true })
                    }
                    aria-label={`${label} color hex`}
                    style={{ fontVariantNumeric: "tabular-nums", fontSize: 12.5 }}
                  />
                </div>
                <label
                  style={{
                    width: 28,
                    height: 28,
                    borderRadius: 9999,
                    background: appearance[key],
                    cursor: "pointer",
                    outline: "1px solid var(--vouy-line-strong)",
                    overflow: "hidden",
                    display: "inline-block",
                  }}
                >
                  <input
                    type="color"
                    value={
                      /^#[0-9a-fA-F]{6}$/.test(appearance[key])
                        ? appearance[key]
                        : "#0a0a0a"
                    }
                    onChange={(e) =>
                      update({ [key]: e.target.value, useCustomColors: true })
                    }
                    aria-label={`Pick ${label} color`}
                    style={{ opacity: 0, width: "100%", height: "100%", cursor: "pointer" }}
                  />
                </label>
              </div>
            </div>
          ))}
        </section>

        <section className="vouy-section-group">
          <div className="vouy-section-label">Background image</div>
          <div className="vouy-setting-row" style={{ flexWrap: "wrap" }}>
            <div className="vouy-setting-copy">
              <span className="vouy-setting-title">Picture behind your chats</span>
              <span className="vouy-setting-sub">
                {appearance.bgImage ? "Custom backdrop active" : "None"}
              </span>
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
              {BACKGROUND_PRESETS.map((preset) => (
                <button
                  key={preset.label}
                  type="button"
                  className={`vouy-pill-btn ${
                    appearance.bgImage === preset.url ? "is-primary" : ""
                  }`}
                  onClick={() => update({ bgImage: preset.url })}
                >
                  {preset.label}
                </button>
              ))}
            </div>
          </div>
          <div className="vouy-search-pill">
            <input
              type="url"
              value={appearance.bgImage.startsWith("data:") ? "" : appearance.bgImage}
              onChange={(e) => update({ bgImage: e.target.value })}
              placeholder="Paste image URL (https://...)"
              aria-label="Background image URL"
            />
          </div>
        </section>

        <section className="vouy-section-group">
          <div className="vouy-section-label">Window</div>
          <div className="vouy-setting-row">
            <div className="vouy-setting-copy">
              <span className="vouy-setting-title">Rounded canvas</span>
              <span className="vouy-setting-sub">
                Frame pages inside a 16px concentric rounded canvas with a 6px gap
              </span>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={appearance.roundedCanvas}
              aria-label="Toggle rounded canvas"
              className={`vouy-toggle ${appearance.roundedCanvas ? "is-on" : ""}`}
              onClick={() => update({ roundedCanvas: !appearance.roundedCanvas })}
            >
              <span className="vouy-toggle-knob" />
            </button>
          </div>

          <div className="vouy-setting-row">
            <div className="vouy-setting-copy">
              <span className="vouy-setting-title">Dithered halftone home backdrop</span>
              <span className="vouy-setting-sub">
                Subtle interactive halftone horizon behind the home composer
              </span>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={appearance.ditherBackdrop}
              aria-label="Toggle dithered halftone home backdrop"
              className={`vouy-toggle ${appearance.ditherBackdrop ? "is-on" : ""}`}
              onClick={() => update({ ditherBackdrop: !appearance.ditherBackdrop })}
            >
              <span className="vouy-toggle-knob" />
            </button>
          </div>

          <div className="vouy-setting-row">
            <div className="vouy-setting-copy">
              <span className="vouy-setting-title">See-through sidebar</span>
              <span className="vouy-setting-sub">
                Translucent glass material behind the sidebar navigation
              </span>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={appearance.seeThroughSidebar}
              aria-label="Toggle see-through sidebar"
              className={`vouy-toggle ${appearance.seeThroughSidebar ? "is-on" : ""}`}
              onClick={() => update({ seeThroughSidebar: !appearance.seeThroughSidebar })}
            >
              <span className="vouy-toggle-knob" />
            </button>
          </div>
        </section>

        <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
          <button
            type="button"
            className="vouy-pill-btn"
            onClick={() => onChange(DEFAULT_APPEARANCE)}
          >
            Reset appearance
          </button>
          <span style={{ fontSize: 12.5, color: "var(--vouy-faint)" }}>
            Restore neutral #0A0A0A canvas and default toggles
          </span>
        </div>
      </div>
    </div>
  );
}

/* ---------------- Providers View ---------------- */

interface ProvidersViewProps {
  providers: ProviderConfig[];
  selectedProvider: ProviderId;
  onSelectProvider: (id: ProviderId) => void;
  onConnectProvider: (id: ProviderId, apiKey: string) => void;
  onDisconnectProvider: (id: ProviderId) => void;
}

export function ProvidersView({
  providers,
  selectedProvider,
  onSelectProvider,
  onConnectProvider,
  onDisconnectProvider,
}: ProvidersViewProps) {
  const [query, setQuery] = useState("");
  const [editingId, setEditingId] = useState<ProviderId | null>(null);
  const [draftKey, setDraftKey] = useState("");

  const visible = providers.filter(
    (p) => !query.trim() || searchWithZig(`${p.label} ${p.description}`, query)
  );

  const submitKey = (id: ProviderId) => {
    const k = draftKey.trim();
    if (!k) return;
    onConnectProvider(id, k);
    setDraftKey("");
    setEditingId(null);
  };

  return (
    <div className="vouy-page-scroll">
      <div className="vouy-page-inner">
        <header className="vouy-page-heading">
          <h1>Providers</h1>
          <p>
            Connect hosted or BYOK model providers. API keys stay strictly in browser memory and are sent over HTTPS to /api/beta/chat.
          </p>
        </header>

        <div className="vouy-search-pill">
          <IconSearch size={14} />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search providers..."
            aria-label="Search providers"
          />
        </div>

        <section className="vouy-section-group">
          <div className="vouy-section-label">Available providers</div>
          {visible.map((p) => {
            const isEditing = editingId === p.id;
            const isSelected = selectedProvider === p.id;
            return (
              <div key={p.id} style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <div className="vouy-setting-row">
                  <div className="vouy-setting-copy">
                    <span className="vouy-setting-title">
                      {p.label}
                      {isSelected && (
                        <span
                          style={{
                            marginLeft: 8,
                            fontSize: 11.5,
                            color: "var(--vouy-muted)",
                            fontWeight: 500,
                          }}
                        >
                          Active
                        </span>
                      )}
                    </span>
                    <span className="vouy-setting-sub">{p.description}</span>
                  </div>

                  <div style={{ display: "flex", alignItems: "center", gap: 8, flex: "none" }}>
                    {p.connected ? (
                      <>
                        {!isSelected && (
                          <button
                            type="button"
                            className="vouy-pill-btn is-primary"
                            onClick={() => onSelectProvider(p.id)}
                          >
                            Use
                          </button>
                        )}
                        {!p.hosted && (
                          <button
                            type="button"
                            className="vouy-pill-btn"
                            onClick={() => onDisconnectProvider(p.id)}
                          >
                            Disconnect
                          </button>
                        )}
                        {p.hosted && (
                          <span
                            style={{
                              fontSize: 12.5,
                              fontWeight: 500,
                              color: "var(--vouy-good)",
                            }}
                          >
                            Connected
                          </span>
                        )}
                      </>
                    ) : (
                      <button
                        type="button"
                        className="vouy-pill-btn"
                        onClick={() => {
                          setEditingId(isEditing ? null : p.id);
                          setDraftKey("");
                        }}
                      >
                        Connect
                      </button>
                    )}
                  </div>
                </div>

                {isEditing && (
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: 8,
                      paddingBottom: 6,
                    }}
                  >
                    <div className="vouy-search-pill" style={{ flex: 1 }}>
                      <input
                        type="password"
                        autoFocus
                        autoComplete="off"
                        value={draftKey}
                        onChange={(e) => setDraftKey(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            submitKey(p.id);
                          }
                        }}
                        placeholder={`Paste ${p.label} API key (memory only)`}
                        aria-label={`${p.label} API key`}
                      />
                    </div>
                    <button
                      type="button"
                      className="vouy-pill-btn is-primary"
                      onClick={() => submitKey(p.id)}
                    >
                      Save
                    </button>
                    <button
                      type="button"
                      className="vouy-pill-btn"
                      onClick={() => setEditingId(null)}
                    >
                      Cancel
                    </button>
                  </div>
                )}
              </div>
            );
          })}
        </section>
      </div>
    </div>
  );
}

/* ---------------- Usage View (Cardless + 40-week Heatmap) ---------------- */

interface UsageViewProps {
  tasks: CloudTask[];
  sessionTokens: number;
}

export function UsageView({ tasks, sessionTokens }: UsageViewProps) {
  const activity = useMemo(() => build40WeekActivity(), []);
  const [hovered, setHovered] = useState<{ date: string; tokens: number } | null>(null);

  const maxDay = useMemo(
    () => Math.max(1, ...activity.map((d) => d.tokens)),
    [activity]
  );

  const weekTokens = useMemo(
    () =>
      activity.slice(-7).reduce((acc, d) => acc + d.tokens, 0) + sessionTokens,
    [activity, sessionTokens]
  );

  const totalTokens = useMemo(
    () =>
      activity.reduce((acc, d) => acc + d.tokens, 0) + sessionTokens,
    [activity, sessionTokens]
  );

  const formatShort = (n: number) =>
    n >= 1_000_000
      ? `${(n / 1_000_000).toFixed(2)}M`
      : n >= 1_000
        ? `${(n / 1_000).toFixed(1)}k`
        : String(n);

  const weeks = useMemo(() => {
    const cols: { date: string; tokens: number }[][] = [];
    for (let w = 0; w < 40; w++) {
      cols.push(activity.slice(w * 7, w * 7 + 7));
    }
    return cols;
  }, [activity]);

  return (
    <div className="vouy-page-scroll">
      <div className="vouy-page-inner">
        <header className="vouy-page-heading">
          <h1>Usage</h1>
          <p>Cloud session tokens, 40-week activity rhythm, and estimated cost.</p>
        </header>

        {/* Cardless top stats with subtle vertical separators */}
        <section className="vouy-usage-stats" aria-label="Usage summary">
          <div className="vouy-usage-stat">
            <span style={{ fontSize: 12, color: "var(--vouy-muted)", fontWeight: 500 }}>
              Last 7 days
            </span>
            <span className="vouy-usage-val">{formatShort(weekTokens)}</span>
            <span style={{ fontSize: 12.5, color: "var(--vouy-soft)", fontVariantNumeric: "tabular-nums" }}>
              ${estimateCostUsdWithRust(weekTokens, Math.round(weekTokens * 0.25)).toFixed(2)} est.
            </span>
          </div>

          <div className="vouy-usage-stat has-sep">
            <span style={{ fontSize: 12, color: "var(--vouy-muted)", fontWeight: 500 }}>
              All time
            </span>
            <span className="vouy-usage-val">{formatShort(totalTokens)}</span>
            <span style={{ fontSize: 12.5, color: "var(--vouy-soft)", fontVariantNumeric: "tabular-nums" }}>
              ${estimateCostUsdWithRust(totalTokens, Math.round(totalTokens * 0.25)).toFixed(2)} est.
            </span>
          </div>

          <div className="vouy-usage-stat has-sep">
            <span style={{ fontSize: 12, color: "var(--vouy-muted)", fontWeight: 500 }}>
              Tasks
            </span>
            <span className="vouy-usage-val">{tasks.length}</span>
            <span style={{ fontSize: 12.5, color: "var(--vouy-soft)" }}>
              Cloud sessions
            </span>
          </div>
        </section>

        {/* Full-width 40-week Activity heatmap — cardless */}
        <section className="vouy-section-group">
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 12,
            }}
          >
            <span style={{ fontSize: 13, fontWeight: 500, color: "var(--vouy-text)" }}>
              Activity
            </span>
            <span
              style={{
                fontSize: 12,
                color: "var(--vouy-muted)",
                fontVariantNumeric: "tabular-nums",
              }}
            >
              {hovered
                ? `${hovered.date} · ${hovered.tokens.toLocaleString()} tokens`
                : "40 weeks · Hover any day"}
            </span>
          </div>

          <div className="vouy-heatmap-grid" role="img" aria-label="40-week cloud token activity heatmap">
            {weeks.map((col, wi) => (
              <div className="vouy-heatmap-col" key={wi}>
                {col.map((day, di) => {
                  const ratio = day.tokens === 0 ? 0 : Math.max(0.22, day.tokens / maxDay);
                  return (
                    <div
                      key={`${wi}-${di}`}
                      className="vouy-heatmap-cell"
                      onMouseEnter={() => setHovered(day)}
                      onMouseLeave={() => setHovered(null)}
                      title={`${day.date}: ${day.tokens.toLocaleString()} tokens`}
                      style={
                        ratio > 0
                          ? {
                              background: "var(--vouy-accent)",
                              opacity: 0.24 + ratio * 0.76,
                            }
                          : undefined
                      }
                    />
                  );
                })}
              </div>
            ))}
          </div>
        </section>

        <section className="vouy-section-group">
          <div className="vouy-section-label">By model</div>
          {[
            { model: "vouy-cloud-1", provider: "Cloud Sandbox", calls: 18 + tasks.length, tokens: 124_400 + sessionTokens, cost: "$0.00" },
            { model: "claude-sonnet-4-5", provider: "Anthropic", calls: 11, tokens: 82_100, cost: "$0.39" },
            { model: "gpt-5", provider: "OpenAI", calls: 7, tokens: 51_600, cost: "$0.24" },
          ].map((r) => (
            <div className="vouy-setting-row" key={r.model}>
              <div className="vouy-setting-copy">
                <span className="vouy-setting-title">{r.model}</span>
                <span className="vouy-setting-sub">
                  {r.provider} · {r.calls} requests
                </span>
              </div>
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: 12,
                  fontSize: 12.5,
                  fontVariantNumeric: "tabular-nums",
                }}
              >
                <span style={{ color: "var(--vouy-muted)" }}>{formatShort(r.tokens)} tokens</span>
                <span style={{ fontWeight: 500, color: "var(--vouy-text)" }}>{r.cost}</span>
              </div>
            </div>
          ))}
        </section>

        <section className="vouy-section-group">
          <div className="vouy-section-label">By task</div>
          {tasks.map((t) => {
            const taskTok = t.messages.reduce((sum, m) => sum + (m.tokens || 42), 0);
            return (
              <div className="vouy-setting-row" key={t.id}>
                <div className="vouy-setting-copy">
                  <span className="vouy-setting-title">{t.title}</span>
                  <span className="vouy-setting-sub">
                    {t.updatedAt} · {t.messages.length} turns
                  </span>
                </div>
                <span
                  style={{
                    fontSize: 12.5,
                    fontWeight: 500,
                    color: "var(--vouy-soft)",
                    fontVariantNumeric: "tabular-nums",
                  }}
                >
                  {formatShort(taskTok)} tokens
                </span>
              </div>
            );
          })}
        </section>
      </div>
    </div>
  );
}

/* ---------------- Extensions View (ZERO duplicate inner tab bar) ---------------- */

const CATEGORY_COPY: Record<ExtensionCategory, { title: string; subtitle: string }> = {
  connectors: {
    title: "Connectors",
    subtitle: "Cloud integrations available inside hosted Vouy sessions.",
  },
  mcp: {
    title: "MCP servers",
    subtitle: "Streamable HTTP Model Context Protocol endpoints for cloud tools.",
  },
  skills: {
    title: "Skills",
    subtitle: "Design craft and engineering playbooks bundled in the workspace.",
  },
  plugins: {
    title: "Plugins",
    subtitle: "Client-side Rust and Zig WebAssembly modules powering Cloud Beta.",
  },
};

interface ExtensionsViewProps {
  category: ExtensionCategory;
  extensions: ExtensionItem[];
  onToggleExtension: (id: string) => void;
}

export function ExtensionsView({
  category,
  extensions,
  onToggleExtension,
}: ExtensionsViewProps) {
  const [query, setQuery] = useState("");
  const copy = CATEGORY_COPY[category];
  const rows = extensions.filter(
    (item) =>
      item.category === category &&
      (!query.trim() || searchWithZig(`${item.name} ${item.summary} ${item.meta}`, query))
  );

  return (
    <div className="vouy-page-scroll">
      <div className="vouy-page-inner">
        <header className="vouy-page-heading">
          <h1>{copy.title}</h1>
          <p>{copy.subtitle}</p>
        </header>

        <div className="vouy-search-pill">
          <IconSearch size={14} />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={`Search ${copy.title.toLowerCase()}...`}
            aria-label={`Search ${copy.title}`}
          />
        </div>

        <section className="vouy-section-group">
          {rows.map((item) => (
            <div className="vouy-setting-row" key={item.id}>
              <div className="vouy-setting-copy">
                <span className="vouy-setting-title">{item.name}</span>
                <span className="vouy-setting-sub">
                  {item.summary} · {item.meta}
                </span>
              </div>
              <button
                type="button"
                className={`vouy-pill-btn ${item.connected ? "" : "is-primary"}`}
                onClick={() => onToggleExtension(item.id)}
              >
                {item.connected ? "Disconnect" : "Connect"}
              </button>
            </div>
          ))}
          {rows.length === 0 && (
            <p style={{ fontSize: 13, color: "var(--vouy-muted)" }}>
              No matching entries in {copy.title}.
            </p>
          )}
        </section>
      </div>
    </div>
  );
}

/* ---------------- Tides View (Scheduled Cloud Tasks) ---------------- */

interface TidesViewProps {
  tides: TideSchedule[];
  onToggleTide: (id: string) => void;
  onAddTide: (name: string, prompt: string, scheduleLabel: string) => void;
}

export function TidesView({ tides, onToggleTide, onAddTide }: TidesViewProps) {
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [prompt, setPrompt] = useState("");
  const [schedule, setSchedule] = useState("Daily at 09:00 UTC");

  const handleCreate = (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !prompt.trim()) return;
    onAddTide(name.trim(), prompt.trim(), schedule);
    setName("");
    setPrompt("");
    setCreating(false);
  };

  return (
    <div className="vouy-page-scroll">
      <div className="vouy-page-inner">
        <header
          className="vouy-page-heading"
          style={{ flexDirection: "row", alignItems: "flex-start", justifyContent: "space-between", gap: 16 }}
        >
          <div>
            <h1>Tides</h1>
            <p>Recurring cloud tasks running on schedule in the hosted sandbox.</p>
          </div>
          <button
            type="button"
            className="vouy-pill-btn is-primary"
            onClick={() => setCreating((c) => !c)}
          >
            <IconPlus size={14} />
            <span>New tide</span>
          </button>
        </header>

        {creating && (
          <form
            onSubmit={handleCreate}
            style={{
              padding: 16,
              borderRadius: 16,
              background: "var(--vouy-composer)",
              display: "flex",
              flexDirection: "column",
              gap: 10,
            }}
          >
            <div className="vouy-search-pill">
              <input
                type="text"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="Schedule name (e.g. Morning contrast sweep)"
                aria-label="Tide name"
              />
            </div>
            <div className="vouy-search-pill">
              <input
                type="text"
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                placeholder="What should Vouy run on each tick?"
                aria-label="Tide prompt"
              />
            </div>
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
              <div className="vouy-seg">
                {["Every 6 hours", "Daily at 09:00 UTC", "Mondays at 10:00 UTC"].map((opt) => (
                  <button
                    key={opt}
                    type="button"
                    className={`vouy-seg-btn ${schedule === opt ? "is-active" : ""}`}
                    onClick={() => setSchedule(opt)}
                  >
                    {opt}
                  </button>
                ))}
              </div>
              <div style={{ display: "flex", gap: 6 }}>
                <button type="button" className="vouy-pill-btn" onClick={() => setCreating(false)}>
                  Cancel
                </button>
                <button type="submit" className="vouy-pill-btn is-primary">
                  Schedule
                </button>
              </div>
            </div>
          </form>
        )}

        <section className="vouy-section-group">
          <div className="vouy-section-label">Scheduled cloud tasks</div>
          {tides.map((t) => (
            <div className="vouy-setting-row" key={t.id}>
              <div className="vouy-setting-copy">
                <span className="vouy-setting-title">{t.name}</span>
                <span className="vouy-setting-sub">{t.prompt}</span>
                <span
                  style={{
                    fontSize: 12,
                    fontWeight: 500,
                    color: "var(--vouy-faint)",
                    marginTop: 2,
                    fontVariantNumeric: "tabular-nums",
                  }}
                >
                  {t.scheduleLabel} · Next run: {t.nextRunLabel} · Last: {t.lastRunLabel}
                </span>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={t.enabled}
                aria-label={`Toggle ${t.name}`}
                className={`vouy-toggle ${t.enabled ? "is-on" : ""}`}
                onClick={() => onToggleTide(t.id)}
              >
                <span className="vouy-toggle-knob" />
              </button>
            </div>
          ))}
        </section>
      </div>
    </div>
  );
}

/* ---------------- About View ---------------- */

export function AboutView({ wasmStatus }: { wasmStatus: WasmStatus }) {
  return (
    <div className="vouy-page-scroll">
      <div className="vouy-page-inner">
        <header className="vouy-page-heading">
          <h1>Vouy Cloud Beta</h1>
          <p>
            Hosted browser edition powered by compiled Rust and Zig WebAssembly modules with zero local disk access.
          </p>
        </header>

        <section className="vouy-section-group">
          <div className="vouy-section-label">WebAssembly runtime</div>
          <div className="vouy-setting-row">
            <div className="vouy-setting-copy">
              <span className="vouy-setting-title">Zig Engine (vouy-zig.wasm)</span>
              <span className="vouy-setting-sub">
                Token estimation, line/byte counting, FNV checksum, and live task search
              </span>
            </div>
            <span
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: 6,
                fontSize: 12.5,
                fontWeight: 500,
                color: wasmStatus.zigLoaded ? "var(--vouy-good)" : "var(--vouy-muted)",
              }}
            >
              {wasmStatus.zigLoaded && <IconCheck size={14} />}
              {wasmStatus.zigLoaded ? "Loaded" : "Initializing"}
            </span>
          </div>

          <div className="vouy-setting-row">
            <div className="vouy-setting-copy">
              <span className="vouy-setting-title">Rust Auditor (vouy-rust.wasm)</span>
              <span className="vouy-setting-sub">
                Real-time design quality, contrast polarity, and anti-slop scoring
              </span>
            </div>
            <span
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: 6,
                fontSize: 12.5,
                fontWeight: 500,
                color: wasmStatus.rustLoaded ? "var(--vouy-good)" : "var(--vouy-muted)",
              }}
            >
              {wasmStatus.rustLoaded && <IconCheck size={14} />}
              {wasmStatus.rustLoaded ? "Loaded" : "Initializing"}
            </span>
          </div>
        </section>

        <section className="vouy-section-group">
          <div className="vouy-section-label">Keyboard shortcuts</div>
          {[
            ["New task", "⌘N"],
            ["Search tasks", "⌘K"],
            ["Toggle Cloud Sandbox", "⌘J"],
            ["Open Settings", "⌘,"],
          ].map(([label, key]) => (
            <div className="vouy-setting-row" key={label}>
              <span className="vouy-setting-title">{label}</span>
              <span
                style={{
                  fontSize: 12.5,
                  fontWeight: 500,
                  color: "var(--vouy-muted)",
                }}
              >
                {key}
              </span>
            </div>
          ))}
        </section>
      </div>
    </div>
  );
}
