import { isTauri } from "@tauri-apps/api/core";
import {
  readText as nativeReadText,
  writeHtml as nativeWriteHtml,
  writeText as nativeWriteText,
} from "@tauri-apps/plugin-clipboard-manager";

/**
 * WKWebView 里 navigator.clipboard 对非用户手势的写入经常直接拒绝，
 * 对象菜单取完 DDL 再复制时 await 之后手势已经失效，
 * 所以桌面端优先走 Tauri 原生剪贴板（NSPasteboard），浏览器环境再降级。
 */
function execCommandCopy(text: string): boolean {
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.top = "-1000px";
  area.style.left = "-1000px";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  area.setSelectionRange(0, text.length);
  let copied = false;
  try {
    copied = document.execCommand("copy");
  } catch {
    copied = false;
  } finally {
    area.remove();
  }
  return copied;
}

export async function writeClipboard(text: string): Promise<void> {
  if (isTauri()) {
    try {
      await nativeWriteText(text);
      return;
    } catch {
      // 插件不可用时继续尝试 Web API
    }
  }

  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // 继续降级到 execCommand
    }
  }

  if (!execCommandCopy(text)) {
    throw new Error("当前环境不允许写入剪贴板");
  }
}

/// Writes a rich HTML table plus a plain-text fallback. Some targets (Excel,
/// Numbers, rich editors) use text/html; others read the fallback source.
export async function writeClipboardHtml(
  html: string,
  text: string,
): Promise<void> {
  if (isTauri()) {
    try {
      await nativeWriteHtml(html, text);
      return;
    } catch {
      // Fall through to plain text when the native HTML write is unavailable.
    }
  }
  if (navigator.clipboard?.write) {
    try {
      await navigator.clipboard.write([
        new ClipboardItem({
          "text/html": new Blob([html], { type: "text/html" }),
          "text/plain": new Blob([text], { type: "text/plain" }),
        }),
      ]);
      return;
    } catch {
      // Fall through to the plain-text helper.
    }
  }
  await writeClipboard(text);
}

let clearTimer: number | undefined;

/**
 * 含密码的剪贴板内容只保留一段时间：到时若剪贴板仍是这段文本就清空；
 * 用户期间复制了别的内容时不覆盖。
 */
export function scheduleClipboardClear(text: string, seconds = 60): void {
  if (!text) return;
  if (clearTimer !== undefined) window.clearTimeout(clearTimer);
  clearTimer = window.setTimeout(() => {
    clearTimer = undefined;
    void (async () => {
      try {
        if (await readClipboard() === text) {
          await writeClipboard("");
        }
      } catch {
        // 读取失败时无法确认剪贴板是否已被替换。含密码文本不能无限期留在
        // 剪贴板里，因此宁可清空；清空也失败时只能放弃。
        try {
          await writeClipboard("");
        } catch {
          // 清空失败，忽略以免影响用户操作。
        }
      }
    })();
  }, Math.max(1, seconds) * 1000);
}

export async function readClipboard(): Promise<string> {
  if (isTauri()) {
    try {
      return await nativeReadText();
    } catch {
      // 插件不可用时继续尝试 Web API
    }
  }

  if (navigator.clipboard?.readText) {
    return navigator.clipboard.readText();
  }

  throw new Error("当前环境不允许读取剪贴板");
}