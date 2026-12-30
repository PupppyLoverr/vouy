export interface BetaWasmStatus {
  zigReady: boolean;
  rustReady: boolean;
  zigBytes: number;
  rustBytes: number;
}

export interface RustAuditResult {
  score: number;
  flags: string[];
  mask: number;
  engine: "rust-wasm" | "ts-fallback";
}

interface ZigWasmExports {
  memory: WebAssembly.Memory;
  alloc: (len: number) => number;
  free: (ptr: number, len: number) => void;
  count_tokens: (ptr: number, len: number) => number;
  count_lines: (ptr: number, len: number) => number;
  search_substring: (
    hayPtr: number,
    hayLen: number,
    needlePtr: number,
    needleLen: number,
  ) => number;
  fnv1a_hash: (ptr: number, len: number) => number;
}

interface RustWasmExports {
  memory: WebAssembly.Memory;
  alloc: (len: number) => number;
  dealloc: (ptr: number, len: number) => void;
  slop_score: (ptr: number, len: number) => number;
  estimate_cost_micro_usd: (
    inputTokens: number,
    outputTokens: number,
    rateIn: number,
    rateOut: number,
  ) => number;
  count_words: (ptr: number, len: number) => number;
}

const FLAG_LABELS: ReadonlyArray<{ bit: number; label: string; penalty: number }> = [
  { bit: 1 << 0, label: "Banned font (Inter / Roboto / Poppins / DM Sans / Space Grotesk)", penalty: 15 },
  { bit: 1 << 1, label: "Drop/box shadow detected", penalty: 12 },
  { bit: 1 << 2, label: "Backdrop blur enabled", penalty: 10 },
  { bit: 1 << 3, label: "Purple/violet AI gradient", penalty: 14 },
  { bit: 1 << 4, label: "AI cliché buzzwords", penalty: 12 },
  { bit: 1 << 5, label: "Em dash in UI copy", penalty: 8 },
  { bit: 1 << 6, label: "Lucide or cliché AI icons", penalty: 12 },
  { bit: 1 << 7, label: "Pulsing dot or neon glow", penalty: 8 },
  { bit: 1 << 8, label: "Generic placeholder CTA/copy", penalty: 6 },
  { bit: 1 << 9, label: "Bluish-grey dark canvas tint", penalty: 6 },
];

const encoder = new TextEncoder();

let zigExports: ZigWasmExports | null = null;
let rustExports: RustWasmExports | null = null;
let zigBytes = 0;
let rustBytes = 0;
let initPromise: Promise<BetaWasmStatus> | null = null;

function snapshotStatus(): BetaWasmStatus {
  return {
    zigReady: zigExports !== null,
    rustReady: rustExports !== null,
    zigBytes,
    rustBytes,
  };
}

export function getBetaWasmStatus(): BetaWasmStatus {
  return snapshotStatus();
}

async function loadWasmModule<T>(url: string): Promise<{ exports: T; bytes: number } | null> {
  try {
    const res = await fetch(url, { cache: "force-cache" });
    if (!res.ok) return null;
    const buffer = await res.arrayBuffer();
    if (buffer.byteLength < 8) return null;
    const { instance } = await WebAssembly.instantiate(buffer);
    return {
      exports: instance.exports as unknown as T,
      bytes: buffer.byteLength,
    };
  } catch {
    return null;
  }
}

/**
 * Loads both `/beta/vouy-zig.wasm` and `/beta/vouy-rust.wasm` in parallel.
 * Safe to call repeatedly; falls back cleanly to pure-TS if unavailable.
 */
export async function initBetaWasm(): Promise<BetaWasmStatus> {
  if (typeof window === "undefined" || typeof WebAssembly === "undefined") {
    return snapshotStatus();
  }
  if (zigExports && rustExports) {
    return snapshotStatus();
  }
  if (initPromise) {
    return initPromise;
  }

  initPromise = (async () => {
    const [zigRes, rustRes] = await Promise.all([
      zigExports ? Promise.resolve(null) : loadWasmModule<ZigWasmExports>("/beta/vouy-zig.wasm"),
      rustExports ? Promise.resolve(null) : loadWasmModule<RustWasmExports>("/beta/vouy-rust.wasm"),
    ]);

    if (zigRes) {
      zigExports = zigRes.exports;
      zigBytes = zigRes.bytes;
    }
    if (rustRes) {
      rustExports = rustRes.exports;
      rustBytes = rustRes.bytes;
    }

    const status = snapshotStatus();
    if (!status.zigReady || !status.rustReady) {
      // Allow retry if a transient network glitch prevented loading
      initPromise = null;
    }
    return status;
  })();

  return initPromise;
}

function withZigBytes<T>(text: string, fn: (z: ZigWasmExports, ptr: number, len: number) => T): T | null {
  const z = zigExports;
  if (!z) return null;
  const bytes = encoder.encode(text);
  if (bytes.length === 0) {
    return fn(z, 0, 0);
  }
  const ptr = z.alloc(bytes.length) >>> 0;
  if (ptr === 0) return null;
  try {
    new Uint8Array(z.memory.buffer, ptr, bytes.length).set(bytes);
    return fn(z, ptr, bytes.length);
  } finally {
    z.free(ptr, bytes.length);
  }
}

function withRustBytes<T>(text: string, fn: (r: RustWasmExports, ptr: number, len: number) => T): T | null {
  const r = rustExports;
  if (!r) return null;
  const bytes = encoder.encode(text);
  if (bytes.length === 0) {
    return fn(r, 0, 0);
  }
  const ptr = r.alloc(bytes.length) >>> 0;
  if (ptr === 0) return null;
  try {
    new Uint8Array(r.memory.buffer, ptr, bytes.length).set(bytes);
    return fn(r, ptr, bytes.length);
  } finally {
    r.dealloc(ptr, bytes.length);
  }
}

// --- Pure-TS fallbacks (exact parity with Zig & Rust WASM) ---

function isAsciiAlnum(c: number): boolean {
  return (c >= 97 && c <= 122) || (c >= 65 && c <= 90) || (c >= 48 && c <= 57) || c === 95;
}

function isAsciiSpace(c: number): boolean {
  return c === 32 || c === 9 || c === 10 || c === 13 || c === 11 || c === 12;
}

function tsCountTokens(text: string): number {
  const data = encoder.encode(text);
  if (data.length === 0) return 0;
  let tokens = 0;
  let i = 0;
  while (i < data.length) {
    const c = data[i];
    if (isAsciiSpace(c)) {
      i += 1;
      continue;
    }
    if (c >= 0x80) {
      if ((c & 0xc0) !== 0x80) tokens += 1;
      i += 1;
      continue;
    }
    if (isAsciiAlnum(c)) {
      const start = i;
      while (i < data.length && isAsciiAlnum(data[i])) i += 1;
      tokens += Math.floor((i - start + 3) / 4);
      continue;
    }
    if (i + 1 < data.length) {
      const n = data[i + 1];
      const isPair =
        (c === 61 && (n === 61 || n === 62)) ||
        (c === 33 && n === 61) ||
        (c === 60 && (n === 61 || n === 60)) ||
        (c === 62 && (n === 61 || n === 62)) ||
        (c === 38 && n === 38) ||
        (c === 124 && n === 124) ||
        (c === 58 && n === 58) ||
        (c === 45 && n === 62) ||
        (c === 47 && n === 47);
      if (isPair) {
        tokens += 1;
        i += 2;
        continue;
      }
    }
    tokens += 1;
    i += 1;
  }
  return tokens;
}

function tsCountLines(text: string): number {
  if (text.length === 0) return 0;
  let lines = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) lines += 1;
  }
  if (text.charCodeAt(text.length - 1) !== 10) lines += 1;
  return lines;
}

function tsFnv1aU32(text: string): number {
  const data = encoder.encode(text);
  let hash = 0x811c9dc5;
  for (let i = 0; i < data.length; i += 1) {
    hash ^= data[i];
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

function decodeFlags(mask: number): string[] {
  const out: string[] = [];
  for (const item of FLAG_LABELS) {
    if ((mask & item.bit) !== 0) {
      out.push(item.label);
    }
  }
  return out;
}

function tsAuditDesign(code: string): RustAuditResult {
  if (!code) {
    return { score: 100, flags: [], mask: 0, engine: "ts-fallback" };
  }
  const lower = code.toLowerCase();
  let mask = 0;
  let penalty = 0;

  const hasBannedFont =
    /dm sans|space grotesk|\broboto\b|\bpoppins\b|family=inter|'inter'|"inter"|font-inter/.test(lower) ||
    /font-family:[^;\n}]*\binter\b/.test(lower);
  if (hasBannedFont) {
    mask |= 1 << 0;
    penalty += 15;
  }

  const hasBoxShadow =
    /box-shadow\s*:(?![^;\n},]*\bnone\b)/.test(lower) ||
    /drop-shadow\(|\bshadow-(?:sm|md|lg|xl|2xl)\b/.test(lower);
  if (hasBoxShadow) {
    mask |= 1 << 1;
    penalty += 12;
  }

  const hasBackdropBlur =
    (/backdrop-blur/.test(lower) && !/backdrop-blur-none/.test(lower)) ||
    /backdrop-filter\s*:[^;\n}]*blur\(/.test(lower);
  if (hasBackdropBlur) {
    mask |= 1 << 2;
    penalty += 10;
  }

  const hasPurpleGrad =
    (/(?:linear|radial|conic)-gradient|bg-gradient/.test(lower) &&
      /purple|violet|indigo|fuchsia|magenta|#7c3aed|#8b5cf6|#6366f1|#a855f7|#9333ea|#4f46e5|#6d28d9/.test(lower)) ||
    /(?:from|to)-(?:purple|violet|indigo)/.test(lower);
  if (hasPurpleGrad) {
    mask |= 1 << 3;
    penalty += 14;
  }

  const hasBuzzwords =
    /\b(?:delve|tapestry|seamless|seamlessly|elevate|leverage|supercharge|revolutionize|unleash)\b|game-changer|cutting-edge|ai-powered|it's not just/.test(
      lower,
    );
  if (hasBuzzwords) {
    mask |= 1 << 4;
    penalty += 12;
  }

  if (code.includes("\u2014") || /&mdash;|&#8212;/.test(lower)) {
    mask |= 1 << 5;
    penalty += 8;
  }

  if (/lucide-react|lucide-icons|\blucide\b|\bsparkles\b|braincircuit|wand2/.test(lower)) {
    mask |= 1 << 6;
    penalty += 12;
  }

  if (/animate-pulse|animate-ping|neon-glow|glow-purple/.test(lower)) {
    mask |= 1 << 7;
    penalty += 8;
  }

  if (/get started|lorem ipsum/.test(lower)) {
    mask |= 1 << 8;
    penalty += 6;
  }

  if (/#0f172a|#111827|#1e293b|#1f2937|bg-slate-900|bg-slate-950|bg-gray-900/.test(lower)) {
    mask |= 1 << 9;
    penalty += 6;
  }

  return {
    score: Math.max(0, 100 - penalty),
    flags: decodeFlags(mask),
    mask,
    engine: "ts-fallback",
  };
}

// --- Public API ---

export function zigCountTokens(text: string): number {
  const res = withZigBytes(text, (z, ptr, len) => z.count_tokens(ptr, len) >>> 0);
  return res !== null ? res : tsCountTokens(text);
}

export function zigCountLines(text: string): number {
  const res = withZigBytes(text, (z, ptr, len) => z.count_lines(ptr, len) >>> 0);
  return res !== null ? res : tsCountLines(text);
}

export function zigSearch(haystack: string, needle: string): number {
  if (needle.length === 0) return 0;
  const z = zigExports;
  if (z) {
    const hBytes = encoder.encode(haystack);
    const nBytes = encoder.encode(needle);
    if (nBytes.length > hBytes.length) return -1;
    const hPtr = z.alloc(hBytes.length) >>> 0;
    const nPtr = z.alloc(nBytes.length) >>> 0;
    if (hPtr !== 0 && nPtr !== 0) {
      try {
        new Uint8Array(z.memory.buffer, hPtr, hBytes.length).set(hBytes);
        new Uint8Array(z.memory.buffer, nPtr, nBytes.length).set(nBytes);
        return z.search_substring(hPtr, hBytes.length, nPtr, nBytes.length) | 0;
      } finally {
        z.free(nPtr, nBytes.length);
        z.free(hPtr, hBytes.length);
      }
    }
    if (hPtr !== 0) z.free(hPtr, hBytes.length);
    if (nPtr !== 0) z.free(nPtr, nBytes.length);
  }
  return haystack.toLowerCase().indexOf(needle.toLowerCase());
}

export function zigHashU32(text: string): number {
  const res = withZigBytes(text, (z, ptr, len) => z.fnv1a_hash(ptr, len) >>> 0);
  return res !== null ? res : tsFnv1aU32(text);
}

export function zigHash(text: string): string {
  return zigHashU32(text).toString(16).padStart(8, "0");
}

export function rustAuditDesign(code: string): RustAuditResult {
  const packed = withRustBytes(code, (r, ptr, len) => r.slop_score(ptr, len) >>> 0);
  if (packed !== null) {
    const score = packed & 0xff;
    const mask = packed >>> 8;
    return {
      score,
      flags: decodeFlags(mask),
      mask,
      engine: "rust-wasm",
    };
  }
  return tsAuditDesign(code);
}

export function rustEstimateCostMicroUsd(
  inputTokens: number,
  outputTokens: number,
  rateIn: number,
  rateOut: number,
): number {
  const inTok = Math.max(0, Math.floor(Number.isFinite(inputTokens) ? inputTokens : 0));
  const outTok = Math.max(0, Math.floor(Number.isFinite(outputTokens) ? outputTokens : 0));
  const rIn = Number.isFinite(rateIn) && rateIn > 0 ? rateIn : 0;
  const rOut = Number.isFinite(rateOut) && rateOut > 0 ? rateOut : 0;

  if (rustExports) {
    return rustExports.estimate_cost_micro_usd(inTok, outTok, rIn, rOut) >>> 0;
  }
  return Math.round(inTok * rIn + outTok * rOut);
}

export function rustCountWords(text: string): number {
  const res = withRustBytes(text, (r, ptr, len) => r.count_words(ptr, len) >>> 0);
  if (res !== null) return res;
  const trimmed = text.trim();
  return trimmed ? trimmed.split(/\s+/).length : 0;
}
