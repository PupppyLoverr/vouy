"use client";

import React, { useEffect, useRef } from "react";

interface DitherBackdropProps {
  isDark: boolean;
}

/**
 * Subtle dithered halftone horizon behind the home composer.
 * Strictly OFF by default (only mounted when appearance.ditherBackdrop is true).
 */
export function DitherBackdrop({ isDark }: DitherBackdropProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const draw = () => {
      const rect = canvas.getBoundingClientRect();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.max(1, Math.floor(rect.width * dpr));
      canvas.height = Math.max(1, Math.floor(rect.height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, rect.width, rect.height);

      const step = 12;
      const ink = isDark ? "rgba(242, 242, 242, 0.14)" : "rgba(17, 17, 17, 0.12)";
      ctx.fillStyle = ink;

      for (let y = rect.height * 0.52; y < rect.height; y += step) {
        const t = (y - rect.height * 0.52) / Math.max(1, rect.height * 0.48);
        const radius = Math.max(0.6, t * 2.1);
        for (let x = 6; x < rect.width; x += step) {
          const wave = Math.sin(x * 0.015 + y * 0.02) * 0.5 + 0.5;
          if (wave < t * 0.92) {
            ctx.beginPath();
            ctx.arc(x, y, radius, 0, Math.PI * 2);
            ctx.fill();
          }
        }
      }
    };

    draw();
    window.addEventListener("resize", draw);
    return () => window.removeEventListener("resize", draw);
  }, [isDark]);

  return <canvas ref={canvasRef} className="vouy-dither-canvas" aria-hidden="true" />;
}
