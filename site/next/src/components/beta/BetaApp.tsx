"use client";

import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import "./beta.css";
import {
  DEFAULT_APPEARANCE,
  resolveThemeColors,
  type ActiveView,
  type AppearanceSettings,
  type ChatMessage,
  type CloudProject,
  type CloudTask,
  type ExecutionStep,
  type ExtensionItem,
  type OrgFeatures,
  type OrgMember,
  type OrgProviderFlags,
  type OrgRole,
  type OrgState,
  type ProviderConfig,
  type ProviderId,
  type ServerSessionState,
  type TerminalEntry,
  type TideSchedule,
  type WasmStatus,
  type WorkspaceFileName,
  type WorkspaceFiles,
} from "./types";
import {
  DEFAULT_WORKSPACE_FILES,
  INITIAL_EXTENSIONS,
  INITIAL_PROJECTS,
  INITIAL_PROVIDERS,
  INITIAL_TASKS,
  INITIAL_TIDES,
  STARTER_PROMPTS,
} from "./sandbox-defaults";
import {
  analyzeWorkspaceWithZig,
  auditWorkspaceWithRust,
  countTokensWithZig,
  loadBetaWasmRuntime,
  runBetaChat,
} from "./wasm-bridge";
import { BetaSidebar } from "./BetaSidebar";
import { BetaSandboxPane, type SandboxTab } from "./BetaSandboxPane";
import {
  AboutView,
  AppearanceView,
  ExtensionsView,
  ProvidersView,
  TidesView,
  UsageView,
} from "./BetaSettingsViews";
import {
  BetaAdminView,
  INITIAL_PREVIEW_ORG,
  MAX_ORG_SEATS,
  normalizeServerHttpUrl,
} from "./BetaAdminView";
import { DitherBackdrop } from "./DitherBackdrop";
import {
  IconArrowUp,
  IconChevronDown,
  IconChevronRight,
  IconCopy,
  IconPanelRight,
  IconSidebar,
  WorkingLoader,
} from "./BetaIcons";

function nowClock(): string {
  const d = new Date();
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
}

function asRecord(v: unknown): Record<string, unknown> | null {
  return v && typeof v === "object" && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : null;
}

function normalizeOrgState(raw: unknown, fallback: OrgState): OrgState {
  const root = asRecord(raw);
  if (!root) return fallback;
  const orgObj = asRecord(root.org) ?? root;
  const featObj = asRecord(orgObj.features) ?? asRecord(root.features);
  const provObj =
    asRecord(orgObj.providers) ??
    asRecord(featObj?.providers) ??
    asRecord(root.providers);
  const provConfObj =
    asRecord(orgObj.providers_configured) ??
    asRecord(root.providers_configured);

  const rawMembers = Array.isArray(root.members)
    ? root.members
    : Array.isArray(orgObj.members)
      ? orgObj.members
      : null;

  const members: OrgMember[] = rawMembers
    ? rawMembers
        .map((m, idx) => {
          const r = asRecord(m);
          if (!r || typeof r.email !== "string") return null;
          const role: OrgRole = r.role === "admin" ? "admin" : "member";
          return {
            id: typeof r.id === "string" && r.id ? r.id : `mem-${idx}-${r.email}`,
            email: r.email,
            name: typeof r.name === "string" ? r.name : undefined,
            role,
            enabled: typeof r.enabled === "boolean" ? r.enabled : true,
            created_at:
              typeof r.created_at === "number" || typeof r.created_at === "string"
                ? r.created_at
                : undefined,
            last_seen:
              typeof r.last_seen === "number" || typeof r.last_seen === "string"
                ? r.last_seen
                : null,
          } as OrgMember;
        })
        .filter((x): x is OrgMember => x !== null)
    : fallback.members;

  const maxSeats =
    typeof orgObj.max_seats === "number" && orgObj.max_seats > 0
      ? orgObj.max_seats
      : fallback.max_seats || MAX_ORG_SEATS;

  const seatCount =
    typeof orgObj.seat_count === "number"
      ? orgObj.seat_count
      : typeof root.seat_count === "number"
        ? root.seat_count
        : members.length;

  return {
    name:
      typeof orgObj.name === "string" && orgObj.name.trim()
        ? orgObj.name
        : fallback.name,
    max_seats: maxSeats,
    seat_count: seatCount,
    open_join:
      typeof orgObj.open_join === "boolean" ? orgObj.open_join : fallback.open_join,
    features: {
      allow_web_beta:
        typeof featObj?.allow_web_beta === "boolean"
          ? featObj.allow_web_beta
          : fallback.features.allow_web_beta,
      allow_desktop_app:
        typeof featObj?.allow_desktop_app === "boolean"
          ? featObj.allow_desktop_app
          : fallback.features.allow_desktop_app,
      allow_terminal:
        typeof featObj?.allow_terminal === "boolean"
          ? featObj.allow_terminal
          : fallback.features.allow_terminal,
      allow_browser_preview:
        typeof featObj?.allow_browser_preview === "boolean"
          ? featObj.allow_browser_preview
          : fallback.features.allow_browser_preview,
      allow_glide:
        typeof featObj?.allow_glide === "boolean"
          ? featObj.allow_glide
          : fallback.features.allow_glide,
    },
    providers: {
      anthropic:
        typeof provObj?.anthropic === "boolean"
          ? provObj.anthropic
          : fallback.providers.anthropic,
      openai:
        typeof provObj?.openai === "boolean"
          ? provObj.openai
          : fallback.providers.openai,
      gemini:
        typeof provObj?.gemini === "boolean"
          ? provObj.gemini
          : fallback.providers.gemini,
      openrouter:
        typeof provObj?.openrouter === "boolean"
          ? provObj.openrouter
          : fallback.providers.openrouter,
    },
    providers_configured: {
      anthropic:
        typeof provConfObj?.anthropic === "boolean"
          ? provConfObj.anthropic
          : fallback.providers_configured.anthropic,
      openai:
        typeof provConfObj?.openai === "boolean"
          ? provConfObj.openai
          : fallback.providers_configured.openai,
      gemini:
        typeof provConfObj?.gemini === "boolean"
          ? provConfObj.gemini
          : fallback.providers_configured.gemini,
      openrouter:
        typeof provConfObj?.openrouter === "boolean"
          ? provConfObj.openrouter
          : fallback.providers_configured.openrouter,
    },
    members,
    active_ws_clients:
      typeof root.active_ws_clients === "number"
        ? root.active_ws_clients
        : typeof orgObj.active_ws_clients === "number"
          ? orgObj.active_ws_clients
          : fallback.active_ws_clients,
    google_configured:
      typeof root.google_configured === "boolean"
        ? root.google_configured
        : typeof orgObj.google_configured === "boolean"
          ? orgObj.google_configured
          : fallback.google_configured,
  };
}

function toWebSocketUrl(httpUrl: string, token: string): string {
  const base = httpUrl.replace(/^https:/i, "wss:").replace(/^http:/i, "ws:").replace(/\/+$/, "");
  return `${base}/ws?token=${encodeURIComponent(token)}`;
}

export function BetaApp() {
  const [appearance, setAppearance] = useState<AppearanceSettings>(DEFAULT_APPEARANCE);
  const [systemDark, setSystemDark] = useState(true);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [mobileSidebarOpen, setMobileSidebarOpen] = useState(false);

  const [activeView, setActiveView] = useState<ActiveView>({ kind: "chat" });
  const [projects, setProjects] = useState<CloudProject[]>(INITIAL_PROJECTS);
  const [tasks, setTasks] = useState<CloudTask[]>(INITIAL_TASKS);
  const [activeProjectId, setActiveProjectId] = useState<string>(INITIAL_PROJECTS[0].id);
  const [activeTaskId, setActiveTaskId] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");

  // User-entered API keys live strictly in React memory (NEVER persisted to localStorage).
  const [providers, setProviders] = useState<ProviderConfig[]>(INITIAL_PROVIDERS);
  const [selectedProviderId, setSelectedProviderId] = useState<ProviderId>("cloud-sandbox");
  const [providerMenuOpen, setProviderMenuOpen] = useState(false);

  const [draftInput, setDraftInput] = useState("");
  const [isWorking, setIsWorking] = useState(false);
  const [expandedSteps, setExpandedSteps] = useState<Record<string, boolean>>({});
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const [sandboxOpen, setSandboxOpen] = useState(false);
  const [sandboxTab, setSandboxTab] = useState<SandboxTab>("preview");
  const [draftFiles, setDraftFiles] = useState<WorkspaceFiles>(DEFAULT_WORKSPACE_FILES);

  const [extensions, setExtensions] = useState<ExtensionItem[]>(INITIAL_EXTENSIONS);
  const [tides, setTides] = useState<TideSchedule[]>(INITIAL_TIDES);
  const [sessionTokens, setSessionTokens] = useState(0);

  // Server session token lives STRICTLY in React memory (NEVER persisted to localStorage).
  const [serverSession, setServerSession] = useState<ServerSessionState>({
    mode: "preview",
    serverUrl: "",
    token: "",
    userEmail: "founder@studio.example",
    userName: "Alex Rivera",
    userRole: "admin",
    wsStatus: "preview",
    wsError: null,
    revokedNotice: null,
    lastSyncAt: null,
  });
  const [orgState, setOrgState] = useState<OrgState>(INITIAL_PREVIEW_ORG);
  const [adminBusy, setAdminBusy] = useState(false);
  const [adminError, setAdminError] = useState<string | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const wsReconnectTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const [wasmStatus, setWasmStatus] = useState<WasmStatus>({
    ready: false,
    zigLoaded: false,
    rustLoaded: false,
  });

  const [terminalEntries, setTerminalEntries] = useState<TerminalEntry[]>([
    {
      id: "term-0",
      time: "00:00",
      tag: "cloud",
      text: "Vouy Cloud Sandbox session ready · zero local disk access",
    },
  ]);

  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const composerRef = useRef<HTMLTextAreaElement | null>(null);
  const transcriptEndRef = useRef<HTMLDivElement | null>(null);
  const providerMenuRef = useRef<HTMLDivElement | null>(null);

  const appendTerminal = useCallback((tag: TerminalEntry["tag"], text: string) => {
    setTerminalEntries((prev) => [
      ...prev.slice(-80),
      {
        id: `t-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
        time: nowClock(),
        tag,
        text,
      },
    ]);
  }, []);

  const serverFetch = useCallback(
    async (
      baseUrl: string,
      token: string,
      path: string,
      init?: RequestInit
    ): Promise<Record<string, unknown>> => {
      const res = await fetch(`${baseUrl.replace(/\/+$/, "")}${path}`, {
        ...init,
        headers: {
          "Content-Type": "application/json",
          Authorization: `Bearer ${token}`,
          ...(init?.headers ?? {}),
        },
      });
      const text = await res.text();
      let parsed: Record<string, unknown> = {};
      if (text) {
        try {
          const json = JSON.parse(text);
          if (json && typeof json === "object") {
            parsed = json as Record<string, unknown>;
          }
        } catch {
          parsed = { error: text };
        }
      }
      if (!res.ok) {
        const msg =
          typeof parsed.error === "string"
            ? parsed.error
            : typeof parsed.message === "string"
              ? parsed.message
              : `Server returned HTTP ${res.status}`;
        throw new Error(msg);
      }
      return parsed;
    },
    []
  );

  const syncLiveServerState = useCallback(
    async (baseUrl: string, token: string): Promise<void> => {
      setAdminBusy(true);
      setAdminError(null);
      try {
        const me = await serverFetch(baseUrl, token, "/api/me", { method: "GET" });
        const userObj = asRecord(me.user);
        const email =
          typeof userObj?.email === "string" ? userObj.email : "member@server";
        const name = typeof userObj?.name === "string" ? userObj.name : "";
        const role: OrgRole = userObj?.role === "admin" ? "admin" : "member";

        let nextOrg = normalizeOrgState(me, orgState);

        if (role === "admin") {
          try {
            const adminState = await serverFetch(baseUrl, token, "/api/admin/state", {
              method: "GET",
            });
            nextOrg = normalizeOrgState(adminState, nextOrg);
          } catch {
            // Non-admin or partial endpoint — keep /api/me org view
          }
        }

        if (!nextOrg.features.allow_web_beta) {
          setServerSession((prev) => ({
            ...prev,
            mode: "preview",
            token: "",
            wsStatus: "disconnected",
            revokedNotice: "Web Beta access is disabled by your organization admin.",
          }));
          return;
        }

        setOrgState(nextOrg);
        setServerSession({
          mode: "live",
          serverUrl: baseUrl,
          token,
          userEmail: email,
          userName: name,
          userRole: role,
          wsStatus: "connecting",
          wsError: null,
          revokedNotice: null,
          lastSyncAt: nowClock(),
        });
        appendTerminal("cloud", `Connected to vouy-server (${baseUrl}) as ${email}`);
      } catch (err) {
        const msg = err instanceof Error ? err.message : "Failed to connect to vouy-server";
        setAdminError(msg);
      } finally {
        setAdminBusy(false);
      }
    },
    [appendTerminal, orgState, serverFetch]
  );

  // Read Google OAuth callback `#token=...` into React memory ONLY (never localStorage)
  useEffect(() => {
    if (typeof window === "undefined") return;
    const hash = window.location.hash || "";
    const hashParams = new URLSearchParams(hash.startsWith("#") ? hash.slice(1) : hash);
    const callbackToken = hashParams.get("token")?.trim();
    if (!callbackToken) return;

    const searchParams = new URLSearchParams(window.location.search);
    const rawServer =
      searchParams.get("server") ||
      hashParams.get("server") ||
      window.location.origin;
    const normalized = normalizeServerHttpUrl(rawServer);

    // Immediately scrub #token from the URL bar and browser history
    window.history.replaceState(null, "", window.location.pathname);
    setActiveView({ kind: "admin" });

    if (normalized) {
      void syncLiveServerState(normalized, callbackToken);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Realtime WebSocket connection to live vouy-server with automatic reconnect & org_update sync
  useEffect(() => {
    if (serverSession.mode !== "live" || !serverSession.serverUrl || !serverSession.token) {
      if (wsReconnectTimerRef.current) {
        clearTimeout(wsReconnectTimerRef.current);
        wsReconnectTimerRef.current = null;
      }
      if (wsRef.current) {
        wsRef.current.close();
        wsRef.current = null;
      }
      return;
    }

    let cancelled = false;
    let attempt = 0;

    const connect = () => {
      if (cancelled) return;
      const wsUrl = toWebSocketUrl(serverSession.serverUrl, serverSession.token);
      setServerSession((prev) => ({
        ...prev,
        wsStatus: attempt === 0 ? "connecting" : "reconnecting",
      }));

      let ws: WebSocket;
      try {
        ws = new WebSocket(wsUrl);
      } catch {
        setServerSession((prev) => ({
          ...prev,
          wsStatus: "error",
          wsError: "Could not open WebSocket connection to server.",
        }));
        return;
      }
      wsRef.current = ws;

      ws.onopen = () => {
        if (cancelled) return;
        attempt = 0;
        setServerSession((prev) => ({
          ...prev,
          wsStatus: "connected",
          wsError: null,
          lastSyncAt: nowClock(),
        }));
        appendTerminal("cloud", `Realtime WS connected to ${serverSession.serverUrl}`);
        // Also send auth/subscribe handshake for servers that authenticate on first WS frame
        try {
          ws.send(
            JSON.stringify({
              do: "subscribe",
              token: serverSession.token,
              key: serverSession.token,
              client: "web-beta",
            })
          );
        } catch {
          // Ignore if server closed immediately
        }
      };

      ws.onmessage = (evt) => {
        if (cancelled || typeof evt.data !== "string") return;
        let msg: Record<string, unknown> | null = null;
        try {
          msg = asRecord(JSON.parse(evt.data));
        } catch {
          return;
        }
        if (!msg) return;

        const kind = typeof msg.type === "string" ? msg.type : "";
        if (kind === "disabled" || kind === "revoked") {
          const reason =
            typeof msg.reason === "string" && msg.reason
              ? msg.reason
              : "Your access was disabled by an organization admin.";
          cancelled = true;
          ws.close();
          setServerSession((prev) => ({
            ...prev,
            mode: "preview",
            token: "",
            wsStatus: "disconnected",
            revokedNotice: reason,
          }));
          appendTerminal("cloud", `Session ended by admin: ${reason}`);
          return;
        }

        if (kind === "org_update") {
          const revoked = Array.isArray(msg.revoked_emails)
            ? msg.revoked_emails.filter((e): e is string => typeof e === "string").map((e) => e.toLowerCase())
            : [];
          const meEmail = serverSession.userEmail.toLowerCase();

          setOrgState((prev) => {
            const updated = normalizeOrgState(msg, prev);
            const meRow = updated.members.find((m) => m.email.toLowerCase() === meEmail);
            const isRevoked =
              (meEmail && revoked.includes(meEmail)) ||
              (meRow !== undefined && !meRow.enabled);

            if (isRevoked) {
              cancelled = true;
              ws.close();
              setServerSession((s) => ({
                ...s,
                mode: "preview",
                token: "",
                wsStatus: "disconnected",
                revokedNotice: "Your account was disabled or removed by an organization admin.",
              }));
              appendTerminal("cloud", "Disconnected: account disabled by admin");
            } else if (!updated.features.allow_web_beta) {
              cancelled = true;
              ws.close();
              setServerSession((s) => ({
                ...s,
                mode: "preview",
                token: "",
                wsStatus: "disconnected",
                revokedNotice: "Web Beta was disabled by an organization admin.",
              }));
              appendTerminal("cloud", "Disconnected: Web Beta disabled by admin");
            } else {
              appendTerminal(
                "cloud",
                `Live org_update received · ${updated.seat_count}/${updated.max_seats} seats`
              );
            }
            return updated;
          });
          setServerSession((prev) => ({ ...prev, lastSyncAt: nowClock() }));
        }
      };

      ws.onclose = () => {
        if (cancelled) return;
        attempt += 1;
        const delayMs = Math.min(15000, 1000 * Math.pow(2, Math.min(attempt - 1, 4)));
        setServerSession((prev) =>
          prev.mode === "live"
            ? { ...prev, wsStatus: "reconnecting" }
            : prev
        );
        wsReconnectTimerRef.current = setTimeout(connect, delayMs);
      };

      ws.onerror = () => {
        if (cancelled) return;
        setServerSession((prev) =>
          prev.mode === "live" ? { ...prev, wsStatus: "reconnecting" } : prev
        );
      };
    };

    connect();

    return () => {
      cancelled = true;
      if (wsReconnectTimerRef.current) {
        clearTimeout(wsReconnectTimerRef.current);
        wsReconnectTimerRef.current = null;
      }
      if (wsRef.current) {
        wsRef.current.close();
        wsRef.current = null;
      }
    };
  }, [
    serverSession.mode,
    serverSession.serverUrl,
    serverSession.token,
    serverSession.userEmail,
    appendTerminal,
  ]);

  const handleConnectWithGoogle = useCallback((normalizedServerUrl: string) => {
    if (typeof window === "undefined") return;
    const nextUrl = `${window.location.origin}/beta?server=${encodeURIComponent(normalizedServerUrl)}`;
    const authUrl = `${normalizedServerUrl}/auth/google?next=${encodeURIComponent(nextUrl)}`;
    window.location.assign(authUrl);
  }, []);

  const handleConnectWithToken = useCallback(
    async (normalizedServerUrl: string, token: string) => {
      await syncLiveServerState(normalizedServerUrl, token);
    },
    [syncLiveServerState]
  );

  const handleDisconnectServer = useCallback(() => {
    if (wsRef.current) {
      wsRef.current.close();
      wsRef.current = null;
    }
    setServerSession({
      mode: "preview",
      serverUrl: "",
      token: "",
      userEmail: "founder@studio.example",
      userName: "Alex Rivera",
      userRole: "admin",
      wsStatus: "preview",
      wsError: null,
      revokedNotice: null,
      lastSyncAt: null,
    });
    setOrgState(INITIAL_PREVIEW_ORG);
    setAdminError(null);
    appendTerminal("cloud", "Disconnected from server · switched to Cloud Preview");
  }, [appendTerminal]);

  const handleAdminAddMember = useCallback(
    async (email: string, role: OrgRole) => {
      setAdminError(null);
      const maxSeats = orgState.max_seats || MAX_ORG_SEATS;
      if (orgState.members.length >= maxSeats) {
        setAdminError("10-seat org limit reached");
        return;
      }
      if (orgState.members.some((m) => m.email.toLowerCase() === email.toLowerCase())) {
        setAdminError(`${email} is already in this organization.`);
        return;
      }

      if (serverSession.mode === "live") {
        setAdminBusy(true);
        try {
          const data = await serverFetch(
            serverSession.serverUrl,
            serverSession.token,
            "/api/admin/members",
            {
              method: "POST",
              body: JSON.stringify({ email, role }),
            }
          );
          const added = asRecord(data.member);
          setOrgState((prev) => {
            const next = normalizeOrgState(data, prev);
            if (!Array.isArray(data.members) && added && typeof added.email === "string") {
              const memberObj: OrgMember = {
                id: typeof added.id === "string" && added.id ? added.id : `mem-${Date.now()}`,
                email: added.email,
                name: typeof added.name === "string" ? added.name : undefined,
                role: added.role === "admin" ? "admin" : "member",
                enabled: typeof added.enabled === "boolean" ? added.enabled : true,
                last_seen:
                  typeof added.last_seen === "number" || typeof added.last_seen === "string"
                    ? added.last_seen
                    : null,
              };
              const exists = next.members.some((m) => m.id === memberObj.id);
              const members = exists
                ? next.members.map((m) => (m.id === memberObj.id ? memberObj : m))
                : [...next.members, memberObj];
              return { ...next, members, seat_count: Math.max(next.seat_count, members.length) };
            }
            return next;
          });
          appendTerminal("cloud", `Added org member ${email} (${role})`);
        } catch (err) {
          setAdminError(err instanceof Error ? err.message : "Failed to add member");
        } finally {
          setAdminBusy(false);
        }
        return;
      }

      // Interactive Cloud Preview mode
      const created: OrgMember = {
        id: `mem-${Date.now()}`,
        email,
        role,
        enabled: true,
        last_seen: "Invited",
      };
      setOrgState((prev) => {
        const nextMembers = [...prev.members, created];
        return { ...prev, members: nextMembers, seat_count: nextMembers.length };
      });
      appendTerminal("cloud", `[preview org_update] Added ${email} (${role})`);
    },
    [appendTerminal, orgState, serverFetch, serverSession, syncLiveServerState]
  );

  const handleAdminToggleMember = useCallback(
    async (memberId: string, enabled: boolean) => {
      setAdminError(null);
      const target = orgState.members.find((m) => m.id === memberId);
      if (!target) return;
      const activeAdmins = orgState.members.filter((m) => m.role === "admin" && m.enabled).length;
      if (!enabled && target.role === "admin" && target.enabled && activeAdmins <= 1) {
        setAdminError("Cannot disable the last active admin.");
        return;
      }

      if (serverSession.mode === "live") {
        setAdminBusy(true);
        try {
          const data = await serverFetch(
            serverSession.serverUrl,
            serverSession.token,
            `/api/admin/members/${encodeURIComponent(memberId)}`,
            {
              method: "PATCH",
              body: JSON.stringify({ enabled }),
            }
          );
          setOrgState((prev) => {
            const next = normalizeOrgState(data, prev);
            if (!Array.isArray(data.members)) {
              return {
                ...next,
                members: next.members.map((m) =>
                  m.id === memberId ? { ...m, enabled } : m
                ),
              };
            }
            return next;
          });
          appendTerminal("cloud", `${enabled ? "Enabled" : "Disabled"} ${target.email}`);
        } catch (err) {
          setAdminError(err instanceof Error ? err.message : "Failed to update member");
        } finally {
          setAdminBusy(false);
        }
        return;
      }

      setOrgState((prev) => ({
        ...prev,
        members: prev.members.map((m) => (m.id === memberId ? { ...m, enabled } : m)),
      }));
      appendTerminal(
        "cloud",
        `[preview org_update] ${enabled ? "Enabled" : "Disabled"} ${target.email}`
      );
    },
    [appendTerminal, orgState.members, serverFetch, serverSession, syncLiveServerState]
  );

  const handleAdminChangeRole = useCallback(
    async (memberId: string, role: OrgRole) => {
      setAdminError(null);
      const target = orgState.members.find((m) => m.id === memberId);
      if (!target) return;
      const activeAdmins = orgState.members.filter((m) => m.role === "admin" && m.enabled).length;
      if (role !== "admin" && target.role === "admin" && target.enabled && activeAdmins <= 1) {
        setAdminError("Cannot demote the last active admin.");
        return;
      }

      if (serverSession.mode === "live") {
        setAdminBusy(true);
        try {
          const data = await serverFetch(
            serverSession.serverUrl,
            serverSession.token,
            `/api/admin/members/${encodeURIComponent(memberId)}`,
            {
              method: "PATCH",
              body: JSON.stringify({ role }),
            }
          );
          setOrgState((prev) => {
            const next = normalizeOrgState(data, prev);
            if (!Array.isArray(data.members)) {
              return {
                ...next,
                members: next.members.map((m) =>
                  m.id === memberId ? { ...m, role } : m
                ),
              };
            }
            return next;
          });
          appendTerminal("cloud", `Updated ${target.email} role to ${role}`);
        } catch (err) {
          setAdminError(err instanceof Error ? err.message : "Failed to update role");
        } finally {
          setAdminBusy(false);
        }
        return;
      }

      setOrgState((prev) => ({
        ...prev,
        members: prev.members.map((m) => (m.id === memberId ? { ...m, role } : m)),
      }));
      appendTerminal("cloud", `[preview org_update] ${target.email} is now ${role}`);
    },
    [appendTerminal, orgState.members, serverFetch, serverSession, syncLiveServerState]
  );

  const handleAdminRemoveMember = useCallback(
    async (memberId: string) => {
      setAdminError(null);
      const target = orgState.members.find((m) => m.id === memberId);
      if (!target) return;
      const activeAdmins = orgState.members.filter((m) => m.role === "admin" && m.enabled).length;
      if (target.role === "admin" && target.enabled && activeAdmins <= 1) {
        setAdminError("Cannot remove the last active admin.");
        return;
      }

      if (serverSession.mode === "live") {
        setAdminBusy(true);
        try {
          const data = await serverFetch(
            serverSession.serverUrl,
            serverSession.token,
            `/api/admin/members/${encodeURIComponent(memberId)}`,
            { method: "DELETE" }
          );
          setOrgState((prev) => {
            const next = normalizeOrgState(data, prev);
            if (!Array.isArray(data.members)) {
              const members = next.members.filter((m) => m.id !== memberId);
              return { ...next, members, seat_count: members.length };
            }
            return next;
          });
          appendTerminal("cloud", `Removed ${target.email}`);
        } catch (err) {
          setAdminError(err instanceof Error ? err.message : "Failed to remove member");
        } finally {
          setAdminBusy(false);
        }
        return;
      }

      setOrgState((prev) => {
        const nextMembers = prev.members.filter((m) => m.id !== memberId);
        return { ...prev, members: nextMembers, seat_count: nextMembers.length };
      });
      appendTerminal("cloud", `[preview org_update] Removed ${target.email}`);
    },
    [appendTerminal, orgState.members, serverFetch, serverSession, syncLiveServerState]
  );

  const handleAdminToggleFeature = useCallback(
    async (key: keyof OrgFeatures, enabled: boolean) => {
      setAdminError(null);
      const nextFeatures = { ...orgState.features, [key]: enabled };

      if (serverSession.mode === "live") {
        setAdminBusy(true);
        try {
          const data = await serverFetch(
            serverSession.serverUrl,
            serverSession.token,
            "/api/admin/settings",
            {
              method: "PATCH",
              body: JSON.stringify({ features: nextFeatures }),
            }
          );
          setOrgState((prev) =>
            data.org || data.features
              ? normalizeOrgState(data, prev)
              : { ...prev, features: nextFeatures }
          );
          appendTerminal("cloud", `Feature ${key} set to ${enabled ? "on" : "off"}`);
        } catch (err) {
          setAdminError(err instanceof Error ? err.message : "Failed to update feature");
        } finally {
          setAdminBusy(false);
        }
        return;
      }

      setOrgState((prev) => ({ ...prev, features: nextFeatures }));
      appendTerminal("cloud", `[preview org_update] ${key} = ${enabled}`);
    },
    [appendTerminal, orgState.features, serverFetch, serverSession]
  );

  const handleAdminToggleProvider = useCallback(
    async (key: keyof OrgProviderFlags, enabled: boolean) => {
      setAdminError(null);
      const nextProviders = { ...orgState.providers, [key]: enabled };

      if (serverSession.mode === "live") {
        setAdminBusy(true);
        try {
          const data = await serverFetch(
            serverSession.serverUrl,
            serverSession.token,
            "/api/admin/settings",
            {
              method: "PATCH",
              body: JSON.stringify({ providers: nextProviders }),
            }
          );
          setOrgState((prev) =>
            data.org || data.providers
              ? normalizeOrgState(data, prev)
              : { ...prev, providers: nextProviders }
          );
          appendTerminal("cloud", `Provider ${key} policy set to ${enabled ? "enabled" : "disabled"}`);
        } catch (err) {
          setAdminError(err instanceof Error ? err.message : "Failed to update provider policy");
        } finally {
          setAdminBusy(false);
        }
        return;
      }

      setOrgState((prev) => ({ ...prev, providers: nextProviders }));
      appendTerminal("cloud", `[preview org_update] provider.${key} = ${enabled}`);
    },
    [appendTerminal, orgState.providers, serverFetch, serverSession]
  );

  const handleAdminUpdateProviderKey = useCallback(
    async (key: keyof OrgProviderFlags, apiKey: string | null) => {
      setAdminError(null);
      const isConnecting = Boolean(apiKey && apiKey.trim());

      if (serverSession.mode === "live") {
        setAdminBusy(true);
        try {
          const data = await serverFetch(
            serverSession.serverUrl,
            serverSession.token,
            "/api/admin/settings",
            {
              method: "PATCH",
              body: JSON.stringify({
                provider_keys: { [key]: apiKey ?? "" },
              }),
            }
          );
          setOrgState((prev) =>
            data.org || data.providers_configured
              ? normalizeOrgState(data, prev)
              : {
                  ...prev,
                  providers_configured: {
                    ...prev.providers_configured,
                    [key]: isConnecting,
                  },
                }
          );
          appendTerminal(
            "cloud",
            `${isConnecting ? "Connected" : "Disconnected"} server key for ${key}`
          );
        } catch (err) {
          setAdminError(err instanceof Error ? err.message : "Failed to update API key");
        } finally {
          setAdminBusy(false);
        }
        return;
      }

      setOrgState((prev) => ({
        ...prev,
        providers_configured: {
          ...prev.providers_configured,
          [key]: isConnecting,
        },
        providers: isConnecting ? { ...prev.providers, [key]: true } : prev.providers,
      }));
      appendTerminal(
        "cloud",
        `[preview org_update] ${isConnecting ? "Connected" : "Disconnected"} ${key} key`
      );
    },
    [appendTerminal, serverFetch, serverSession]
  );

  const handleAdminUpdateOrgName = useCallback(
    async (name: string) => {
      setAdminError(null);
      if (serverSession.mode === "live") {
        setAdminBusy(true);
        try {
          const data = await serverFetch(
            serverSession.serverUrl,
            serverSession.token,
            "/api/admin/settings",
            {
              method: "PATCH",
              body: JSON.stringify({ name }),
            }
          );
          setOrgState((prev) =>
            data.org || data.name ? normalizeOrgState(data, prev) : { ...prev, name }
          );
          appendTerminal("cloud", `Renamed org to "${name}"`);
        } catch (err) {
          setAdminError(err instanceof Error ? err.message : "Failed to rename org");
        } finally {
          setAdminBusy(false);
        }
        return;
      }

      setOrgState((prev) => ({ ...prev, name }));
      appendTerminal("cloud", `[preview org_update] Org renamed to "${name}"`);
    },
    [appendTerminal, serverFetch, serverSession]
  );

  // Responsive sidebar initial collapse on narrow viewports
  useEffect(() => {
    if (typeof window === "undefined") return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    setSystemDark(mq.matches);
    const onTheme = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener("change", onTheme);

    if (window.innerWidth <= 960) {
      setSidebarCollapsed(true);
    }

    return () => mq.removeEventListener("change", onTheme);
  }, []);

  // Initialize Rust + Zig WASM modules on mount
  useEffect(() => {
    let alive = true;
    loadBetaWasmRuntime().then((status) => {
      if (!alive) return;
      setWasmStatus(status);
      appendTerminal(
        "wasm",
        `Loaded runtime · Zig WASM: ${status.zigLoaded ? "ready" : "fallback"} · Rust WASM: ${status.rustLoaded ? "ready" : "fallback"}`
      );
    });
    return () => {
      alive = false;
    };
  }, [appendTerminal]);

  // Close provider dropdown on outside click
  useEffect(() => {
    if (!providerMenuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (providerMenuRef.current && !providerMenuRef.current.contains(e.target as Node)) {
        setProviderMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [providerMenuOpen]);

  // Global keyboard shortcuts matching Vouy desktop app
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (!mod) return;
      if (e.key.toLowerCase() === "k") {
        e.preventDefault();
        setSidebarCollapsed(false);
        setActiveView({ kind: "chat" });
        setTimeout(() => searchInputRef.current?.focus(), 40);
      } else if (e.key.toLowerCase() === "n") {
        e.preventDefault();
        setActiveView({ kind: "chat" });
        setActiveTaskId(null);
        setTimeout(() => composerRef.current?.focus(), 40);
      } else if (e.key.toLowerCase() === "j") {
        e.preventDefault();
        setSandboxOpen((o) => !o);
      } else if (e.key === ",") {
        e.preventDefault();
        setActiveView({ kind: "settings", section: "appearance" });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const activeTask = useMemo(
    () => tasks.find((t) => t.id === activeTaskId) || null,
    [tasks, activeTaskId]
  );

  const activeFiles: WorkspaceFiles = activeTask ? activeTask.files : draftFiles;

  // Live Rust WASM audit + Zig WASM workspace telemetry
  const auditSummary = useMemo(
    () => auditWorkspaceWithRust(activeFiles),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [activeFiles, wasmStatus.rustLoaded]
  );

  const zigMetrics = useMemo(
    () => analyzeWorkspaceWithZig(activeFiles),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [activeFiles, wasmStatus.zigLoaded]
  );

  const promptTokens = useMemo(
    () => countTokensWithZig(draftInput),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [draftInput, wasmStatus.zigLoaded]
  );

  const theme = useMemo(
    () => resolveThemeColors(appearance, systemDark),
    [appearance, systemDark]
  );

  const activeProvider = useMemo(
    () => providers.find((p) => p.id === selectedProviderId) || providers[0],
    [providers, selectedProviderId]
  );

  const handleUpdateFile = useCallback(
    (name: WorkspaceFileName, next: string) => {
      if (activeTaskId) {
        setTasks((prev) =>
          prev.map((t) =>
            t.id === activeTaskId ? { ...t, files: { ...t.files, [name]: next } } : t
          )
        );
      } else {
        setDraftFiles((prev) => ({ ...prev, [name]: next }));
      }
    },
    [activeTaskId]
  );

  const handleSend = useCallback(
    async (overridePrompt?: string) => {
      const text = (overridePrompt ?? draftInput).trim();
      if (!text || isWorking) return;

      setDraftInput("");
      setActiveView({ kind: "chat" });
      setIsWorking(true);

      const userMsg: ChatMessage = {
        id: `u-${Date.now()}`,
        role: "user",
        content: text,
        timestamp: nowClock(),
        tokens: countTokensWithZig(text),
      };

      let targetTaskId = activeTaskId;
      let baseFiles = activeFiles;
      let history: { role: "user" | "assistant"; content: string }[] = [];

      if (!targetTaskId) {
        const newId = `task-${Date.now()}`;
        const title = text.length > 46 ? `${text.slice(0, 44)}...` : text;
        const created: CloudTask = {
          id: newId,
          projectId: activeProjectId,
          title,
          updatedAt: `Today, ${nowClock()}`,
          messages: [userMsg],
          files: { ...draftFiles },
        };
        setTasks((prev) => [created, ...prev]);
        setActiveTaskId(newId);
        targetTaskId = newId;
        baseFiles = created.files;
      } else {
        const existing = tasks.find((t) => t.id === targetTaskId);
        if (existing) {
          baseFiles = existing.files;
          history = existing.messages.map((m) => ({
            role: m.role,
            content: m.content,
          }));
        }
        setTasks((prev) =>
          prev.map((t) =>
            t.id === targetTaskId
              ? {
                  ...t,
                  updatedAt: `Today, ${nowClock()}`,
                  messages: [...t.messages, userMsg],
                }
              : t
          )
        );
      }

      appendTerminal("cloud", `Running task via ${activeProvider.label}: "${text.slice(0, 64)}"`);

      // Brief deliberate rhythm so the 4x4 kinetic dot-matrix loader renders smoothly
      const started = performance.now();
      const response = await runBetaChat({
        prompt: text,
        provider: activeProvider.id,
        model: activeProvider.defaultModel,
        apiKey: activeProvider.apiKey || undefined,
        files: baseFiles,
        history,
      });

      const elapsed = performance.now() - started;
      if (elapsed < 420) {
        await new Promise((r) => setTimeout(r, 420 - elapsed));
      }

      const nextFiles: WorkspaceFiles = {
        "index.html": response.files?.["index.html"] ?? baseFiles["index.html"],
        "styles.css": response.files?.["styles.css"] ?? baseFiles["styles.css"],
        "app.js": response.files?.["app.js"] ?? baseFiles["app.js"],
      };

      const nextAudit = auditWorkspaceWithRust(nextFiles);
      const nextZig = analyzeWorkspaceWithZig(nextFiles);
      const replyTokens = countTokensWithZig(response.reply) + (userMsg.tokens || 0);
      setSessionTokens((n) => n + replyTokens);

      const steps: ExecutionStep[] = response.steps && response.steps.length > 0
        ? response.steps
        : [
            {
              id: `st-1-${Date.now()}`,
              label: "Indexed prompt & workspace",
              detail: `${nextZig.tokens} tokens · ${nextZig.lines} lines (#${nextZig.hashHex})`,
              engine: "zig-wasm",
              status: "done",
            },
            {
              id: `st-2-${Date.now()}`,
              label: response.viaWorker
                ? `Completed via /api/beta/chat (${response.providerUsed})`
                : `Synthesized workspace in ${response.providerUsed}`,
              detail: "Updated index.html, styles.css, app.js in browser memory",
              engine: response.viaWorker ? "cloud-api" : "sandbox",
              status: "done",
            },
            {
              id: `st-3-${Date.now()}`,
              label: "Audited design tokens & contrast",
              detail: `Rust WASM quality score ${nextAudit.score}/100`,
              engine: "rust-wasm",
              status: "done",
            },
          ];

      const assistantMsg: ChatMessage = {
        id: `a-${Date.now()}`,
        role: "assistant",
        content: response.reply,
        timestamp: nowClock(),
        steps,
        tokens: replyTokens,
        auditScore: nextAudit.score,
        followups: response.followups,
        providerLabel: response.providerUsed,
      };

      setTasks((prev) =>
        prev.map((t) =>
          t.id === targetTaskId
            ? {
                ...t,
                updatedAt: `Today, ${nowClock()}`,
                files: nextFiles,
                messages: [...t.messages, assistantMsg],
              }
            : t
        )
      );

      setIsWorking(false);
      setSandboxOpen(true);
      setSandboxTab("preview");

      appendTerminal(
        "audit",
        `Workspace updated · Rust score ${nextAudit.score}/100 · Zig ${nextZig.tokens} tokens (#${nextZig.hashHex})`
      );
      setTimeout(() => {
        transcriptEndRef.current?.scrollIntoView({ behavior: "smooth" });
      }, 60);
    },
    [
      draftInput,
      isWorking,
      activeTaskId,
      activeFiles,
      activeProjectId,
      draftFiles,
      tasks,
      activeProvider,
      appendTerminal,
    ]
  );

  const handleTerminalCommand = useCallback(
    (cmd: string) => {
      appendTerminal("cmd", `$ ${cmd}`);
      const low = cmd.toLowerCase();
      if (low === "clear") {
        setTerminalEntries([]);
        return;
      }
      if (low === "help") {
        appendTerminal("cloud", "Commands: help, ls, audit, stats, clear");
        return;
      }
      if (low === "ls") {
        appendTerminal("cloud", "index.html  styles.css  app.js  (virtual cloud memory)");
        return;
      }
      if (low === "audit") {
        appendTerminal(
          "audit",
          `Rust WASM score: ${auditSummary.score}/100 (${auditSummary.issues.length} checks)`
        );
        return;
      }
      if (low === "stats") {
        appendTerminal(
          "wasm",
          `Zig WASM: ${zigMetrics.tokens} tokens · ${zigMetrics.lines} lines · ${zigMetrics.bytes} bytes · #${zigMetrics.hashHex}`
        );
        return;
      }
      appendTerminal("cloud", `Unknown command "${cmd}". Type "help" for virtual cloud commands.`);
    },
    [appendTerminal, auditSummary, zigMetrics]
  );

  const handleNewTask = (projectId?: string) => {
    if (projectId) setActiveProjectId(projectId);
    setActiveTaskId(null);
    setActiveView({ kind: "chat" });
    setTimeout(() => composerRef.current?.focus(), 40);
  };

  const handleOpenVirtualProject = (name: string) => {
    const existing = projects.find((p) => p.name === name);
    if (existing) {
      setActiveProjectId(existing.id);
      setActiveTaskId(null);
      setActiveView({ kind: "chat" });
      appendTerminal("cloud", `Opened cloud project "${name}"`);
      return;
    }
    const id = `proj-${Date.now()}`;
    setProjects((prev) => [{ id, name, slug: name }, ...prev]);
    setActiveProjectId(id);
    setActiveTaskId(null);
    setActiveView({ kind: "chat" });
    appendTerminal("cloud", `Opened cloud template project "${name}"`);
  };

  const handleCreateVirtualProject = (name: string) => {
    const slug = name.toLowerCase().replace(/[^a-z0-9-]+/g, "-").replace(/^-|-$/g, "") || "cloud-project";
    const id = `proj-${Date.now()}`;
    setProjects((prev) => [{ id, name: slug, slug }, ...prev]);
    setActiveProjectId(id);
    setActiveTaskId(null);
    setActiveView({ kind: "chat" });
    appendTerminal("cloud", `Created virtual cloud project "${slug}"`);
  };

  const handleConnectProvider = (id: ProviderId, apiKey: string) => {
    setProviders((prev) =>
      prev.map((p) => (p.id === id ? { ...p, connected: true, apiKey } : p))
    );
    setSelectedProviderId(id);
    appendTerminal("cloud", `Connected provider "${id}" (session key held in memory only)`);
  };

  const handleDisconnectProvider = (id: ProviderId) => {
    setProviders((prev) =>
      prev.map((p) => (p.id === id ? { ...p, connected: false, apiKey: "" } : p))
    );
    if (selectedProviderId === id) {
      setSelectedProviderId("cloud-sandbox");
    }
    appendTerminal("cloud", `Disconnected provider "${id}" and cleared session key`);
  };

  const isSidebarHidden = sidebarCollapsed && !mobileSidebarOpen;

  const renderComposer = () => (
    <div className="vouy-composer">
      <textarea
        ref={composerRef}
        className="vouy-composer-input"
        rows={activeTask ? 2 : 3}
        value={draftInput}
        onChange={(e) => setDraftInput(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            void handleSend();
          }
        }}
        placeholder="Describe what you want to build in the cloud sandbox..."
        aria-label="Message composer"
      />

      <div className="vouy-composer-bar">
        <div className="vouy-composer-left">
          <div style={{ position: "relative" }} ref={providerMenuRef}>
            <button
              type="button"
              className="vouy-pill-btn"
              style={{ height: 28, padding: "0 11px", fontSize: 12.5 }}
              onClick={() => setProviderMenuOpen((o) => !o)}
              aria-haspopup="listbox"
              aria-expanded={providerMenuOpen}
            >
              <span>{activeProvider.label.replace(" (Hosted)", "")}</span>
              <IconChevronDown size={12} />
            </button>

            {providerMenuOpen && (
              <div
                className="vouy-popover"
                style={{ bottom: 34, left: 0, width: 236 }}
                role="listbox"
              >
                {providers.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    role="option"
                    aria-selected={p.id === selectedProviderId}
                    className={`vouy-popover-item ${p.id === selectedProviderId ? "is-active" : ""}`}
                    onClick={() => {
                      if (!p.connected) {
                        setActiveView({ kind: "settings", section: "providers" });
                      } else {
                        setSelectedProviderId(p.id);
                      }
                      setProviderMenuOpen(false);
                    }}
                  >
                    <span style={{ flex: 1 }}>{p.label.replace(" (Hosted)", "")}</span>
                    <span style={{ fontSize: 11.5, color: "var(--vouy-muted)" }}>
                      {p.connected ? p.defaultModel.split("/").pop() : "Connect"}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>

        <div className="vouy-composer-right">
          {draftInput.trim().length > 0 && (
            <span
              style={{
                fontSize: 12,
                fontWeight: 500,
                color: "var(--vouy-faint)",
                fontVariantNumeric: "tabular-nums",
                paddingRight: 4,
              }}
            >
              {promptTokens} tokens
            </span>
          )}
          <button
            type="button"
            className={`vouy-send-btn ${draftInput.trim().length > 0 || isWorking ? "is-ready" : ""}`}
            onClick={() => {
              if (isWorking) {
                setIsWorking(false);
              } else {
                void handleSend();
              }
            }}
            aria-label={isWorking ? "Stop task" : "Send message"}
          >
            {isWorking ? (
              <span
                style={{
                  width: 10,
                  height: 10,
                  borderRadius: 2.5,
                  background: "currentColor",
                  display: "block",
                }}
              />
            ) : (
              <IconArrowUp size={15} />
            )}
          </button>
        </div>
      </div>
    </div>
  );

  const wasmBadgeText =
    wasmStatus.zigLoaded && wasmStatus.rustLoaded
      ? "Cloud Beta · Rust + Zig WASM"
      : wasmStatus.ready
        ? "Cloud Beta · Rust + Zig WASM"
        : "Cloud Beta · Loading WASM";

  const showHome = activeView.kind === "chat" && !activeTask;

  return (
    <div
      className="vouy-beta-root"
      data-theme={theme.isDark ? "dark" : "light"}
      data-rounded={appearance.roundedCanvas ? "true" : "false"}
      data-blur={appearance.seeThroughSidebar ? "true" : "false"}
      data-sidebar-collapsed={isSidebarHidden ? "true" : "false"}
      style={theme.vars as React.CSSProperties}
    >
      {mobileSidebarOpen && (
        <div
          className="vouy-mobile-scrim"
          onClick={() => setMobileSidebarOpen(false)}
          aria-hidden="true"
        />
      )}

      <BetaSidebar
        collapsed={isSidebarHidden}
        onToggleCollapse={() => {
          setSidebarCollapsed((c) => !c);
          setMobileSidebarOpen(false);
        }}
        activeView={activeView}
        onNavigate={setActiveView}
        projects={projects}
        tasks={tasks}
        activeTaskId={activeTaskId}
        searchQuery={searchQuery}
        onSearchChange={setSearchQuery}
        searchInputRef={searchInputRef}
        onNewTask={handleNewTask}
        onSelectTask={(taskId) => {
          setActiveTaskId(taskId);
          setActiveView({ kind: "chat" });
        }}
        onToggleProjectFold={(projId) =>
          setProjects((prev) =>
            prev.map((p) => (p.id === projId ? { ...p, collapsed: !p.collapsed } : p))
          )
        }
        onOpenVirtualProject={handleOpenVirtualProject}
        onCreateVirtualProject={handleCreateVirtualProject}
        onCloseMobileDrawer={() => setMobileSidebarOpen(false)}
        serverWsStatus={serverSession.wsStatus}
        orgSeatLabel={`${Math.max(orgState.members.length, orgState.seat_count)}/${orgState.max_seats || MAX_ORG_SEATS}`}
      />

      <div className="vouy-canvas-wrap">
        <main className="vouy-canvas">
          {appearance.bgImage && (
            <>
              <img
                src={appearance.bgImage}
                alt=""
                className="vouy-canvas-bg-img"
                aria-hidden="true"
              />
              <div className="vouy-canvas-bg-veil" aria-hidden="true" />
            </>
          )}

          {showHome && appearance.ditherBackdrop && (
            <DitherBackdrop isDark={theme.isDark} />
          )}

          <header className="vouy-topbar">
            <div className="vouy-topbar-left">
              {isSidebarHidden && (
                <button
                  type="button"
                  className="vouy-icon-btn"
                  onClick={() => {
                    if (typeof window !== "undefined" && window.innerWidth <= 960) {
                      setMobileSidebarOpen(true);
                    } else {
                      setSidebarCollapsed(false);
                    }
                  }}
                  aria-label="Open sidebar"
                  title="Open sidebar"
                >
                  <IconSidebar size={17} />
                </button>
              )}

              {activeView.kind === "chat" && activeTask && (
                <span
                  style={{
                    fontSize: 13,
                    fontWeight: 500,
                    color: "var(--vouy-soft)",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                    maxWidth: 280,
                  }}
                >
                  {activeTask.title}
                </span>
              )}
            </div>

            <div className="vouy-topbar-right">
              {serverSession.mode === "live" && (
                <button
                  type="button"
                  className="vouy-cloud-badge"
                  onClick={() => setActiveView({ kind: "admin" })}
                  style={{
                    color:
                      serverSession.wsStatus === "connected"
                        ? "var(--vouy-good)"
                        : "var(--vouy-muted)",
                  }}
                  title={`Connected to ${serverSession.serverUrl}`}
                >
                  {serverSession.wsStatus === "connected"
                    ? "WS Connected"
                    : serverSession.wsStatus === "reconnecting"
                      ? "Reconnecting"
                      : "Connecting"}
                </button>
              )}

              <button
                type="button"
                className="vouy-cloud-badge"
                onClick={() => {
                  setSandboxOpen(true);
                  setSandboxTab("audit");
                }}
                title={
                  wasmStatus.zigLoaded && wasmStatus.rustLoaded
                    ? "vouy-rust.wasm and vouy-zig.wasm active"
                    : "Cloud WebAssembly runtime status"
                }
              >
                <span>{wasmBadgeText}</span>
                {wasmStatus.zigLoaded && wasmStatus.rustLoaded && (
                  <span
                    className="vouy-cloud-badge-detail"
                    style={{ color: "var(--vouy-good)" }}
                  >
                    {" · Ready"}
                  </span>
                )}
              </button>

              <button
                type="button"
                className={`vouy-icon-btn ${sandboxOpen ? "is-active" : ""}`}
                onClick={() => setSandboxOpen((o) => !o)}
                aria-label="Toggle Cloud Sandbox pane"
                title="Toggle Cloud Sandbox pane (⌘J)"
              >
                <IconPanelRight size={17} />
              </button>
            </div>
          </header>

          <div className="vouy-stage">
            {activeView.kind === "chat" && !activeTask && (
              <div className="vouy-home-scroll">
                <div className="vouy-home-inner">
                  {/* Exact Section 7 requirement: "Let's build something" (not the logo) */}
                  <h1 className="vouy-home-title">Let&apos;s build something</h1>
                  {renderComposer()}

                  <div className="vouy-starter-list" aria-label="Starter prompts">
                    {STARTER_PROMPTS.map((item) => (
                      <button
                        key={item.title}
                        type="button"
                        className="vouy-starter-row"
                        onClick={() => void handleSend(item.prompt)}
                      >
                        <span>{item.title}</span>
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            )}

            {activeView.kind === "chat" && activeTask && (
              <>
                <div className="vouy-transcript">
                  <div className="vouy-transcript-inner">
                    {activeTask.messages.map((msg) =>
                      msg.role === "user" ? (
                        <div className="vouy-user-row" key={msg.id}>
                          <div className="vouy-user-bubble">{msg.content}</div>
                        </div>
                      ) : (
                        <div className="vouy-agent-row" key={msg.id}>
                          {msg.steps && msg.steps.length > 0 && (
                            <div className="vouy-step-rail">
                              <button
                                type="button"
                                className="vouy-step-trigger"
                                onClick={() =>
                                  setExpandedSteps((prev) => ({
                                    ...prev,
                                    [msg.id]: !prev[msg.id],
                                  }))
                                }
                                aria-expanded={Boolean(expandedSteps[msg.id])}
                              >
                                {expandedSteps[msg.id] ? (
                                  <IconChevronDown size={12} />
                                ) : (
                                  <IconChevronRight size={12} />
                                )}
                                <span>
                                  {msg.steps.length} cloud steps completed
                                </span>
                              </button>

                              {expandedSteps[msg.id] && (
                                <div className="vouy-step-list">
                                  {msg.steps.map((st) => (
                                    <div className="vouy-step-item" key={st.id}>
                                      <span style={{ color: "var(--vouy-text)", fontWeight: 500 }}>
                                        {st.label}
                                      </span>
                                      <span style={{ color: "var(--vouy-muted)" }}>
                                        {st.detail}
                                      </span>
                                    </div>
                                  ))}
                                </div>
                              )}
                            </div>
                          )}

                          <div className="vouy-agent-body">{msg.content}</div>

                          <div
                            style={{
                              display: "flex",
                              alignItems: "center",
                              flexWrap: "wrap",
                              gap: 8,
                            }}
                          >
                            <button
                              type="button"
                              className="vouy-pill-btn"
                              style={{ height: 28, fontSize: 12 }}
                              onClick={() => {
                                setSandboxOpen(true);
                                setSandboxTab("preview");
                              }}
                            >
                              Open preview
                            </button>

                            <button
                              type="button"
                              className="vouy-icon-btn"
                              style={{ width: 26, height: 26 }}
                              onClick={() => {
                                navigator.clipboard?.writeText(msg.content).catch(() => {});
                                setCopiedId(msg.id);
                                setTimeout(() => setCopiedId(null), 1500);
                              }}
                              aria-label="Copy reply"
                              title={copiedId === msg.id ? "Copied" : "Copy"}
                            >
                              <IconCopy size={13} />
                            </button>

                            {typeof msg.tokens === "number" && (
                              <span
                                style={{
                                  fontSize: 12,
                                  fontWeight: 500,
                                  color: "var(--vouy-muted)",
                                  fontVariantNumeric: "tabular-nums",
                                }}
                              >
                                {msg.tokens} tokens
                              </span>
                            )}

                            {typeof msg.auditScore === "number" && (
                              <span
                                style={{
                                  fontSize: 12,
                                  fontWeight: 500,
                                  color: "var(--vouy-good)",
                                  fontVariantNumeric: "tabular-nums",
                                }}
                              >
                                Quality {msg.auditScore}/100
                              </span>
                            )}
                          </div>

                          {msg.followups && msg.followups.length > 0 && (
                            <div
                              style={{
                                display: "flex",
                                flexWrap: "wrap",
                                gap: 6,
                                paddingTop: 4,
                              }}
                            >
                              {msg.followups.map((fu) => (
                                <button
                                  key={fu}
                                  type="button"
                                  className="vouy-pill-btn"
                                  style={{ height: 29, fontSize: 12.5 }}
                                  onClick={() => void handleSend(fu)}
                                >
                                  {fu}
                                </button>
                              ))}
                            </div>
                          )}
                        </div>
                      )
                    )}

                    {/* Exact 4x4 kinetic dot-matrix loader + shimmer — ZERO ticking seconds */}
                    {isWorking && <WorkingLoader label="Working" />}

                    <div ref={transcriptEndRef} />
                  </div>
                </div>

                <div className="vouy-chat-dock">
                  <div className="vouy-chat-dock-inner">{renderComposer()}</div>
                </div>
              </>
            )}

            {(activeView.kind === "usage" ||
              (activeView.kind === "settings" && activeView.section === "usage")) && (
              <UsageView tasks={tasks} sessionTokens={sessionTokens} />
            )}

            {activeView.kind === "tides" && (
              <TidesView
                tides={tides}
                onToggleTide={(id) =>
                  setTides((prev) =>
                    prev.map((t) => (t.id === id ? { ...t, enabled: !t.enabled } : t))
                  )
                }
                onAddTide={(name, prompt, scheduleLabel) =>
                  setTides((prev) => [
                    {
                      id: `tide-${Date.now()}`,
                      name,
                      prompt,
                      scheduleLabel,
                      nextRunLabel: "Scheduled · Cloud",
                      lastRunLabel: "Not run yet",
                      enabled: true,
                    },
                    ...prev,
                  ])
                }
              />
            )}

            {activeView.kind === "extensions" && (
              <ExtensionsView
                category={activeView.category}
                extensions={extensions}
                onToggleExtension={(id) =>
                  setExtensions((prev) =>
                    prev.map((e) =>
                      e.id === id ? { ...e, connected: !e.connected } : e
                    )
                  )
                }
              />
            )}

            {activeView.kind === "settings" && activeView.section === "appearance" && (
              <AppearanceView appearance={appearance} onChange={setAppearance} />
            )}

            {activeView.kind === "settings" && activeView.section === "providers" && (
              <ProvidersView
                providers={providers}
                selectedProvider={selectedProviderId}
                onSelectProvider={setSelectedProviderId}
                onConnectProvider={handleConnectProvider}
                onDisconnectProvider={handleDisconnectProvider}
              />
            )}

            {(activeView.kind === "admin" ||
              (activeView.kind === "settings" && activeView.section === "admin")) && (
              <BetaAdminView
                session={serverSession}
                org={orgState}
                busy={adminBusy}
                actionError={adminError}
                onClearError={() => setAdminError(null)}
                onConnectWithGoogle={handleConnectWithGoogle}
                onConnectWithToken={handleConnectWithToken}
                onDisconnectServer={handleDisconnectServer}
                onRefreshState={() =>
                  serverSession.mode === "live"
                    ? syncLiveServerState(serverSession.serverUrl, serverSession.token)
                    : Promise.resolve()
                }
                onAddMember={handleAdminAddMember}
                onToggleMemberEnabled={handleAdminToggleMember}
                onChangeMemberRole={handleAdminChangeRole}
                onRemoveMember={handleAdminRemoveMember}
                onToggleFeature={handleAdminToggleFeature}
                onToggleProviderPolicy={handleAdminToggleProvider}
                onUpdateProviderKey={handleAdminUpdateProviderKey}
                onUpdateOrgName={handleAdminUpdateOrgName}
              />
            )}

            {activeView.kind === "settings" && activeView.section === "about" && (
              <AboutView wasmStatus={wasmStatus} />
            )}
          </div>
        </main>
      </div>

      <BetaSandboxPane
        open={sandboxOpen}
        tab={sandboxTab}
        onTabChange={setSandboxTab}
        onClose={() => setSandboxOpen(false)}
        files={activeFiles}
        onFileChange={handleUpdateFile}
        audit={auditSummary}
        metrics={zigMetrics}
        wasmStatus={wasmStatus}
        terminalEntries={terminalEntries}
        onTerminalCommand={handleTerminalCommand}
        orgFeatures={orgState.features}
      />
    </div>
  );
}
