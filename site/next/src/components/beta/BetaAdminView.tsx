"use client";

import React, { useMemo, useState } from "react";
import type {
  OrgFeatures,
  OrgProviderFlags,
  OrgRole,
  OrgState,
  ServerSessionState,
} from "./types";
import { IconCheck, IconCopy, IconPlus, IconRefresh } from "./BetaIcons";

export const MAX_ORG_SEATS = 10;

export const INITIAL_PREVIEW_ORG: OrgState = {
  name: "Vouy Studio",
  max_seats: MAX_ORG_SEATS,
  seat_count: 3,
  open_join: false,
  features: {
    allow_web_beta: true,
    allow_desktop_app: true,
    allow_terminal: true,
    allow_browser_preview: true,
    allow_glide: true,
  },
  providers: {
    anthropic: true,
    openai: true,
    gemini: true,
    openrouter: false,
  },
  providers_configured: {
    anthropic: true,
    openai: false,
    gemini: false,
    openrouter: false,
  },
  members: [
    {
      id: "mem-1",
      email: "founder@studio.example",
      name: "Alex Rivera",
      role: "admin",
      enabled: true,
      last_seen: "Active now",
    },
    {
      id: "mem-2",
      email: "design@studio.example",
      name: "Mina Sato",
      role: "member",
      enabled: true,
      last_seen: "12m ago",
    },
    {
      id: "mem-3",
      email: "systems@studio.example",
      name: "Devon Brooks",
      role: "member",
      enabled: true,
      last_seen: "1h ago",
    },
  ],
  active_ws_clients: 2,
  google_configured: true,
};

interface BetaAdminViewProps {
  session: ServerSessionState;
  org: OrgState;
  busy: boolean;
  actionError: string | null;
  onClearError: () => void;
  onConnectWithGoogle: (serverUrl: string) => void;
  onConnectWithToken: (serverUrl: string, token: string) => Promise<void>;
  onDisconnectServer: () => void;
  onRefreshState: () => Promise<void>;
  onAddMember: (email: string, role: OrgRole) => Promise<void>;
  onToggleMemberEnabled: (memberId: string, enabled: boolean) => Promise<void>;
  onChangeMemberRole: (memberId: string, role: OrgRole) => Promise<void>;
  onRemoveMember: (memberId: string) => Promise<void>;
  onToggleFeature: (key: keyof OrgFeatures, enabled: boolean) => Promise<void>;
  onToggleProviderPolicy: (key: keyof OrgProviderFlags, enabled: boolean) => Promise<void>;
  onUpdateProviderKey: (key: keyof OrgProviderFlags, apiKey: string | null) => Promise<void>;
  onUpdateOrgName: (name: string) => Promise<void>;
}

const FEATURE_ROWS: { key: keyof OrgFeatures; label: string; desc: string }[] = [
  {
    key: "allow_web_beta",
    label: "Web Beta",
    desc: "Browser sessions on vo.uy/beta connected to this server",
  },
  {
    key: "allow_desktop_app",
    label: "Desktop App",
    desc: "Native macOS, Linux, and Windows Vouy desktop clients",
  },
  {
    key: "allow_terminal",
    label: "Terminal",
    desc: "Shell execution and cloud terminal commands inside workspaces",
  },
  {
    key: "allow_browser_preview",
    label: "Browser Preview",
    desc: "Sandboxed live preview pane for generated HTML, CSS, and JS",
  },
  {
    key: "allow_glide",
    label: "Glide",
    desc: "Desktop voice and screen copilot overlay across team devices",
  },
];

const PROVIDER_ROWS: {
  key: keyof OrgProviderFlags;
  label: string;
  envName: string;
  desc: string;
}[] = [
  {
    key: "anthropic",
    label: "Anthropic",
    envName: "ANTHROPIC_API_KEY",
    desc: "Claude models routed through server credentials",
  },
  {
    key: "openai",
    label: "OpenAI",
    envName: "OPENAI_API_KEY",
    desc: "GPT-5 and reasoning models for org members",
  },
  {
    key: "gemini",
    label: "Gemini",
    envName: "GEMINI_API_KEY",
    desc: "Gemini 2.5 Pro and Flash models",
  },
  {
    key: "openrouter",
    label: "OpenRouter",
    envName: "OPENROUTER_API_KEY",
    desc: "Unified multi-model routing gateway",
  },
];

export function normalizeServerHttpUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;

  // Support pasting vouy://host:7332/?... links as well as https://... or host:port
  let candidate = trimmed;
  if (/^vouy:\/\//i.test(candidate)) {
    candidate = candidate.replace(/^vouy:\/\//i, "https://");
  } else if (!/^https?:\/\//i.test(candidate)) {
    const isLocal = /^(localhost|127\.0\.0\.1|\[::1\])(?::\d+)?(\/|$)/i.test(candidate);
    candidate = `${isLocal ? "http" : "https"}://${candidate}`;
  }

  try {
    const parsed = new URL(candidate);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
    if (!parsed.hostname || parsed.hostname.toUpperCase() === "YOUR-SERVER") return null;
    return `${parsed.protocol}//${parsed.host}`;
  } catch {
    return null;
  }
}

export function extractTokenFromInput(rawUrl: string, rawToken: string): string {
  const explicit = rawToken.trim();
  if (explicit) return explicit;
  const trimmed = rawUrl.trim();
  const hashMatch = trimmed.match(/[#&]token=([^&\s]+)/i);
  if (hashMatch?.[1]) {
    try {
      return decodeURIComponent(hashMatch[1]);
    } catch {
      return hashMatch[1];
    }
  }
  const queryMatch = trimmed.match(/[?&](?:token|key|code)=([^&#\s]+)/i);
  if (queryMatch?.[1]) {
    try {
      return decodeURIComponent(queryMatch[1]);
    } catch {
      return queryMatch[1];
    }
  }
  return "";
}

function wsStatusMeta(status: ServerSessionState["wsStatus"]): {
  label: string;
  color: string;
} {
  switch (status) {
    case "connected":
      return { label: "WS Connected", color: "var(--vouy-good)" };
    case "connecting":
      return { label: "WS Connecting", color: "var(--vouy-muted)" };
    case "reconnecting":
      return { label: "Reconnecting", color: "var(--vouy-muted)" };
    case "error":
      return { label: "WS Disconnected", color: "var(--vouy-danger)" };
    case "preview":
      return { label: "Cloud Preview", color: "var(--vouy-muted)" };
    default:
      return { label: "Disconnected", color: "var(--vouy-muted)" };
  }
}

export function BetaAdminView({
  session,
  org,
  busy,
  actionError,
  onClearError,
  onConnectWithGoogle,
  onConnectWithToken,
  onDisconnectServer,
  onRefreshState,
  onAddMember,
  onToggleMemberEnabled,
  onChangeMemberRole,
  onRemoveMember,
  onToggleFeature,
  onToggleProviderPolicy,
  onUpdateProviderKey,
  onUpdateOrgName,
}: BetaAdminViewProps) {
  const [urlInput, setUrlInput] = useState(session.serverUrl);
  const [tokenInput, setTokenInput] = useState("");
  const [connectHint, setConnectHint] = useState<string | null>(null);

  const [newEmail, setNewEmail] = useState("");
  const [newRole, setNewRole] = useState<OrgRole>("member");
  const [editingOrgName, setEditingOrgName] = useState(false);
  const [orgNameDraft, setOrgNameDraft] = useState(org.name);

  const [editingProvider, setEditingProvider] = useState<keyof OrgProviderFlags | null>(null);
  const [providerKeyDraft, setProviderKeyDraft] = useState("");

  // Self-host setup wizard snippet generator state
  const [wizardMode, setWizardMode] = useState<"docker" | "bare">("docker");
  const [wizardHost, setWizardHost] = useState("vouy.example.com");
  const [wizardPort, setWizardPort] = useState("7332");
  const [wizardOrg, setWizardOrg] = useState(org.name || "Vouy Studio");
  const [wizardAdminEmail, setWizardAdminEmail] = useState("admin@example.com");
  const [wizardGoogleClientId, setWizardGoogleClientId] = useState("");
  const [copiedSnippet, setCopiedSnippet] = useState(false);

  const maxSeats = org.max_seats || MAX_ORG_SEATS;
  const seatCount = Math.max(org.members.length, org.seat_count);
  const seatLimitReached = seatCount >= maxSeats;
  const isLive = session.mode === "live";
  const isAdmin = !isLive || session.userRole === "admin";
  const wsMeta = wsStatusMeta(session.wsStatus);

  const activeAdminCount = useMemo(
    () => org.members.filter((m) => m.role === "admin" && m.enabled).length,
    [org.members]
  );

  const cleanHost = (wizardHost.trim() || "vouy.example.com")
    .replace(/^https?:\/\//i, "")
    .replace(/\/.*$/, "");
  const cleanPort = wizardPort.trim() || "7332";
  const publicUrl =
    cleanPort === "443" || cleanPort === ""
      ? `https://${cleanHost}`
      : `https://${cleanHost}:${cleanPort}`;
  const callbackUrl = `${publicUrl}/auth/google/callback`;

  const setupSnippet = useMemo(() => {
    const clientId = wizardGoogleClientId.trim() || "YOUR_GOOGLE_CLIENT_ID.apps.googleusercontent.com";
    const orgLabel = wizardOrg.trim() || "Vouy Studio";
    const adminMail = wizardAdminEmail.trim() || "admin@example.com";

    if (wizardMode === "docker") {
      return `# 1. Save as .env (chmod 600 .env)
VOUY_HOST=${cleanHost}
VOUY_LISTEN=0.0.0.0:${cleanPort}
VOUY_ORG_NAME="${orgLabel}"
VOUY_ADMIN_EMAIL=${adminMail}
VOUY_MAX_SEATS=10
GOOGLE_CLIENT_ID=${clientId}
GOOGLE_CLIENT_SECRET=YOUR_GOOGLE_CLIENT_SECRET
# Google OAuth Authorized Redirect URI:
# ${callbackUrl}

# 2. Run Vouy Server container
docker run -d \\
  --name vouy-server \\
  --restart unless-stopped \\
  --env-file .env \\
  -p ${cleanPort}:${cleanPort} \\
  -v vouy-data:/data \\
  -v vouy-work:/work \\
  ghcr.io/mohameodo/vouy-server:latest

# Admin Console: ${publicUrl}/admin
# Connect /beta: ${publicUrl}`;
    }

    return `# 1. Run the interactive bare-server setup wizard
vouy-server setup

# Or export environment variables directly (chmod 600 /etc/vouy/server.env)
export VOUY_HOST=${cleanHost}
export VOUY_LISTEN=0.0.0.0:${cleanPort}
export VOUY_DATA=/var/lib/vouy/data
export VOUY_WORK=/var/lib/vouy/work
export VOUY_ORG_NAME="${orgLabel}"
export VOUY_ADMIN_EMAIL=${adminMail}
export VOUY_MAX_SEATS=10
export GOOGLE_CLIENT_ID=${clientId}
export GOOGLE_CLIENT_SECRET=YOUR_GOOGLE_CLIENT_SECRET
# Google OAuth Authorized Redirect URI:
# ${callbackUrl}

# 2. Start vouy-server
vouy-server serve

# Admin Console: ${publicUrl}/admin
# Connect /beta: ${publicUrl}`;
  }, [
    wizardMode,
    cleanHost,
    cleanPort,
    wizardOrg,
    wizardAdminEmail,
    wizardGoogleClientId,
    callbackUrl,
    publicUrl,
  ]);

  const handleGoogleClick = () => {
    onClearError();
    const target = urlInput.trim() || session.serverUrl;
    const normalized = normalizeServerHttpUrl(target);
    if (!normalized) {
      setConnectHint("Enter your vouy-server URL first (e.g. https://vouy.example.com)");
      return;
    }
    setConnectHint(null);
    onConnectWithGoogle(normalized);
  };

  const handleDirectConnect = async (e: React.FormEvent) => {
    e.preventDefault();
    onClearError();
    const normalized = normalizeServerHttpUrl(urlInput);
    if (!normalized) {
      setConnectHint("Enter a valid https:// or http:// vouy-server address.");
      return;
    }
    const token = extractTokenFromInput(urlInput, tokenInput);
    if (!token) {
      setConnectHint("Paste a session token or server invite link, or use Connect with Google.");
      return;
    }
    setConnectHint(null);
    await onConnectWithToken(normalized, token);
    setTokenInput("");
  };

  const handleMemberSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    onClearError();
    if (seatLimitReached) return;
    const clean = newEmail.trim().toLowerCase();
    if (!clean || !clean.includes("@")) return;
    await onAddMember(clean, newRole);
    setNewEmail("");
  };

  const handleSaveProviderKey = async (key: keyof OrgProviderFlags) => {
    const val = providerKeyDraft.trim();
    if (!val) return;
    await onUpdateProviderKey(key, val);
    setProviderKeyDraft("");
    setEditingProvider(null);
  };

  const handleCopySnippet = () => {
    navigator.clipboard?.writeText(setupSnippet).catch(() => {});
    setCopiedSnippet(true);
    setTimeout(() => setCopiedSnippet(false), 1800);
  };

  return (
    <div className="vouy-page-scroll">
      <div className="vouy-page-inner">
        <header
          className="vouy-page-heading"
          style={{
            flexDirection: "row",
            alignItems: "flex-start",
            justifyContent: "space-between",
            gap: 16,
            flexWrap: "wrap",
          }}
        >
          <div style={{ minWidth: 0 }}>
            <h1>Server &amp; Org</h1>
            <p>
              {isLive
                ? `Connected to ${session.serverUrl} as ${session.userEmail || "member"}`
                : "Connect a self-hosted vouy-server with Google login, or preview the 10-seat Admin Panel locally."}
            </p>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <span className="vouy-cloud-badge" style={{ color: wsMeta.color }}>
              {wsMeta.label}
              {isLive && org.active_ws_clients > 0 ? ` · ${org.active_ws_clients} online` : ""}
            </span>
            {isLive && (
              <button
                type="button"
                className="vouy-icon-btn"
                onClick={() => void onRefreshState()}
                aria-label="Refresh server state"
                title="Refresh server state"
              >
                <IconRefresh size={14} />
              </button>
            )}
          </div>
        </header>

        {(session.revokedNotice || actionError || connectHint || session.wsError) && (
          <div className="vouy-admin-notice" role="status" aria-live="polite">
            <span style={{ color: "var(--vouy-danger)", fontWeight: 500 }}>
              {session.revokedNotice || actionError || connectHint || session.wsError}
            </span>
            {(actionError || connectHint) && (
              <button
                type="button"
                className="vouy-pill-btn is-ghost"
                style={{ height: 24, padding: "0 10px", fontSize: 12 }}
                onClick={() => {
                  onClearError();
                  setConnectHint(null);
                }}
              >
                Dismiss
              </button>
            )}
          </div>
        )}

        {/* 1. Server Connection & Google Login */}
        <section className="vouy-section-group">
          <div className="vouy-section-label">Server connection</div>

          <form onSubmit={(e) => void handleDirectConnect(e)} className="vouy-admin-surface">
            <div className="vouy-admin-form-grid">
              <div className="vouy-search-pill" style={{ flex: 1, minWidth: 200 }}>
                <input
                  type="text"
                  value={urlInput}
                  onChange={(e) => setUrlInput(e.target.value)}
                  placeholder="https://vouy.yourcompany.com or vouy://..."
                  aria-label="Vouy server URL"
                />
              </div>

              <div className="vouy-search-pill" style={{ flex: 1, minWidth: 180 }}>
                <input
                  type="password"
                  autoComplete="off"
                  value={tokenInput}
                  onChange={(e) => setTokenInput(e.target.value)}
                  placeholder="Session or invite token (optional)"
                  aria-label="Server session token"
                />
              </div>
            </div>

            <div className="vouy-admin-actions-row">
              <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                <button
                  type="button"
                  className="vouy-pill-btn is-primary"
                  onClick={handleGoogleClick}
                  disabled={busy}
                >
                  Connect with Google
                </button>
                <button type="submit" className="vouy-pill-btn" disabled={busy}>
                  {busy ? "Connecting..." : "Connect with token"}
                </button>
                {isLive && (
                  <button
                    type="button"
                    className="vouy-pill-btn is-ghost"
                    onClick={onDisconnectServer}
                  >
                    Disconnect
                  </button>
                )}
              </div>

              <span style={{ fontSize: 12, color: "var(--vouy-faint)" }}>
                Tokens stay in React memory only
              </span>
            </div>
          </form>
        </section>

        {/* 2. Organization & 10-Seat Roster */}
        <section className="vouy-section-group">
          <div className="vouy-admin-section-head">
            <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
              <span className="vouy-section-label">Admin Panel · {org.name}</span>
              {!editingOrgName && isAdmin && (
                <button
                  type="button"
                  className="vouy-pill-btn is-ghost"
                  style={{ height: 22, padding: "0 8px", fontSize: 11.5 }}
                  onClick={() => {
                    setOrgNameDraft(org.name);
                    setEditingOrgName(true);
                  }}
                >
                  Rename
                </button>
              )}
            </div>

            <span
              className="vouy-seat-counter"
              style={{
                color: seatLimitReached ? "var(--vouy-danger)" : "var(--vouy-text)",
              }}
            >
              {seatCount} / {maxSeats} seats
            </span>
          </div>

          {editingOrgName && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                if (!orgNameDraft.trim()) return;
                void onUpdateOrgName(orgNameDraft.trim());
                setEditingOrgName(false);
              }}
              style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}
            >
              <div className="vouy-search-pill" style={{ flex: 1, minWidth: 180 }}>
                <input
                  type="text"
                  autoFocus
                  value={orgNameDraft}
                  onChange={(e) => setOrgNameDraft(e.target.value)}
                  placeholder="Organization name"
                  aria-label="Organization name"
                />
              </div>
              <button type="submit" className="vouy-pill-btn is-primary">
                Save
              </button>
              <button
                type="button"
                className="vouy-pill-btn"
                onClick={() => setEditingOrgName(false)}
              >
                Cancel
              </button>
            </form>
          )}

          {isAdmin && (
            <form onSubmit={(e) => void handleMemberSubmit(e)} className="vouy-admin-surface">
              <div className="vouy-admin-form-grid">
                <div className="vouy-search-pill" style={{ flex: 1, minWidth: 180 }}>
                  <input
                    type="email"
                    value={newEmail}
                    onChange={(e) => setNewEmail(e.target.value)}
                    placeholder="teammate@company.com"
                    aria-label="Invite member email"
                    disabled={seatLimitReached || busy}
                  />
                </div>

                <div className="vouy-seg" role="radiogroup" aria-label="Member role">
                  {(["member", "admin"] as OrgRole[]).map((role) => (
                    <button
                      key={role}
                      type="button"
                      role="radio"
                      aria-checked={newRole === role}
                      className={`vouy-seg-btn ${newRole === role ? "is-active" : ""}`}
                      onClick={() => setNewRole(role)}
                      disabled={seatLimitReached || busy}
                    >
                      {role === "admin" ? "Admin" : "Member"}
                    </button>
                  ))}
                </div>

                <button
                  type="submit"
                  className="vouy-pill-btn is-primary"
                  disabled={seatLimitReached || busy || !newEmail.trim()}
                  style={{ opacity: seatLimitReached ? 0.45 : undefined }}
                >
                  <IconPlus size={14} />
                  <span>Add member</span>
                </button>
              </div>

              {seatLimitReached && (
                <div
                  style={{
                    fontSize: 12.5,
                    fontWeight: 500,
                    color: "var(--vouy-danger)",
                  }}
                  role="alert"
                >
                  10-seat org limit reached. Remove a member to free a seat.
                </div>
              )}
            </form>
          )}

          <div className="vouy-member-list" role="table" aria-label="Organization members">
            {org.members.map((member) => {
              const isLastActiveAdmin =
                member.role === "admin" && member.enabled && activeAdminCount <= 1;
              return (
                <div className="vouy-member-row" key={member.id} role="row">
                  <div className="vouy-member-meta" role="cell">
                    <span className="vouy-setting-title" style={{ overflowWrap: "anywhere" }}>
                      {member.email}
                    </span>
                    <span className="vouy-setting-sub">
                      {member.name ? `${member.name} · ` : ""}
                      {member.role === "admin" ? "Admin" : "Member"}
                      {member.last_seen ? ` · ${String(member.last_seen)}` : ""}
                    </span>
                  </div>

                  <div className="vouy-member-controls" role="cell">
                    <span
                      className={`vouy-status-pill ${member.enabled ? "is-active" : "is-disabled"}`}
                    >
                      {member.enabled ? "Active" : "Disabled"}
                    </span>

                    {isAdmin && (
                      <>
                        <button
                          type="button"
                          className="vouy-pill-btn"
                          style={{ height: 28, padding: "0 11px", fontSize: 12 }}
                          disabled={busy || (member.enabled && isLastActiveAdmin)}
                          title={
                            member.enabled && isLastActiveAdmin
                              ? "Cannot disable the last active admin"
                              : member.enabled
                                ? "Disable member"
                                : "Enable member"
                          }
                          onClick={() =>
                            void onToggleMemberEnabled(member.id, !member.enabled)
                          }
                        >
                          {member.enabled ? "Disable" : "Enable"}
                        </button>

                        <button
                          type="button"
                          className="vouy-pill-btn is-ghost"
                          style={{ height: 28, padding: "0 10px", fontSize: 12 }}
                          disabled={busy || (member.role === "admin" && isLastActiveAdmin)}
                          title={
                            member.role === "admin" && isLastActiveAdmin
                              ? "Cannot demote the last active admin"
                              : member.role === "admin"
                                ? "Make member"
                                : "Make admin"
                          }
                          onClick={() =>
                            void onChangeMemberRole(
                              member.id,
                              member.role === "admin" ? "member" : "admin"
                            )
                          }
                        >
                          {member.role === "admin" ? "Demote" : "Promote"}
                        </button>

                        <button
                          type="button"
                          className="vouy-pill-btn is-ghost"
                          style={{
                            height: 28,
                            padding: "0 10px",
                            fontSize: 12,
                            color: isLastActiveAdmin ? "var(--vouy-faint)" : "var(--vouy-danger)",
                          }}
                          disabled={busy || isLastActiveAdmin}
                          title={
                            isLastActiveAdmin
                              ? "Cannot remove the last active admin"
                              : "Remove member"
                          }
                          onClick={() => void onRemoveMember(member.id)}
                        >
                          Remove
                        </button>
                      </>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </section>

        {/* 3. Feature & Tool Toggles */}
        <section className="vouy-section-group">
          <div className="vouy-section-label">Feature &amp; tool controls</div>
          {FEATURE_ROWS.map((item) => {
            const on = org.features[item.key];
            return (
              <div className="vouy-setting-row" key={item.key}>
                <div className="vouy-setting-copy">
                  <span className="vouy-setting-title">{item.label}</span>
                  <span className="vouy-setting-sub">{item.desc}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={on}
                  aria-label={`Toggle ${item.label}`}
                  disabled={!isAdmin || busy}
                  className={`vouy-toggle ${on ? "is-on" : ""}`}
                  onClick={() => void onToggleFeature(item.key, !on)}
                >
                  <span className="vouy-toggle-knob" />
                </button>
              </div>
            );
          })}
        </section>

        {/* 4. Provider Controls & API Keys */}
        <section className="vouy-section-group">
          <div className="vouy-section-label">Provider controls &amp; API keys</div>
          {PROVIDER_ROWS.map((prov) => {
            const enabled = org.providers[prov.key];
            const configured = org.providers_configured[prov.key];
            const isEditing = editingProvider === prov.key;
            return (
              <div key={prov.key} style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <div className="vouy-setting-row">
                  <div className="vouy-setting-copy">
                    <span className="vouy-setting-title">
                      {prov.label}
                      <span
                        style={{
                          marginLeft: 8,
                          fontSize: 11.5,
                          fontWeight: 500,
                          color: configured ? "var(--vouy-good)" : "var(--vouy-faint)",
                        }}
                      >
                        {configured ? "Connected" : "No key"}
                      </span>
                    </span>
                    <span className="vouy-setting-sub">{prov.desc}</span>
                  </div>

                  <div style={{ display: "flex", alignItems: "center", gap: 8, flex: "none" }}>
                    {isAdmin && (
                      <>
                        {configured ? (
                          <button
                            type="button"
                            className="vouy-pill-btn"
                            style={{ height: 28, padding: "0 11px", fontSize: 12 }}
                            disabled={busy}
                            onClick={() => void onUpdateProviderKey(prov.key, null)}
                          >
                            Disconnect
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="vouy-pill-btn"
                            style={{ height: 28, padding: "0 11px", fontSize: 12 }}
                            disabled={busy}
                            onClick={() => {
                              setEditingProvider(isEditing ? null : prov.key);
                              setProviderKeyDraft("");
                            }}
                          >
                            Connect
                          </button>
                        )}
                      </>
                    )}

                    <button
                      type="button"
                      role="switch"
                      aria-checked={enabled}
                      aria-label={`Allow ${prov.label}`}
                      disabled={!isAdmin || busy}
                      className={`vouy-toggle ${enabled ? "is-on" : ""}`}
                      onClick={() => void onToggleProviderPolicy(prov.key, !enabled)}
                    >
                      <span className="vouy-toggle-knob" />
                    </button>
                  </div>
                </div>

                {isEditing && (
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: 8,
                      paddingBottom: 6,
                      flexWrap: "wrap",
                    }}
                  >
                    <div className="vouy-search-pill" style={{ flex: 1, minWidth: 200 }}>
                      <input
                        type="password"
                        autoFocus
                        autoComplete="off"
                        value={providerKeyDraft}
                        onChange={(e) => setProviderKeyDraft(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            e.preventDefault();
                            void handleSaveProviderKey(prov.key);
                          }
                        }}
                        placeholder={`Paste ${prov.envName} (never returned by server)`}
                        aria-label={`${prov.label} server API key`}
                      />
                    </div>
                    <button
                      type="button"
                      className="vouy-pill-btn is-primary"
                      onClick={() => void handleSaveProviderKey(prov.key)}
                    >
                      Save
                    </button>
                    <button
                      type="button"
                      className="vouy-pill-btn"
                      onClick={() => setEditingProvider(null)}
                    >
                      Cancel
                    </button>
                  </div>
                )}
              </div>
            );
          })}
        </section>

        {/* 5. Self-Host Setup Wizard Snippet Generator */}
        <section className="vouy-section-group">
          <div className="vouy-admin-section-head">
            <span className="vouy-section-label">Self-host setup wizard</span>
            <div className="vouy-seg" role="radiogroup" aria-label="Deployment target">
              <button
                type="button"
                role="radio"
                aria-checked={wizardMode === "docker"}
                className={`vouy-seg-btn ${wizardMode === "docker" ? "is-active" : ""}`}
                onClick={() => setWizardMode("docker")}
              >
                Docker
              </button>
              <button
                type="button"
                role="radio"
                aria-checked={wizardMode === "bare"}
                className={`vouy-seg-btn ${wizardMode === "bare" ? "is-active" : ""}`}
                onClick={() => setWizardMode("bare")}
              >
                Bare Server
              </button>
            </div>
          </div>

          <div className="vouy-admin-surface">
            <div className="vouy-wizard-grid">
              <label className="vouy-wizard-field">
                <span>Public domain</span>
                <div className="vouy-search-pill">
                  <input
                    type="text"
                    value={wizardHost}
                    onChange={(e) => setWizardHost(e.target.value)}
                    placeholder="vouy.example.com"
                  />
                </div>
              </label>

              <label className="vouy-wizard-field">
                <span>Port</span>
                <div className="vouy-search-pill">
                  <input
                    type="text"
                    value={wizardPort}
                    onChange={(e) => setWizardPort(e.target.value)}
                    placeholder="7332"
                    style={{ fontVariantNumeric: "tabular-nums" }}
                  />
                </div>
              </label>

              <label className="vouy-wizard-field">
                <span>Organization name</span>
                <div className="vouy-search-pill">
                  <input
                    type="text"
                    value={wizardOrg}
                    onChange={(e) => setWizardOrg(e.target.value)}
                    placeholder="Vouy Studio"
                  />
                </div>
              </label>

              <label className="vouy-wizard-field">
                <span>Admin email</span>
                <div className="vouy-search-pill">
                  <input
                    type="email"
                    value={wizardAdminEmail}
                    onChange={(e) => setWizardAdminEmail(e.target.value)}
                    placeholder="admin@example.com"
                  />
                </div>
              </label>

              <label className="vouy-wizard-field" style={{ gridColumn: "1 / -1" }}>
                <span>Google OAuth Client ID (Callback: {callbackUrl})</span>
                <div className="vouy-search-pill">
                  <input
                    type="text"
                    value={wizardGoogleClientId}
                    onChange={(e) => setWizardGoogleClientId(e.target.value)}
                    placeholder="Optional — paste Google OAuth Client ID"
                  />
                </div>
              </label>
            </div>

            <div className="vouy-snippet-wrap">
              <div className="vouy-snippet-head">
                <span style={{ fontSize: 12, color: "var(--vouy-muted)", fontWeight: 500 }}>
                  {wizardMode === "docker"
                    ? "ghcr.io/mohameodo/vouy-server"
                    : "vouy-server (bare host)"}
                </span>
                <button
                  type="button"
                  className="vouy-pill-btn"
                  style={{ height: 26, padding: "0 10px", fontSize: 12 }}
                  onClick={handleCopySnippet}
                >
                  {copiedSnippet ? <IconCheck size={13} /> : <IconCopy size={13} />}
                  <span>{copiedSnippet ? "Copied" : "Copy"}</span>
                </button>
              </div>
              <pre className="vouy-snippet-code">
                <code>{setupSnippet}</code>
              </pre>
            </div>
          </div>
        </section>
      </div>
    </div>
  );
}
