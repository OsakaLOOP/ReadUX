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
      // 限制单帧时间步长，避免加载书籍主线程繁忙时一次跳过大量帧导致视觉卡顿
      const delta = Math.min(48, Math.max(0, timestamp - lastTimestamp));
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
  const castShadow = svg.querySelector<SVGPathElement>(`#${prefix}-book-turn-cast-shadow`);
  const sheet = svg.querySelector<SVGPathElement>(`#${prefix}-book-turn-leaf-sheet`);
  const lines = svg.querySelector<SVGPathElement>(`#${prefix}-book-turn-leaf-lines`);
  const backWing = svg.querySelector<SVGGElement>(`#${prefix}-book-back-cover-wing`);
  const frontWing = svg.querySelector<SVGGElement>(`#${prefix}-book-front-cover-wing`);

  let raf = 0;
  let activeDirection: BookTurnDirection = "rtl";
  let currentProgress = 0;
  let animStart = 0;
  let animDuration = 380;
  let startProgress = 0;
  let targetProgress = 0;
  let useInOutEasing = true;
  let lastFillSide: "front" | "back" | null = null;
  let linesCleared = true;

  function f(n: number): string {
    return n.toFixed(1);
  }

  function resetWings() {
    backWing?.removeAttribute("transform");
    frontWing?.removeAttribute("transform");
  }

  function applyFrame(direction: BookTurnDirection, rawProgress: number) {
    if (!layer || !sheet) return;
    const p = Math.max(0, Math.min(1, rawProgress));
    currentProgress = p;
    if (p <= 0.002 || p >= 0.998) {
      layer.setAttribute("opacity", "0");
      sheet.setAttribute("d", "");
      lastFillSide = null;
      if (lines && !linesCleared) {
        lines.setAttribute("d", "");
        linesCleared = true;
      }
      if (castShadow) {
        castShadow.setAttribute("d", "");
        castShadow.setAttribute("opacity", "0");
      }
      resetWings();
      return;
    }

    const theta = (direction === "rtl" ? p : 1 - p) * Math.PI;
    const u = Math.cos(theta);
    const lift = Math.sin(theta);
    const motionLag = direction === "rtl" ? 1 : -1;

    // 书页底缘锚定于书脊并藏于封皮内侧，上缘顺三阶贝塞尔弧线跃出顶边并在暗色兜帽前清晰翻折
    const spBotX = 296;
    const spBotY = 294;
    const spTopX = 296 + motionLag * 4 * lift;
    const spTopY = 280 - 44 * lift;
    const tipX = 296 + 105 * u + motionLag * 14 * Math.pow(lift, 1.25);
    const tipY = 266 - 88 * lift;
    const outBotX = 296 + 106 * u + motionLag * 4 * lift;
    const outBotY = 288 - 18 * lift;

    const topC1X = spTopX + (tipX - spTopX) * 0.34 - motionLag * 6 * lift;
    const topC1Y = spTopY + (tipY - spTopY) * 0.28 - 18 * (0.65 + 0.35 * lift);
    const topC2X = spTopX + (tipX - spTopX) * 0.72 + motionLag * 10 * lift;
    const topC2Y = spTopY + (tipY - spTopY) * 0.78 - 14 * (0.5 + 0.5 * lift);

    const sideCX = (tipX + outBotX) / 2 + motionLag * 10 * lift + u * 5;
    const sideCY = (tipY + outBotY) / 2;

    const botC1X = outBotX + (spBotX - outBotX) * 0.32;
    const botC1Y = outBotY + (spBotY - outBotY) * 0.35 - 6 * lift;
    const botC2X = outBotX + (spBotX - outBotX) * 0.68;
    const botC2Y = outBotY + (spBotY - outBotY) * 0.72 - 3 * lift;

    const leafPath = [
      `M ${f(spBotX)} ${f(spBotY)}`,
      `L ${f(spTopX)} ${f(spTopY)}`,
      `C ${f(topC1X)} ${f(topC1Y)}, ${f(topC2X)} ${f(topC2Y)}, ${f(tipX)} ${f(tipY)}`,
      `Q ${f(sideCX)} ${f(sideCY)}, ${f(outBotX)} ${f(outBotY)}`,
      `C ${f(botC1X)} ${f(botC1Y)}, ${f(botC2X)} ${f(botC2Y)}, ${f(spBotX)} ${f(spBotY)}`,
      "Z",
    ].join(" ");

    const edgeFade = Math.min(1, p / 0.06, (1 - p) / 0.06);
    layer.setAttribute("opacity", edgeFade.toFixed(3));
    sheet.setAttribute("d", leafPath);
    const fillSide = u >= 0 ? "front" : "back";
    if (fillSide !== lastFillSide) {
      lastFillSide = fillSide;
      sheet.setAttribute(
        "fill",
        fillSide === "front" ? `url(#${prefix}-book-turn-leaf-grad)` : `url(#${prefix}-book-turn-leaf-back-grad)`,
      );
    }

    if (lines) {
      const faceVis = Math.min(1, Math.max(0, (Math.abs(u) - 0.14) / 0.25));
      if (faceVis > 0.02) {
        linesCleared = false;
        const linePaths: string[] = [];
        for (const tV of [0.38, 0.64]) {
          const lx1 = spTopX + (spBotX - spTopX) * tV + (tipX - spTopX) * 0.22;
          const ly1 = spTopY + (spBotY - spTopY) * tV + (tipY - spTopY) * 0.22 - 8 * (1 - tV);
          const lx2 = spTopX + (spBotX - spTopX) * tV + (tipX - spTopX) * 0.78 + motionLag * 6 * lift * (1 - tV);
          const ly2 = spTopY + (spBotY - spTopY) * tV + (tipY - spTopY) * 0.78 - 6 * (1 - tV);
          const lcx = (lx1 + lx2) / 2;
          const lcy = (ly1 + ly2) / 2 - 5 * (1 - tV * 0.5);
          linePaths.push(`M ${f(lx1)} ${f(ly1)} Q ${f(lcx)} ${f(lcy)}, ${f(lx2)} ${f(ly2)}`);
        }
        lines.setAttribute("d", linePaths.join(" "));
        lines.setAttribute("stroke-opacity", (0.5 * faceVis).toFixed(3));
      } else if (!linesCleared) {
        lines.setAttribute("d", "");
        linesCleared = true;
      }
    }

    if (castShadow) {
      const shSpan = Math.max(18, Math.abs(tipX - 296) * 0.85);
      const shSign = u >= 0 ? 1 : -1;
      const shEndX = 296 + shSign * shSpan;
      const shMidX = 296 + shSign * shSpan * 0.55;
      castShadow.setAttribute(
        "d",
        `M 296 291 Q ${f(shMidX)} 264, ${f(shEndX)} 274 L ${f(shEndX)} 288 Q ${f(shMidX)} 282, 296 296 Z`,
      );
      castShadow.setAttribute("opacity", (0.28 * lift * edgeFade).toFixed(3));
    }

    // 封底与封面随书页翻动产生微幅联动倾角，增强物理手感
    const backTilt = -1.7 * lift * (u < 0 ? 1 : 0.35);
    const frontTilt = 1.7 * lift * (u >= 0 ? 1 : 0.35);
    backWing?.setAttribute("transform", `rotate(${backTilt.toFixed(2)} 296 380)`);
    frontWing?.setAttribute("transform", `rotate(${frontTilt.toFixed(2)} 296 380)`);
  }

  function stopAnim() {
    if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
    }
  }

  function step(now: number) {
    if (animStart === 0) animStart = now;
    const elapsed = now - animStart;
    const ratio = animDuration <= 0 ? 1 : Math.min(1, elapsed / animDuration);
    const eased = useInOutEasing
      ? (ratio < 0.5 ? 4 * ratio * ratio * ratio : 1 - Math.pow(-2 * ratio + 2, 3) / 2)
      : (1 - Math.pow(1 - ratio, 3));
    const p = startProgress + (targetProgress - startProgress) * eased;
    applyFrame(activeDirection, p);
    if (ratio < 1) {
      raf = requestAnimationFrame(step);
    } else {
      raf = 0;
      applyFrame(activeDirection, 0);
    }
  }

  function animateTo(
    direction: BookTurnDirection,
    from: number,
    to: number,
    durationMs: number,
    inOut = true,
  ) {
    stopAnim();
    activeDirection = direction;
    if (reducedMotion.matches) {
      applyFrame(direction, 0);
      return;
    }
    startProgress = from;
    targetProgress = to;
    animDuration = Math.max(120, durationMs);
    useInOutEasing = inOut;
    // 在首个 rAF 回调再锚定起始时刻，防止同步翻页 DOM/分页工作挤占首帧时间导致丢帧
    animStart = 0;
    applyFrame(direction, from);
    raf = requestAnimationFrame(step);
  }

  function trigger(direction: BookTurnDirection, durationMs = 380) {
    // 连续快速翻页时若尚未过半则顺滑接续，已过半则从新页起翻完整弧线
    const from = raf && activeDirection === direction && currentProgress < 0.42
      ? Math.max(0.04, currentProgress * 0.55)
      : 0.02;
    animateTo(direction, from, 1, durationMs, true);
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

  function settle(direction: BookTurnDirection, complete: boolean, durationMs = 200) {
    if (currentProgress <= 0.002 || currentProgress >= 0.998) {
      applyFrame(direction, 0);
      return;
    }
    animateTo(direction, currentProgress, complete ? 1 : 0, durationMs, false);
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
