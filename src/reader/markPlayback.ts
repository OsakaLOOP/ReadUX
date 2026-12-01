export const MARK_DURATION = 2200;

// 所有 SVG 动画共用一个时间值；反向操作从当前帧继续。
export function createMarkPlayback(svg: SVGSVGElement) {
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  let time = 0;
  let target = 0;
  let frame = 0;
  let lastTimestamp: number | null = null;
  let settle: (() => void) | undefined;

  svg.pauseAnimations();
  svg.setCurrentTime(0);

  function finish() {
    cancelAnimationFrame(frame);
    frame = 0;
    lastTimestamp = null;
    settle?.();
    settle = undefined;
  }

  function tick(timestamp: number) {
    if (lastTimestamp !== null) {
      const delta = timestamp - lastTimestamp;
      time = target > time ? Math.min(target, time + delta) : Math.max(target, time - delta);
    }
    lastTimestamp = timestamp;
    svg.setCurrentTime(time / 1000);
    if (time === target) finish();
    else frame = requestAnimationFrame(tick);
  }

  function play(open: boolean) {
    finish();
    target = open ? MARK_DURATION : 0;
    if (reducedMotion.matches || time === target) {
      time = target;
      svg.setCurrentTime(time / 1000);
      return Promise.resolve();
    }
    return new Promise<void>((resolve) => {
      settle = resolve;
      frame = requestAnimationFrame(tick);
    });
  }

  function motionChanged() {
    if (reducedMotion.matches) void play(target > 0);
  }
  reducedMotion.addEventListener("change", motionChanged);

  return {
    play,
    dispose() {
      finish();
      reducedMotion.removeEventListener("change", motionChanged);
    },
  };
}

export type BookTurnDirection = "rtl" | "ltr";

/**
 * 独立于开合 SMIL 时间轴的 SVG 书页翻动控制器，支持脉冲翻页与拖拽跟手实时插值。
 * - `rtl`：视觉上从右向左翻页（横排 LTR 下一页 / 竖排 RTL 上一页）
 * - `ltr`：视觉上从左向右翻页（竖排 RTL 下一页 / 横排 LTR 上一页）
 */
export function createBookTurnController(svg: SVGSVGElement, prefix: string) {
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  const layer = svg.querySelector<SVGGElement>(`#${prefix}-book-turn-leaf-layer`);
  const pivot = svg.querySelector<SVGGElement>(`#${prefix}-book-turn-leaf-pivot`);
  const castShadow = svg.querySelector<SVGGElement>(`#${prefix}-book-turn-cast-shadow`);
  const sheet = svg.querySelector<SVGPathElement>(`#${prefix}-book-turn-leaf-sheet`);

  let raf = 0;
  let activeDirection: BookTurnDirection = "rtl";
  let currentProgress = 0;
  let animStart = 0;
  let animDuration = 200;
  let startProgress = 0;
  let targetProgress = 0;

  function applyFrame(direction: BookTurnDirection, rawProgress: number) {
    if (!layer || !pivot) return;
    const p = Math.max(0, Math.min(1, rawProgress));
    currentProgress = p;
    if (p <= 0.001 || p >= 0.999) {
      layer.setAttribute("opacity", "0");
      pivot.setAttribute("transform", "scale(1 1)");
      if (castShadow) castShadow.setAttribute("opacity", "0");
      return;
    }

    const theta = (direction === "rtl" ? p : 1 - p) * Math.PI;
    const cos = Math.cos(theta);
    const sin = Math.sin(theta);
    const sign = cos >= 0 ? 1 : -1;
    const scaleX = Math.abs(cos) < 0.04 ? sign * 0.04 : cos;
    const scaleY = 1 + 0.045 * sin;
    const skewY = -14 * sin * sign;
    const liftY = -6.5 * sin;
    const edgeFade = Math.min(1, p / 0.08, (1 - p) / 0.08);

    layer.setAttribute("opacity", edgeFade.toFixed(3));
    pivot.setAttribute(
      "transform",
      `translate(0 ${liftY.toFixed(2)}) skewY(${skewY.toFixed(2)}) scale(${scaleX.toFixed(4)} ${scaleY.toFixed(4)})`,
    );
    if (sheet) {
      sheet.setAttribute("fill-opacity", (0.94 + 0.06 * Math.abs(cos)).toFixed(3));
    }
    if (castShadow) {
      castShadow.setAttribute("transform", `translate(296 380) scale(${sign} 1) translate(-296 -380)`);
      castShadow.setAttribute("opacity", (0.65 * sin * edgeFade).toFixed(3));
    }
  }

  function stopAnim() {
    if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
    }
  }

  function step(now: number) {
    const elapsed = now - animStart;
    const ratio = animDuration <= 0 ? 1 : Math.min(1, elapsed / animDuration);
    const eased = 1 - Math.pow(1 - ratio, 3);
    const p = startProgress + (targetProgress - startProgress) * eased;
    applyFrame(activeDirection, p);
    if (ratio < 1) {
      raf = requestAnimationFrame(step);
    } else {
      raf = 0;
      applyFrame(activeDirection, 0);
    }
  }

  function animateTo(direction: BookTurnDirection, from: number, to: number, durationMs: number) {
    stopAnim();
    activeDirection = direction;
    if (reducedMotion.matches) {
      applyFrame(direction, 0);
      return;
    }
    startProgress = from;
    targetProgress = to;
    animDuration = Math.max(80, durationMs);
    animStart = performance.now();
    applyFrame(direction, from);
    raf = requestAnimationFrame(step);
  }

  function trigger(direction: BookTurnDirection, durationMs = 200) {
    // 连续快速翻页时若已过半则立即从新页起翻，否则顺滑接续
    const from = raf && activeDirection === direction && currentProgress < 0.45
      ? Math.max(0.06, currentProgress * 0.5)
      : 0.04;
    animateTo(direction, from, 1, durationMs);
  }

  function scrub(direction: BookTurnDirection, progress: number) {
    stopAnim();
    if (reducedMotion.matches) {
      applyFrame(direction, 0);
      return;
    }
    activeDirection = direction;
    applyFrame(direction, progress);
  }

  function settle(direction: BookTurnDirection, complete: boolean, durationMs = 150) {
    if (currentProgress <= 0.001 || currentProgress >= 0.999) {
      applyFrame(direction, 0);
      return;
    }
    animateTo(direction, currentProgress, complete ? 1 : 0, durationMs);
  }

  return {
    trigger,
    scrub,
    settle,
    dispose() {
      stopAnim();
      applyFrame(activeDirection, 0);
    },
  };
}
