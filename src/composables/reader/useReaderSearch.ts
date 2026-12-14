import { computed, onBeforeUnmount, ref, watch, type Ref } from "vue";
import {
  buildSearchHitPreviews,
  findTextMatchesDetailed,
  type FindMatch,
  type SearchHitPreview,
} from "../../reader/find";

export type SearchViewMode = "closed" | "compact" | "expanded";

interface BookSearchSnapshot {
  query: string;
  activeIndex: number;
  caseInsensitive: boolean;
  viewMode: SearchViewMode;
  listScrollTop: number;
}

const RECENT_STORAGE_KEY = "readux.search.recent";
const MAX_RECENT_QUERIES = 8;
const sessionCache = new Map<string, BookSearchSnapshot>();

function loadRecentQueries(): string[] {
  if (typeof localStorage === "undefined") return [];
  try {
    const raw = localStorage.getItem(RECENT_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string").slice(0, MAX_RECENT_QUERIES) : [];
  } catch {
    return [];
  }
}

function saveRecentQueries(list: string[]) {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(list.slice(0, MAX_RECENT_QUERIES)));
  } catch {
    // 忽略配额异常
  }
}

/**
 * 按书籍持久化全文检索状态、防抖执行与结果列表投影。
 */
export function useReaderSearch(params: {
  bookId: Ref<string>;
  preparedText: Ref<string>;
  preparedChars: Ref<string[]>;
  resolveChapter: (offset: number) => string;
  pageNumberForOffset: (offset: number) => number | undefined;
  layoutEpoch?: Ref<number>;
}) {
  const query = ref("");
  const debouncedQuery = ref("");
  const caseInsensitive = ref(true);
  const activeIndex = ref(0);
  const viewMode = ref<SearchViewMode>("closed");
  const listScrollTop = ref(0);
  const recentQueries = ref<string[]>(loadRecentQueries());

  let debounceTimer: number | null = null;

  function persistCurrent(bookId: string) {
    if (!bookId) return;
    sessionCache.set(bookId, {
      query: query.value,
      activeIndex: activeIndex.value,
      caseInsensitive: caseInsensitive.value,
      viewMode: viewMode.value,
      listScrollTop: listScrollTop.value,
    });
  }

  function restoreForBook(bookId: string) {
    const cached = sessionCache.get(bookId);
    if (cached) {
      query.value = cached.query;
      debouncedQuery.value = cached.query.trim();
      activeIndex.value = cached.activeIndex;
      caseInsensitive.value = cached.caseInsensitive;
      viewMode.value = cached.viewMode;
      listScrollTop.value = cached.listScrollTop;
    } else {
      query.value = "";
      debouncedQuery.value = "";
      activeIndex.value = 0;
      viewMode.value = "closed";
      listScrollTop.value = 0;
    }
  }

  watch(
    params.bookId,
    (nextId, prevId) => {
      if (prevId) persistCurrent(prevId);
      restoreForBook(nextId);
    },
    { immediate: true },
  );

  watch(query, (val) => {
    if (debounceTimer !== null) window.clearTimeout(debounceTimer);
    const trimmed = val.trim();
    if (!trimmed) {
      debouncedQuery.value = "";
      activeIndex.value = 0;
      return;
    }
    debounceTimer = window.setTimeout(() => {
      debounceTimer = null;
      debouncedQuery.value = trimmed;
      activeIndex.value = 0;
    }, 180);
  });

  watch(caseInsensitive, () => {
    activeIndex.value = 0;
  });

  const resultBundle = computed<{ matches: FindMatch[]; truncated: boolean }>(() => {
    const q = debouncedQuery.value;
    if (!q) return { matches: [], truncated: false };
    return findTextMatchesDetailed(params.preparedText.value, q, {
      caseInsensitive: caseInsensitive.value,
      maxResults: 500,
    });
  });

  const matches = computed(() => resultBundle.value.matches);
  const truncated = computed(() => resultBundle.value.truncated);

  const previews = computed<SearchHitPreview[]>(() => {
    void params.layoutEpoch?.value;
    if (viewMode.value !== "expanded" || matches.value.length === 0) return [];
    return buildSearchHitPreviews(
      params.preparedChars.value,
      matches.value,
      params.resolveChapter,
      params.pageNumberForOffset,
    );
  });

  const activeHighlight = computed<[number, number] | null>(() => {
    if (viewMode.value === "closed" || matches.value.length === 0) return null;
    const hit = matches.value[activeIndex.value % matches.value.length];
    return hit ? [hit.start, hit.end] : null;
  });

  function pushRecentQuery(q: string) {
    const trimmed = q.trim();
    if (!trimmed) return;
    const next = [trimmed, ...recentQueries.value.filter((item) => item !== trimmed)].slice(0, MAX_RECENT_QUERIES);
    recentQueries.value = next;
    saveRecentQueries(next);
  }

  function clearRecentQueries() {
    recentQueries.value = [];
    saveRecentQueries([]);
  }

  function openExpanded(initialQuery?: string, preferOffset?: number): FindMatch | null {
    viewMode.value = "expanded";
    if (initialQuery !== undefined) {
      if (debounceTimer !== null) {
        window.clearTimeout(debounceTimer);
        debounceTimer = null;
      }
      const cleaned = initialQuery.replace(/\s+/g, " ").trim().slice(0, 40);
      query.value = cleaned;
      debouncedQuery.value = cleaned;
      pushRecentQuery(cleaned);
      const list = matches.value;
      if (list.length > 0 && preferOffset !== undefined) {
        const nearest = list.findIndex((m) => m.start >= preferOffset);
        activeIndex.value = nearest >= 0 ? nearest : 0;
      } else {
        activeIndex.value = 0;
      }
      persistCurrent(params.bookId.value);
      return list[activeIndex.value] ?? null;
    }
    persistCurrent(params.bookId.value);
    return null;
  }

  function commitQueryNow(): boolean {
    if (debounceTimer !== null) {
      window.clearTimeout(debounceTimer);
      debounceTimer = null;
    }
    const trimmed = query.value.trim();
    const changed = trimmed !== debouncedQuery.value;
    debouncedQuery.value = trimmed;
    if (trimmed) pushRecentQuery(trimmed);
    return changed;
  }

  function stepHit(step: -1 | 1): FindMatch | null {
    const queryChanged = commitQueryNow();
    const list = matches.value;
    if (list.length === 0) {
      activeIndex.value = 0;
      return null;
    }
    if (queryChanged) {
      activeIndex.value = step > 0 ? 0 : list.length - 1;
    } else {
      activeIndex.value = (activeIndex.value + step + list.length) % list.length;
    }
    persistCurrent(params.bookId.value);
    return list[activeIndex.value] ?? null;
  }

  function selectHit(index: number): FindMatch | null {
    const list = matches.value;
    if (index < 0 || index >= list.length) return null;
    activeIndex.value = index;
    if (debouncedQuery.value) pushRecentQuery(debouncedQuery.value);
    persistCurrent(params.bookId.value);
    return list[index];
  }

  function setViewMode(mode: SearchViewMode) {
    viewMode.value = mode;
    persistCurrent(params.bookId.value);
  }

  function closeSearch() {
    viewMode.value = "closed";
    persistCurrent(params.bookId.value);
  }

  onBeforeUnmount(() => {
    if (debounceTimer !== null) window.clearTimeout(debounceTimer);
    persistCurrent(params.bookId.value);
  });

  return {
    query,
    debouncedQuery,
    caseInsensitive,
    activeIndex,
    viewMode,
    listScrollTop,
    recentQueries,
    matches,
    truncated,
    previews,
    activeHighlight,
    openExpanded,
    commitQueryNow,
    stepHit,
    selectHit,
    setViewMode,
    closeSearch,
    clearRecentQueries,
  };
}
