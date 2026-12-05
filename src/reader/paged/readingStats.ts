export const DEFAULT_PRIOR_CPM = 400;
export const DEFAULT_PRIOR_WEIGHT_MINUTES = 5;
export const MIN_CALIBRATED_CPM = 80;
export const MAX_CALIBRATED_CPM = 1200;
export const IDLE_TIMEOUT_MS = 120_000;
export const MIN_PAGE_DWELL_SECONDS = 2;
export const MAX_PAGE_DWELL_SECONDS = 300;

export interface ReadingDeltaFlush {
  activeSeconds: number;
  charsRead: number;
  pagesRead: number;
  speedChars: number;
  speedSeconds: number;
}

/**
 * 基于先验基准速率与实测样本计算平滑校准阅读速度（字/分钟）。
 */
export function calibrateReadingSpeed(
  speedChars: number,
  speedSeconds: number,
  priorCpm = DEFAULT_PRIOR_CPM,
  priorWeightMinutes = DEFAULT_PRIOR_WEIGHT_MINUTES,
): number {
  const safeChars = Math.max(0, Number.isFinite(speedChars) ? speedChars : 0);
  const safeMinutes = Math.max(0, Number.isFinite(speedSeconds) ? speedSeconds : 0) / 60;
  const raw = (priorWeightMinutes * priorCpm + safeChars) / (priorWeightMinutes + safeMinutes);
  return Math.round(Math.min(MAX_CALIBRATED_CPM, Math.max(MIN_CALIBRATED_CPM, raw)));
}

/**
 * 格式化本地日期键（YYYY-MM-DD）。
 */
export function localDateKey(date = new Date()): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

/**
 * 返回距今若干天前的本地日期键（用于统计回溯窗口）。
 */
export function daysAgoDateKey(days: number, now = new Date()): string {
  const target = new Date(now.getTime() - Math.max(0, days) * 86_400_000);
  return localDateKey(target);
}

/**
 * 将累计秒数格式化为简洁可读时长（如「不足 1 分钟」「24 分钟」「2 小时 15 分钟」）。
 */
export function formatElapsedDuration(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(Number.isFinite(totalSeconds) ? totalSeconds : 0));
  if (safe < 60) return safe === 0 ? "0 分钟" : "不足 1 分钟";
  const totalMinutes = Math.floor(safe / 60);
  if (totalMinutes < 60) return `${totalMinutes} 分钟`;
  const hours = Math.floor(totalMinutes / 60);
  const mins = totalMinutes % 60;
  return mins === 0 ? `${hours} 小时` : `${hours} 小时 ${mins} 分钟`;
}

/**
 * 阅读活跃计时与翻页样本采集器（纯逻辑，不依赖 DOM 定时器）。
 * - 超过空闲阈值或窗口不可见时暂停累计活跃时长；
 * - 仅顺向翻页且停留时长落在有效区间 `[2s, 300s]` 内时计入速度校准样本；
 * - 目录、搜索与滑块大跨度跳转不污染读速统计。
 */
export class ReadingActivityTracker {
  private lastTickMs: number;
  private lastInteractionMs: number;
  private pageEnteredMs: number;
  private visible = true;

  private pendingActiveMs = 0;
  private pendingCharsRead = 0;
  private pendingPagesRead = 0;
  private pendingSpeedChars = 0;
  private pendingSpeedSeconds = 0;

  private sessionActiveSeconds = 0;
  private sessionPagesRead = 0;

  constructor(nowMs = Date.now()) {
    this.lastTickMs = nowMs;
    this.lastInteractionMs = nowMs;
    this.pageEnteredMs = nowMs;
  }

  get currentSessionSeconds(): number {
    return this.sessionActiveSeconds + Math.floor(this.pendingActiveMs / 1000);
  }

  get currentSessionPages(): number {
    return this.sessionPagesRead;
  }

  setVisible(visible: boolean, nowMs = Date.now()) {
    this.tick(nowMs);
    this.visible = visible;
    this.lastTickMs = nowMs;
    if (visible) {
      this.lastInteractionMs = nowMs;
      this.pageEnteredMs = nowMs;
    }
  }

  recordInteraction(nowMs = Date.now()) {
    this.tick(nowMs);
    this.lastInteractionMs = nowMs;
  }

  tick(nowMs = Date.now()) {
    const delta = nowMs - this.lastTickMs;
    this.lastTickMs = nowMs;
    if (!this.visible || delta <= 0) return;
    if (nowMs - this.lastInteractionMs > IDLE_TIMEOUT_MS) return;
    const clamped = Math.min(delta, IDLE_TIMEOUT_MS);
    this.pendingActiveMs += clamped;
  }

  /**
   * 正常翻页（`forward === true` 表示向后翻读下一页）时采集页字符与速度样本。
   */
  recordPageTurn(prevPageChars: number, forward: boolean, nowMs = Date.now()) {
    this.tick(nowMs);
    const dwellSec = Math.max(0, (nowMs - this.pageEnteredMs) / 1000);
    this.pageEnteredMs = nowMs;
    this.lastInteractionMs = nowMs;

    if (!forward || prevPageChars <= 0) return;

    if (dwellSec >= MIN_PAGE_DWELL_SECONDS && dwellSec <= MAX_PAGE_DWELL_SECONDS) {
      const clampedChars = Math.min(prevPageChars, 4000);
      this.pendingCharsRead += clampedChars;
      this.pendingPagesRead += 1;
      this.sessionPagesRead += 1;
      this.pendingSpeedChars += clampedChars;
      this.pendingSpeedSeconds += Math.round(dwellSec);
    } else if (dwellSec > MAX_PAGE_DWELL_SECONDS) {
      // 超时停留仍记为已翻 1 页，但不污染速度校准样本
      this.pendingPagesRead += 1;
      this.sessionPagesRead += 1;
    }
  }

  /**
   * 大跨度跳转（目录、搜索、滑块）时仅重置当前页进入时间，不计入读速样本。
   */
  recordJump(nowMs = Date.now()) {
    this.tick(nowMs);
    this.pageEnteredMs = nowMs;
    this.lastInteractionMs = nowMs;
  }

  flush(nowMs = Date.now()): ReadingDeltaFlush {
    this.tick(nowMs);
    const activeSeconds = Math.floor(this.pendingActiveMs / 1000);
    this.pendingActiveMs -= activeSeconds * 1000;
    this.sessionActiveSeconds += activeSeconds;

    const result: ReadingDeltaFlush = {
      activeSeconds,
      charsRead: this.pendingCharsRead,
      pagesRead: this.pendingPagesRead,
      speedChars: this.pendingSpeedChars,
      speedSeconds: this.pendingSpeedSeconds,
    };
    this.pendingCharsRead = 0;
    this.pendingPagesRead = 0;
    this.pendingSpeedChars = 0;
    this.pendingSpeedSeconds = 0;
    return result;
  }
}
