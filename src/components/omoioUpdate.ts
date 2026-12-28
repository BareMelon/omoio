// This fork has no signing key or update feed. Never install upstream releases
// over it: they would replace this fork. Emulator updates still work.
import { openUrl } from "@tauri-apps/plugin-opener";
import { platform } from "../platform";
export function missedUpdate(): string | null { return null; }
export function readyUpdate(): { version: string } | null { return null; }
export function onUpdateChange(_listener: () => void): () => void { return () => {}; }
export async function restartToUpdate(): Promise<string | null> { return null; }
export function startUpdateChecks(): void {}

export const builds = platform.os === "linux"
  ? "https://github.com/BareMelon/omoio/actions/workflows/linux.yml"
  : platform.os === "macos"
    ? "https://github.com/BareMelon/omoio/actions/workflows/macos.yml"
    : "https://github.com/BareMelon/omoio/actions";

export function updateControls(): HTMLElement[] {
  const link = document.createElement("a");
  link.href = builds;
  link.className = "small-btn";
  link.target = "_blank";
  link.rel = "noopener noreferrer";
  link.textContent = "Download fork builds";
  link.onclick = (event) => {
    event.preventDefault();
    void openUrl(link.href);
  };
  return [link];
}
