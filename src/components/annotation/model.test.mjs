import assert from "node:assert/strict";
import test from "node:test";
import {
  adjustOptionPercent,
  analyzeOptionColumns,
  applyEqualSplit,
  applyRatioPreset,
  buildSentenceSegments,
  countLlmExportStatuses,
  dominantOptionId,
  filterLlmExportRows,
  formatLlmCompactJsonl,
  formatLlmReadableText,
  nextRandomSeed,
  normalizePageQueryResponse,
  percentsToScores,
  resolveNextFocusId,
  scoresToPercents,
  sortAnnotationRows,
  toggleDistributionOption,
} from "./model.ts";

function makeDetail(id, options, extra = {}) {
  return {
    id,
    sentence_start: 10,
    status: "pending",
    selected_option_id: null,
    confidence_scores: null,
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
  const nextFromPending = resolveNextFocusId(
    [{ id: 1 }, { id: 3 }, { id: 4 }, { id: 99 }],
    2,
    1,
    3,
  );
  assert.equal(nextFromPending, 3);

  const lastRemoved = resolveNextFocusId([{ id: 1 }, { id: 2 }], 3, 2, undefined);
  assert.equal(lastRemoved, 2);

  const stayInAll = resolveNextFocusId([{ id: 1 }, { id: 2 }, { id: 3 }], 2, 1, 3);
  assert.equal(stayInAll, 3);
});

test("confidence distribution presets, toggling, and renormalization always sum to 100%", () => {
  const ids = ["loc", "means", "cause"];

  // Shift+点击第二项时自动按 7:3 拆分
  const toggled = toggleDistributionOption(undefined, ids, "cause", "loc");
  assert.deepEqual(toggled, { loc: 70, cause: 30 });

  // 再加入第三项并验证均分
  const withThird = toggleDistributionOption(toggled, ids, "means");
  assert.equal(withThird.loc + withThird.means + withThird.cause, 100);
  assert.equal(withThird.means, 30);

  const equal = applyEqualSplit(withThird, ids);
  assert.deepEqual(equal, { loc: 34, means: 33, cause: 33 });

  // 8:2 档位保留当前主次项并调整比例
  const preset82 = applyRatioPreset(toggled, ids, 80);
  assert.deepEqual(preset82, { loc: 80, cause: 20 });

  // 调整其中一项百分比时其余项自动按比例重归一化
  const adjusted = adjustOptionPercent({ loc: 60, means: 20, cause: 20 }, ids, "loc", 50);
  assert.deepEqual(adjusted, { loc: 50, means: 25, cause: 25 });

  // 归零某项时将其移出分布，余项升至 100%
  const zeroed = adjustOptionPercent(adjusted, ids, "cause", 0);
  assert.deepEqual(zeroed, { loc: 67, means: 33 });

  // 往返浮点转换精度保持总和 1.0 与主选一致性
  const floats = percentsToScores({ loc: 70, means: 30 });
  assert.deepEqual(floats, { loc: 0.7, means: 0.3 });
  assert.deepEqual(scoresToPercents(floats, ids), { loc: 70, means: 30 });
  assert.equal(dominantOptionId({ loc: 50, means: 50 }, ids, "means"), "means");
});

test("LLM minimal export includes context, spans, and disambiguation status without token noise", () => {
  const detail = {
    ...makeDetail(
      1,
      [
        { option_id: "loc", label: "场所", gloss: "地点", is_fallback: true },
        { option_id: "means", label: "手段", gloss: "工具", is_fallback: false },
      ],
    ),
    status: "confirmed",
    selected_option_id: "loc",
    confidence_scores: { loc: 0.7, means: 0.3 },
    note: "语境偏场所",
    sentence: {
      prev_sentence: "雨が降っていた。",
      sentence_text: "家で本を読む。",
      next_sentence: "静かな時間だった。",
    },
  };
  const items = [{ row: { layer: "relation", category: "で" }, detail }];
  const readable = formatLlmReadableText(items, {
    category: (id) => id,
    layer: () => "句法关系",
    status: () => "已确认",
  });
  assert.match(readable, /\[1\] 状态: 已确认 \| 类型: 句法关系 \(で\)/);
  assert.match(readable, /前句: 雨が降っていた。/);
  assert.match(readable, /本句: 家【で】本を〈読む〉。 \(目标\[1,2\]=で \| 挂靠\[4,6\]=読む\)/);
  assert.match(readable, /后句: 静かな時間だった。/);
  assert.match(readable, /结果: 场所 \(0\.70\) \/ 手段 \(0\.30\)/);
  assert.match(readable, /备注: 语境偏场所/);

  const jsonl = formatLlmCompactJsonl(items, (id) => id);
  const parsed = JSON.parse(jsonl);
  assert.equal(parsed.status, "confirmed");
  assert.equal(parsed.marked, "家【で】本を〈読む〉。");
  assert.deepEqual(parsed.target, { span: [1, 2], text: "で" });
  assert.deepEqual(parsed.head, { span: [4, 6], text: "読む" });
  assert.deepEqual(parsed.confidence_scores, { loc: 0.7, means: 0.3 });
  assert.equal("tokens" in parsed, false);
  assert.equal("decision_id" in parsed, false);
});

test("LLM export clearly marks literal_split option for split-to-underlying semantics", () => {
  const detail = makeDetail(2, [
    { option_id: "idiomatic", label: "构式整体", gloss: "固定语法化义项", is_fallback: true },
    { option_id: "literal_split", label: "非构式拆分", gloss: "恢复底层字面句法", is_fallback: false },
  ]);
  const items = [{ row: { layer: "construction", category: "construction.wake_dewa_nai" }, detail }];
  const readable = formatLlmReadableText(items, {
    category: (id) => id,
    layer: () => "构式义项",
    status: () => "待标注",
  });
  assert.match(readable, /非构式拆分\[非构式拆分，恢复底层句法\]/);

  const parsed = JSON.parse(formatLlmCompactJsonl(items, (id) => id));
  const splitOpt = parsed.options.find((o) => o.id === "literal_split");
  assert.equal(splitOpt?.literal_split, true);
  assert.equal(splitOpt?.effect, "split_to_underlying_relations");
});

test("sortAnnotationRows supports deterministic random order and normal restoration", () => {
  const rows = Array.from({ length: 12 }, (_, idx) => ({
    id: 100 + idx,
    offset: idx * 10,
  }));
  const shuffledInput = [...rows].reverse();

  const normal = sortAnnotationRows(shuffledInput, "normal", 1);
  assert.deepEqual(
    normal.map((r) => r.id),
    rows.map((r) => r.id),
  );

  const seedA = 424242;
  const randA1 = sortAnnotationRows(rows, "random", seedA);
  const randA2 = sortAnnotationRows(shuffledInput, "random", seedA);
  assert.deepEqual(
    randA1.map((r) => r.id),
    randA2.map((r) => r.id),
  );
  assert.notDeepEqual(
    randA1.map((r) => r.id),
    normal.map((r) => r.id),
  );

  const seedB = nextRandomSeed(seedA);
  assert.notEqual(seedB, seedA);
  const randB = sortAnnotationRows(rows, "random", seedB);
  assert.notDeepEqual(
    randA1.map((r) => r.id),
    randB.map((r) => r.id),
  );
});

test("filterLlmExportRows and countLlmExportStatuses support scope and status filters", () => {
  const rows = [
    { id: 1, status: "pending" },
    { id: 2, status: "confirmed" },
    { id: 3, status: "doubt" },
    { id: 4, status: "review" },
    { id: 5, status: "skipped" },
  ];
  const visible = rows.slice(0, 3);
  const filteredByScope = rows.slice(0, 4);

  assert.deepEqual(countLlmExportStatuses(rows), {
    all: 5,
    annotated: 2,
    pending: 1,
    review: 1,
    doubt: 1,
    confirmed: 1,
    skipped: 1,
  });

  assert.deepEqual(
    filterLlmExportRows({ scope: "current", status: "confirmed", current: rows[0], visible, filteredByScope, all: rows }).map((r) => r.id),
    [1],
  );
  assert.deepEqual(
    filterLlmExportRows({ scope: "page", status: "annotated", current: rows[0], visible, filteredByScope, all: rows }).map((r) => r.id),
    [2, 3],
  );
  assert.deepEqual(
    filterLlmExportRows({ scope: "scope", status: "confirmed", current: rows[0], visible, filteredByScope, all: rows }).map((r) => r.id),
    [2],
  );
  assert.deepEqual(
    filterLlmExportRows({ scope: "all", status: "skipped", current: rows[0], visible, filteredByScope, all: rows }).map((r) => r.id),
    [5],
  );
});

test("normalizePageQueryResponse merges top-level facets from open response and provides safe fallback", () => {
  const topFacets = {
    status_counts: { total: 12, pending: 5, review: 2, doubt: 1, confirmed: 3, skipped: 1 },
    categories: [{ category: "c1", layer: "construction", total: 12, count: 12 }],
    stale_unit_count: 2,
    clearable_stale_count: 0,
  };
  const fromOpen = normalizePageQueryResponse(
    { page: 0, page_size: 40, total: 12, rows: [], details: [] },
    topFacets,
  );
  assert.deepEqual(fromOpen.facets, topFacets);

  const missingAll = normalizePageQueryResponse({ page: 0, page_size: 40, total: 0, rows: [], details: [] });
  assert.equal(missingAll.facets.status_counts.total, 0);
  assert.deepEqual(missingAll.facets.categories, []);
});
