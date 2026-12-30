import {
  getBetaWasmStatus,
  initBetaWasm,
  rustAuditDesign,
  rustCountWords,
  rustEstimateCostMicroUsd,
  zigCountLines,
  zigCountTokens,
  zigHash,
  zigSearch,
} from "@/lib/beta-wasm";
import type {
  AuditIssue,
  AuditSummary,
  ExecutionStep,
  ProviderId,
  WasmStatus,
  WorkspaceFiles,
  ZigMetrics,
} from "./types";
import { generateCloudSandboxBuild } from "./sandbox-defaults";

export interface BetaChatRequest {
  prompt: string;
  provider: ProviderId;
  model: string;
  apiKey?: string;
  files: WorkspaceFiles;
  history: { role: "user" | "assistant"; content: string }[];
}

export interface BetaChatResponse {
  reply: string;
  files?: Partial<WorkspaceFiles>;
  steps?: ExecutionStep[];
  followups?: string[];
  providerUsed: string;
  viaWorker: boolean;
  inputTokens?: number;
  outputTokens?: number;
}

export async function loadBetaWasmRuntime(): Promise<WasmStatus> {
  const status = await initBetaWasm();
  return {
    ready: status.zigReady || status.rustReady,
    zigLoaded: status.zigReady,
    rustLoaded: status.rustReady,
    zigVersion: status.zigReady ? `${(status.zigBytes / 1024).toFixed(1)} KB` : undefined,
    rustVersion: status.rustReady ? `${(status.rustBytes / 1024).toFixed(1)} KB` : undefined,
  };
}

export function getWasmStatus(): WasmStatus {
  const status = getBetaWasmStatus();
  return {
    ready: status.zigReady || status.rustReady,
    zigLoaded: status.zigReady,
    rustLoaded: status.rustReady,
    zigVersion: status.zigReady ? `${(status.zigBytes / 1024).toFixed(1)} KB` : undefined,
    rustVersion: status.rustReady ? `${(status.rustBytes / 1024).toFixed(1)} KB` : undefined,
  };
}

export function countTokensWithZig(text: string): number {
  return zigCountTokens(text);
}

export function searchWithZig(haystack: string, query: string): boolean {
  const q = query.trim();
  if (!q) return true;
  return zigSearch(haystack, q) >= 0;
}

export function estimateCostUsdWithRust(inputTokens: number, outputTokens: number): number {
  const micro = rustEstimateCostMicroUsd(inputTokens, outputTokens, 3, 15);
  return micro / 1_000_000;
}

export function analyzeWorkspaceWithZig(files: WorkspaceFiles): ZigMetrics {
  const combined = `${files["index.html"]}\n${files["styles.css"]}\n${files["app.js"]}`;
  const bytes = new TextEncoder().encode(combined).length;
  const status = getBetaWasmStatus();
  return {
    tokens: zigCountTokens(combined),
    lines: zigCountLines(combined),
    bytes,
    hashHex: zigHash(combined),
    source: status.zigReady ? "zig-wasm" : "fallback",
  };
}

export function auditWorkspaceWithRust(files: WorkspaceFiles): AuditSummary {
  const combined = `${files["index.html"]}\n${files["styles.css"]}\n${files["app.js"]}`;
  const result = rustAuditDesign(combined);
  const words = rustCountWords(files["index.html"] || "");
  const issues: AuditIssue[] = [];

  if (result.flags.length === 0) {
    issues.push({
      rule: "Neutral luminance & zero shadows",
      severity: "pass",
      detail: "No drop shadows, backdrop blur, or bluish-grey canvas tint detected",
    });
    issues.push({
      rule: "Typography & anti-slop discipline",
      severity: "pass",
      detail: `Zero banned fonts, clichés, or generic copy (${words} HTML words scanned)`,
    });
    issues.push({
      rule: "Clean geometric iconography",
      severity: "pass",
      detail: "Zero Lucide, sparkle, pulsing dot, or neon glow artifacts",
    });
  } else {
    for (const flag of result.flags) {
      issues.push({
        rule: "Anti-slop rule triggered",
        severity: "warn",
        detail: flag,
      });
    }
    issues.push({
      rule: "Rust WASM word scan",
      severity: "info",
      detail: `Scanned ${words} words across active virtual workspace`,
    });
  }

  return {
    score: result.score,
    issues,
    source: result.engine === "rust-wasm" ? "rust-wasm" : "fallback",
  };
}

export async function runBetaChat(req: BetaChatRequest): Promise<BetaChatResponse> {
  const apiProvider = req.provider === "cloud-sandbox" ? "sandbox" : req.provider;
  const messages = [
    ...req.history.slice(-10),
    { role: "user" as const, content: req.prompt },
  ];

  // On local Next.js static-export dev server (:3107 / :3000), Cloudflare Worker
  // routes (/api/beta/chat) are not mounted and Next's /[lang]/[...slug] catch-all
  // returns a 500. Use the in-browser Cloud Sandbox directly for hosted sandbox mode
  // so local dev stays fast with zero 500 console noise; production (vo.uy) and
  // Wrangler dev always call /api/beta/chat live.
  const isNextDevPort =
    typeof window !== "undefined" &&
    (window.location.hostname === "localhost" || window.location.hostname === "127.0.0.1") &&
    (window.location.port === "3107" || window.location.port === "3000");

  if (!(isNextDevPort && apiProvider === "sandbox" && !req.apiKey)) {
    try {
      const res = await fetch("/api/beta/chat", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          provider: apiProvider,
          model: req.model,
          apiKey: req.apiKey || undefined,
          messages,
          files: req.files,
        }),
      });
      if (res.ok) {
        const data = await res.json();
        if (data && typeof data.reply === "string") {
          const steps: ExecutionStep[] | undefined = Array.isArray(data.steps)
            ? data.steps.map(
                (s: { tool?: string; label?: string; detail?: string }, i: number) => ({
                  id: `api-step-${Date.now()}-${i}`,
                  label: s.label || s.tool || "Cloud step",
                  detail: s.detail || "",
                  engine: s.tool === "rust_audit" ? "rust-wasm" : "cloud-api",
                  status: "done" as const,
                })
              )
            : undefined;

          return {
            reply: data.reply,
            files: data.files,
            steps,
            followups: Array.isArray(data.followups) ? data.followups : undefined,
            providerUsed: data.provider === "sandbox" ? "Cloud Sandbox" : data.provider || req.provider,
            viaWorker: true,
            inputTokens: typeof data.usage?.inputTokens === "number" ? data.usage.inputTokens : undefined,
            outputTokens: typeof data.usage?.outputTokens === "number" ? data.usage.outputTokens : undefined,
          };
        }
      }
    } catch {
      // Fallback cleanly to in-browser Cloud Sandbox if /api/beta/chat is unreachable
    }
  }

  const built = generateCloudSandboxBuild(req.prompt);
  return {
    reply: built.reply,
    files: built.files,
    followups: built.followups,
    providerUsed: req.provider === "cloud-sandbox" ? "Cloud Sandbox" : `${req.provider} (Sandbox fallback)`,
    viaWorker: false,
  };
}
