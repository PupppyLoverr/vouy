import type {
  CloudProject,
  CloudTask,
  ExtensionItem,
  ProviderConfig,
  TideSchedule,
  WorkspaceFiles,
} from "./types";

export const INITIAL_PROVIDERS: ProviderConfig[] = [
  {
    id: "cloud-sandbox",
    label: "Cloud Sandbox (Hosted)",
    description: "Built-in hosted workspace runtime with Rust + Zig WASM auditing",
    defaultModel: "vouy-cloud-1",
    models: ["vouy-cloud-1", "vouy-cloud-fast"],
    hosted: true,
    connected: true,
    apiKey: "",
  },
  {
    id: "anthropic",
    label: "Anthropic",
    description: "Claude models via HTTPS session key, kept in browser memory",
    defaultModel: "claude-sonnet-4-5",
    models: ["claude-sonnet-4-5", "claude-opus-4-1", "claude-haiku-4-5"],
    connected: false,
    apiKey: "",
  },
  {
    id: "openai",
    label: "OpenAI",
    description: "GPT-5 and o-series models via HTTPS session key",
    defaultModel: "gpt-5",
    models: ["gpt-5", "gpt-5-mini", "o4-mini"],
    connected: false,
    apiKey: "",
  },
  {
    id: "gemini",
    label: "Gemini",
    description: "Gemini 2.5 Pro & Flash via HTTPS session key",
    defaultModel: "gemini-2.5-pro",
    models: ["gemini-2.5-pro", "gemini-2.5-flash"],
    connected: false,
    apiKey: "",
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    description: "Unified model routing via HTTPS session key",
    defaultModel: "anthropic/claude-sonnet-4.5",
    models: ["anthropic/claude-sonnet-4.5", "openai/gpt-5", "google/gemini-2.5-pro"],
    connected: false,
    apiKey: "",
  },
];

export const DEFAULT_WORKSPACE_FILES: WorkspaceFiles = {
  "index.html": `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>Monolith Studio</title>
</head>
<body>
  <header class="top">
    <span class="mark">MONOLITH</span>
    <nav class="links">
      <a href="#work">Index</a>
      <a href="#notes">Notes</a>
      <button id="theme-btn" class="pill" type="button">Invert</button>
    </nav>
  </header>

  <main class="stage">
    <section class="hero">
      <h1>Quiet instruments for precise teams.</h1>
      <p class="lead">Built in the browser with live Rust and Zig WebAssembly analysis.</p>
      <div class="actions">
        <button id="pulse-btn" class="pill primary" type="button">Run benchmark</button>
        <span id="status-readout" class="meta">Ready · 0 runs</span>
      </div>
    </section>

    <section id="work" class="metrics" aria-label="Telemetry">
      <div class="metric">
        <span class="k">Frame budget</span>
        <strong id="m-frame">16.6 ms</strong>
      </div>
      <div class="metric">
        <span class="k">Surface contrast</span>
        <strong>14.8:1</strong>
      </div>
      <div class="metric">
        <span class="k">Bundle weight</span>
        <strong>4.2 KB</strong>
      </div>
    </section>
  </main>
</body>
</html>`,
  "styles.css": `:root {
  --bg: #0a0a0a;
  --surface: #141414;
  --surface-2: #1d1d1d;
  --ink: #f2f2f2;
  --muted: #9a9a9a;
  --accent: #f2f2f2;
  --on-accent: #0a0a0a;
}

body.light {
  --bg: #ffffff;
  --surface: #f4f4f4;
  --surface-2: #eaeaea;
  --ink: #111111;
  --muted: #5a5a5a;
  --accent: #111111;
  --on-accent: #ffffff;
}

* { box-sizing: border-box; margin: 0; padding: 0; }

body {
  min-height: 100vh;
  background: var(--bg);
  color: var(--ink);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  line-height: 1.5;
  padding: 28px;
  transition: background 220ms ease, color 220ms ease;
}

.top {
  max-width: 760px;
  margin: 0 auto 64px;
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.mark {
  font-size: 13px;
  font-weight: 700;
  letter-spacing: 0.14em;
}

.links {
  display: flex;
  align-items: center;
  gap: 18px;
  font-size: 13px;
  color: var(--muted);
}

.links a { color: inherit; text-decoration: none; }
.links a:hover { color: var(--ink); }

.stage {
  max-width: 760px;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 56px;
}

h1 {
  font-size: clamp(32px, 5vw, 52px);
  font-weight: 600;
  line-height: 1.04;
  letter-spacing: -0.04em;
  max-width: 14ch;
}

.lead {
  margin-top: 16px;
  font-size: 15px;
  color: var(--muted);
  max-width: 44ch;
}

.actions {
  margin-top: 26px;
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: wrap;
}

.pill {
  height: 34px;
  padding: 0 16px;
  border: none;
  border-radius: 9999px;
  background: var(--surface-2);
  color: var(--ink);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
}

.pill.primary {
  background: var(--accent);
  color: var(--on-accent);
}

.meta {
  font-size: 13px;
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}

.metrics {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 18px;
  padding-top: 28px;
}

.metric {
  padding: 18px;
  border-radius: 16px;
  background: var(--surface);
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.metric .k {
  font-size: 12px;
  color: var(--muted);
}

.metric strong {
  font-size: 24px;
  font-weight: 600;
  letter-spacing: -0.03em;
  font-variant-numeric: tabular-nums;
}

@media (max-width: 560px) {
  .metrics { grid-template-columns: 1fr; }
}`,
  "app.js": `const status = document.getElementById("status-readout");
const frameEl = document.getElementById("m-frame");
const pulseBtn = document.getElementById("pulse-btn");
const themeBtn = document.getElementById("theme-btn");

let runs = 0;

pulseBtn?.addEventListener("click", () => {
  runs += 1;
  const start = performance.now();
  let acc = 0;
  for (let i = 0; i < 60000; i++) acc += Math.sqrt(i);
  const elapsed = (performance.now() - start).toFixed(2);
  if (frameEl) frameEl.textContent = elapsed + " ms";
  if (status) status.textContent = "Verified · " + runs + (runs === 1 ? " run" : " runs");
  void acc;
});

themeBtn?.addEventListener("click", () => {
  document.body.classList.toggle("light");
});`,
};

export const INITIAL_PROJECTS: CloudProject[] = [
  { id: "proj-cloud-studio", name: "cloud-studio", slug: "cloud-studio" },
  { id: "proj-editorial", name: "editorial-kit", slug: "editorial-kit" },
  { id: "proj-signal", name: "signal-lab", slug: "signal-lab" },
];

export const INITIAL_TASKS: CloudTask[] = [
  {
    id: "task-monolith",
    projectId: "proj-cloud-studio",
    title: "Monolith studio landing page",
    updatedAt: "Today, 14:20",
    files: DEFAULT_WORKSPACE_FILES,
    messages: [
      {
        id: "m-1",
        role: "user",
        content: "Build a crisp neutral dark landing page with live benchmark telemetry and a light mode invert toggle.",
        timestamp: "14:19",
      },
      {
        id: "m-2",
        role: "assistant",
        content:
          "Built the Monolith Studio workspace across `index.html`, `styles.css`, and `app.js` using pure neutral luminance steps (`#0A0A0A` -> `#141414` -> `#1D1D1D`) with zero card borders, pill buttons, and an interactive benchmark readout.\n\nOpen the Cloud Sandbox pane to inspect the live preview, edit files, or review the Rust + Zig WASM audit.",
        timestamp: "14:20",
        tokens: 412,
        auditScore: 96,
        providerLabel: "Cloud Sandbox",
        steps: [
          {
            id: "s-1",
            label: "Tokenize prompt and workspace",
            detail: "Zig WASM indexed 3 virtual files",
            engine: "zig-wasm",
            status: "done",
          },
          {
            id: "s-2",
            label: "Generate virtual cloud files",
            detail: "Updated index.html, styles.css, app.js",
            engine: "cloud-api",
            status: "done",
          },
          {
            id: "s-3",
            label: "Run design quality audit",
            detail: "Rust WASM verified neutral luminance and contrast",
            engine: "rust-wasm",
            status: "done",
          },
        ],
        followups: [
          "Add a live pricing comparison strip",
          "Switch palette to warm linen paper",
          "Add keyboard navigation to the metrics",
        ],
      },
    ],
  },
  {
    id: "task-type-specimen",
    projectId: "proj-editorial",
    title: "Geist typography scale specimen",
    updatedAt: "Yesterday, 18:05",
    files: {
      "index.html": `<!doctype html>
<html lang="en">
<head><meta charset="utf-8" /><title>Type Specimen</title></head>
<body>
  <main class="wrap">
    <p class="eyebrow">Specimen 04 · Neutral Scale</p>
    <h1>Typography carries hierarchy without borders.</h1>
    <div class="rows">
      <div class="row"><span>Display 56</span><strong class="t-56">Precision</strong></div>
      <div class="row"><span>Heading 28</span><strong class="t-28">Luminance over chrome</strong></div>
      <div class="row"><span>Body 15</span><p class="t-15">Readable copy relies on rhythm, spacing, and contrast polarity.</p></div>
    </div>
  </main>
</body>
</html>`,
      "styles.css": `body { margin: 0; background: #0a0a0a; color: #f2f2f2; font-family: -apple-system, BlinkMacSystemFont, sans-serif; padding: 36px; }
.wrap { max-width: 680px; margin: 0 auto; }
.eyebrow { color: #8c8c8c; font-size: 12px; letter-spacing: 0.08em; text-transform: uppercase; }
h1 { margin: 12px 0 36px; font-size: 38px; line-height: 1.06; letter-spacing: -0.04em; font-weight: 600; }
.rows { display: flex; flex-direction: column; gap: 12px; }
.row { padding: 18px 20px; border-radius: 16px; background: #141414; display: flex; flex-direction: column; gap: 6px; }
.row span { font-size: 12px; color: #8c8c8c; }
.t-56 { font-size: 44px; letter-spacing: -0.04em; line-height: 1; }
.t-28 { font-size: 24px; letter-spacing: -0.025em; }
.t-15 { margin: 0; font-size: 15px; color: #cfcfcf; }`,
      "app.js": `console.log("Type specimen ready");`,
    },
    messages: [
      {
        id: "m-ts-1",
        role: "user",
        content: "Create a minimalist typography specimen focused on display tracking and neutral hierarchy.",
        timestamp: "18:04",
      },
      {
        id: "m-ts-2",
        role: "assistant",
        content: "Created a three-tier neutral typography specimen in the virtual workspace with tight display tracking and `#141414` stepped surfaces.",
        timestamp: "18:05",
        tokens: 248,
        auditScore: 95,
        providerLabel: "Cloud Sandbox",
      },
    ],
  },
  {
    id: "task-analytics",
    projectId: "proj-signal",
    title: "Latency telemetry view",
    updatedAt: "Mon, 11:40",
    files: DEFAULT_WORKSPACE_FILES,
    messages: [
      {
        id: "m-an-1",
        role: "user",
        content: "Draft a clean latency telemetry screen without heavy cards.",
        timestamp: "11:39",
      },
      {
        id: "m-an-2",
        role: "assistant",
        content: "Structured a borderless latency readout with tabular numerals and live benchmark triggers.",
        timestamp: "11:40",
        tokens: 215,
        auditScore: 94,
        providerLabel: "Cloud Sandbox",
      },
    ],
  },
];

export const STARTER_PROMPTS = [
  {
    title: "Build an editorial architecture studio landing page",
    prompt: "Build an editorial architecture studio landing page with a light paper theme, crisp typography, and interactive project filter.",
  },
  {
    title: "Create a dark SaaS telemetry dashboard with live metrics",
    prompt: "Create a pure neutral dark telemetry dashboard with live interactive metrics, filter pills, and zero card borders.",
  },
  {
    title: "Design a minimal product launch waitlist page",
    prompt: "Design a minimal product launch page with an interactive email pill form, countdown status, and high-contrast monochrome palette.",
  },
  {
    title: "Build an interactive color & contrast lab",
    prompt: "Build an interactive color contrast studio that computes WCAG luminance ratios live as you adjust foreground and background swatches.",
  },
];

export const INITIAL_EXTENSIONS: ExtensionItem[] = [
  {
    id: "ext-github",
    category: "connectors",
    name: "GitHub Cloud",
    summary: "Browse public repositories, diffs, and pull request threads over HTTPS.",
    meta: "OAuth · Read-only",
    connected: true,
  },
  {
    id: "ext-linear",
    category: "connectors",
    name: "Linear",
    summary: "Pull cycle issues and update task status from cloud sessions.",
    meta: "Workspace connector",
    connected: false,
  },
  {
    id: "ext-figma",
    category: "connectors",
    name: "Figma",
    summary: "Inspect component tokens, spacing, and typography scales via URL.",
    meta: "Design tokens",
    connected: false,
  },
  {
    id: "ext-cloudflare",
    category: "mcp",
    name: "Cloudflare Workers MCP",
    summary: "Inspect edge routes, KV metadata, and live Worker telemetry.",
    meta: "Streamable HTTP MCP",
    connected: true,
  },
  {
    id: "ext-fetch",
    category: "mcp",
    name: "Web Fetch MCP",
    summary: "Fetch documentation and open web pages cleanly in hosted sessions.",
    meta: "Hosted MCP",
    connected: true,
  },
  {
    id: "ext-context",
    category: "mcp",
    name: "Docs Index MCP",
    summary: "Search versioned framework references without leaving the sandbox.",
    meta: "Hosted MCP",
    connected: false,
  },
  {
    id: "ext-skill-audit",
    category: "skills",
    name: "UI Visual Audit",
    summary: "Enforce neutral luminance steps, concentric radii, and APCA contrast.",
    meta: "Bundled skill · Rust WASM",
    connected: true,
  },
  {
    id: "ext-skill-motion",
    category: "skills",
    name: "Microinteractions & Motion",
    summary: "Calibrate GPU-safe transitions under 300ms with reduced-motion support.",
    meta: "Bundled skill",
    connected: true,
  },
  {
    id: "ext-plugin-zig",
    category: "plugins",
    name: "Zig Token & Search Engine",
    summary: "Client-side WebAssembly tokenizer, FNV hash, and instant task search.",
    meta: "vouy-zig.wasm",
    connected: true,
  },
  {
    id: "ext-plugin-rust",
    category: "plugins",
    name: "Rust Anti-Slop Auditor",
    summary: "Client-side WebAssembly design quality analyzer for HTML and CSS.",
    meta: "vouy-rust.wasm",
    connected: true,
  },
];

export const INITIAL_TIDES: TideSchedule[] = [
  {
    id: "tide-audit",
    name: "Daily design token audit",
    prompt: "Run Rust WASM contrast and border checks across the active cloud project and summarize regressions.",
    scheduleLabel: "Daily at 09:00 UTC",
    nextRunLabel: "Tomorrow, 09:00",
    lastRunLabel: "Today, 09:00 · Passed",
    enabled: true,
  },
  {
    id: "tide-bundle",
    name: "Workspace size watch",
    prompt: "Measure Zig WASM byte size and token footprint for all virtual sandbox files.",
    scheduleLabel: "Every 6 hours",
    nextRunLabel: "Today, 20:00",
    lastRunLabel: "Today, 14:00 · 4.2 KB",
    enabled: true,
  },
  {
    id: "tide-changelog",
    name: "Weekly cloud changelog",
    prompt: "Compile a concise release brief from completed cloud tasks this week.",
    scheduleLabel: "Mondays at 10:00 UTC",
    nextRunLabel: "Mon, 10:00",
    lastRunLabel: "Last Monday · 3 items",
    enabled: false,
  },
];

export const BACKGROUND_PRESETS = [
  {
    label: "None",
    url: "",
  },
  {
    label: "Meadow",
    url: "/meadow.jpg",
  },
  {
    label: "Dusk Gradient",
    url: "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='1200' height='800'%3E%3Cdefs%3E%3CradialGradient id='g' cx='25%25' cy='25%25' r='85%25'%3E%3Cstop offset='0%25' stop-color='%23292524'/%3E%3Cstop offset='55%25' stop-color='%23121212'/%3E%3Cstop offset='100%25' stop-color='%23050505'/%3E%3C/radialGradient%3E%3C/defs%3E%3Crect width='1200' height='800' fill='url(%23g)'/%3E%3C/svg%3E",
  },
];

/** Deterministic 40-week (280-day) activity dataset for Usage heatmap */
export function build40WeekActivity(): { date: string; tokens: number }[] {
  const days = 40 * 7;
  const out: { date: string; tokens: number }[] = [];
  const base = new Date(2026, 11, 29);
  for (let i = days - 1; i >= 0; i--) {
    const d = new Date(base);
    d.setDate(base.getDate() - i);
    const seed = (i * 37 + 19) % 23;
    const weekend = d.getDay() === 0 || d.getDay() === 6;
    let tokens = 0;
    if (seed > (weekend ? 14 : 6)) {
      tokens = ((seed * 1840 + (i % 7) * 920) % 18400) + 1200;
    }
    const label = d.toLocaleDateString("en-US", {
      month: "short",
      day: "numeric",
    });
    out.push({ date: label, tokens });
  }
  return out;
}

/**
 * Generates clean, interactive virtual workspace files in-browser whenever
 * `/api/beta/chat` is unavailable (e.g. during static `next dev` preview).
 */
export function generateCloudSandboxBuild(prompt: string): {
  reply: string;
  files: WorkspaceFiles;
  followups: string[];
} {
  const low = prompt.toLowerCase();
  const isLight = low.includes("light") || low.includes("paper") || low.includes("linen") || low.includes("editorial") || low.includes("studio");
  const isContrastLab = low.includes("contrast") || low.includes("color") || low.includes("swatch");
  const isDashboard = low.includes("dashboard") || low.includes("analytics") || low.includes("telemetry") || low.includes("metric");
  const isWaitlist = low.includes("waitlist") || low.includes("launch") || low.includes("email");

  if (isContrastLab) {
    return {
      reply:
        "Built an interactive Contrast & Luminance Lab in the Cloud Sandbox. Adjust foreground and background hex values to compute live WCAG ratios and surface luminance steps.\n\nBoth `vouy-rust.wasm` and `vouy-zig.wasm` re-scored the updated workspace automatically.",
      files: {
        "index.html": `<!doctype html>
<html lang="en">
<head><meta charset="utf-8" /><meta name="viewport" content="width=device-width,initial-scale=1" /><title>Contrast Lab</title></head>
<body>
  <main class="shell">
    <header class="hdr">
      <h1>Contrast Studio</h1>
      <p>Live WCAG 2.2 polarity ratio calculator on neutral surfaces.</p>
    </header>
    <section class="controls">
      <label class="ctrl"><span>Foreground</span><input id="fg" type="color" value="#f2f2f2" /></label>
      <label class="ctrl"><span>Background</span><input id="bg" type="color" value="#0a0a0a" /></label>
      <button id="swap" class="pill" type="button">Swap polarity</button>
    </section>
    <section id="sample" class="sample">
      <div class="ratio-row">
        <strong id="ratio">18.1:1</strong>
        <span id="grade" class="badge">AAA Pass</span>
      </div>
      <h2>Hierarchy without ornamental chrome.</h2>
      <p>Every text token holds legibility across canvas, sidebar, and elevated fields.</p>
    </section>
  </main>
</body>
</html>`,
        "styles.css": `* { box-sizing: border-box; margin: 0; padding: 0; }
body { min-height: 100vh; background: #0a0a0a; color: #f2f2f2; font-family: -apple-system, BlinkMacSystemFont, sans-serif; padding: 28px; }
.shell { max-width: 680px; margin: 0 auto; display: flex; flex-direction: column; gap: 28px; }
h1 { font-size: 32px; font-weight: 600; letter-spacing: -0.035em; }
.hdr p { margin-top: 6px; color: #9a9a9a; font-size: 14px; }
.controls { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.ctrl { display: inline-flex; align-items: center; gap: 10px; padding: 8px 14px; border-radius: 9999px; background: #141414; font-size: 13px; color: #d4d4d4; }
.ctrl input { width: 24px; height: 24px; border: none; background: transparent; cursor: pointer; }
.pill { height: 38px; padding: 0 16px; border: none; border-radius: 9999px; background: #f2f2f2; color: #0a0a0a; font-size: 13px; font-weight: 600; cursor: pointer; }
.sample { padding: 32px; border-radius: 20px; background: #0a0a0a; color: #f2f2f2; transition: background 180ms ease, color 180ms ease; display: flex; flex-direction: column; gap: 14px; }
.ratio-row { display: flex; align-items: center; justify-content: space-between; }
.ratio-row strong { font-size: 40px; letter-spacing: -0.04em; font-variant-numeric: tabular-nums; }
.badge { padding: 6px 12px; border-radius: 9999px; background: rgba(128,128,128,0.2); font-size: 12.5px; font-weight: 600; }
.sample h2 { font-size: 24px; letter-spacing: -0.03em; font-weight: 600; }
.sample p { font-size: 14.5px; opacity: 0.82; line-height: 1.55; }`,
        "app.js": `const fg = document.getElementById("fg");
const bg = document.getElementById("bg");
const swap = document.getElementById("swap");
const sample = document.getElementById("sample");
const ratioEl = document.getElementById("ratio");
const gradeEl = document.getElementById("grade");

function lum(hex) {
  const n = parseInt(hex.slice(1), 16);
  const ch = (s) => {
    const v = ((n >> s) & 255) / 255;
    return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0);
}

function update() {
  const f = fg.value;
  const b = bg.value;
  sample.style.color = f;
  sample.style.background = b;
  const l1 = lum(f);
  const l2 = lum(b);
  const r = (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
  ratioEl.textContent = r.toFixed(1) + ":1";
  gradeEl.textContent = r >= 7 ? "AAA Pass" : r >= 4.5 ? "AA Pass" : "Low Contrast";
}

fg?.addEventListener("input", update);
bg?.addEventListener("input", update);
swap?.addEventListener("click", () => {
  const tmp = fg.value;
  fg.value = bg.value;
  bg.value = tmp;
  update();
});
update();`,
      },
      followups: ["Add preset neutral pairs", "Include APCA Lc estimate", "Export CSS custom properties"],
    };
  }

  if (isDashboard) {
    return {
      reply:
        "Built a pure neutral dark telemetry dashboard in the Cloud Sandbox with interactive range toggles (`24h`, `7d`, `30d`), tabular numerals, and zero card borders.",
      files: {
        "index.html": `<!doctype html>
<html lang="en">
<head><meta charset="utf-8" /><meta name="viewport" content="width=device-width,initial-scale=1" /><title>Signal Telemetry</title></head>
<body>
  <main class="dash">
    <header class="bar">
      <div><h1>Signal Telemetry</h1><p>Edge runtime throughput and p95 latency</p></div>
      <div class="seg" role="tablist">
        <button class="tab active" data-range="24h" type="button">24h</button>
        <button class="tab" data-range="7d" type="button">7d</button>
        <button class="tab" data-range="30d" type="button">30d</button>
      </div>
    </header>
    <section class="stats">
      <div class="stat"><span>Requests</span><strong id="s-req">1.42M</strong></div>
      <div class="stat sep"><span>p95 Latency</span><strong id="s-lat">14.2 ms</strong></div>
      <div class="stat sep"><span>Availability</span><strong id="s-up">99.98%</strong></div>
    </section>
    <section class="bars" id="bars" aria-label="Hourly distribution"></section>
  </main>
</body>
</html>`,
        "styles.css": `* { box-sizing: border-box; margin: 0; padding: 0; }
body { min-height: 100vh; background: #0a0a0a; color: #f2f2f2; font-family: -apple-system, BlinkMacSystemFont, sans-serif; padding: 28px; }
.dash { max-width: 720px; margin: 0 auto; display: flex; flex-direction: column; gap: 32px; }
.bar { display: flex; align-items: center; justify-content: space-between; gap: 16px; flex-wrap: wrap; }
h1 { font-size: 24px; font-weight: 600; letter-spacing: -0.03em; }
.bar p { color: #9a9a9a; font-size: 13px; margin-top: 2px; }
.seg { display: inline-flex; padding: 3px; gap: 2px; border-radius: 9999px; background: #1c1c1c; }
.tab { height: 28px; padding: 0 14px; border: none; border-radius: 9999px; background: transparent; color: #9a9a9a; font-size: 12.5px; font-weight: 500; cursor: pointer; }
.tab.active { background: #0a0a0a; color: #f2f2f2; }
.stats { display: grid; grid-template-columns: repeat(3, 1fr); gap: 20px; }
.stat { display: flex; flex-direction: column; gap: 4px; }
.stat.sep { padding-left: 20px; border-left: 1px solid rgba(255,255,255,0.14); }
.stat span { font-size: 12px; color: #9a9a9a; }
.stat strong { font-size: 28px; font-weight: 500; letter-spacing: -0.03em; font-variant-numeric: tabular-nums; }
.bars { height: 180px; display: grid; grid-template-columns: repeat(16, 1fr); align-items: end; gap: 8px; padding: 20px; border-radius: 18px; background: #141414; }
.col { border-radius: 6px; background: #f2f2f2; transition: height 260ms cubic-bezier(0.23,1,0.32,1), opacity 180ms ease; }`,
        "app.js": `const DATA = {
  "24h": { req: "1.42M", lat: "14.2 ms", up: "99.98%", bars: [34,42,38,54,68,72,64,81,92,86,74,69,78,84,66,58] },
  "7d":  { req: "9.84M", lat: "16.1 ms", up: "99.97%", bars: [52,61,58,74,82,79,88,94,81,76,84,91,87,79,72,85] },
  "30d": { req: "41.2M", lat: "15.4 ms", up: "99.99%", bars: [44,49,56,62,67,71,75,78,82,86,84,89,93,90,94,96] },
};
const barsEl = document.getElementById("bars");
function render(key) {
  const d = DATA[key];
  document.getElementById("s-req").textContent = d.req;
  document.getElementById("s-lat").textContent = d.lat;
  document.getElementById("s-up").textContent = d.up;
  barsEl.innerHTML = d.bars.map((h) => '<div class="col" style="height:' + h + '%;opacity:' + (0.28 + h / 140).toFixed(2) + '"></div>').join("");
}
document.querySelectorAll(".tab").forEach((btn) => {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".tab").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    render(btn.dataset.range);
  });
});
render("24h");`,
      },
      followups: ["Add regional edge breakdown", "Switch to light mode", "Add CSV export button"],
    };
  }

  if (isWaitlist) {
    return {
      reply:
        "Built a minimal monochrome launch waitlist page in the Cloud Sandbox with a borderless pill email form and live confirmation state.",
      files: {
        "index.html": `<!doctype html>
<html lang="en">
<head><meta charset="utf-8" /><meta name="viewport" content="width=device-width,initial-scale=1" /><title>Vesper Launch</title></head>
<body>
  <main class="launch">
    <span class="word">VESPER</span>
    <h1>Software that stays out of your way.</h1>
    <p>Private cloud beta opens next month. Request early access with one address.</p>
    <form id="waitlist" class="form">
      <input id="email" type="email" required placeholder="you@studio.com" aria-label="Email address" />
      <button type="submit">Request access</button>
    </form>
    <p id="msg" class="note">418 teams queued</p>
  </main>
</body>
</html>`,
        "styles.css": `* { box-sizing: border-box; margin: 0; padding: 0; }
body { min-height: 100vh; display: grid; place-items: center; background: #0a0a0a; color: #f2f2f2; font-family: -apple-system, BlinkMacSystemFont, sans-serif; padding: 28px; }
.launch { width: 100%; max-width: 520px; display: flex; flex-direction: column; gap: 18px; }
.word { font-size: 12px; font-weight: 700; letter-spacing: 0.16em; color: #9a9a9a; }
h1 { font-size: clamp(32px, 5vw, 48px); font-weight: 600; line-height: 1.05; letter-spacing: -0.04em; }
p { color: #9a9a9a; font-size: 15px; line-height: 1.5; }
.form { margin-top: 8px; display: flex; gap: 8px; padding: 6px; border-radius: 9999px; background: #141414; }
.form input { flex: 1; min-width: 0; padding: 0 14px; border: none; background: transparent; color: #f2f2f2; font-size: 14px; outline: none; }
.form button { height: 36px; padding: 0 18px; border: none; border-radius: 9999px; background: #f2f2f2; color: #0a0a0a; font-size: 13px; font-weight: 600; cursor: pointer; }
.note { font-size: 13px; color: #787878; font-variant-numeric: tabular-nums; }`,
        "app.js": `let count = 418;
const form = document.getElementById("waitlist");
const email = document.getElementById("email");
const msg = document.getElementById("msg");
form?.addEventListener("submit", (e) => {
  e.preventDefault();
  if (!email.value.trim()) return;
  count += 1;
  msg.textContent = "Confirmed for " + email.value.trim() + " · #" + count + " in queue";
  email.value = "";
});`,
      },
      followups: ["Add release timeline milestones", "Switch to crisp white paper theme", "Add team size selector"],
    };
  }

  // Editorial studio / general prompt build
  const cleanTitle = prompt.trim().replace(/\.$/, "").slice(0, 64) || "Studio Workspace";
  const bg = isLight ? "#ffffff" : "#0a0a0a";
  const surface = isLight ? "#f4f4f4" : "#141414";
  const ink = isLight ? "#111111" : "#f2f2f2";
  const muted = isLight ? "#595959" : "#9a9a9a";
  const onAccent = isLight ? "#ffffff" : "#0a0a0a";

  return {
    reply: `Updated the Cloud Sandbox workspace for "${cleanTitle}".\n\nI generated semantic HTML, luminance-stepped CSS (${bg} canvas with ${surface} surfaces, zero card borders, pill actions), and interactive client filtering in \`app.js\`.`,
    files: {
      "index.html": `<!doctype html>
<html lang="en">
<head><meta charset="utf-8" /><meta name="viewport" content="width=device-width,initial-scale=1" /><title>${cleanTitle.replace(/[<>]/g, "")}</title></head>
<body>
  <header class="nav">
    <span class="brand">ATELIER NORD</span>
    <div class="filters" role="group" aria-label="Filter projects">
      <button class="chip active" data-cat="all" type="button">All</button>
      <button class="chip" data-cat="spatial" type="button">Spatial</button>
      <button class="chip" data-cat="print" type="button">Editorial</button>
    </div>
  </header>
  <main class="wrap">
    <h1>${cleanTitle.replace(/[<>]/g, "")}</h1>
    <p class="sub">Crafted in the Vouy Cloud Sandbox with real-time Rust and Zig WebAssembly analysis.</p>
    <section id="grid" class="grid">
      <article class="work" data-cat="spatial"><span>01 · Spatial</span><h2>Timber Pavilion</h2><p>Zurich · 2026</p></article>
      <article class="work" data-cat="print"><span>02 · Editorial</span><h2>Monograph IV</h2><p>Copenhagen · 2026</p></article>
      <article class="work" data-cat="spatial"><span>03 · Spatial</span><h2>Harbor Archive</h2><p>Oslo · 2025</p></article>
      <article class="work" data-cat="print"><span>04 · Editorial</span><h2>Material Index</h2><p>Kyoto · 2025</p></article>
    </section>
  </main>
</body>
</html>`,
      "styles.css": `* { box-sizing: border-box; margin: 0; padding: 0; }
body { min-height: 100vh; background: ${bg}; color: ${ink}; font-family: -apple-system, BlinkMacSystemFont, sans-serif; padding: 28px; }
.nav, .wrap { max-width: 760px; margin: 0 auto; }
.nav { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 48px; flex-wrap: wrap; }
.brand { font-size: 13px; font-weight: 700; letter-spacing: 0.14em; }
.filters { display: flex; gap: 6px; }
.chip { height: 30px; padding: 0 14px; border: none; border-radius: 9999px; background: ${surface}; color: ${muted}; font-size: 12.5px; font-weight: 500; cursor: pointer; }
.chip.active { background: ${ink}; color: ${onAccent}; }
h1 { font-size: clamp(30px, 4.5vw, 48px); font-weight: 600; line-height: 1.06; letter-spacing: -0.04em; max-width: 18ch; }
.sub { margin-top: 14px; color: ${muted}; font-size: 15px; max-width: 46ch; }
.grid { margin-top: 40px; display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 14px; }
.work { padding: 22px; border-radius: 18px; background: ${surface}; display: flex; flex-direction: column; gap: 8px; }
.work span { font-size: 12px; color: ${muted}; }
.work h2 { font-size: 20px; font-weight: 600; letter-spacing: -0.025em; }
.work p { font-size: 13.5px; color: ${muted}; }
.work.hidden { display: none; }
@media (max-width: 560px) { .grid { grid-template-columns: 1fr; } }`,
      "app.js": `document.querySelectorAll(".chip").forEach((btn) => {
  btn.addEventListener("click", () => {
    const cat = btn.dataset.cat;
    document.querySelectorAll(".chip").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    document.querySelectorAll(".work").forEach((el) => {
      el.classList.toggle("hidden", cat !== "all" && el.dataset.cat !== cat);
    });
  });
});`,
    },
    followups: [
      "Invert dark and light polarity",
      "Add a project detail drawer",
      "Tighten typography scale",
    ],
  };
}
