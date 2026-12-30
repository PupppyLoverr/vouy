"use client";

import React from "react";

interface IconProps {
  size?: number;
  className?: string;
}

const baseProps = (size = 16) => ({
  width: size,
  height: size,
  viewBox: "0 0 20 20",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.6,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
  "aria-hidden": true,
});

export function IconCompose({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M13.5 3.5l3 3-8.5 8.5H5v-3l8.5-8.5z" />
      <path d="M4 16.5h12" />
    </svg>
  );
}

export function IconSearch({ size = 15, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <circle cx="9" cy="9" r="5.5" />
      <path d="M13.2 13.2L16.5 16.5" />
    </svg>
  );
}

export function IconFolder({ size = 16, open = false, className }: IconProps & { open?: boolean }) {
  return open ? (
    <svg {...baseProps(size)} className={className}>
      <path d="M2.5 6.5A1.5 1.5 0 0 1 4 5h3.5l1.5 1.8H16A1.5 1.5 0 0 1 17.5 8.3v.7H5.2L3.5 15h11.8l1.7-6" />
      <path d="M2.5 6.5V15h12.8" />
    </svg>
  ) : (
    <svg {...baseProps(size)} className={className}>
      <path d="M2.5 5.5A1.5 1.5 0 0 1 4 4h3.5l1.6 2H16a1.5 1.5 0 0 1 1.5 1.5v7A1.5 1.5 0 0 1 16 16H4a1.5 1.5 0 0 1-1.5-1.5v-9z" />
    </svg>
  );
}

export function IconFolderAdd({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M2.5 5.5A1.5 1.5 0 0 1 4 4h3.5l1.6 2H16a1.5 1.5 0 0 1 1.5 1.5v7A1.5 1.5 0 0 1 16 16H4a1.5 1.5 0 0 1-1.5-1.5v-9z" />
      <path d="M10 8.5v4M8 10.5h4" />
    </svg>
  );
}

export function IconChevronDown({ size = 12, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M5.5 7.75L10 12.25l4.5-4.5" />
    </svg>
  );
}

export function IconChevronRight({ size = 12, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M7.75 5.5L12.25 10l-4.5 4.5" />
    </svg>
  );
}

export function IconSidebar({ size = 17, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <rect x="2.5" y="3.5" width="15" height="13" rx="2.5" />
      <path d="M7.5 3.5v13" />
    </svg>
  );
}

export function IconPanelRight({ size = 17, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <rect x="2.5" y="3.5" width="15" height="13" rx="2.5" />
      <path d="M12.5 3.5v13" />
    </svg>
  );
}

export function IconArrowLeft({ size = 15, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M15.5 10h-11" />
      <path d="M8.5 6l-4 4 4 4" />
    </svg>
  );
}

export function IconArrowUp({ size = 15, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M10 15.5v-11" />
      <path d="M6 8.5l4-4 4 4" />
    </svg>
  );
}

export function IconClose({ size = 14, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M5.5 5.5l9 9M14.5 5.5l-9 9" />
    </svg>
  );
}

export function IconPlus({ size = 15, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M10 4.5v11M4.5 10h11" />
    </svg>
  );
}

export function IconUsage({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M4.5 15.5v-4.5M10 15.5V6.5M15.5 15.5v-7.5" />
    </svg>
  );
}

export function IconExtensions({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <rect x="3.5" y="3.5" width="5.5" height="5.5" rx="1.4" />
      <rect x="11" y="3.5" width="5.5" height="5.5" rx="1.4" />
      <rect x="3.5" y="11" width="5.5" height="5.5" rx="1.4" />
      <rect x="11" y="11" width="5.5" height="5.5" rx="1.4" />
    </svg>
  );
}

export function IconTides({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <circle cx="10" cy="10" r="6.5" />
      <path d="M10 6.5V10l2.5 1.8" />
    </svg>
  );
}

export function IconSettings({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M3.5 6.5h13M3.5 13.5h13" />
      <circle cx="7.5" cy="6.5" r="2" fill="var(--vouy-sidebar)" />
      <circle cx="12.5" cy="13.5" r="2" fill="var(--vouy-sidebar)" />
    </svg>
  );
}

export function IconPalette({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <circle cx="10" cy="10" r="6.5" />
      <path d="M10 3.5v13" />
      <path d="M10 6.5h5.5M10 10h6.3M10 13.5h5.5" />
    </svg>
  );
}

export function IconProviders({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <circle cx="7" cy="10" r="3" />
      <path d="M10 10h6.5M14.5 10v2.5" />
    </svg>
  );
}

export function IconInfo({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <circle cx="10" cy="10" r="6.5" />
      <path d="M10 9v4.2M10 6.8h.01" />
    </svg>
  );
}

export function IconCheck({ size = 14, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M4.5 10.5l3.5 3.5 7.5-8" />
    </svg>
  );
}

export function IconCode({ size = 15, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M7 6L3.5 10 7 14M13 6l3.5 4-3.5 4M11 4.5l-2 11" />
    </svg>
  );
}

export function IconGlobe({ size = 15, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <circle cx="10" cy="10" r="6.5" />
      <path d="M3.8 10h12.4M10 3.5c2 2 2.8 4.2 2.8 6.5S12 14.5 10 16.5M10 3.5C8 5.5 7.2 7.7 7.2 10s.8 4.5 2.8 6.5" />
    </svg>
  );
}

export function IconTerminal({ size = 15, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M4.5 6.5L8 10l-3.5 3.5M10 13.5h5.5" />
    </svg>
  );
}

export function IconRefresh({ size = 14, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <path d="M15.5 10a5.5 5.5 0 1 1-1.3-3.6" />
      <path d="M15.5 4.5v3h-3" />
    </svg>
  );
}

export function IconCopy({ size = 14, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <rect x="7" y="7" width="9" height="9" rx="2" />
      <path d="M13 7V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h2" />
    </svg>
  );
}

export function IconServer({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <rect x="3.5" y="4" width="13" height="5" rx="1.6" />
      <rect x="3.5" y="11" width="13" height="5" rx="1.6" />
      <path d="M6.5 6.5h.01M6.5 13.5h.01" />
    </svg>
  );
}

export function IconUsers({ size = 16, className }: IconProps) {
  return (
    <svg {...baseProps(size)} className={className}>
      <circle cx="8" cy="7.2" r="2.7" />
      <path d="M3.5 15.8c.5-2.3 2.2-3.6 4.5-3.6s4 1.3 4.5 3.6" />
      <circle cx="14.2" cy="8" r="2" />
      <path d="M14.5 12.2c1.4.2 2.4 1.1 2.8 2.8" />
    </svg>
  );
}

/**
 * Exact 4x4 kinetic dot-matrix loader + theme-aware shimmer
 * Matches app/src/ui/mod.rs::working_indicator — NO ticking seconds counter.
 */
export function WorkingLoader({ label = "Working" }: { label?: string }) {
  const dots = [];
  for (let r = 0; r < 4; r++) {
    for (let c = 0; c < 4; c++) {
      const delayMs = -Math.round((r + c) * 0.16 * 1150);
      dots.push(
        <span
          key={`${r}-${c}`}
          className="vouy-dot-cell"
          style={{ animationDelay: `${delayMs}ms` }}
        />
      );
    }
  }
  return (
    <div className="vouy-working-row" role="status" aria-live="polite">
      <span className="vouy-dot-matrix" aria-hidden="true">
        {dots}
      </span>
      <span className="vouy-working-shimmer">{label}</span>
    </div>
  );
}
