import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { onBeforeUnmount, onMounted, readonly, ref } from "vue";

/**
 * 统一封装桌面端（Tauri 2 窗口）与浏览器端（Fullscreen API）全屏状态切换。
 */
export function useReaderFullscreen() {
  const isFullscreen = ref(false);
  const supported = typeof document !== "undefined"
    && (isTauri() || Boolean(document.documentElement?.requestFullscreen));

  let unlistenResize: (() => void) | null = null;

  async function syncState() {
    try {
      if (isTauri()) {
        isFullscreen.value = await getCurrentWindow().isFullscreen();
      } else if (typeof document !== "undefined") {
        isFullscreen.value = Boolean(document.fullscreenElement);
      }
    } catch {
      // 权限或运行环境不支持时保持当前状态
    }
  }

  async function setFullscreen(next: boolean) {
    if (!supported) return;
    try {
      if (isTauri()) {
        const win = getCurrentWindow();
        await win.setFullscreen(next);
        isFullscreen.value = await win.isFullscreen();
      } else if (typeof document !== "undefined") {
        if (next && !document.fullscreenElement) {
          await document.documentElement.requestFullscreen();
        } else if (!next && document.fullscreenElement) {
          await document.exitFullscreen();
        }
        isFullscreen.value = Boolean(document.fullscreenElement);
      }
    } catch {
      await syncState();
    }
  }

  async function toggleFullscreen() {
    await setFullscreen(!isFullscreen.value);
  }

  function handleFullscreenChange() {
    if (!isTauri() && typeof document !== "undefined") {
      isFullscreen.value = Boolean(document.fullscreenElement);
    }
  }

  onMounted(async () => {
    await syncState();
    if (isTauri()) {
      try {
        unlistenResize = await getCurrentWindow().onResized(() => {
          void syncState();
        });
      } catch {
        // 忽略监听异常
      }
    } else if (typeof document !== "undefined") {
      document.addEventListener("fullscreenchange", handleFullscreenChange);
    }
  });

  onBeforeUnmount(() => {
    unlistenResize?.();
    if (!isTauri() && typeof document !== "undefined") {
      document.removeEventListener("fullscreenchange", handleFullscreenChange);
    }
  });

  return {
    isFullscreen: readonly(isFullscreen),
    supported,
    setFullscreen,
    toggleFullscreen,
  };
}
