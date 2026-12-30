export type ColorMode = "system" | "light" | "dark";

export type ProviderId =
  | "cloud-sandbox"
  | "anthropic"
  | "openai"
  | "gemini"
  | "openrouter";

export interface ProviderConfig {
  id: ProviderId;
  label: string;
  description: string;
  defaultModel: string;
  models: string[];
  hosted?: boolean;
  connected: boolean;
  apiKey: string;
}

export interface ThemePreset {
  key: string;
  label: string;
  dark: boolean;
  bg: string;
  text: string;
  accent: string;
}

export interface AppearanceSettings {
  mode: ColorMode;
  presetKey: string;
  customMain: string;
  customBg: string;
  customText: string;
  useCustomColors: boolean;
  bgImage: string;
  roundedCanvas: boolean;
  ditherBackdrop: boolean;
  seeThroughSidebar: boolean;
}

export interface WorkspaceFiles {
  "index.html": string;
  "styles.css": string;
  "app.js": string;
}

export type WorkspaceFileName = keyof WorkspaceFiles;

export interface ExecutionStep {
  id: string;
  label: string;
  detail: string;
  engine: "zig-wasm" | "rust-wasm" | "cloud-api" | "sandbox";
  status: "running" | "done";
}

export interface ChatMessage {
  id: string;
  role: "user" | "assistant";
  content: string;
  timestamp: string;
  steps?: ExecutionStep[];
  tokens?: number;
  auditScore?: number;
  followups?: string[];
  providerLabel?: string;
}

export interface CloudTask {
  id: string;
  projectId: string;
  title: string;
  updatedAt: string;
  messages: ChatMessage[];
  files: WorkspaceFiles;
}

export interface CloudProject {
  id: string;
  name: string;
  slug: string;
  collapsed?: boolean;
}

export type ExtensionCategory =
  | "connectors"
  | "mcp"
  | "skills"
  | "plugins";

export interface ExtensionItem {
  id: string;
  category: ExtensionCategory;
  name: string;
  summary: string;
  meta: string;
  connected: boolean;
}

export interface TideSchedule {
  id: string;
  name: string;
  prompt: string;
  scheduleLabel: string;
  nextRunLabel: string;
  enabled: boolean;
  lastRunLabel: string;
}

export type ActiveView =
  | { kind: "chat" }
  | { kind: "usage" }
  | { kind: "tides" }
  | { kind: "admin" }
  | { kind: "extensions"; category: ExtensionCategory }
  | { kind: "settings"; section: "appearance" | "providers" | "usage" | "admin" | "about" };

export type ServerWsStatus =
  | "preview"
  | "disconnected"
  | "connecting"
  | "connected"
  | "reconnecting"
  | "error";

export type OrgRole = "admin" | "member";

export interface OrgMember {
  id: string;
  email: string;
  name?: string;
  role: OrgRole;
  enabled: boolean;
  created_at?: number | string;
  last_seen?: number | string | null;
}

export interface OrgFeatures {
  allow_web_beta: boolean;
  allow_desktop_app: boolean;
  allow_terminal: boolean;
  allow_browser_preview: boolean;
  allow_glide: boolean;
}

export interface OrgProviderFlags {
  anthropic: boolean;
  openai: boolean;
  gemini: boolean;
  openrouter: boolean;
}

export interface OrgState {
  name: string;
  max_seats: number;
  seat_count: number;
  open_join: boolean;
  features: OrgFeatures;
  providers: OrgProviderFlags;
  providers_configured: OrgProviderFlags;
  members: OrgMember[];
  active_ws_clients: number;
  google_configured: boolean;
}

export interface ServerSessionState {
  mode: "preview" | "live";
  serverUrl: string;
  token: string;
  userEmail: string;
  userName: string;
  userRole: OrgRole;
  wsStatus: ServerWsStatus;
  wsError: string | null;
  revokedNotice: string | null;
  lastSyncAt: string | null;
}

export interface AuditIssue {
  rule: string;
  severity: "pass" | "warn" | "info";
  detail: string;
}

export interface AuditSummary {
  score: number;
  issues: AuditIssue[];
  source: "rust-wasm" | "fallback";
}

export interface ZigMetrics {
  tokens: number;
  lines: number;
  bytes: number;
  hashHex: string;
  source: "zig-wasm" | "fallback";
}

export interface TerminalEntry {
  id: string;
  time: string;
  tag: "wasm" | "cloud" | "audit" | "cmd";
  text: string;
}

export interface WasmStatus {
  ready: boolean;
  zigLoaded: boolean;
  rustLoaded: boolean;
  zigVersion?: string;
  rustVersion?: string;
  error?: string;
}

export const THEME_PRESETS: ThemePreset[] = [
  { key: "dark", label: "Graphite", dark: true, bg: "#0a0a0a", text: "#f2f2f2", accent: "#f2f2f2" },
  { key: "black", label: "Pitch", dark: true, bg: "#000000", text: "#f5f5f5", accent: "#f5f5f5" },
  { key: "midnight", label: "Midnight", dark: true, bg: "#0a0e17", text: "#f0f4fa", accent: "#58a6ff" },
  { key: "moss", label: "Moss", dark: true, bg: "#0b120e", text: "#edf5f0", accent: "#34d399" },
  { key: "ember", label: "Ember", dark: true, bg: "#140e0b", text: "#f7efe9", accent: "#fb923c" },
  { key: "plum", label: "Plum", dark: true, bg: "#110c16", text: "#f3edfa", accent: "#a78bfa" },
  { key: "light", label: "Paper", dark: false, bg: "#ffffff", text: "#111111", accent: "#111111" },
  { key: "linen", label: "Linen", dark: false, bg: "#f8f5ef", text: "#1f1914", accent: "#c2591a" },
  { key: "sky", label: "Sky", dark: false, bg: "#f4f8fd", text: "#0f1b2d", accent: "#2563eb" },
  { key: "sage", label: "Sage", dark: false, bg: "#f3f8f4", text: "#122218", accent: "#16804a" },
  { key: "rose", label: "Rose", dark: false, bg: "#fdf6f8", text: "#241419", accent: "#d6336c" },
];

export const DEFAULT_APPEARANCE: AppearanceSettings = {
  mode: "dark",
  presetKey: "dark",
  customMain: "#f2f2f2",
  customBg: "#0a0a0a",
  customText: "#f2f2f2",
  useCustomColors: false,
  bgImage: "",
  roundedCanvas: true,
  ditherBackdrop: false,
  seeThroughSidebar: false,
};

function parseHexToInt(hex: string, fallback: number): number {
  const clean = hex.trim().replace(/^#/, "");
  const expanded =
    clean.length === 3
      ? clean
          .split("")
          .map((c) => c + c)
          .join("")
      : clean;
  if (!/^[0-9a-fA-F]{6}$/.test(expanded)) return fallback;
  return parseInt(expanded, 16);
}

function intToHex(c: number): string {
  return `#${(c & 0xffffff).toString(16).padStart(6, "0")}`;
}

function ch(c: number, shift: number): number {
  return (c >> shift) & 0xff;
}

function mixInt(a: number, b: number, t: number): number {
  const m = (shift: number) =>
    Math.min(255, Math.max(0, Math.round(ch(a, shift) * (1 - t) + ch(b, shift) * t))) << shift;
  return m(16) | m(8) | m(0);
}

function luminance(c: number): number {
  const f = (shift: number) => {
    const v = ch(c, shift) / 255;
    return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * f(16) + 0.7152 * f(8) + 0.722 * 0 + 0.0722 * f(0);
}

function contrastRatio(a: number, b: number): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

function legible(c: number, text: number, on: number, min: number): number {
  for (let i = 0; i <= 20; i++) {
    const cand = mixInt(c, text, i / 20);
    if (contrastRatio(cand, on) >= min) return cand;
  }
  return text;
}

export function resolveThemeColors(
  settings: AppearanceSettings,
  systemPrefersDark: boolean
): {
  isDark: boolean;
  vars: Record<string, string>;
} {
  let bgHex = "#0a0a0a";
  let textHex = "#f2f2f2";
  let accentHex = "#f2f2f2";

  if (settings.useCustomColors) {
    bgHex = settings.customBg;
    textHex = settings.customText;
    accentHex = settings.customMain;
  } else {
    const effectiveDark =
      settings.mode === "dark" || (settings.mode === "system" && systemPrefersDark);
    const preset = THEME_PRESETS.find((p) => p.key === settings.presetKey);
    if (preset && preset.dark === effectiveDark) {
      bgHex = preset.bg;
      textHex = preset.text;
      accentHex = preset.accent;
    } else if (effectiveDark) {
      bgHex = "#0a0a0a";
      textHex = "#f2f2f2";
      accentHex = "#f2f2f2";
    } else {
      bgHex = "#ffffff";
      textHex = "#111111";
      accentHex = "#111111";
    }
  }

  const bg = parseHexToInt(bgHex, 0x0a0a0a);
  const text = parseHexToInt(textHex, 0xf2f2f2);
  const accent = parseHexToInt(accentHex, 0xf2f2f2);
  const isDark = luminance(bg) < 0.35;
  const onAccent = luminance(accent) > 0.45 ? 0x0a0a0a : 0xffffff;
  const toward = isDark ? 0xffffff : 0x000000;
  const step = (d: number, l: number) => mixInt(bg, toward, isDark ? d : l);

  // Neutral pure black / lighter black stepping matching Section 7 & theme.rs
  const sidebar = bg === 0x0a0a0a ? 0x141414 : bg === 0xffffff ? 0xf5f5f5 : step(0.04, 0.038);
  const composer = bg === 0x0a0a0a ? 0x141414 : bg === 0xffffff ? 0xf4f4f4 : step(0.06, 0.045);
  const field = bg === 0x0a0a0a ? 0x1c1c1c : bg === 0xffffff ? 0xefefef : step(0.085, 0.06);
  const menu = bg === 0x0a0a0a ? 0x1e1e1e : bg === 0xffffff ? 0xf0f0f0 : step(0.095, 0.065);
  const bubble = bg === 0x0a0a0a ? 0x1c1c1c : bg === 0xffffff ? 0xf2f2f2 : step(0.085, 0.05);
  const codeBg = bg === 0x0a0a0a ? 0x121212 : bg === 0xffffff ? 0xf6f6f6 : step(0.04, 0.035);

  const soft = legible(mixInt(text, bg, 0.12), text, menu, 7);
  const muted = legible(mixInt(text, bg, isDark ? 0.30 : 0.32), text, menu, 5.2);
  const faint = legible(mixInt(text, bg, isDark ? 0.45 : 0.46), text, menu, 4.5);

  return {
    isDark,
    vars: {
      "--vouy-canvas": intToHex(bg),
      "--vouy-sidebar": intToHex(sidebar),
      "--vouy-composer": intToHex(composer),
      "--vouy-field": intToHex(field),
      "--vouy-menu": intToHex(menu),
      "--vouy-bubble": intToHex(bubble),
      "--vouy-code-bg": intToHex(codeBg),
      "--vouy-hover": isDark ? "rgba(255, 255, 255, 0.065)" : "rgba(0, 0, 0, 0.05)",
      "--vouy-selected": isDark ? "rgba(255, 255, 255, 0.115)" : "rgba(0, 0, 0, 0.09)",
      "--vouy-line-strong": isDark ? "rgba(255, 255, 255, 0.14)" : "rgba(0, 0, 0, 0.13)",
      "--vouy-text": intToHex(text),
      "--vouy-soft": intToHex(soft),
      "--vouy-muted": intToHex(muted),
      "--vouy-faint": intToHex(faint),
      "--vouy-accent": intToHex(accent),
      "--vouy-on-accent": intToHex(onAccent),
      "--vouy-good": isDark ? "#6fd195" : "#1a7f42",
      "--vouy-danger": isDark ? "#f87171" : "#d02626",
      "--vouy-info": isDark ? "#6cb2ff" : "#1d63d8",
    },
  };
}
