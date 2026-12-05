import assert from "node:assert/strict";
import test from "node:test";
import { buildSearchHitPreviews, findTextMatches, findTextMatchesDetailed } from "../find.ts";
import { buildSelectionsMarkdown, formatCompactDateTime } from "../exportNotes.ts";
import { normalizeAppearance, readingEstimate } from "../reading.ts";
import {
  clampCrossPageRange,
  extendCrossPageSelection,
  startCrossPageSelection,
} from "./crossPageSelection.ts";
import { extractBlocksPlainText, resolveFootnoteTarget } from "./footnote.ts";
import { classifyTap } from "./gestures.ts";
import { ReadingHistoryStack } from "./history.ts";
import {
  buildChapterNavPoints,
  buildScrubberTicks,
  parseJumpInput,
  resolveAdjacentChapter,
} from "./navigation.ts";
import { BookPaginationIndex } from "./paginator.ts";
import {
  calibrateReadingSpeed,
  formatElapsedDuration,
  ReadingActivityTracker,
} from "./readingStats.ts";

test("findTextMatches handles supplementary plane characters and case-insensitive search", () => {
  const text = "𠀋Alphaの夜とalphaの朝𠀋";
  const exact = findTextMatches(text, "alpha");
  assert.deepEqual(exact, [{ start: 9, end: 14 }]);

  const ci = findTextMatchesDetailed(text, "ALPHA", { caseInsensitive: true });
  assert.equal(ci.truncated, false);
  assert.deepEqual(ci.matches, [
    { start: 1, end: 6 },
    { start: 9, end: 14 },
  ]);

  const chars = Array.from(text);
  const previews = buildSearchHitPreviews(
    chars,
    ci.matches,
    () => "第一章",
    (offset) => offset + 1,
    4,
    4,
  );
  assert.equal(previews[0].match, "Alpha");
  assert.equal(previews[0].chapterTitle, "第一章");
  assert.equal(previews[0].pageNumber, 2);
});

test("classifyTap prioritizes top/bottom chrome edge bands in hidden immersive mode", () => {
  const cfg = {
    progression: "ltr",
    viewportWidth: 1000,
    tapZoneTurnPage: true,
    wheelTurnPage: true,
    immersiveChrome: true,
  };
  // 满页正文命中时，点击顶部 20px 热区仍可唤出控制栏
  const topHit = classifyTap(
    {
      clientX: 500,
      viewportLeft: 0,
      clientY: 20,
      viewportTop: 0,
      viewportHeight: 800,
      chromeVisible: false,
      hitTextOrCapsule: true,
      pointerType: "mouse",
    },
    cfg,
  );
  assert.deepEqual(topHit, { kind: "toggle-chrome" });

  // 非热区命中正文仍优先查词
  const bodyHit = classifyTap(
    {
      clientX: 500,
      viewportLeft: 0,
      clientY: 400,
      viewportTop: 0,
      viewportHeight: 800,
      chromeVisible: false,
      hitTextOrCapsule: true,
      pointerType: "mouse",
    },
    cfg,
  );
  assert.deepEqual(bodyHit, { kind: "lookup" });
});

test("ReadingHistoryStack exposes lastForwardEntry symmetrically", () => {
  const stack = new ReadingHistoryStack();
  stack.push({ charOffset: 100, label: "第一章" });
  const backTarget = stack.back({ charOffset: 500, label: "第三章" });
  assert.equal(backTarget?.charOffset, 100);
  assert.equal(stack.canForward, true);
  assert.equal(stack.lastForwardEntry?.label, "第三章");
  const forwardTarget = stack.forward({ charOffset: 100, label: "第一章" });
  assert.equal(forwardTarget?.charOffset, 500);
  assert.equal(stack.lastForwardEntry, undefined);
});

test("navigation builds chapter points, adjacent jumps, scrubber ticks, and jump input parsing", () => {
  const sections = [
    { id: "s1", role: "content", charRange: [0, 2000], blocks: [] },
    { id: "s2", role: "content", charRange: [2000, 6000], blocks: [] },
    { id: "s3", role: "content", charRange: [6000, 9000], blocks: [] },
  ];
  const index = new BookPaginationIndex(sections, 500);
  const toc = [
    { id: "c1", title: "一", level: 1, sectionId: "s1", charOffset: 0, children: [] },
    { id: "c2", title: "二", level: 1, sectionId: "s2", charOffset: 2000, children: [] },
    { id: "c3", title: "三", level: 1, sectionId: "s3", charOffset: 6000, children: [] },
  ];
  const points = buildChapterNavPoints(toc, [], sections, index);
  assert.equal(points.length, 3);
  assert.equal(resolveAdjacentChapter(points, 2500, -1)?.id, "c1");
  assert.equal(resolveAdjacentChapter(points, 2500, 1)?.id, "c3");
  assert.equal(resolveAdjacentChapter(points, 0, -1), null);

  const ticks = buildScrubberTicks(points, index.getTotalPages());
  assert.ok(ticks.length >= 1);

  assert.deepEqual(parseJumpInput("12", "page", 20, 9000), {
    kind: "page",
    globalPageIndex: 11,
    pageNumber: 12,
  });
  const pct = parseJumpInput("50%", "page", 20, 9000);
  assert.equal(pct.kind, "percent");
  assert.equal(pct.charOffset, 4500);
  assert.equal(parseJumpInput("99", "page", 20, 9000).kind, "invalid");
});

test("ReadingActivityTracker excludes idle time and jumps while calibrating speed", () => {
  assert.equal(calibrateReadingSpeed(0, 0), 400);
  assert.equal(calibrateReadingSpeed(3000, 600), 333);

  const tracker = new ReadingActivityTracker(1_000);
  // 正常读完一页 500 字，耗时 60 秒
  tracker.recordPageTurn(500, true, 61_000);
  // 随后长时间挂机 10 分钟（超过 120s 空闲阈值）
  tracker.tick(661_000);
  // 目录大跨度跳转不计入速度样本
  tracker.recordJump(662_000);

  const flushed = tracker.flush(663_000);
  assert.equal(flushed.pagesRead, 1);
  assert.equal(flushed.speedChars, 500);
  assert.equal(flushed.speedSeconds, 60);
  assert.ok(flushed.activeSeconds <= 65);
  assert.equal(formatElapsedDuration(3720), "1 小时 2 分钟");

  const est = readingEstimate(0, 800, new Date(0), 200);
  assert.equal(est.remainingMinutes, 4);
});

test("crossPageSelection clamps range and handles backward extension", () => {
  const s0 = startCrossPageSelection(100, 120);
  const s1 = extendCrossPageSelection(s0, 300, 350);
  assert.deepEqual(s1.resolvedRange, [100, 350]);

  const sBack = extendCrossPageSelection(s0, 20, 40);
  assert.deepEqual(sBack.resolvedRange, [20, 120]);

  assert.deepEqual(clampCrossPageRange(10, 20, 9999, 10000, 500), [10, 510]);
});

test("resolveFootnoteTarget finds nested aside blocks and extracts plain text", () => {
  const sections = [
    {
      id: "sec-notes",
      role: "backmatter",
      charRange: [1000, 1060],
      blocks: [
        {
          kind: "aside",
          id: "fn-wrap",
          charRange: [1000, 1060],
          anchorIds: ["fn-1"],
          children: [
            {
              kind: "paragraph",
              id: "fn-p1",
              charRange: [1000, 1030],
              inlines: [
                { kind: "text", text: "注：", charRange: [1000, 1002] },
                {
                  kind: "mark",
                  marks: ["em"],
                  charRange: [1002, 1008],
                  children: [{ kind: "text", text: "詳解", charRange: [1002, 1004] }],
                },
              ],
            },
          ],
        },
      ],
    },
  ];
  const resolved = resolveFootnoteTarget(sections, 0, "sec-notes", "fn-1", () => 42);
  assert.ok(resolved);
  assert.equal(resolved.pageNumber, 42);
  assert.equal(resolved.blocks.length, 1);
  assert.equal(extractBlocksPlainText(resolved.blocks), "注：詳解");
});

test("exportNotes builds chapter-grouped markdown and appearance normalizes new fields", () => {
  const md = buildSelectionsMarkdown({
    bookTitle: "テスト本",
    author: "著者",
    selections: [
      {
        book_id: "b1",
        text_version: "v1",
        start: 10,
        end: 20,
        surface: "雨の夜だった。",
        base_form: "雨の夜だった。",
        reading: "",
        note: "情景描写",
        color: "blue",
        created_at: "2026-12-03T01:00:00Z",
      },
    ],
    resolveChapter: () => "第一章",
    pageNumberForOffset: () => 5,
    exportedAt: new Date("2026-12-03T02:00:00Z"),
  });
  assert.match(md, /# テスト本/);
  assert.match(md, /## 第一章/);
  assert.match(md, /> 雨の夜だった。/);
  assert.match(md, /笔记：情景描写/);
  assert.match(md, /P\.5 · 蓝色/);
  assert.ok(formatCompactDateTime("2026-12-03T01:00:00Z", new Date("2026-12-03T02:00:00Z")).length > 0);

  const norm = normalizeAppearance({ statusBarMode: "minimal", showRunningHeader: false });
  assert.equal(norm.statusBarMode, "minimal");
  assert.equal(norm.showRunningHeader, false);
  assert.equal(norm.lastHighlightColor, "yellow");
});
