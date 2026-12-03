import { check, type Update } from "@tauri-apps/plugin-updater";
import { ref } from "vue";

export type UpdatePhase =
  | "idle"
  | "checking"
  | "latest"
  | "available"
  | "downloading"
  | "installed"
  | "error";

/**
 * Manual update check backed by the Tauri updater plugin.
 *
 * The app never checks for updates on its own: a request is only made when the
 * user opens 帮助 → 检查更新, so there is no background network traffic. Update
 * artifacts are verified against the minisign public key in `tauri.conf.json`.
 */
export function useUpdater() {
  const open = ref(false);
  const phase = ref<UpdatePhase>("idle");
  const version = ref("");
  const notes = ref("");
  const error = ref("");
  const progress = ref(0);
  let pending: Update | null = null;
  let checking = false;

  function describeError(value: unknown): string {
    if (value instanceof Error) return value.message;
    return String(value ?? "未知错误");
  }

  async function checkForUpdates(): Promise<void> {
    if (checking) return;
    checking = true;
    open.value = true;
    phase.value = "checking";
    version.value = "";
    notes.value = "";
    error.value = "";
    progress.value = 0;
    pending = null;
    try {
      const update = await check();
      if (!update) {
        phase.value = "latest";
        return;
      }
      pending = update;
      version.value = update.version;
      notes.value = update.body?.trim() ?? "";
      phase.value = "available";
    } catch (reason) {
      error.value = describeError(reason);
      phase.value = "error";
    } finally {
      checking = false;
    }
  }

  async function install(): Promise<void> {
    if (!pending || phase.value === "downloading") return;
    phase.value = "downloading";
    error.value = "";
    progress.value = 0;
    let downloaded = 0;
    let total = 0;
    try {
      await pending.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0;
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          progress.value = total > 0 ? Math.min(1, downloaded / total) : 0;
        } else if (event.event === "Finished") {
          progress.value = 1;
        }
      });
      phase.value = "installed";
    } catch (reason) {
      error.value = describeError(reason);
      phase.value = "error";
    }
  }

  /** Closing is ignored while installing; a restart is left to the user. */
  function close(): void {
    if (phase.value === "downloading") return;
    open.value = false;
    if (phase.value === "installed") phase.value = "idle";
  }

  return {
    open,
    phase,
    version,
    notes,
    error,
    progress,
    checkForUpdates,
    install,
    close,
  };
}
