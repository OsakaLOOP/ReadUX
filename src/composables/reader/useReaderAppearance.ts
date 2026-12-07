import { computed, ref, type Ref } from "vue";
import type { ReaderAppearance } from "../../reader/reading";

/** 根据字体配置标识解析正文渲染使用的 CSS font-family 字符串。 */
export function resolveReaderFontFamily(family: ReaderAppearance["fontFamily"] | undefined): string {
  if (family === "mincho") return "var(--font-ja-mincho)";
  if (family === "maru") return "var(--font-ja-maru)";
  if (family === "system") return "system-ui, -apple-system, sans-serif";
  return "var(--font-ja-gothic, var(--font-ja))";
}

/**
 * 滚动端与分页端阅读器共享的外观面板状态、字族解析、ruby 注音切换与墨水屏模式控制。
 */
export function useReaderAppearance(params: {
  appearance: Ref<ReaderAppearance>;
  emitUpdateAppearance: (next: ReaderAppearance) => void;
}) {
  const showAppearance = ref(false);
  const showRubyMenu = ref(false);
  const showSyntaxMenu = ref(false);
  const showDictionarySettings = ref(false);
  const einkMode = ref(false);

  const effectiveFontFamily = computed(() =>
    resolveReaderFontFamily(params.appearance.value.fontFamily),
  );

  function setRubyMode(rubyMode: ReaderAppearance["rubyMode"]) {
    params.emitUpdateAppearance({ ...params.appearance.value, rubyMode });
  }

  function toggleRubyAll() {
    const nextMode: ReaderAppearance["rubyMode"] =
      params.appearance.value.rubyMode === "all" ? "author" : "all";
    setRubyMode(nextMode);
  }

  function toggleEinkMode() {
    einkMode.value = !einkMode.value;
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
