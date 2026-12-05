import assert from "node:assert/strict";
import test from "node:test";
import { capsuleRenderBlocks, groupCapsuleRuns, resolveCapsuleFocusRanges, splitCapsulesAtOffset, stemEndingHighlights } from "./capsuleRuns.ts";
import { morphologyHighlightForToken } from "./lookupPresentation.ts";
import { classifyInflection, inflectionStemAndEnding, volitionalStemAndEnding } from "./japaneseInflectionRanges.ts";

const parts = [
  { key: "prepare", text: "準備", range: [8, 10] },
  { key: "shi", text: "し", range: [10, 11] },
  { key: "ta", text: "た", range: [11, 12] },
];
const runs = [{ key: "plain", parts }];

test("整体词范围由一个查询容器覆盖全部片段", () => {
  const groups = groupCapsuleRuns(runs, [{ range: [8, 12], tone: "blue" }]);
  assert.equal(groups.length, 1);
  assert.equal(groups[0].active, true);
  assert.equal(groups[0].activeGroup, "8:12");
  assert.deepEqual(groups[0].runs[0].parts.map((part) => part.text), ["準備", "し", "た"]);
});

test("活用子范围只包裹对应连续片段", () => {
  const groups = groupCapsuleRuns(runs, [{ range: [10, 12], tone: "grammar" }]);
  assert.equal(groups.length, 2);
  assert.deepEqual(groups.map((group) => ({ active: group.active, text: group.runs.flatMap((run) => run.parts).map((part) => part.text).join("") })), [
    { active: false, text: "準備" },
    { active: true, text: "した" },
  ]);
});

test("相邻完整 ruby run 合并进同一个查询容器", () => {
  const groupedRuns = [
    { key: "first", reading: "じゅんび", parts: [parts[0]] },
    { key: "second", parts: parts.slice(1) },
  ];
  const groups = groupCapsuleRuns(groupedRuns, [{ range: [8, 12], tone: "blue" }]);
  assert.equal(groups.length, 1);
  assert.equal(groups[0].active, true);
  assert.equal(groups[0].runs.length, 2);
});

test("词干蓝色与语法黄色连续组合成一个活用词容器", () => {
  const inflected = [
    { key: "koroshi-kanji", text: "殺", range: [2, 3] },
    { key: "koroshi-kana", text: "し", range: [3, 4] },
    { key: "mashi-1", text: "ま", range: [4, 5] },
    { key: "mashi-2", text: "し", range: [5, 6] },
    { key: "ta", text: "た", range: [6, 7] },
  ];
  const coloredRanges = [
    { range: [2, 4], tone: "blue", group: "verb" },
    { range: [4, 6], tone: "grammar", group: "verb" },
    { range: [6, 7], tone: "grammar", group: "verb" },
  ];
  const groups = groupCapsuleRuns([{ key: "inflected", parts: inflected }], coloredRanges);
  assert.equal(groups.length, 1);
  assert.equal(groups[0].active, true);
  assert.deepEqual(groups[0].runs[0].parts.map((part) => part.text).join(""), "殺しました");
});

test("同一图元素的词干与首个活用假名共用一个高亮对象", () => {
  const diagram = { sentence: [
    { unit: "stem", range: [0, 2], selected: false },
    { unit: "ending", range: [2, 3], selected: true },
  ] };
  const routed = morphologyHighlightForToken(diagram, [2, 3], "fallback");
  assert.equal(routed.unit, "ending");
  assert.deepEqual(routed.range, [2, 3]);
  const groups = groupCapsuleRuns([{ key: "all", parts: [
    { key: "stem", text: "読", range: [0, 1] },
    { key: "stem2", text: "み", range: [1, 2] },
    { key: "ending", text: "た", range: [2, 3] },
    { key: "ending2", text: "い", range: [3, 4] },
  ] }], [
    { range: [0, 2], tone: "blue", group: "stem-ending" },
    { range: [2, 4], tone: "grammar", group: "stem-ending" },
  ]);
  assert.equal(groups.length, 1);
  assert.equal(groups[0].activeGroup, "stem-ending");
});

test("相邻的不同接续图元素保持独立高亮组", () => {
  const groups = groupCapsuleRuns([{ key: "all", parts: [
    { key: "a", text: "て", range: [0, 1] },
    { key: "b", text: "いる", range: [1, 3] },
  ] }], [
    { range: [0, 1], tone: "grammar", group: "te" },
    { range: [1, 3], tone: "grammar", group: "iru" },
  ]);
  assert.equal(groups.length, 2);
  assert.deepEqual(groups.map((group) => group.activeGroup), ["te", "iru"]);
});

test("同一高亮组遇到原文间隔时分开绘制", () => {
  const groups = groupCapsuleRuns([{ key: "all", parts: [
    { key: "before", text: "読", range: [0, 1] },
    { key: "after", text: "む", range: [2, 3] },
  ] }], [{ range: [0, 3], tone: "blue", group: "word" }]);
  assert.equal(groups.length, 2);
  assert.ok(groups.every((group) => group.activeGroup === "word"));
});

test("点击词尾时显示蓝色词干和黄色连续尾缀", () => {
  const parts = [
    { range: [2, 3], role: "stem" },
    { range: [3, 4], role: "stem" },
    { range: [4, 6], role: "grammar" },
    { range: [6, 7], role: "grammar" },
    { range: [9, 11], role: "grammar" },
  ];
  assert.deepEqual(stemEndingHighlights(parts, [6, 7]), [
    { range: [2, 4], tone: "blue" },
    { range: [4, 6], tone: "grammar" },
    { range: [6, 7], tone: "grammar" },
  ]);
  assert.equal(stemEndingHighlights([
    { range: [2, 3], role: "stem" },
    { range: [3, 4], role: "stem" },
    { range: [5, 7], role: "grammar" },
  ], [5, 7]), null);
});

test("整形态素的五段意志形与一段意志形各自保留不变词干与可变词尾边界", () => {
  assert.deepEqual(volitionalStemAndEnding("作ろう", [3, 6], "五段-ラ行"), {
    stem: [3, 4],
    ending: [4, 6],
  });
  assert.deepEqual(volitionalStemAndEnding("逃げ出そう", [0, 5], "五段-サ行"), {
    stem: [0, 3],
    ending: [3, 5],
  });
  assert.deepEqual(volitionalStemAndEnding("入れよう", [0, 4], "下一段-ラ行"), {
    stem: [0, 2],
    ending: [2, 4],
  });
});

test("各类动词与形容词的活用拆分规则覆盖全部主要活用型与活用形", () => {
  // 五段各活用形（非意向形结尾为 う/よう 的词不被误判为意向形）
  assert.deepEqual(inflectionStemAndEnding("かよう", [0, 3], "五段-ワア行", "終止形-一般"), { stem: [0, 2], ending: [2, 3] });
  assert.deepEqual(inflectionStemAndEnding("潜っ", [0, 2], "五段-ラ行", "連用形-促音便"), { stem: [0, 1], ending: [1, 2] });
  assert.deepEqual(inflectionStemAndEnding("書けりゃ", [0, 4], "五段-カ行", "仮定形-融合"), { stem: [0, 1], ending: [1, 4] });

  // 普通一段：未然/连用与くれ命令形保留纯词干，其余拆出词尾
  assert.deepEqual(classifyInflection("食べ", [0, 2], { conjugationType: "下一段-バ行", conjugationForm: "未然形-一般" }), { stem: [0, 2], ending: null });
  assert.deepEqual(classifyInflection("見", [0, 1], { conjugationType: "上一段-マ行", conjugationForm: "連用形-一般" }), { stem: [0, 1], ending: null });
  assert.deepEqual(classifyInflection("くれ", [0, 2], { conjugationType: "下一段-ラ行", conjugationForm: "命令形-一般" }), { stem: [0, 2], ending: null });
  assert.deepEqual(inflectionStemAndEnding("食べろ", [0, 3], "下一段-バ行", "命令形-一般"), { stem: [0, 2], ending: [2, 3] });

  // 五段可能动词：相对五段词干区分可变部分
  assert.deepEqual(inflectionStemAndEnding("めくれる", [0, 4], "下一段-ラ行", "連体形-一般", {
    lookupForm: "めくる", dictionaryForm: "めくれる", evidence: ["unidic:potential"],
  }), { stem: [0, 2], ending: [2, 4] });
  assert.deepEqual(inflectionStemAndEnding("なれ", [0, 2], "下一段-ラ行", "未然形-一般", {
    lookupForm: "なる", dictionaryForm: "なれる", evidence: ["unidic:potential"],
  }), { stem: [0, 1], ending: [1, 2] });
  assert.deepEqual(inflectionStemAndEnding("めくれよう", [0, 5], "下一段-ラ行", "意志推量形", {
    lookupForm: "めくる", dictionaryForm: "めくれる", evidence: ["unidic:potential"],
  }), { stem: [0, 2], ending: [2, 5] });

  // サ変・カ変：区分独立假名与带词干/汉字形式
  assert.deepEqual(classifyInflection("し", [0, 1], { conjugationType: "サ行変格", conjugationForm: "連用形-一般" }), { stem: null, ending: [0, 1] });
  assert.deepEqual(classifyInflection("すれ", [0, 2], { conjugationType: "サ行変格", conjugationForm: "仮定形-一般" }), { stem: null, ending: [0, 2] });
  assert.deepEqual(inflectionStemAndEnding("ようする", [0, 4], "サ行変格", "終止形-一般"), { stem: [0, 2], ending: [2, 4] });
  assert.deepEqual(inflectionStemAndEnding("信じ", [0, 2], "サ行変格", "未然形-一般"), { stem: [0, 1], ending: [1, 2] });
  assert.deepEqual(classifyInflection("こ", [0, 1], { conjugationType: "カ行変格", conjugationForm: "未然形-一般" }), { stem: null, ending: [0, 1] });
  assert.deepEqual(classifyInflection("来", [0, 1], { conjugationType: "カ行変格", conjugationForm: "連用形-一般" }), { stem: [0, 1], ending: null });
  assert.deepEqual(inflectionStemAndEnding("来よう", [0, 3], "カ行変格", "意志推量形"), { stem: [0, 1], ending: [1, 3] });

  // 形容词：语干、未然、音便、假定、融合与文言
  assert.deepEqual(classifyInflection("涼し", [0, 2], { conjugationType: "形容詞", conjugationForm: "語幹-一般" }), { stem: [0, 2], ending: null });
  assert.deepEqual(inflectionStemAndEnding("高かろ", [0, 3], "形容詞", "未然形-一般"), { stem: [0, 1], ending: [1, 3] });
  assert.deepEqual(inflectionStemAndEnding("高かろう", [0, 4], "形容詞", "意志推量形"), { stem: [0, 1], ending: [1, 4] });
  assert.deepEqual(inflectionStemAndEnding("よう", [0, 2], "形容詞", "連用形-ウ音便"), { stem: [0, 1], ending: [1, 2] });
  assert.deepEqual(inflectionStemAndEnding("嬉しゅう", [0, 4], "形容詞", "連用形-ウ音便"), { stem: [0, 2], ending: [2, 4] });
  assert.deepEqual(inflectionStemAndEnding("すげー", [0, 3], "形容詞", "終止形-融合", { lookupForm: "すごい" }), { stem: [0, 1], ending: [1, 3] });
  assert.deepEqual(inflectionStemAndEnding("懐かしー", [0, 4], "形容詞", "終止形-融合", { lookupForm: "懐かしい" }), { stem: [0, 3], ending: [3, 4] });
  assert.deepEqual(inflectionStemAndEnding("高けりゃ", [0, 4], "形容詞", "仮定形-融合"), { stem: [0, 1], ending: [1, 4] });
  assert.deepEqual(inflectionStemAndEnding("起くる", [0, 3], "文語上二段-カ行", "連体形-一般"), { stem: [0, 1], ending: [1, 3] });
  assert.deepEqual(inflectionStemAndEnding("高かり", [0, 3], "文語形容詞-ク", "連用形-カリ"), { stem: [0, 1], ending: [1, 3] });
});

test("选中共享整词注音的内部片段时保留单一 ruby 容器而不重复假名", () => {
  const blocks = capsuleRenderBlocks([
    {
      key: "name",
      reading: "おうづかまい",
      parts: [
        { key: "surname", text: "王塚", range: [151, 153] },
        { key: "given1", text: "真", range: [153, 154] },
        { key: "given2", text: "唯", range: [154, 155] },
      ],
    },
  ], [{ range: [153, 154], tone: "blue", group: "lookup:153:154:outer" }]);

  assert.equal(blocks.length, 1);
  assert.equal(blocks[0].kind, "ruby");
  assert.equal(blocks[0].reading, "おうづかまい");
  assert.deepEqual(
    blocks[0].slices.map((slice) => ({
      active: slice.active,
      text: slice.parts.map((part) => part.text).join(""),
    })),
    [
      { active: false, text: "王塚" },
      { active: true, text: "真" },
      { active: false, text: "唯" },
    ],
  );
});

test("整词注音全部处于同一高亮组时保持可合并的常规 group 渲染块", () => {
  const blocks = capsuleRenderBlocks([
    {
      key: "name",
      reading: "おうづかまい",
      parts: [
        { key: "surname", text: "王塚", range: [151, 153] },
        { key: "given", text: "真唯", range: [153, 155] },
      ],
    },
  ], [{ range: [151, 155], tone: "blue", group: "lookup:151:155:outer" }]);

  assert.equal(blocks.length, 1);
  assert.equal(blocks[0].kind, "group");
  assert.equal(blocks[0].active, true);
  assert.equal(blocks[0].runs.length, 1);
  assert.equal(blocks[0].runs[0].reading, "おうづかまい");
});

test("在句末偏移切分段落胶囊时保持整句不断裂并拆分跨越句界的无查询标点空白", () => {
  const mkCap = (key, text, range, capsuleKey = null) => ({
    key,
    capsuleKey,
    parts: [{ key, text, range }],
    runs: [{ key: `run:${key}`, parts: [{ key, text, range }] }],
  });
  const capsules = [
    mkCap("c0", "醜く", [0, 2], "w0"),
    mkCap("c1", "？　", [2, 4], null),
    mkCap("c2", "けれども", [4, 8], "w1"),
  ];
  const { before, after } = splitCapsulesAtOffset(capsules, 3);
  assert.equal(before.map((c) => c.parts.map((p) => p.text).join("")).join(""), "醜く？");
  assert.equal(after.map((c) => c.parts.map((p) => p.text).join("")).join(""), "　けれども");
  assert.deepEqual(before[1].parts[0].range, [2, 3]);
  assert.deepEqual(after[0].parts[0].range, [3, 4]);
  assert.equal(before[0], capsules[0]);
  assert.equal(after[1], capsules[2]);
});

test("resolveCapsuleFocusRanges 点击胶囊后半语法片段时保持词干与聚焦切分正确", () => {
  // 1. 同一屈折拆分 detail（词干蓝 + 活用尾黄）：点击后半不把前半变黄
  const splitDetail = {
    id: "core-conj",
    highlight: {
      unit: "core",
      range: [0, 2],
      segments: [
        { range: [0, 1], tone: "blue" },
        { range: [1, 2], tone: "grammar" },
      ],
    },
  };
  assert.deepEqual(
    resolveCapsuleFocusRanges({
      range: [100, 105],
      partRange: [101, 102],
      contextOffset: 100,
      targetDecision: "queryable",
      targetKey: "u1:t1",
      detailRole: "grammar",
      detail: splitDetail,
    }),
    [
      { range: [100, 101], tone: "blue", group: "core" },
      { range: [101, 102], tone: "grammar", group: "core" },
    ],
  );

  // 2. 独立后半辅助算子（例如「でいた」）：点击后半时仅聚焦并黄亮后半区间，不覆盖前半
  const auxDetail = {
    id: "occ-te-iru",
    highlight: {
      unit: "op-te-iru",
      range: [2, 5],
      segments: [{ range: [2, 5], tone: "grammar" }],
    },
  };
  assert.deepEqual(
    resolveCapsuleFocusRanges({
      range: [100, 105],
      partRange: [102, 105],
      contextOffset: 100,
      targetDecision: "queryable",
      targetKey: "u1:t1",
      detailRole: "grammar",
      detail: auxDetail,
    }),
    [{ range: [102, 105], tone: "grammar", group: "op-te-iru" }],
  );

  // 3. 复合词内部分别点击前后组分时，聚焦范围精确切换到对应组分
  assert.deepEqual(
    resolveCapsuleFocusRanges({
      range: [100, 103],
      partRange: [102, 103],
      contextOffset: 100,
      targetDecision: "queryable",
      targetKey: "u1:t2",
      component: { key: "u1:c2", range: [102, 103], decision: "queryable" },
    }),
    [{ range: [102, 103], tone: "blue", group: "u1:c2" }],
  );
});
