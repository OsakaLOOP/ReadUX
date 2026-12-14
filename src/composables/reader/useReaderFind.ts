import { computed, nextTick, ref, type Ref } from "vue";
import { findTextMatches, type FindMatch } from "../../reader/find";

/** 判定正文范围是否与激活或命中的查找区间重叠，返回高亮 CSS 类名。 */
export function resolveFindMatchClass(
  range: [number, number],
  matches: FindMatch[],
  activeIndex: number,
): string {
  if (!matches.length) return "";
  const active = matches[activeIndex];
  if (active && range[0] < active.end && range[1] > active.start) {
    return "reader-find-match--active";
  }
  return matches.some((match) => range[0] < match.end && range[1] > match.start)
    ? "reader-find-match"
    : "";
}

/**
 * 滚动端轻量化全文查找状态与跳转控制，统一高亮判定、状态文案及输入聚焦。
 */
export function useReaderFind(params: {
  text: Ref<string>;
  onBeforeOpen?: () => void;
  onRevealMatch: (match: FindMatch) => void;
}) {
  const showFind = ref(false);
  const findQuery = ref("");
  const findActiveIndex = ref(0);
  const findInput = ref<HTMLInputElement | null>(null);

  const findMatches = computed<FindMatch[]>(() =>
    findTextMatches(params.text.value, findQuery.value),
  );

  const findStatusLabel = computed(() => {
    if (!findQuery.value) return "请先输入文本";
    if (!findMatches.value.length) return "未找到";
    return `${findActiveIndex.value + 1} / ${findMatches.value.length}`;
  });

  function findMatchClass(range: [number, number]): string {
    return resolveFindMatchClass(range, findMatches.value, findActiveIndex.value);
  }

  function revealFindMatch() {
    const matches = findMatches.value;
    if (!matches.length) return;
    const match = matches[findActiveIndex.value];
    if (match) params.onRevealMatch(match);
  }

  function openFind() {
    showFind.value = true;
    params.onBeforeOpen?.();
    void nextTick().then(() => {
      findInput.value?.focus();
      findInput.value?.select();
      revealFindMatch();
    });
  }

  function closeFind() {
    showFind.value = false;
    findQuery.value = "";
    findActiveIndex.value = 0;
    findInput.value?.blur();
  }

  function clearFind() {
    findQuery.value = "";
    findActiveIndex.value = 0;
    void nextTick().then(() => findInput.value?.focus());
  }

  function navigateFind(direction: 1 | -1) {
    const matches = findMatches.value;
    if (!matches.length) return;
    findActiveIndex.value =
      (findActiveIndex.value + direction + matches.length) % matches.length;
    revealFindMatch();
  }

  return {
    showFind,
    findQuery,
    findActiveIndex,
    findInput,
    findMatches,
    findStatusLabel,
    findMatchClass,
    revealFindMatch,
    openFind,
    closeFind,
    clearFind,
    navigateFind,
  };
}
