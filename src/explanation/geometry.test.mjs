import assert from "node:assert/strict";
import test from "node:test";
import { explanationPanelWidth, isWithinPanelGroupTriangle, measureIntrinsicPanel, particlePopoverStyle, placeExplanationPanels } from "./geometry.ts";

const rect = (left, top, width, height) => ({
  left,
  top,
  right: left + width,
  bottom: top + height,
  width,
  height,
});

const overlaps = (left, right) => (
  Math.max(left.left, right.left) < Math.min(left.left + left.width, right.right)
  && Math.max(left.top, right.top) < Math.min(left.top + left.height, right.bottom)
);

test("布局读取内容固有高度而不是受约束的外框高度", () => {
  const constrained = measureIntrinsicPanel({
    getBoundingClientRect: () => rect(0, 0, 420, 300),
    scrollHeight: 980,
  });
  const differentlyConstrained = measureIntrinsicPanel({
    getBoundingClientRect: () => rect(0, 0, 420, 420),
    scrollHeight: 980,
  });
  assert.deepEqual(constrained, { width: 420, height: 980 });
  assert.deepEqual(differentlyConstrained, constrained);

  const anchor = rect(430, 386, 40, 28);
  const viewport = { width: 900, height: 800 };
  assert.deepEqual(
    placeExplanationPanels(anchor, anchor, constrained, viewport),
    placeExplanationPanels(anchor, anchor, differentlyConstrained, viewport),
  );
});

test("单面板保持在视口内且不遮挡语素", () => {
  const anchor = rect(380, 360, 42, 28);
  const placement = placeExplanationPanels(anchor, anchor, { width: 420, height: 360 }, { width: 900, height: 720 });
  assert.equal(overlaps(placement.component, anchor), false);
  assert.ok(placement.component.left >= 12);
  assert.ok(placement.component.top >= 12);
  assert.ok(placement.component.left + placement.component.width <= 888);
  assert.ok(placement.component.top + placement.component.height <= 708);
});

test("16:9 视口中双面板强制左右捆绑并限制高度", () => {
  const anchor = rect(920, 520, 80, 30);
  const placement = placeExplanationPanels(
    anchor,
    anchor,
    { width: 420, height: 1200 },
    { width: 1920, height: 1080 },
    { width: 420, height: 900 },
  );
  assert.ok(placement.whole);
  assert.equal(placement.whole.top, placement.component.top);
  assert.equal(placement.whole.left + placement.whole.width + 10, placement.component.left);
  assert.equal(placement.whole.maxHeight, placement.component.maxHeight);
  assert.ok(placement.component.maxHeight <= 480);
  assert.equal(overlaps(placement.whole, placement.component), false);
  assert.equal(overlaps(placement.whole, anchor), false);
  assert.equal(overlaps(placement.component, anchor), false);
});

test("上方双面板组以最高面板底边与锚点保持间距", () => {
  const anchor = rect(740, 650, 60, 28);
  const placement = placeExplanationPanels(
    anchor,
    anchor,
    { width: 365, height: 180 },
    { width: 1600, height: 900 },
    { width: 365, height: 420 },
  );
  assert.ok(placement.whole);
  assert.equal(placement.whole.top, placement.component.top);
  assert.equal(placement.whole.top + placement.whole.height, anchor.top - 10);
  assert.equal(placement.component.top + placement.component.height < anchor.top - 10, true);
});

test("较短气泡下方的过渡三角形保持气泡组打开", () => {
  const tallLeft = rect(80, 120, 365, 420);
  const shortRight = rect(455, 120, 300, 180);
  assert.equal(isWithinPanelGroupTriangle(455, 540, tallLeft, shortRight), true);
  assert.equal(isWithinPanelGroupTriangle(605, 420, tallLeft, shortRight), true);
  assert.equal(isWithinPanelGroupTriangle(605, 421, tallLeft, shortRight), false);
  assert.equal(isWithinPanelGroupTriangle(756, 300, tallLeft, shortRight), false);

  const shortLeft = rect(80, 120, 300, 180);
  const tallRight = rect(390, 120, 365, 420);
  assert.equal(isWithinPanelGroupTriangle(380, 540, shortLeft, tallRight), true);
  assert.equal(isWithinPanelGroupTriangle(230, 420, shortLeft, tallRight), true);
  assert.equal(isWithinPanelGroupTriangle(230, 421, shortLeft, tallRight), false);
});

test("靠近水平边界时只平移整个双面板组", () => {
  const viewport = { width: 1920, height: 1080 };
  for (const anchor of [rect(8, 700, 60, 28), rect(1850, 700, 60, 28)]) {
    const placement = placeExplanationPanels(
      anchor,
      anchor,
      { width: 420, height: 300 },
      viewport,
      { width: 420, height: 280 },
    );
    assert.ok(placement.whole);
    assert.equal(placement.whole.top, placement.component.top);
    assert.equal(placement.whole.left + placement.whole.width + 10, placement.component.left);
    assert.ok(placement.whole.left >= 12);
    assert.ok(placement.component.left + placement.component.width <= 1908);
  }
});

test("窄屏安全收窄时仍保持左右捆绑", () => {
  assert.equal(explanationPanelWidth(360, true), 163);
  const anchor = rect(150, 320, 60, 28);
  const placement = placeExplanationPanels(
    anchor,
    anchor,
    { width: 336, height: 240 },
    { width: 360, height: 720 },
    { width: 336, height: 220 },
  );
  assert.ok(placement.whole);
  assert.equal(placement.whole.top, placement.component.top);
  assert.equal(placement.whole.left + placement.whole.width + 10, placement.component.left);
  assert.ok(placement.component.left + placement.component.width <= 348);
  assert.equal(overlaps(placement.whole, placement.component), false);
  assert.equal(overlaps(placement.whole, anchor), false);
  assert.equal(overlaps(placement.component, anchor), false);
});

test("助词气泡应用布局宽高与 maxHeight 约束且不遮挡下方与上方锚点", () => {
  const viewport = { width: 1280, height: 800 };
  const lowerAnchor = rect(520, 440, 24, 28);
  const tallPlacement = placeExplanationPanels(
    lowerAnchor,
    lowerAnchor,
    { width: 420, height: 620 },
    viewport,
  ).component;
  assert.equal(tallPlacement.top + tallPlacement.maxHeight <= lowerAnchor.top - 10, true);
  assert.deepEqual(
    particlePopoverStyle({
      docked: false,
      x: tallPlacement.left,
      y: tallPlacement.top,
      width: tallPlacement.width,
      maxHeight: tallPlacement.maxHeight,
      viewport,
    }),
    {
      left: `${tallPlacement.left}px`,
      top: `${tallPlacement.top}px`,
      width: `${tallPlacement.width}px`,
      maxHeight: `${tallPlacement.maxHeight}px`,
    },
  );

  const shortPlacement = placeExplanationPanels(
    lowerAnchor,
    lowerAnchor,
    { width: 420, height: 180 },
    viewport,
  ).component;
  assert.equal(shortPlacement.top + shortPlacement.height, lowerAnchor.top - 10);
  assert.equal(overlaps(shortPlacement, lowerAnchor), false);

  const bottomAnchor = rect(520, 740, 24, 28);
  const flipped = placeExplanationPanels(
    bottomAnchor,
    bottomAnchor,
    { width: 420, height: 320 },
    viewport,
  ).component;
  assert.equal(flipped.top + flipped.height <= bottomAnchor.top - 10, true);
  assert.equal(overlaps(flipped, bottomAnchor), false);

  assert.deepEqual(
    particlePopoverStyle({
      docked: true,
      x: 100,
      y: 200,
      width: 420,
      maxHeight: 300,
      viewport,
    }),
    {},
  );
});

test("竖排模式下悬浮气泡定位于锚点较宽一侧且不遮挡竖列", () => {
  const viewport = { width: 1280, height: 800 };
  const anchor = { left: 900, right: 936, top: 180, bottom: 320, width: 36, height: 140 };
  const placed = placeExplanationPanels(
    anchor,
    anchor,
    { width: 320, height: 260 },
    viewport,
    { width: 320, height: 240 },
    "vertical-rl",
  );
  assert.ok(placed.whole);
  assert.ok(placed.component.left + placed.component.width <= anchor.left);
  assert.ok(placed.whole.left + placed.whole.width <= anchor.left);
});
