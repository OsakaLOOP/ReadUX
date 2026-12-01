import { mapPhysicalDirectionToPageDelta } from "./axis.ts";

export interface GestureConfig {
  progression: "ltr" | "rtl";
  viewportWidth: number;
  tapZoneTurnPage: boolean;
  wheelTurnPage: boolean;
  immersiveChrome: boolean;
  edgeZoneRatio?: number;      // 默认 0.14
  dragThresholdPx?: number;    // 默认 5
  swipeDistancePx?: number;    // 默认 36
  swipeVelocityPxMs?: number;  // 默认 0.45
  wheelThreshold?: number;     // 默认 50
  wheelCooldownMs?: number;    // 默认 140
}

export type PointerTapDecision =
  | { kind: "lookup" }
  | { kind: "turn"; delta: -1 | 1 }
  | { kind: "toggle-chrome" }
  | { kind: "none" };

export type PointerDragDecision =
  | { kind: "drag-merge" }
  | { kind: "shift-select" }
  | { kind: "swipe-turn"; delta: -1 | 1 }
  | { kind: "none" };

export function classifyTap(
  params: {
    clientX: number;
    viewportLeft: number;
    hitTextOrCapsule: boolean;
  },
  config: GestureConfig,
): PointerTapDecision {
  if (params.hitTextOrCapsule) {
    return { kind: "lookup" };
  }
  const edgeRatio = config.edgeZoneRatio ?? 0.14;
  const relX = params.clientX - params.viewportLeft;
  const width = Math.max(1, config.viewportWidth);
  const edgeWidth = width * edgeRatio;

  if (config.tapZoneTurnPage) {
    if (relX <= edgeWidth) {
      return {
        kind: "turn",
        delta: mapPhysicalDirectionToPageDelta("left", config.progression),
      };
    }
    if (relX >= width - edgeWidth) {
      return {
        kind: "turn",
        delta: mapPhysicalDirectionToPageDelta("right", config.progression),
      };
    }
  }

  if (config.immersiveChrome) {
    return { kind: "toggle-chrome" };
  }
  return { kind: "none" };
}

export function classifyPointerMove(
  params: {
    dx: number;
    dy: number;
    durationMs: number;
    pointerType: "mouse" | "touch" | "pen";
    startedOnText: boolean;
    shiftKey: boolean;
  },
  config: GestureConfig,
): PointerDragDecision {
  const dist = Math.hypot(params.dx, params.dy);
  const dragThreshold = config.dragThresholdPx ?? 5;

  if (params.pointerType === "mouse" && params.startedOnText && dist >= dragThreshold) {
    return params.shiftKey ? { kind: "shift-select" } : { kind: "drag-merge" };
  }

  if (params.pointerType === "touch") {
    const absX = Math.abs(params.dx);
    const absY = Math.abs(params.dy);
    const swipeDist = config.swipeDistancePx ?? 36;
    const swipeVel = config.swipeVelocityPxMs ?? 0.45;
    const velocity = params.durationMs > 0 ? absX / params.durationMs : 0;
    if (absX > absY && (absX > swipeDist || velocity > swipeVel)) {
      // 手指向左滑 (dx < 0) 在 LTR 下翻下一页，在 RTL 下翻上一页
      const physicalSide: "left" | "right" = params.dx < 0 ? "right" : "left";
      return {
        kind: "swipe-turn",
        delta: mapPhysicalDirectionToPageDelta(physicalSide, config.progression),
      };
    }
  }

  return { kind: "none" };
}

/**
 * 滚轮翻页累计与冷却状态机。
 */
export class WheelTurnController {
  private accum = 0;
  private lastTurnAt = -Infinity;

  reset() {
    this.accum = 0;
  }

  handleWheel(
    deltaX: number,
    deltaY: number,
    nowMs: number,
    config: GestureConfig,
  ): -1 | 0 | 1 {
    if (!config.wheelTurnPage) return 0;
    const cooldown = config.wheelCooldownMs ?? 140;
    if (nowMs - this.lastTurnAt < cooldown) {
      return 0;
    }
    const primary = Math.abs(deltaY) >= Math.abs(deltaX) ? deltaY : deltaX;
    if (primary === 0) return 0;

    // 反向滚动时重置累计
    if (this.accum !== 0 && Math.sign(primary) !== Math.sign(this.accum)) {
      this.accum = 0;
    }
    this.accum += primary;

    const threshold = config.wheelThreshold ?? 50;
    if (Math.abs(this.accum) >= threshold) {
      const delta: -1 | 1 = this.accum > 0 ? 1 : -1;
      this.accum = 0;
      this.lastTurnAt = nowMs;
      return delta;
    }
    return 0;
  }
}
