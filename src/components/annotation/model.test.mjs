import assert from "node:assert/strict";
import test from "node:test";
import {
  analyzeOptionColumns,
  buildSentenceSegments,
  resolveNextFocusId,
} from "./model.ts";

function makeDetail(id, options, extra = {}) {
  return {
    id,
    sentence_start: 10,
    status: "pending",
    selected_option_id: null,
    suggestion: null,
    reason: null,
    note: "",
    sentence: { sentence_text: "家で本を読む。" },
    point: {
      target_char_range: [11, 12],
      head_char_range: [14, 16],
      initial_tier: "fast_local",
      options,
      candidate_heads: [],
      ...extra,
    },
  };
}

test("buildSentenceSegments splits target and hovered candidate head highlights", () => {
  const d = makeDetail(
    1,
    [
      { option_id: "h1", label: "読む", gloss: "", is_fallback: true },
      { option_id: "h2", label: "本", gloss: "", is_fallback: false },
    ],
    {
      candidate_heads: [
        { option_id: "h1", head_char_range: [14, 16] },
        { option_id: "h2", head_char_range: [12, 13] },
      ],
    },
  );
  const segDefault = buildSentenceSegments(d);
  assert.deepEqual(segDefault, [
    { text: "家", kind: "" },
    { text: "で", kind: "target" },
    { text: "本を", kind: "" },
    { text: "読む", kind: "head" },
    { text: "。", kind: "" },
  ]);

  const segHovered = buildSentenceSegments(d, "h2");
  assert.deepEqual(segHovered, [
    { text: "家", kind: "" },
    { text: "で", kind: "target" },
    { text: "本", kind: "head" },
    { text: "を読む。", kind: "" },
  ]);
});

test("analyzeOptionColumns returns shared headers only when all rows match", () => {
  const optsA = [
    { option_id: "loc", label: "场所", gloss: "地点", is_fallback: true },
    { option_id: "means", label: "手段", gloss: "工具", is_fallback: false },
  ];
  const optsB = [
    { option_id: "loc", label: "场所", gloss: "地点", is_fallback: false },
    { option_id: "means", label: "手段", gloss: "工具", is_fallback: true },
  ];
  const optsC = [
    { option_id: "h1", label: "読む", gloss: "", is_fallback: true },
    { option_id: "h2", label: "見る", gloss: "", is_fallback: false },
    { option_id: "h3", label: "書く", gloss: "", is_fallback: false },
  ];

  const shared = analyzeOptionColumns([makeDetail(1, optsA), makeDetail(2, optsB)]);
  assert.equal(shared.maxOptions, 2);
  assert.equal(shared.sharedHeaders?.length, 2);
  assert.deepEqual(
    shared.sharedHeaders?.map((o) => o.label),
    ["场所", "手段"],
  );

  const mixed = analyzeOptionColumns([makeDetail(1, optsA), makeDetail(3, optsC)]);
  assert.equal(mixed.maxOptions, 3);
  assert.equal(mixed.sharedHeaders, null);
});

test("resolveNextFocusId handles filtered removal and background extraction appends", () => {
  // 待标注页签中当前项已移除，且后续行被后台提取追加了新行
  const nextFromPending = resolveNextFocusId(
    [{ id: 1 }, { id: 3 }, { id: 4 }, { id: 99 }],
    2,
    1,
    3,
  );
  assert.equal(nextFromPending, 3);

  // 删除最后一项时回退到新的末项
  const lastRemoved = resolveNextFocusId([{ id: 1 }, { id: 2 }], 3, 2, undefined);
  assert.equal(lastRemoved, 2);

  // 在“全部”页签中当前项仍存在时跳转到下一条
  const stayInAll = resolveNextFocusId([{ id: 1 }, { id: 2 }, { id: 3 }], 2, 1, 3);
  assert.equal(stayInAll, 3);
});
