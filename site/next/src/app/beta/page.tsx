import type { Metadata } from "next";
import { BetaApp } from "@/components/beta/BetaApp";

export const metadata: Metadata = {
  title: "Vouy Cloud Beta | Hosted Web Workspace",
  description:
    "Hosted cloud beta of the Vouy workspace powered by Rust and Zig WebAssembly with live sandbox preview.",
};

export default function BetaPage() {
  return <BetaApp />;
}
