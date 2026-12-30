"use client";

import React, { useRef, useState, useEffect } from "react";
import type {
  ActiveView,
  CloudProject,
  CloudTask,
  ExtensionCategory,
  ServerWsStatus,
} from "./types";
import {
  IconArrowLeft,
  IconChevronDown,
  IconChevronRight,
  IconClose,
  IconCompose,
  IconExtensions,
  IconFolder,
  IconFolderAdd,
  IconInfo,
  IconPalette,
  IconPlus,
  IconProviders,
  IconSearch,
  IconServer,
  IconSettings,
  IconSidebar,
  IconTides,
  IconUsage,
} from "./BetaIcons";
import { searchWithZig } from "./wasm-bridge";

const OPEN_PROJECT_TEMPLATES = [
  { name: "commerce-grid", desc: "Edge-to-edge monochrome storefront" },
  { name: "audio-deck", desc: "Minimal browser synth & waveform studio" },
  { name: "notes-press", desc: "Editorial reader & typographic index" },
];

interface BetaSidebarProps {
  collapsed: boolean;
  onToggleCollapse: () => void;
  activeView: ActiveView;
  onNavigate: (view: ActiveView) => void;
  projects: CloudProject[];
  tasks: CloudTask[];
  activeTaskId: string | null;
  searchQuery: string;
  onSearchChange: (q: string) => void;
  searchInputRef: React.RefObject<HTMLInputElement | null>;
  onNewTask: (projectId?: string) => void;
  onSelectTask: (taskId: string) => void;
  onToggleProjectFold: (projectId: string) => void;
  onOpenVirtualProject: (name: string) => void;
  onCreateVirtualProject: (name: string) => void;
  onCloseMobileDrawer: () => void;
  serverWsStatus?: ServerWsStatus;
  orgSeatLabel?: string;
}

export function BetaSidebar({
  collapsed,
  onToggleCollapse,
  activeView,
  onNavigate,
  projects,
  tasks,
  activeTaskId,
  searchQuery,
  onSearchChange,
  searchInputRef,
  onNewTask,
  onSelectTask,
  onToggleProjectFold,
  onOpenVirtualProject,
  onCreateVirtualProject,
  onCloseMobileDrawer,
  serverWsStatus,
  orgSeatLabel,
}: BetaSidebarProps) {
  const [projectsHidden, setProjectsHidden] = useState(false);
  const [projectMenuOpen, setProjectMenuOpen] = useState(false);
  const [projectActionMode, setProjectActionMode] = useState<"none" | "open" | "new">("none");
  const [newProjectName, setNewProjectName] = useState("");
  const [settingsFilter, setSettingsFilter] = useState("");
  const menuRef = useRef<HTMLDivElement | null>(null);

  const inSettingsNav =
    activeView.kind === "settings" || activeView.kind === "extensions";

  useEffect(() => {
    if (!projectMenuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setProjectMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [projectMenuOpen]);

  const handleCreateSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const clean = newProjectName.trim();
    if (!clean) return;
    onCreateVirtualProject(clean);
    setNewProjectName("");
    setProjectActionMode("none");
    setProjectMenuOpen(false);
  };

  const matchSettings = (label: string) =>
    !settingsFilter.trim() ||
    searchWithZig(label, settingsFilter);

  const go = (view: ActiveView) => {
    onNavigate(view);
    onCloseMobileDrawer();
  };

  return (
    <aside
      className={`vouy-sidebar ${collapsed ? "is-collapsed" : ""}`}
      aria-label="Sidebar navigation"
    >
      <div className="vouy-sidebar-head">
        <button
          type="button"
          className="vouy-wordmark-btn"
          onClick={() => {
            onNewTask();
            onCloseMobileDrawer();
          }}
        >
          <span>Vouy</span>
        </button>
        <button
          type="button"
          className="vouy-icon-btn"
          onClick={onToggleCollapse}
          aria-label="Toggle sidebar"
          title="Toggle sidebar"
        >
          <IconSidebar size={17} />
        </button>
      </div>

      {inSettingsNav ? (
        <div className="vouy-sidebar-body" style={{ padding: "0 8px 12px" }}>
          <button
            type="button"
            className="vouy-nav-row"
            style={{ marginBottom: 8 }}
            onClick={() => go({ kind: "chat" })}
          >
            <IconArrowLeft size={14} />
            <span className="vouy-nav-row-label">Back to app</span>
          </button>

          <div className="vouy-search-pill" style={{ marginBottom: 12 }}>
            <IconSearch size={13} />
            <input
              type="text"
              value={settingsFilter}
              onChange={(e) => setSettingsFilter(e.target.value)}
              placeholder="Search settings..."
              aria-label="Search settings"
            />
            {settingsFilter && (
              <button
                type="button"
                className="vouy-icon-btn"
                style={{ width: 20, height: 20 }}
                onClick={() => setSettingsFilter("")}
                aria-label="Clear search"
              >
                <IconClose size={11} />
              </button>
            )}
          </div>

          <div className="vouy-projects-scroll" style={{ padding: 0 }}>
            {matchSettings("Appearance") && (
              <>
                <div
                  style={{
                    padding: "8px 10px 4px",
                    fontSize: 11.5,
                    fontWeight: 500,
                    color: "var(--vouy-faint)",
                  }}
                >
                  Preferences
                </div>
                <button
                  type="button"
                  className={`vouy-nav-row ${
                    activeView.kind === "settings" && activeView.section === "appearance"
                      ? "is-active"
                      : ""
                  }`}
                  onClick={() => go({ kind: "settings", section: "appearance" })}
                >
                  <IconPalette size={16} />
                  <span className="vouy-nav-row-label">Appearance</span>
                </button>
              </>
            )}

            {(matchSettings("Providers") || matchSettings("Usage")) && (
              <>
                <div
                  style={{
                    padding: "14px 10px 4px",
                    fontSize: 11.5,
                    fontWeight: 500,
                    color: "var(--vouy-faint)",
                  }}
                >
                  Intelligence
                </div>
                {matchSettings("Providers") && (
                  <button
                    type="button"
                    className={`vouy-nav-row ${
                      activeView.kind === "settings" && activeView.section === "providers"
                        ? "is-active"
                        : ""
                    }`}
                    onClick={() => go({ kind: "settings", section: "providers" })}
                  >
                    <IconProviders size={16} />
                    <span className="vouy-nav-row-label">Providers</span>
                  </button>
                )}
                {matchSettings("Usage") && (
                  <button
                    type="button"
                    className={`vouy-nav-row ${
                      activeView.kind === "settings" && activeView.section === "usage"
                        ? "is-active"
                        : ""
                    }`}
                    onClick={() => go({ kind: "settings", section: "usage" })}
                  >
                    <IconUsage size={16} />
                    <span className="vouy-nav-row-label">Usage</span>
                  </button>
                )}
              </>
            )}

            {(
              [
                ["connectors", "Connectors"],
                ["mcp", "MCP servers"],
                ["skills", "Skills"],
                ["plugins", "Plugins"],
              ] as [ExtensionCategory, string][]
            ).some(([, label]) => matchSettings(label)) && (
              <>
                <div
                  style={{
                    padding: "14px 10px 4px",
                    fontSize: 11.5,
                    fontWeight: 500,
                    color: "var(--vouy-faint)",
                  }}
                >
                  Extensions
                </div>
                {(
                  [
                    ["connectors", "Connectors"],
                    ["mcp", "MCP servers"],
                    ["skills", "Skills"],
                    ["plugins", "Plugins"],
                  ] as [ExtensionCategory, string][]
                ).map(
                  ([category, label]) =>
                    matchSettings(label) && (
                      <button
                        key={category}
                        type="button"
                        className={`vouy-nav-row ${
                          activeView.kind === "extensions" &&
                          activeView.category === category
                            ? "is-active"
                            : ""
                        }`}
                        onClick={() => go({ kind: "extensions", category })}
                      >
                        <IconExtensions size={15} />
                        <span className="vouy-nav-row-label">{label}</span>
                      </button>
                    )
                )}
              </>
            )}

            {(matchSettings("Server & Org") || matchSettings("Admin")) && (
              <>
                <div
                  style={{
                    padding: "14px 10px 4px",
                    fontSize: 11.5,
                    fontWeight: 500,
                    color: "var(--vouy-faint)",
                  }}
                >
                  Organization
                </div>
                <button
                  type="button"
                  className={`vouy-nav-row ${
                    activeView.kind === "settings" && activeView.section === "admin"
                      ? "is-active"
                      : ""
                  }`}
                  onClick={() => go({ kind: "settings", section: "admin" })}
                >
                  <IconServer size={16} />
                  <span className="vouy-nav-row-label">Server &amp; Org</span>
                  {orgSeatLabel && (
                    <span
                      style={{
                        fontSize: 11,
                        fontWeight: 500,
                        color: "var(--vouy-faint)",
                        fontVariantNumeric: "tabular-nums",
                      }}
                    >
                      {orgSeatLabel}
                    </span>
                  )}
                </button>
              </>
            )}

            {matchSettings("About") && (
              <div style={{ paddingTop: 12 }}>
                <button
                  type="button"
                  className={`vouy-nav-row ${
                    activeView.kind === "settings" && activeView.section === "about"
                      ? "is-active"
                      : ""
                  }`}
                  onClick={() => go({ kind: "settings", section: "about" })}
                >
                  <IconInfo size={16} />
                  <span className="vouy-nav-row-label">About</span>
                </button>
              </div>
            )}
          </div>
        </div>
      ) : (
        <div className="vouy-sidebar-body">
          <div className="vouy-nav-group">
            <button
              type="button"
              className={`vouy-nav-row ${
                activeView.kind === "chat" && activeTaskId === null ? "is-active" : ""
              }`}
              onClick={() => {
                onNewTask();
                onCloseMobileDrawer();
              }}
            >
              <IconCompose size={16} />
              <span className="vouy-nav-row-label">New task</span>
              <span className="vouy-nav-kbd">⌘N</span>
            </button>

            <div className="vouy-search-pill" style={{ margin: "4px 0 4px" }}>
              <IconSearch size={14} />
              <input
                ref={searchInputRef}
                type="text"
                value={searchQuery}
                onChange={(e) => onSearchChange(e.target.value)}
                placeholder="Search tasks"
                aria-label="Search tasks"
              />
              {searchQuery && (
                <button
                  type="button"
                  className="vouy-icon-btn"
                  style={{ width: 20, height: 20 }}
                  onClick={() => onSearchChange("")}
                  aria-label="Clear task search"
                >
                  <IconClose size={11} />
                </button>
              )}
            </div>

            <button
              type="button"
              className={`vouy-nav-row ${activeView.kind === "tides" ? "is-active" : ""}`}
              onClick={() => go({ kind: "tides" })}
            >
              <IconTides size={16} />
              <span className="vouy-nav-row-label">Tides</span>
            </button>

            <button
              type="button"
              className={`vouy-nav-row ${activeView.kind === "usage" ? "is-active" : ""}`}
              onClick={() => go({ kind: "usage" })}
            >
              <IconUsage size={16} />
              <span className="vouy-nav-row-label">Usage</span>
            </button>

            <button
              type="button"
              className="vouy-nav-row"
              onClick={() => go({ kind: "extensions", category: "connectors" })}
            >
              <IconExtensions size={16} />
              <span className="vouy-nav-row-label">Extensions</span>
            </button>

            <button
              type="button"
              className={`vouy-nav-row ${activeView.kind === "admin" ? "is-active" : ""}`}
              onClick={() => go({ kind: "admin" })}
            >
              <IconServer size={16} />
              <span className="vouy-nav-row-label">Server &amp; Org</span>
              {serverWsStatus === "connected" ? (
                <span
                  style={{
                    fontSize: 11,
                    fontWeight: 500,
                    color: "var(--vouy-good)",
                  }}
                >
                  Live
                </span>
              ) : (
                orgSeatLabel && (
                  <span
                    style={{
                      fontSize: 11,
                      fontWeight: 500,
                      color: "var(--vouy-faint)",
                      fontVariantNumeric: "tabular-nums",
                    }}
                  >
                    {orgSeatLabel}
                  </span>
                )
              )}
            </button>
          </div>

          {/* Projects Header — chevron appears ONLY on hover */}
          <div className="vouy-projects-bar" ref={menuRef}>
            <button
              type="button"
              className="vouy-projects-toggle"
              onClick={() => setProjectsHidden((h) => !h)}
              aria-expanded={!projectsHidden}
            >
              <span>Projects</span>
              <span className="vouy-projects-chevron">
                {projectsHidden ? (
                  <IconChevronRight size={11} />
                ) : (
                  <IconChevronDown size={11} />
                )}
              </span>
            </button>

            <div style={{ position: "relative" }}>
              <button
                type="button"
                className="vouy-icon-btn"
                style={{ width: 24, height: 24, borderRadius: 7 }}
                onClick={() => {
                  setProjectMenuOpen((o) => !o);
                  setProjectActionMode("none");
                }}
                aria-label="Project options"
                title="Open or create cloud project"
              >
                <IconFolderAdd size={15} />
              </button>

              {projectMenuOpen && (
                <div
                  className="vouy-popover"
                  style={{ top: 28, right: 0, width: 212 }}
                  role="menu"
                >
                  {/* Exact terminology order: "Open project" BEFORE "New project" */}
                  <button
                    type="button"
                    className="vouy-popover-item"
                    role="menuitem"
                    onClick={() => setProjectActionMode("open")}
                  >
                    <IconFolder size={15} open />
                    <span>Open project</span>
                  </button>
                  <button
                    type="button"
                    className="vouy-popover-item"
                    role="menuitem"
                    onClick={() => setProjectActionMode("new")}
                  >
                    <IconFolderAdd size={15} />
                    <span>New project</span>
                  </button>

                  {projectActionMode === "open" && (
                    <div
                      style={{
                        marginTop: 4,
                        paddingTop: 4,
                        borderTop: "1px solid var(--vouy-line-strong)",
                        display: "flex",
                        flexDirection: "column",
                        gap: 2,
                      }}
                    >
                      {OPEN_PROJECT_TEMPLATES.map((tpl) => (
                        <button
                          key={tpl.name}
                          type="button"
                          className="vouy-popover-item"
                          style={{ height: "auto", padding: "6px 8px", flexDirection: "column", alignItems: "flex-start", gap: 1 }}
                          onClick={() => {
                            onOpenVirtualProject(tpl.name);
                            setProjectMenuOpen(false);
                            setProjectActionMode("none");
                          }}
                        >
                          <span style={{ fontSize: 12.5, color: "var(--vouy-text)" }}>{tpl.name}</span>
                          <span style={{ fontSize: 11, color: "var(--vouy-muted)", fontWeight: 400 }}>{tpl.desc}</span>
                        </button>
                      ))}
                    </div>
                  )}

                  {projectActionMode === "new" && (
                    <form
                      onSubmit={handleCreateSubmit}
                      style={{
                        marginTop: 6,
                        padding: "4px 4px 2px",
                        display: "flex",
                        flexDirection: "column",
                        gap: 6,
                      }}
                    >
                      <div className="vouy-search-pill" style={{ height: 30, padding: "0 10px" }}>
                        <input
                          type="text"
                          autoFocus
                          value={newProjectName}
                          onChange={(e) => setNewProjectName(e.target.value)}
                          placeholder="Cloud project name"
                          aria-label="New cloud project name"
                        />
                      </div>
                      <button type="submit" className="vouy-pill-btn is-primary" style={{ height: 28 }}>
                        Create
                      </button>
                    </form>
                  )}
                </div>
              )}
            </div>
          </div>

          {/* Projects & Tasks List */}
          <div className="vouy-projects-scroll">
            {!projectsHidden &&
              projects.map((proj) => {
                const projTasks = tasks.filter((t) => {
                  if (t.projectId !== proj.id) return false;
                  if (!searchQuery.trim()) return true;
                  const blob = `${t.title} ${proj.name} ${t.messages.map((m) => m.content).join(" ")}`;
                  return searchWithZig(blob, searchQuery);
                });
                if (searchQuery.trim() && projTasks.length === 0) return null;
                const isOpen = Boolean(searchQuery.trim()) || !proj.collapsed;
                return (
                  <div key={proj.id}>
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: 2,
                      }}
                    >
                      <button
                        type="button"
                        className="vouy-project-row"
                        style={{ flex: 1 }}
                        onClick={() => onToggleProjectFold(proj.id)}
                      >
                        <IconFolder size={15} open={isOpen} />
                        <span className="vouy-nav-row-label">{proj.name}</span>
                      </button>
                      <button
                        type="button"
                        className="vouy-icon-btn"
                        style={{ width: 22, height: 22, borderRadius: 7 }}
                        onClick={() => {
                          onNewTask(proj.id);
                          onCloseMobileDrawer();
                        }}
                        aria-label={`New task in ${proj.name}`}
                        title={`New task in ${proj.name}`}
                      >
                        <IconPlus size={13} />
                      </button>
                    </div>
                    {isOpen &&
                      projTasks.map((task) => {
                        const isSelected =
                          activeView.kind === "chat" && activeTaskId === task.id;
                        return (
                          <button
                            key={task.id}
                            type="button"
                            className={`vouy-task-row ${isSelected ? "is-active" : ""}`}
                            onClick={() => {
                              onSelectTask(task.id);
                              onCloseMobileDrawer();
                            }}
                            title={task.title}
                          >
                            <span className="vouy-nav-row-label">{task.title}</span>
                          </button>
                        );
                      })}
                  </div>
                );
              })}
          </div>

          <div className="vouy-sidebar-foot">
            <button
              type="button"
              className="vouy-nav-row"
              onClick={() => go({ kind: "settings", section: "appearance" })}
            >
              <IconSettings size={16} />
              <span className="vouy-nav-row-label">Settings</span>
              <span className="vouy-nav-kbd">⌘,</span>
            </button>
          </div>
        </div>
      )}
    </aside>
  );
}
