import { mapPhysicalDirectionToPageDelta } from "./axis.ts";

export interface GestureConfig {
  progression: "ltr" | "rtl";
  viewportWidth: number;
  tapZoneTurnPage: boolean;
  wheelTurnPage: boolean;
  immersiveChrome: boolean;
  edgeZoneRatio?: number;      // 默认 0.14
  topChromeZonePx?: number;    // 顶部呼出热区高度，默认 36
  bottomChromeZonePx?: number; // 底部呼出热区高度，默认 40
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
    clientY?: number;
    viewportTop?: number;
    viewportHeight?: number;
    chromeVisible?: boolean;
    hitTextOrCapsule: boolean;
    pointerType?: "mouse" | "touch" | "pen";
    hasDismissibleOverlay?: boolean;
  },
  config: GestureConfig,
): PointerTapDecision {
  // 沉浸隐藏态下，顶部/底部边缘呼出带优先于正文命中，确保满页排满文字时菜单仍可稳定唤出
  if (
    config.immersiveChrome
    && params.chromeVisible === false
    && !params.hasDismissibleOverlay
    && params.clientY !== undefined
    && params.viewportTop !== undefined
    && params.viewportHeight !== undefined
    && params.viewportHeight > 0
  ) {
    const relY = params.clientY - params.viewportTop;
    const topBand = config.topChromeZonePx ?? 36;
    const bottomBand = config.bottomChromeZonePx ?? 40;
    if (relY <= topBand || relY >= params.viewportHeight - bottomBand) {
      return { kind: "toggle-chrome" };
    }
  }
  if (params.hitTextOrCapsule) {
    return { kind: "lookup" };
  }
  if (params.hasDismissibleOverlay) {
    return { kind: "none" };
  }
  const edgeRatio = config.edgeZoneRatio ?? 0.14;
  const relX = params.clientX - params.viewportLeft;
  const width = Math.max(1, config.viewportWidth);
  const edgeWidth = width * edgeRatio;

  // 桌面端鼠标已提供显式翻页按钮、键盘与滚轮，仅触摸/触控笔保留边缘点击热区翻页
  if (config.tapZoneTurnPage && params.pointerType !== "mouse") {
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
