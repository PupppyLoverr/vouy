"use client";

import React, { useMemo, useState } from "react";
import type {
  AuditSummary,
  OrgFeatures,
  TerminalEntry,
  WasmStatus,
  WorkspaceFileName,
  WorkspaceFiles,
  ZigMetrics,
} from "./types";
import {
  IconCheck,
  IconClose,
  IconCode,
  IconGlobe,
  IconRefresh,
  IconTerminal,
} from "./BetaIcons";

export type SandboxTab = "preview" | "code" | "audit" | "terminal";

interface BetaSandboxPaneProps {
  open: boolean;
  tab: SandboxTab;
  onTabChange: (tab: SandboxTab) => void;
  onClose: () => void;
  files: WorkspaceFiles;
  onFileChange: (name: WorkspaceFileName, next: string) => void;
  audit: AuditSummary;
  metrics: ZigMetrics;
  wasmStatus: WasmStatus;
  terminalEntries: TerminalEntry[];
  onTerminalCommand: (cmd: string) => void;
  orgFeatures?: OrgFeatures;
}

const FILE_LIST: WorkspaceFileName[] = ["index.html", "styles.css", "app.js"];

function buildSrcDoc(files: WorkspaceFiles): string {
  const html = files["index.html"] || "";
  const css = files["styles.css"] || "";
  const js = files["app.js"] || "";
  const styleTag = `<style>${css}</style>`;
  const scriptTag = `<script>${js.replace(/<\/script>/gi, "<\\/script>")}</script>`;

  let doc = html;
  if (/<\/head>/i.test(doc)) {
    doc = doc.replace(/<\/head>/i, `${styleTag}\n</head>`);
  } else {
    doc = `${styleTag}\n${doc}`;
  }
  if (/<\/body>/i.test(doc)) {
    doc = doc.replace(/<\/body>/i, `${scriptTag}\n</body>`);
  } else {
    doc = `${doc}\n${scriptTag}`;
  }
  return doc;
}

export function BetaSandboxPane({
  open,
  tab,
  onTabChange,
  onClose,
  files,
  onFileChange,
  audit,
  metrics,
  wasmStatus,
  terminalEntries,
  onTerminalCommand,
  orgFeatures,
}: BetaSandboxPaneProps) {
  const allowPreview = orgFeatures?.allow_browser_preview ?? true;
  const allowTerminal = orgFeatures?.allow_terminal ?? true;
  const [activeFile, setActiveFile] = useState<WorkspaceFileName>("index.html");
  const [viewport, setViewport] = useState<"desktop" | "mobile">("desktop");
  const [reloadNonce, setReloadNonce] = useState(0);
  const [cmdInput, setCmdInput] = useState("");

  const srcDoc = useMemo(() => buildSrcDoc(files), [files]);

  if (!open) return null;

  const submitCmd = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = cmdInput.trim();
    if (!trimmed) return;
    onTerminalCommand(trimmed);
    setCmdInput("");
  };

  return (
    <aside className="vouy-right-wrap" aria-label="Cloud Sandbox workspace">
      <div className="vouy-right-pane">
        <div className="vouy-right-head">
          <div className="vouy-right-tabs" role="tablist" aria-label="Sandbox views">
            <button
              type="button"
              role="tab"
              aria-selected={tab === "preview"}
              className={`vouy-pill-btn ${tab === "preview" ? "is-active" : "is-ghost"}`}
              style={{ height: 28, padding: "0 10px" }}
              onClick={() => onTabChange("preview")}
            >
              <IconGlobe size={14} />
              <span>Preview</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "code"}
              className={`vouy-pill-btn ${tab === "code" ? "is-active" : "is-ghost"}`}
              style={{ height: 28, padding: "0 10px" }}
              onClick={() => onTabChange("code")}
            >
              <IconCode size={14} />
              <span>Code</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "audit"}
              className={`vouy-pill-btn ${tab === "audit" ? "is-active" : "is-ghost"}`}
              style={{ height: 28, padding: "0 10px" }}
              onClick={() => onTabChange("audit")}
            >
              <span>Audit</span>
              <span
                style={{
                  fontVariantNumeric: "tabular-nums",
                  color: audit.score >= 85 ? "var(--vouy-good)" : "var(--vouy-text)",
                }}
              >
                {audit.score}
              </span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab === "terminal"}
              className={`vouy-pill-btn ${tab === "terminal" ? "is-active" : "is-ghost"}`}
              style={{ height: 28, padding: "0 10px" }}
              onClick={() => onTabChange("terminal")}
            >
              <IconTerminal size={14} />
              <span>Terminal</span>
            </button>
          </div>

          <button
            type="button"
            className="vouy-icon-btn"
            onClick={onClose}
            aria-label="Close Cloud Sandbox pane"
          >
            <IconClose size={14} />
          </button>
        </div>

        <div className="vouy-right-body">
          {tab === "preview" && !allowPreview && (
            <div style={{ padding: "32px 20px", display: "flex", flexDirection: "column", gap: 6 }}>
              <span style={{ fontSize: 14, fontWeight: 500, color: "var(--vouy-text)" }}>
                Browser Preview disabled
              </span>
              <span style={{ fontSize: 13, color: "var(--vouy-muted)" }}>
                An organization admin has disabled Browser Preview in Server &amp; Org settings.
              </span>
            </div>
          )}

          {tab === "preview" && allowPreview && (
            <div style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
              <div
                style={{
                  padding: "0 12px 10px",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 8,
                }}
              >
                <div className="vouy-seg">
                  <button
                    type="button"
                    className={`vouy-seg-btn ${viewport === "desktop" ? "is-active" : ""}`}
                    onClick={() => setViewport("desktop")}
                  >
                    Desktop
                  </button>
                  <button
                    type="button"
                    className={`vouy-seg-btn ${viewport === "mobile" ? "is-active" : ""}`}
                    onClick={() => setViewport("mobile")}
                  >
                    Mobile
                  </button>
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                  <span
                    style={{
                      fontSize: 12,
                      fontWeight: 500,
                      color: "var(--vouy-muted)",
                      fontVariantNumeric: "tabular-nums",
                    }}
                  >
                    {metrics.tokens} tokens · {audit.score}/100
                  </span>
                  <button
                    type="button"
                    className="vouy-icon-btn"
                    onClick={() => setReloadNonce((n) => n + 1)}
                    aria-label="Reload preview"
                    title="Reload preview"
                  >
                    <IconRefresh size={14} />
                  </button>
                </div>
              </div>

              <div
                style={{
                  flex: 1,
                  minHeight: 0,
                  padding: "0 12px 12px",
                  display: "flex",
                  justifyContent: "center",
                  overflow: "auto",
                }}
              >
                {/* STRICT SECURITY: sandbox="allow-scripts" ONLY — NO allow-same-origin */}
                <iframe
                  key={reloadNonce}
                  title="Vouy Cloud Sandbox Live Preview"
                  sandbox="allow-scripts"
                  srcDoc={srcDoc}
                  style={{
                    width: viewport === "mobile" ? 360 : "100%",
                    maxWidth: "100%",
                    height: "100%",
                    border: "none",
                    borderRadius: 12,
                    background: "#0a0a0a",
                  }}
                />
              </div>
            </div>
          )}

          {tab === "code" && (
            <div style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
              <div
                style={{
                  padding: "0 12px 10px",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 8,
                }}
              >
                <div style={{ display: "flex", gap: 4 }}>
                  {FILE_LIST.map((name) => (
                    <button
                      key={name}
                      type="button"
                      className={`vouy-pill-btn ${activeFile === name ? "is-active" : "is-ghost"}`}
                      style={{ height: 27, padding: "0 10px", fontSize: 12 }}
                      onClick={() => setActiveFile(name)}
                    >
                      {name}
                    </button>
                  ))}
                </div>
                <span
                  style={{
                    fontSize: 12,
                    color: "var(--vouy-faint)",
                    fontVariantNumeric: "tabular-nums",
                  }}
                >
                  {files[activeFile].split("\n").length} lines
                </span>
              </div>

              <textarea
                className="vouy-code-editor"
                value={files[activeFile]}
                onChange={(e) => onFileChange(activeFile, e.target.value)}
                spellCheck={false}
                aria-label={`Edit ${activeFile}`}
              />
            </div>
          )}

          {tab === "audit" && (
            <div
              style={{
                flex: 1,
                minHeight: 0,
                overflowY: "auto",
                padding: "4px 16px 24px",
                display: "flex",
                flexDirection: "column",
                gap: 22,
              }}
            >
              <div style={{ display: "flex", alignItems: "baseline", justifyContent: "space-between" }}>
                <div>
                  <div style={{ fontSize: 12, color: "var(--vouy-muted)", fontWeight: 500 }}>
                    Rust WASM Quality Score
                  </div>
                  <div
                    style={{
                      fontSize: 32,
                      fontWeight: 600,
                      letterSpacing: "-0.035em",
                      fontVariantNumeric: "tabular-nums",
                    }}
                  >
                    {audit.score}
                    <span style={{ fontSize: 15, color: "var(--vouy-muted)", fontWeight: 500 }}>
                      /100
                    </span>
                  </div>
                </div>
                <span className="vouy-cloud-badge">
                  {wasmStatus.rustLoaded ? "vouy-rust.wasm" : "Rust Engine"}
                </span>
              </div>

              {/* Zig WASM Metrics — cardless with subtle vertical separators */}
              <div style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: 12 }}>
                <div>
                  <div style={{ fontSize: 11.5, color: "var(--vouy-muted)" }}>Tokens</div>
                  <div
                    style={{
                      fontSize: 18,
                      fontWeight: 500,
                      fontVariantNumeric: "tabular-nums",
                    }}
                  >
                    {metrics.tokens.toLocaleString()}
                  </div>
                </div>
                <div style={{ paddingLeft: 12, borderLeft: "1px solid var(--vouy-line-strong)" }}>
                  <div style={{ fontSize: 11.5, color: "var(--vouy-muted)" }}>Lines</div>
                  <div
                    style={{
                      fontSize: 18,
                      fontWeight: 500,
                      fontVariantNumeric: "tabular-nums",
                    }}
                  >
                    {metrics.lines.toLocaleString()}
                  </div>
                </div>
                <div style={{ paddingLeft: 12, borderLeft: "1px solid var(--vouy-line-strong)" }}>
                  <div style={{ fontSize: 11.5, color: "var(--vouy-muted)" }}>Size</div>
                  <div
                    style={{
                      fontSize: 18,
                      fontWeight: 500,
                      fontVariantNumeric: "tabular-nums",
                    }}
                  >
                    {(metrics.bytes / 1024).toFixed(1)} KB
                  </div>
                </div>
              </div>

              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  padding: "8px 12px",
                  borderRadius: 12,
                  background: "var(--vouy-field)",
                  fontSize: 12.5,
                }}
              >
                <span style={{ color: "var(--vouy-muted)" }}>
                  {wasmStatus.zigLoaded ? "Zig WASM checksum" : "Workspace checksum"}
                </span>
                <span style={{ fontWeight: 600, fontVariantNumeric: "tabular-nums" }}>
                  #{metrics.hashHex}
                </span>
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <div className="vouy-section-label">Checks</div>
                {audit.issues.map((item, idx) => (
                  <div
                    key={`${item.rule}-${idx}`}
                    style={{
                      display: "flex",
                      alignItems: "flex-start",
                      gap: 10,
                      padding: "8px 10px",
                      borderRadius: 11,
                      background: "var(--vouy-hover)",
                    }}
                  >
                    <span
                      style={{
                        marginTop: 2,
                        color:
                          item.severity === "pass"
                            ? "var(--vouy-good)"
                            : item.severity === "warn"
                              ? "var(--vouy-danger)"
                              : "var(--vouy-muted)",
                      }}
                    >
                      <IconCheck size={14} />
                    </span>
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontSize: 13, fontWeight: 500, color: "var(--vouy-text)" }}>
                        {item.rule}
                      </div>
                      <div style={{ fontSize: 12, color: "var(--vouy-muted)" }}>{item.detail}</div>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}

          {tab === "terminal" && !allowTerminal && (
            <div style={{ padding: "32px 20px", display: "flex", flexDirection: "column", gap: 6 }}>
              <span style={{ fontSize: 14, fontWeight: 500, color: "var(--vouy-text)" }}>
                Terminal disabled
              </span>
              <span style={{ fontSize: 13, color: "var(--vouy-muted)" }}>
                An organization admin has disabled Terminal access in Server &amp; Org settings.
              </span>
            </div>
          )}

          {tab === "terminal" && allowTerminal && (
            <div style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
              <div className="vouy-terminal-body">
                {terminalEntries.map((entry) => (
                  <div key={entry.id} style={{ display: "flex", gap: 8 }}>
                    <span style={{ color: "var(--vouy-faint)", flex: "none" }}>{entry.time}</span>
                    <span
                      style={{
                        color:
                          entry.tag === "wasm"
                            ? "var(--vouy-good)"
                            : entry.tag === "audit"
                              ? "var(--vouy-info)"
                              : "var(--vouy-muted)",
                        flex: "none",
                      }}
                    >
                      [{entry.tag}]
                    </span>
                    <span style={{ color: "var(--vouy-soft)", wordBreak: "break-word" }}>
                      {entry.text}
                    </span>
                  </div>
                ))}
              </div>

              <form
                onSubmit={submitCmd}
                style={{
                  padding: "10px 12px",
                  background: "var(--vouy-canvas)",
                  display: "flex",
                  gap: 8,
                }}
              >
                <div className="vouy-search-pill" style={{ flex: 1 }}>
                  <IconTerminal size={13} />
                  <input
                    type="text"
                    value={cmdInput}
                    onChange={(e) => setCmdInput(e.target.value)}
                    placeholder="Cloud terminal (help, ls, audit, stats, clear)"
                    aria-label="Virtual cloud terminal command"
                  />
                </div>
                <button type="submit" className="vouy-pill-btn">
                  Run
                </button>
              </form>
            </div>
          )}
        </div>
      </div>
    </aside>
  );
}
