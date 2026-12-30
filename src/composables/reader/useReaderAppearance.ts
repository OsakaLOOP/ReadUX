import { computed, ref, watch, type Ref } from "vue";
import { normalizeAppearance, type ReaderAppearance, type ReaderTheme } from "../../reader/reading";

/** 根据字体配置标识解析正文渲染使用的 CSS font-family 字符串。 */
export function resolveReaderFontFamily(family: ReaderAppearance["fontFamily"] | undefined): string {
  if (family === "mincho") return "var(--font-ja-mincho)";
  if (family === "maru") return "var(--font-ja-maru)";
  if (family === "system") return "system-ui, -apple-system, sans-serif";
  return "var(--font-ja-gothic, var(--font-ja))";
}

/**
 * 滚动端与分页端阅读器共享的外观面板状态、字族解析、ruby 注音切换与墨水屏主题快捷控制。
 * 墨水屏状态直接读写 `appearance.theme`，避免独立本地 ref 造成双轨状态不同步。
 */
export function useReaderAppearance(params: {
  appearance: Ref<ReaderAppearance>;
  emitUpdateAppearance: (next: ReaderAppearance) => void;
}) {
  const showAppearance = ref(false);
  const showRubyMenu = ref(false);
  const showSyntaxMenu = ref(false);
  const showDictionarySettings = ref(false);
  let lastNonEinkTheme: ReaderTheme = params.appearance.value.theme === "eink"
    ? "paper"
    : params.appearance.value.theme;

  watch(
    () => params.appearance.value.theme,
    (theme) => {
      if (theme !== "eink") {
        lastNonEinkTheme = theme;
      }
    },
  );

  const einkMode = computed(() => params.appearance.value.theme === "eink");

  const effectiveFontFamily = computed(() =>
    resolveReaderFontFamily(params.appearance.value.fontFamily),
  );

  function setRubyMode(rubyMode: ReaderAppearance["rubyMode"]) {
    params.emitUpdateAppearance(normalizeAppearance({ ...params.appearance.value, rubyMode }));
  }

  function toggleRubyAll() {
    const nextMode: ReaderAppearance["rubyMode"] =
      params.appearance.value.rubyMode === "all" ? "author" : "all";
    setRubyMode(nextMode);
  }

  function toggleEinkMode() {
    const nextTheme: ReaderTheme = einkMode.value ? lastNonEinkTheme : "eink";
    params.emitUpdateAppearance(normalizeAppearance({ ...params.appearance.value, theme: nextTheme }));
  }

  return {
    showAppearance,
    showRubyMenu,
    showSyntaxMenu,
    showDictionarySettings,
    einkMode,
    effectiveFontFamily,
    setRubyMode,
    toggleRubyAll,
    toggleEinkMode,
  };
}
