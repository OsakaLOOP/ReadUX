import { onBeforeUnmount, ref, watch, type Ref } from "vue";

export interface UseImmersiveChromeOptions {
  /** 是否处于覆盖隐藏模式（沉浸模式或全屏模式） */
  overlayMode: Ref<boolean>;
  /** 存在打开的浮层或滑块拖动时锁定控制栏，禁止自动收起 */
  pinned: Ref<boolean>;
  showDelayMs?: number;
  hideDelayMs?: number;
}

/**
 * 分页阅读器呼出态顶/底控制栏显隐状态机。
 * - 支持桌面端上下边缘热区悬停延迟呼出与移出延迟收起；
 * - 支持点击/快捷键显式切换；
 * - 在 `pinned` 为 true 时暂停自动隐藏。
 */
export function useImmersiveChrome(options: UseImmersiveChromeOptions) {
  const showDelay = options.showDelayMs ?? 160;
  const hideDelay = options.hideDelayMs ?? 450;

  const chromeVisible = ref(!options.overlayMode.value);
  let showTimer: number | null = null;
  let hideTimer: number | null = null;
  let pointerInChrome = false;

  function clearTimers() {
    if (showTimer !== null) {
      window.clearTimeout(showTimer);
      showTimer = null;
    }
    if (hideTimer !== null) {
      window.clearTimeout(hideTimer);
      hideTimer = null;
    }
  }

  function showNow() {
    clearTimers();
    chromeVisible.value = true;
  }

  function hideNow() {
    clearTimers();
    if (options.pinned.value) return;
    chromeVisible.value = false;
  }

  function toggleChrome() {
    if (chromeVisible.value) {
      hideNow();
    } else {
      showNow();
    }
  }

  function onHotspotEnter() {
    pointerInChrome = true;
    if (hideTimer !== null) {
      window.clearTimeout(hideTimer);
      hideTimer = null;
    }
    if (!options.overlayMode.value || chromeVisible.value) return;
    if (showTimer !== null) window.clearTimeout(showTimer);
    showTimer = window.setTimeout(() => {
      showTimer = null;
      chromeVisible.value = true;
    }, showDelay);
  }

  function onChromeEnter() {
    pointerInChrome = true;
    if (hideTimer !== null) {
      window.clearTimeout(hideTimer);
      hideTimer = null;
    }
  }

  function onChromeLeave() {
    pointerInChrome = false;
    if (showTimer !== null) {
      window.clearTimeout(showTimer);
      showTimer = null;
    }
    if (!options.overlayMode.value || options.pinned.value) return;
    if (hideTimer !== null) window.clearTimeout(hideTimer);
    hideTimer = window.setTimeout(() => {
      hideTimer = null;
      if (!pointerInChrome && !options.pinned.value && options.overlayMode.value) {
        chromeVisible.value = false;
      }
    }, hideDelay);
  }

  watch(options.overlayMode, (overlay) => {
    clearTimers();
    chromeVisible.value = !overlay;
  });

  watch(options.pinned, (isPinned) => {
    if (isPinned) {
      if (hideTimer !== null) {
        window.clearTimeout(hideTimer);
        hideTimer = null;
      }
    } else if (options.overlayMode.value && !pointerInChrome) {
      onChromeLeave();
    }
  });

  onBeforeUnmount(clearTimers);

  return {
    chromeVisible,
    showNow,
    hideNow,
    toggleChrome,
    onHotspotEnter,
    onChromeEnter,
    onChromeLeave,
  };
}
