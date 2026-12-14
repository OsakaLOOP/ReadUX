import type { PageTurnAnimation } from "../reading.ts";

export interface SlideTurnTiming {
  durationMs: number;
  continuous: boolean;
  triggerIntervalMs: number | null;
}

export interface SlideControllerHost {
  onRender: (translateX: number) => void;
  onSettled?: () => void;
  now?: () => number;
  requestFrame?: (cb: (nowMs: number) => void) => number;
  cancelFrame?: (id: number) => void;
}

const SINGLE_TURN_DURATION_MS = 140;
const CONTINUOUS_THRESHOLD_MS = 180;
const DEFAULT_REPEAT_INTERVAL_MS = 33;
const MIN_SLIDE_DURATION_MS = 16;
const MAX_CONTINUOUS_DURATION_MS = 128;

/**
 * 计算单次与连续翻页时的目标滑移动画时长：
 * - 单次触发保留 140ms 平滑缓出；
 * - 连续触发或键盘重复按键按实际触发间隔收敛时长，使每一页均在下次触发前完成或均速推进。
 */
export function resolveSlideTurnTiming(params: {
  nowMs: number;
  lastTurnAtMs: number | null;
  smoothedIntervalMs: number | null;
  repeat?: boolean;
  animation: PageTurnAnimation;
}): SlideTurnTiming {
  const interval = params.lastTurnAtMs !== null
    ? Math.max(0, params.nowMs - params.lastTurnAtMs)
    : null;

  if (params.animation !== "slide") {
    return {
      durationMs: 0,
      continuous: Boolean(params.repeat || (interval !== null && interval < CONTINUOUS_THRESHOLD_MS)),
      triggerIntervalMs: interval,
    };
  }

  const isContinuous = Boolean(
    params.repeat || (interval !== null && interval < CONTINUOUS_THRESHOLD_MS),
  );
  if (!isContinuous) {
    return {
      durationMs: SINGLE_TURN_DURATION_MS,
      continuous: false,
      triggerIntervalMs: interval,
    };
  }

  const baseInterval = interval !== null && interval > 0 && interval < CONTINUOUS_THRESHOLD_MS
    ? interval
    : (params.smoothedIntervalMs ?? DEFAULT_REPEAT_INTERVAL_MS);
  const blended = params.smoothedIntervalMs !== null && interval !== null && interval < CONTINUOUS_THRESHOLD_MS
    ? params.smoothedIntervalMs * 0.4 + baseInterval * 0.6
    : baseInterval;
  const durationMs = Math.min(
    MAX_CONTINUOUS_DURATION_MS,
    Math.max(MIN_SLIDE_DURATION_MS, Math.round(blended * 0.72)),
  );

  return {
    durationMs,
    continuous: true,
    triggerIntervalMs: interval,
  };
}

/**
 * 纯合成层翻页平移调度器：
 * 直接驱动目标画布 translate3d 位移，绕开 CSS transition 连续打断重置导致的滞后与卡顿。
 */
export class PagedSlideController {
  private host: SlideControllerHost;
  private renderedX = 0;
  private startX = 0;
  private targetX = 0;
  private animStartMs = 0;
  private animDurationMs = 0;
  private continuousEasing = false;
  private hasRenderedCurrentTurn = true;
  private rafId = 0;
  private lastTurnAtMs: number | null = null;
  private smoothedIntervalMs: number | null = null;

  constructor(host: SlideControllerHost) {
    this.host = host;
  }

  private now(): number {
    return this.host.now
      ? this.host.now()
      : (typeof performance !== "undefined" ? performance.now() : Date.now());
  }

  private reqFrame(cb: (nowMs: number) => void): number {
    if (this.host.requestFrame) return this.host.requestFrame(cb);
    return requestAnimationFrame(cb);
  }

  private cancelActiveFrame() {
    if (!this.rafId) return;
    if (this.host.cancelFrame) this.host.cancelFrame(this.rafId);
    else cancelAnimationFrame(this.rafId);
    this.rafId = 0;
  }

  get currentX(): number {
    return this.renderedX;
  }

  get active(): boolean {
    return this.rafId !== 0;
  }

  get recentIntervalMs(): number | null {
    return this.smoothedIntervalMs;
  }

  /**
   * 立即跳转至目标位移（用于初始排版、尺寸重测、跨节重置、触摸跟手拖拽及无动画模式）。
   */
  setImmediate(nextX: number, options?: { resetCadence?: boolean }) {
    this.cancelActiveFrame();
    this.renderedX = nextX;
    this.startX = nextX;
    this.targetX = nextX;
    this.animDurationMs = 0;
    this.hasRenderedCurrentTurn = true;
    if (options?.resetCadence) {
      this.lastTurnAtMs = null;
      this.smoothedIntervalMs = null;
    }
    this.host.onRender(nextX);
  }

  /**
   * 从当前已渲染位移平滑或步进过渡到新的目标页位。
   */
  turnTo(
    nextX: number,
    options: { animation: PageTurnAnimation; repeat?: boolean; immediate?: boolean },
  ) {
    const nowMs = this.now();
    const timing = resolveSlideTurnTiming({
      nowMs,
      lastTurnAtMs: this.lastTurnAtMs,
      smoothedIntervalMs: this.smoothedIntervalMs,
      repeat: options.repeat,
      animation: options.animation,
    });

    this.lastTurnAtMs = nowMs;
    if (timing.continuous && timing.triggerIntervalMs !== null && timing.triggerIntervalMs > 0) {
      const clamped = Math.min(CONTINUOUS_THRESHOLD_MS, Math.max(MIN_SLIDE_DURATION_MS, timing.triggerIntervalMs));
      this.smoothedIntervalMs = this.smoothedIntervalMs === null
        ? clamped
        : this.smoothedIntervalMs * 0.4 + clamped * 0.6;
    } else if (!timing.continuous) {
      this.smoothedIntervalMs = null;
    }

    // 键盘长按（repeat）或上一帧 rAF 尚未执行就被再次抢占时，直接同步更新合成层位移，避免反复取消 rAF 造成画布静默
    const starvedPrevTurn = this.rafId !== 0 && !this.hasRenderedCurrentTurn;
    if (
      options.immediate
      || options.repeat
      || starvedPrevTurn
      || timing.durationMs <= 0
      || Math.abs(nextX - this.renderedX) < 0.5
    ) {
      this.setImmediate(nextX);
      this.host.onSettled?.();
      return;
    }

    this.cancelActiveFrame();
    this.startX = this.renderedX;
    this.targetX = nextX;
    this.animStartMs = nowMs;
    this.animDurationMs = timing.durationMs;
    this.continuousEasing = timing.continuous;
    this.hasRenderedCurrentTurn = false;

    const tick = (frameNowMs: number) => {
      const elapsed = Math.max(0, frameNowMs - this.animStartMs);
      const ratio = this.animDurationMs <= 0 ? 1 : Math.min(1, elapsed / this.animDurationMs);
      // 连续翻页使用轻缓出（近线性）保持每页视觉间距均等；单次翻页使用三次缓出
      const eased = this.continuousEasing
        ? 1 - Math.pow(1 - ratio, 1.5)
        : 1 - Math.pow(1 - ratio, 3);
      const nextRendered = this.startX + (this.targetX - this.startX) * eased;
      this.renderedX = ratio >= 1 ? this.targetX : nextRendered;
      this.hasRenderedCurrentTurn = true;
      this.host.onRender(this.renderedX);

      if (ratio < 1) {
        this.rafId = this.reqFrame(tick);
      } else {
        this.rafId = 0;
        this.host.onSettled?.();
      }
    };

    this.rafId = this.reqFrame(tick);
  }

  dispose() {
    this.cancelActiveFrame();
  }
}
