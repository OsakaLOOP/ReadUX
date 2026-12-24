import assert from "node:assert/strict";
import test from "node:test";
import {
  buildGrammarBlockFromBuiltinLookup,
  buildGrammarBlockFromVoiceOperator,
  orderGrammarBlockSenses,
  resolveDictionaryGrammarBlock,
} from "./dictionaryGrammarBlock.ts";
import { hydrateConstructionEntries } from "./construction/config.ts";

// 预注入最小测试词条（含多义格助词、可拆分构式、单义构式与四义项语态专条）
hydrateConstructionEntries({
  schema: "readux.construction-entries.v3",
  catalog_revision: "test-rev",
  category_labels: {
    compound_postposition: "复合格助词",
    clausal_connective: "从句接续",
    functional_predicate: "复合谓语",
    case_and_stack: "格助词与叠加",
    morphology_group: "连续活用",
  },
  variant_labels: {},
  entries: {
    "relation.case.de": {
      id: "relation.case.de",
      canonical_form: "〜で",
      function_title: "场所・手段・原因与中顿",
      category_label_override: "格助词・助动词",
      register: "通用",
      jlpt: "N5",
      composition_pattern: "{source} ＋ {marker} → {target}",
      summary: { generic: "说明动作场所、手段或原因。", contextual_template: "" },
      senses: [
        {
          id: "location_action",
          title: "场所与场合",
          generic: "表示动作或事件发生的地点。",
          contextual_template: "",
          examples: [{ ja: "図書館で資料を調べた。", zh: "在图书馆查了资料。" }],
        },
        {
          id: "means_tool",
          title: "手段与材料",
          generic: "表示动作使用的工具或交通方式。",
          contextual_template: "",
          examples: [{ ja: "ペンで名前を書いてください。", zh: "请用钢笔写下名字。" }],
        },
        {
          id: "cause_reason",
          title: "原因与理由",
          generic: "表示引发事件或变化的原因。",
          contextual_template: "",
          examples: [{ ja: "台風で電車が止まった。", zh: "因台风电车停运了。" }],
        },
      ],
      connections: [{ id: "nom_de", text: "名词 ＋ で" }],
      usage_notes: ["动态动作场所用「で」，静态存在位置用「に」。"],
      contrast_notes: ["「電車で行く」表交通手段。"],
      examples: [],
    },
    "construction.ni_tsuite": {
      id: "construction.ni_tsuite",
      canonical_form: "〜について",
      function_title: "主题与对象",
      category_label_override: null,
      register: "通用",
      jlpt: "N4",
      composition_pattern: "{antecedent} ＋ {skeleton}",
      summary: { generic: "标示谈论或调查所围绕的主题与对象。", contextual_template: "" },
      senses: [],
      connections: [{ id: "nom", text: "名词 ＋ について" }],
      usage_notes: [],
      contrast_notes: [],
      examples: [{ ja: "環境問題について調査した。", zh: "就环境问题开展了调查。" }],
    },
    "voice.passive_potential": {
      id: "voice.passive_potential",
      canonical_form: "〜れる／〜られる",
      function_title: "被动・可能・尊敬与自发",
      category_label_override: "助动词",
      register: "通用",
      jlpt: "N4",
      composition_pattern: "{stem} ＋ {group}",
      summary: { generic: "表示被动、可能、尊敬或自发。", contextual_template: "" },
      senses: [
        { id: "passive", title: "被动", generic: "主语承受他人动作。", contextual_template: "", examples: [{ ja: "先生に褒められた。", zh: "受到老师表扬。" }] },
        { id: "potential", title: "可能", generic: "表示能力或条件允许。", contextual_template: "", examples: [{ ja: "富士山が見られる。", zh: "可以看到富士山。" }] },
        { id: "honorific", title: "尊敬", generic: "对动作主体表示敬意。", contextual_template: "", examples: [{ ja: "社長は帰られました。", zh: "社长回去了。" }] },
        { id: "spontaneous", title: "自发", generic: "思绪自然浮现。", contextual_template: "", examples: [{ ja: "故郷が思い出される。", zh: "不由得想起故乡。" }] },
      ],
      connections: [],
      usage_notes: [],
      contrast_notes: [],
      examples: [],
    },
  },
});

function makeL9Full(overrides = {}) {
  return {
    globalKey: "u0:rel:de",
    kind: "relation",
    entryId: "relation.case.de",
    functionTitle: "场所・手段・原因与中顿",
    canonicalForm: "〜で",
    categoryLabel: "格助词・助动词",
    registerLabel: "",
    metaLine: "格助词・助动词",
    morphologyLine: "",
    inflectionDetail: null,
    contextualUsage: "",
    compositionTokens: [],
    particleStack: [],
    summaryText: "",
    isAmbiguous: false,
    candidateSenses: [],
    parallelSenses: [],
    highlightedSenseId: null,
    resolvedSenseId: null,
    resolutionKind: "unscored_ambiguous",
    confidence: null,
    senseScores: [],
    connections: [],
    usageNotes: [],
    contrastNotes: [],
    examples: [],
    relatedLinks: [],
    skeletonRanges: [[2, 3]],
    argumentRanges: [],
    anchorRange: [2, 3],
    fullSpanRange: [0, 5],
    ...overrides,
  };
}

test("高置信态默认折叠其他义项，动态切换主标题为命中义项标题并保留其余分数", () => {
  const block = resolveDictionaryGrammarBlock({
    grammarResolution: {
      mode: "full",
      full: makeL9Full({
        resolutionKind: "model_high_confidence",
        resolvedSenseId: "means_tool",
        confidence: 0.94,
        senseScores: [
          { sense_id: "location_action", score: 0.04, is_rule_default: true },
          { sense_id: "means_tool", score: 0.94, is_rule_default: false },
          { sense_id: "cause_reason", score: 0.02, is_rule_default: false },
        ],
      }),
      briefHints: [],
      allBriefHints: [],
      overflowCount: 0,
      pinned: false,
    },
  });
  assert.ok(block);
  assert.equal(block.displayMode, "collapsed_others");
  assert.equal(block.headline, "手段与材料");
  assert.equal(block.primarySenseId, "means_tool");
  assert.equal(block.hasModelScores, true);
  assert.equal(block.senses.length, 3);
  assert.equal(block.senses[1].senseNumber, 2);
  assert.equal(block.senses[1].examples[0].ja, "ペンで名前を書いてください。");
});

test("低置信态默认全展开，双序切换保留固有词典序号", () => {
  const block = resolveDictionaryGrammarBlock({
    grammarResolution: {
      mode: "full",
      full: makeL9Full({
        resolutionKind: "model_ambiguous",
        resolvedSenseId: "location_action",
        confidence: 0.54,
        senseScores: [
          { sense_id: "location_action", score: 0.34, is_rule_default: true },
          { sense_id: "means_tool", score: 0.12, is_rule_default: false },
          { sense_id: "cause_reason", score: 0.54, is_rule_default: false },
        ],
      }),
      briefHints: [],
      allBriefHints: [],
      overflowCount: 0,
      pinned: false,
    },
  });
  assert.ok(block);
  assert.equal(block.displayMode, "expanded_all");
  assert.equal(block.headline, "场所・手段・原因与中顿");
  assert.equal(block.primarySenseId, "cause_reason");

  const byConf = orderGrammarBlockSenses(block.senses, "confidence", block.hasModelScores);
  assert.deepEqual(
    byConf.map((s) => [s.senseId, s.senseNumber]),
    [
      ["cause_reason", 3],
      ["location_action", 1],
      ["means_tool", 2],
    ],
  );

  const byDef = orderGrammarBlockSenses(block.senses, "default", block.hasModelScores);
  assert.deepEqual(
    byDef.map((s) => [s.senseId, s.senseNumber]),
    [
      ["location_action", 1],
      ["means_tool", 2],
      ["cause_reason", 3],
    ],
  );
});

test("未评分多义态不输出伪百分比，规则硬判态折叠其他但不开启置信度排序", () => {
  const unscored = resolveDictionaryGrammarBlock({
    grammarResolution: {
      mode: "full",
      full: makeL9Full({
        resolutionKind: "unscored_ambiguous",
        senseScores: [
          { sense_id: "location_action", is_rule_default: true },
          { sense_id: "means_tool" },
          { sense_id: "cause_reason" },
        ],
      }),
      briefHints: [],
      allBriefHints: [],
      overflowCount: 0,
      pinned: false,
    },
  });
  assert.ok(unscored);
  assert.equal(unscored.displayMode, "expanded_all");
  assert.equal(unscored.hasModelScores, false);

  const hard = resolveDictionaryGrammarBlock({
    grammarResolution: {
      mode: "full",
      full: makeL9Full({
        resolutionKind: "rule_deterministic",
        resolvedSenseId: "location_action",
      }),
      briefHints: [],
      allBriefHints: [],
      overflowCount: 0,
      pinned: false,
    },
  });
  assert.ok(hard);
  assert.equal(hard.displayMode, "collapsed_others");
  assert.equal(hard.headline, "场所与场合");
  assert.equal(hard.hasModelScores, false);
});

test("单义构式与 L4 四义项语态专条及兜底内置助词同构映射", () => {
  const mono = resolveDictionaryGrammarBlock({
    grammarResolution: {
      mode: "full",
      full: makeL9Full({
        globalKey: "u0:const:ni_tsuite",
        kind: "construction",
        entryId: "construction.ni_tsuite",
        functionTitle: "主题与对象",
        canonicalForm: "〜について",
        categoryLabel: "复合格助词",
        resolutionKind: "monosemous",
      }),
      briefHints: [],
      allBriefHints: [],
      overflowCount: 0,
      pinned: false,
    },
  });
  assert.ok(mono);
  assert.equal(mono.displayMode, "monosemous");
  assert.equal(mono.examples.length, 1);

  const voice = buildGrammarBlockFromVoiceOperator(
    {
      operator_id: "op0",
      kind: "passive_potential",
      source_morpheme_range: [1, 2],
      char_range: [2, 5],
      input_state: "",
      output_state: "",
      concept_id: "grammar.voice.passive_potential",
      confidence: 0.92,
      evidence: [],
      candidates: ["potential"],
      label: "可能",
      description: "",
      state_before: { category: "動詞", form: "stem", conjugation_type: "", conjugation_form: "" },
      state_after: { category: "動詞", form: "terminal", conjugation_type: "", conjugation_form: "" },
      normalized_form: "られる",
      resolution_kind: "model_high_confidence",
      resolved_sense_id: "potential",
      sense_scores: [
        { sense_id: "passive", score: 0.05 },
        { sense_id: "potential", score: 0.92 },
        { sense_id: "honorific", score: 0.02 },
        { sense_id: "spontaneous", score: 0.01 },
      ],
    },
    "c0",
  );
  assert.equal(voice.displayMode, "collapsed_others");
  assert.equal(voice.headline, "可能");
  assert.equal(voice.senses.length, 4);
  assert.equal(voice.senses[1].senseNumber, 2);

  const builtin = buildGrammarBlockFromBuiltinLookup({
    query: "よ",
    observed_form: "よ",
    reading: "よ",
    pos: { major: "助詞", sub1: "終助詞", sub2: "*", sub3: "*" },
    mode: "builtin-grammar",
    forms: [],
    dictionary_names: ["ReadUX 内置语法词条"],
    entries: [
      {
        entry_key: "k:yo",
        dict_name: "ReadUX 内置语法词条",
        headword: "よ",
        reading: "よ",
        is_preferred: true,
        definition_html: "",
        style_profile: "grammar",
        content_blocks: [],
        match_type: "exact_form",
        links: [],
        occurrence_id: "k:yo",
        source_record_index: 0,
        entry_kind: "grammar_particle",
        header: {
          display_form: "よ",
          canonical_form: "よ",
          reading: "よ",
          pronunciations: [],
          scoped_forms: [],
          pos_tags: [],
          usage_tags: [],
          origin: "readux-authored-grammar",
          short_note: null,
        },
        senses: [
          {
            sense_id: "yo:1",
            marker: null,
            heading: "提醒与告知",
            glosses: [{ lang: "zh", html: "向听话人告知对方可能不知道的信息。" }],
            gloss_groups: [],
            definitions: [],
            tags: [],
            examples: [{ source: { lang: "ja", html: "もうすぐ始まるよ。" }, translation: { lang: "zh", html: "马上要开始了哦。" }, note: null }],
            notes: [{ lang: "zh", html: "接续：句子末尾" }],
            relations: [],
            children: [],
          },
        ],
        sections: [],
        adapter_diagnostics: { coverage: "authored", warnings: [], omitted: [] },
        match_evidence: null,
        raw_definition: null,
        content_loaded: true,
        has_definition: true,
      },
    ],
  });
  assert.ok(builtin);
  assert.equal(builtin.source, "builtin_particle");
  assert.equal(builtin.displayMode, "monosemous");
  assert.equal(builtin.headline, "提醒与告知");
});
