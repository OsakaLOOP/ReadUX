import { computed, onBeforeUnmount, onMounted, ref, watch, type Ref } from "vue";
import {
  calibrateReadingSpeed,
  daysAgoDateKey,
  DEFAULT_PRIOR_CPM,
  localDateKey,
  ReadingActivityTracker,
  type ReadingDeltaFlush,
} from "../../reader/paged/readingStats";
import { readerRequest } from "../../services/reader";
import { isStaticTestMode, isWebWasmMode } from "../../services/runtime";
import type { ReadingStatsRecord, ReadingStatsSummary } from "../../types/reader";

const LOCAL_STATS_KEY = "readux.reading-stats.v1";

type LocalStatsStore = Record<string, Record<string, {
  activeSeconds: number;
  charsRead: number;
  pagesRead: number;
  speedChars: number;
  speedSeconds: number;
}>>;

function readLocalStats(): LocalStatsStore {
  if (typeof localStorage === "undefined") return {};
  try {
    const raw = localStorage.getItem(LOCAL_STATS_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? parsed as LocalStatsStore : {};
  } catch {
    return {};
  }
}

function writeLocalStats(store: LocalStatsStore) {
  if (typeof localStorage === "undefined") return;
  try {
    // 仅保留最近 90 天记录控制存储体积
    const cutoff = daysAgoDateKey(90);
    const pruned: LocalStatsStore = {};
    for (const [date, entry] of Object.entries(store)) {
      if (date >= cutoff) pruned[date] = entry;
    }
    localStorage.setItem(LOCAL_STATS_KEY, JSON.stringify(pruned));
  } catch {
    // 忽略配额异常
  }
}

function recordLocalStats(record: ReadingStatsRecord) {
  const store = readLocalStats();
  const byDate = store[record.date] ?? (store[record.date] = {});
  const cur = byDate[record.bookId] ?? {
    activeSeconds: 0,
    charsRead: 0,
    pagesRead: 0,
    speedChars: 0,
    speedSeconds: 0,
  };
  cur.activeSeconds += record.activeSeconds;
  cur.charsRead += record.charsRead;
  cur.pagesRead += record.pagesRead;
  cur.speedChars += record.speedChars;
  cur.speedSeconds += record.speedSeconds;
  byDate[record.bookId] = cur;
  writeLocalStats(store);
}

function summarizeLocalStats(bookId: string, todayDate: string, sinceDate: string): ReadingStatsSummary {
  const store = readLocalStats();
  let bookTotalSeconds = 0;
  let bookTotalPagesRead = 0;
  let todayBookSeconds = 0;
  let todayAllBooksSeconds = 0;
  let todayPagesRead = 0;
  let speedChars = 0;
  let speedSeconds = 0;

  for (const [date, byBook] of Object.entries(store)) {
    for (const [bid, stat] of Object.entries(byBook)) {
      if (bid === bookId) {
        bookTotalSeconds += stat.activeSeconds;
        bookTotalPagesRead += stat.pagesRead;
        if (date === todayDate) {
          todayBookSeconds += stat.activeSeconds;
          todayPagesRead += stat.pagesRead;
        }
      }
      if (date === todayDate) {
        todayAllBooksSeconds += stat.activeSeconds;
      }
      if (date >= sinceDate) {
        speedChars += stat.speedChars;
        speedSeconds += stat.speedSeconds;
      }
    }
  }

  return {
    bookTotalSeconds,
    bookTotalPagesRead,
    todayBookSeconds,
    todayAllBooksSeconds,
    todayPagesRead,
    speedChars,
    speedSeconds,
    calibratedCharsPerMinute: calibrateReadingSpeed(speedChars, speedSeconds),
  };
}

function resetLocalSpeedStats() {
  const store = readLocalStats();
  for (const byBook of Object.values(store)) {
    for (const stat of Object.values(byBook)) {
      stat.speedChars = 0;
      stat.speedSeconds = 0;
    }
  }
  writeLocalStats(store);
}

function useLocalBackend(): boolean {
  return isStaticTestMode || isWebWasmMode;
}

/**
 * 分页阅读活跃计时、动态阅读速度校准与双端统计同步。
 */
export function useReadingStats(
  bookId: Ref<string>,
  libraryReadingSeconds: Ref<number>,
) {
  const tracker = new ReadingActivityTracker(Date.now());
  const summary = ref<ReadingStatsSummary>({
    bookTotalSeconds: 0,
    bookTotalPagesRead: 0,
    todayBookSeconds: 0,
    todayAllBooksSeconds: 0,
    todayPagesRead: 0,
    speedChars: 0,
    speedSeconds: 0,
    calibratedCharsPerMinute: DEFAULT_PRIOR_CPM,
  });
  const sessionSeconds = ref(0);
  const sessionPages = ref(0);

  let heartbeatTimer: number | null = null;
  let flushTimer: number | null = null;

  const effectiveBookTotalSeconds = computed(() =>
    Math.max(summary.value.bookTotalSeconds, libraryReadingSeconds.value) + pendingLiveSeconds.value,
  );
  const pendingLiveSeconds = ref(0);

  const calibratedCpm = computed(() =>
    summary.value.calibratedCharsPerMinute || DEFAULT_PRIOR_CPM,
  );

  async function refreshSummary() {
    const bid = bookId.value;
    if (!bid) return;
    const today = localDateKey();
    const since = daysAgoDateKey(30);
    if (useLocalBackend()) {
      summary.value = summarizeLocalStats(bid, today, since);
      return;
    }
    try {
      const res = await readerRequest<ReadingStatsSummary>("reader_stats_summary", {
        bookId: bid,
        todayDate: today,
        sinceDate: since,
      });
      if (res) summary.value = res;
    } catch {
      summary.value = summarizeLocalStats(bid, today, since);
    }
  }

  async function commitDelta(delta: ReadingDeltaFlush): Promise<number> {
    const bid = bookId.value;
    if (
      !bid
      || (delta.activeSeconds <= 0
        && delta.charsRead <= 0
        && delta.pagesRead <= 0
        && delta.speedChars <= 0)
    ) {
      return 0;
    }

    const record: ReadingStatsRecord = {
      date: localDateKey(),
      bookId: bid,
      activeSeconds: delta.activeSeconds,
      charsRead: delta.charsRead,
      pagesRead: delta.pagesRead,
      speedChars: delta.speedChars,
      speedSeconds: delta.speedSeconds,
    };

    // 先在内存中即时累加，确保面板数值实时变化
    summary.value = {
      ...summary.value,
      bookTotalSeconds: summary.value.bookTotalSeconds + record.activeSeconds,
      bookTotalPagesRead: summary.value.bookTotalPagesRead + record.pagesRead,
      todayBookSeconds: summary.value.todayBookSeconds + record.activeSeconds,
      todayAllBooksSeconds: summary.value.todayAllBooksSeconds + record.activeSeconds,
      todayPagesRead: summary.value.todayPagesRead + record.pagesRead,
      speedChars: summary.value.speedChars + record.speedChars,
      speedSeconds: summary.value.speedSeconds + record.speedSeconds,
      calibratedCharsPerMinute: calibrateReadingSpeed(
        summary.value.speedChars + record.speedChars,
        summary.value.speedSeconds + record.speedSeconds,
      ),
    };
    pendingLiveSeconds.value = 0;

    if (useLocalBackend()) {
      recordLocalStats(record);
    } else {
      try {
        await readerRequest("reader_stats_record", { record });
      } catch {
        recordLocalStats(record);
      }
    }
    return delta.activeSeconds;
  }

  function flushStatsNow(): number {
    const delta = tracker.flush(Date.now());
    sessionSeconds.value = tracker.currentSessionSeconds;
    sessionPages.value = tracker.currentSessionPages;
    pendingLiveSeconds.value = 0;
    void commitDelta(delta);
    return delta.activeSeconds;
  }

  function recordInteraction() {
    tracker.recordInteraction(Date.now());
  }

  function recordPageTurn(prevPageChars: number, forward: boolean) {
    tracker.recordPageTurn(prevPageChars, forward, Date.now());
    sessionPages.value = tracker.currentSessionPages;
  }

  function recordJump() {
    tracker.recordJump(Date.now());
  }

  async function resetSpeedCalibration() {
    if (useLocalBackend()) {
      resetLocalSpeedStats();
    } else {
      try {
        await readerRequest("reader_stats_reset_speed");
      } catch {
        resetLocalSpeedStats();
      }
    }
    await refreshSummary();
  }

  function onVisibilityChange() {
    const vis = document.visibilityState === "visible";
    tracker.setVisible(vis, Date.now());
    if (!vis) {
      flushStatsNow();
    }
  }

  function onWindowBlur() {
    tracker.setVisible(false, Date.now());
  }

  function onWindowFocus() {
    tracker.setVisible(document.visibilityState === "visible", Date.now());
  }

  watch(
    bookId,
    () => {
      void refreshSummary();
    },
    { immediate: true },
  );

  onMounted(() => {
    void refreshSummary();
    heartbeatTimer = window.setInterval(() => {
      tracker.tick(Date.now());
      sessionSeconds.value = tracker.currentSessionSeconds;
      sessionPages.value = tracker.currentSessionPages;
    }, 5_000);
    flushTimer = window.setInterval(() => {
      flushStatsNow();
    }, 30_000);
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("blur", onWindowBlur);
    window.addEventListener("focus", onWindowFocus);
  });

  onBeforeUnmount(() => {
    flushStatsNow();
    if (heartbeatTimer !== null) window.clearInterval(heartbeatTimer);
    if (flushTimer !== null) window.clearInterval(flushTimer);
    document.removeEventListener("visibilitychange", onVisibilityChange);
    window.removeEventListener("blur", onWindowBlur);
    window.removeEventListener("focus", onWindowFocus);
  });

  return {
    summary,
    sessionSeconds,
    sessionPages,
    effectiveBookTotalSeconds,
    calibratedCpm,
    refreshSummary,
    recordInteraction,
    recordPageTurn,
    recordJump,
    flushStatsNow,
    resetSpeedCalibration,
  };
}
