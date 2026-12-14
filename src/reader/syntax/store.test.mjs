import test from "node:test";
import assert from "node:assert/strict";
import { L7SessionIndex } from "./store.ts";
import { buildSyntaxHeaderIdentity, buildSyntaxPanelView } from "./presentation.ts";
import { resolveL7Focus, buildSentenceScopeTrays, resolveBunsetsuGrammarKey } from "./model.ts";
import { formatEntityChinese, UD_POS_META, WORD_FORMATION_META } from "./taxonomy.ts";
import { normalizeSyntaxDisplayOptions } from "./options.ts";

function makeSessionFixture(artifactRevision = 1, generation = 1) {
  const text = "王塚真唯とだけは目を合わせない。";
  const unitPlan = {
    id: "u0",
    anchor: { document_id: "doc1", text_version: "v1", char_range: [0, text.length], text_sha256: "sha" },
    context_range: [0, text.length],
    source_range: [0, text.length],
  };
  const doc = {
    schema: "readux.unified-document.v10",
    id: "doc-u0",
    text,
    characters: text.length,
    morphemes: [
      { id: "m0", source_index: 0, surface: "王塚", char_range: [0, 2], pos: ["名詞", "固有名詞", "人名", "姓"], lemma: "王塚", reading: "おうづか", query_forms: [] },
      { id: "m1", source_index: 1, surface: "真唯", char_range: [2, 4], pos: ["名詞", "固有名詞", "人名", "名"], lemma: "真唯", reading: "まい", query_forms: [] },
      { id: "m2", source_index: 2, surface: "と", char_range: [4, 5], pos: ["助詞", "格助詞", null, null], lemma: "と", reading: "と", query_forms: [] },
      { id: "m3", source_index: 3, surface: "だけ", char_range: [5, 7], pos: ["助詞", "副助詞", null, null], lemma: "だけ", reading: "だけ", query_forms: [] },
      { id: "m4", source_index: 4, surface: "は", char_range: [7, 8], pos: ["助詞", "係助詞", null, null], lemma: "は", reading: "は", query_forms: [] },
      { id: "m5", source_index: 5, surface: "目", char_range: [8, 9], pos: ["名詞", "普通名詞", "一般", null], lemma: "目", reading: "め", query_forms: [] },
      { id: "m6", source_index: 6, surface: "を", char_range: [9, 10], pos: ["助詞", "格助詞", null, null], lemma: "を", reading: "を", query_forms: [] },
      { id: "m7", source_index: 7, surface: "合わせ", char_range: [10, 13], pos: ["動詞", "一般", null, null], lemma: "合わせる", reading: "あわせ", query_forms: [{ kind: "base", form: "合わせる", reading: "あわせる", reading_field: "kanaBase" }] },
      { id: "m8", source_index: 8, surface: "ない", char_range: [13, 15], pos: ["助動詞", null, null, null], lemma: "ない", reading: "ない", query_forms: [] },
      { id: "m9", source_index: 9, surface: "。", char_range: [15, 16], pos: ["補助記号", "句点", null, null], lemma: "。", reading: null, query_forms: [] },
    ],
    source: { runs: [], tokens: [] },
    morphology: { schema: "readux.morphology.v1", chains: [], occurrences: [], diagnostics: [] },
    phrase: {
      schema: "readux.phrase-artifact.v1",
      token_identities: [
        {
          morpheme_index: 0,
          ginza_token_id: "t0",
          char_range: [0, 2],
          bunsetu_position: "CONT",
          identity: { ud_pos: "PROPN", subkind: null, fixed_group: null, entity_label: "Person", evidence: ["entity:Person"], candidate_identities: [], status: "observed" },
        },
        {
          morpheme_index: 1,
          ginza_token_id: "t1",
          char_range: [2, 4],
          bunsetu_position: "SEM_HEAD",
          identity: { ud_pos: "PROPN", subkind: null, fixed_group: null, entity_label: "Person", evidence: ["entity:Person"], candidate_identities: [], status: "observed" },
        },
      ],
      word_formations: [
        {
          id: "wf0",
          kind: "compound_nominal",
          char_range: [0, 4],
          morpheme_indices: [0, 1],
          head_morpheme_index: 1,
          sub_token_levels: [],
          overall_identity: { ud_pos: "PROPN", subkind: null, fixed_group: null, entity_label: "Person", evidence: [], candidate_identities: [], status: "observed" },
          evidence: [],
          status: "observed",
        },
      ],
      quote_scopes: [],
      logical_sentences: [
        { id: "ls0", char_range: [0, 16], text_ranges: [[0, 16]], bunsetsu_ids: ["b0", "b1", "b2"], root_bunsetsu_id: "b2", reconstructed: false, diagnostics: [] },
      ],
      bunsetsu: [
        {
          id: "b0",
          char_range: [0, 8],
          morpheme_indices: [0, 1, 2, 3, 4],
          ginza_token_ids: ["t0", "t1", "t2", "t3", "t4"],
          head_morpheme_range: [0, 4],
          head_morpheme_indices: [0, 1],
          head_chain_id: null,
          head_identity: { ud_pos: "PROPN", subkind: null, fixed_group: null, entity_label: "Person", evidence: [], candidate_identities: [], status: "observed" },
          attachments: { case_morpheme_indices: [2, 3, 4], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
          is_predicate: false,
          dep_target_bunsetsu_id: "b2",
          dep_label: "obl",
          adjustments: [],
          status: "observed",
        },
        {
          id: "b1",
          char_range: [8, 10],
          morpheme_indices: [5, 6],
          ginza_token_ids: ["t5", "t6"],
          head_morpheme_range: [8, 9],
          head_morpheme_indices: [5],
          head_chain_id: null,
          head_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
          attachments: { case_morpheme_indices: [6], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
          is_predicate: false,
          dep_target_bunsetsu_id: "b2",
          dep_label: "obj",
          adjustments: [],
          status: "observed",
        },
        {
          id: "b2",
          char_range: [10, 16],
          morpheme_indices: [7, 8, 9],
          ginza_token_ids: ["t7", "t8", "t9"],
          head_morpheme_range: [10, 13],
          head_morpheme_indices: [7],
          head_chain_id: null,
          head_identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
          attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [8], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [9] },
          is_predicate: true,
          dep_target_bunsetsu_id: null,
          dep_label: "ROOT",
          adjustments: [],
          status: "observed",
        },
      ],
      clauses: [
        { id: "c0", kind: "main", logical_sentence_id: "ls0", quote_scope_id: null, parent_clause_id: null, head_bunsetsu_id: "b2", member_bunsetsu_ids: ["b0", "b1", "b2"], text_ranges: [[0, 16]], connective_surface: null, status: "observed" },
      ],
      phrases: [
        { id: "ph0", kind: "nominal_phrase", overall_identity: { ud_pos: "PROPN", subkind: null, fixed_group: null, entity_label: "Person", evidence: [], candidate_identities: [], status: "observed" }, head_bunsetsu_id: "b0", member_bunsetsu_ids: ["b0"], child_phrase_ids: [], char_range: [0, 8], status: "observed" },
        { id: "ph1", kind: "nominal_phrase", overall_identity: { ud_pos: "NOUN", subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" }, head_bunsetsu_id: "b1", member_bunsetsu_ids: ["b0", "b1"], child_phrase_ids: ["ph0"], char_range: [0, 10], status: "observed" },
      ],
      modifications: [],
      case_relations: [],
    },
  };

  return {
    plan: {
      schema: "readux.document-plan.v1",
      id: "doc1",
      text_version: "v1",
      prepared: { text, annotations: [], mapping: { schema: "v1", source_text: text, source_sha256: "v1", text_sha256: "v1", origins: [], removed: [] } },
      routing: { version: "v1", requested: "auto", selected: "cwj", runs: [] },
      units: [unitPlan],
    },
    session_id: "s1",
    text_version: "v1",
    generation,
    revision: artifactRevision,
    paused: false,
    progress: { total: 1, basic: 1, complete: 1, failed: 0, pending: 0, analysis: { complete: 1, total: 1 }, cache: { complete: 0, total: 0 } },
    units: {
      u0: {
        unit_id: "u0",
        stage: "complete",
        analysis_complete: true,
        analysis_runs: 1,
        cache_reads: 0,
        artifact_revision: artifactRevision,
        document: doc,
        lookup: null,
        cache_hit: false,
        providers: [],
        timing: null,
        error: null,
      },
    },
  };
}

test("L7SessionIndex 按单元缓存并仅在 revision 或 generation 变更时重新投影", () => {
  const store = new L7SessionIndex({ includePhenomena: false });
  const s1 = makeSessionFixture(1, 1);
  const c1 = store.syncSession(s1);
  assert.equal(c1.bunsetsu.length, 3);
  assert.equal(store.stats().projectedCount, 1);
  assert.equal(store.stats().cacheHitCount, 0);

  // 同版本重复同步命中缓存，不重复投影
  const c2 = store.syncSession(s1);
  assert.equal(c2, c1);
  assert.equal(store.stats().projectedCount, 1);
  assert.equal(store.stats().cacheHitCount, 1);

  // 段落切片命中缓存
  const slice1 = store.sliceParagraph([0, 16]);
  const slice2 = store.sliceParagraph([0, 16]);
  assert.equal(slice1, slice2);

  // artifact_revision 变更触发重投影与版本递增
  const s2 = makeSessionFixture(2, 1);
  const c3 = store.syncSession(s2);
  assert.notEqual(c3, c1);
  assert.equal(store.stats().projectedCount, 2);

  // 视口范围过滤：不在活跃范围内的单元延后投影，后端释放 document 后已投影单元保持不丢失
  const storeFiltered = new L7SessionIndex({ includePhenomena: false });
  const cEmpty = storeFiltered.syncSession(s2, [[1000, 2000]]);
  assert.equal(cEmpty.bunsetsu.length, 0);
  assert.equal(storeFiltered.stats().projectedCount, 0);
  const cInView = storeFiltered.syncSession(s2, [[0, 100]]);
  assert.equal(cInView.bunsetsu.length, 3);
  assert.equal(storeFiltered.stats().projectedCount, 1);
  const vBeforeEvict = storeFiltered.version;
  const sEvicted = {
    ...s2,
    revision: 3,
    units: {
      u0: { ...s2.units.u0, document: null },
    },
  };
  const cAfterEvict = storeFiltered.syncSession(sEvicted, [[0, 100]]);
  assert.equal(cAfterEvict, cInView);
  assert.equal(storeFiltered.version, vBeforeEvict);
});

test("词典 Header 第三栏与精简语法面板全部使用中文标签且去重冗余词组", () => {
  const store = new L7SessionIndex({ includePhenomena: false });
  const corpus = store.syncSession(makeSessionFixture(1, 1));
  const focus = resolveL7Focus(corpus, [0, 2]);
  assert.ok(focus);

  assert.equal(formatEntityChinese("Person"), "人名");
  assert.equal(formatEntityChinese("Animal_Part"), "身体部位");

  const header = buildSyntaxHeaderIdentity(focus);
  assert.ok(header);
  assert.equal(header.primary, "专有名词");
  assert.deepEqual(header.secondary, ["人名", "复合名词"]);
  // 确保不泄露英文实体标签
  assert.ok(!JSON.stringify(header).includes("Person"));

  const view = buildSyntaxPanelView(focus, [
    {
      id: "exp0",
      layer: "grammar",
      source_id: "g0",
      char_range: [0, 8],
      hit_ranges: [[4, 8]],
      members: [2, 3, 4],
      captures: {},
      chain_ids: [],
      concept_id: "topic",
      sense_id: null,
      sense_candidates: [],
      status: "observed",
      reason: "",
      title: "とだけは",
      summary: "限定对象并加以强调提示",
      evidence: [],
    },
  ], 0, corpus);

  assert.ok(view.bunsetsu);
  assert.equal(view.bunsetsu.headSurface, "王塚真唯");
  assert.equal(view.bunsetsu.attachmentSurface, "とだけは");
  assert.equal(view.bunsetsu.formations.length, 1);
  assert.deepEqual(view.bunsetsu.formations[0].components, ["王塚", "真唯"]);
  assert.equal(view.bunsetsu.formations[0].kindColor, WORD_FORMATION_META.compound_nominal.color);
  assert.equal(view.bunsetsu.formations[0].resultLabel, "专有名词");
  assert.equal(view.bunsetsu.formations[0].resultColor, UD_POS_META.PROPN.color);
  assert.equal(view.bunsetsu.formations[0].resultBg, UD_POS_META.PROPN.softBg);
  assert.equal(view.bunsetsu.formations[0].resultBorder, UD_POS_META.PROPN.border);
  assert.ok(view.bunsetsu.actions.some((a) => a.targetSurface === "合わせ"));
  // ph0 与 b0 单文节重合被过滤，只保留多文节外围词组 ph1
  assert.equal(view.phrases.length, 1);
  assert.equal(view.phrases[0].surface, "王塚真唯とだけは目を");
  assert.ok(view.phrases[0].formationSummary.length > 0);
  assert.ok(view.phrases[0].roleSummary.length > 0);
  assert.equal(view.grammarNotes.length, 1);
  assert.equal(view.grammarNotes[0].title, "とだけは");
});

test("文节构成与词组构成正确消费 L7 格关系、修饰关系、附属职责与名词化形成过程", () => {
  const text = "走るのを見た。";
  const unitPlan = {
    id: "u0",
    anchor: { document_id: "doc2", text_version: "v1", char_range: [0, text.length], text_sha256: "sha" },
    context_range: [0, text.length],
    source_range: [0, text.length],
  };
  const doc = {
    schema: "readux.unified-document.v10",
    id: "doc-u0",
    text,
    characters: text.length,
    morphemes: [
      { id: "m0", source_index: 0, surface: "走る", char_range: [0, 2], pos: ["動詞", "一般", null, null], lemma: "走る", reading: "はしる", query_forms: [] },
      { id: "m1", source_index: 1, surface: "の", char_range: [2, 3], pos: ["助詞", "準体助詞", null, null], lemma: "の", reading: "の", query_forms: [] },
      { id: "m2", source_index: 2, surface: "を", char_range: [3, 4], pos: ["助詞", "格助詞", null, null], lemma: "を", reading: "を", query_forms: [] },
      { id: "m3", source_index: 3, surface: "見", char_range: [4, 5], pos: ["動詞", "一般", null, null], lemma: "見る", reading: "み", query_forms: [{ kind: "base", form: "見る", reading: "みる", reading_field: "kanaBase" }] },
      { id: "m4", source_index: 4, surface: "た", char_range: [5, 6], pos: ["助動詞", null, null, null], lemma: "た", reading: "た", query_forms: [] },
      { id: "m5", source_index: 5, surface: "。", char_range: [6, 7], pos: ["補助記号", "句点", null, null], lemma: "。", reading: null, query_forms: [] },
    ],
    source: { runs: [], tokens: [] },
    morphology: { schema: "readux.morphology.v1", chains: [], occurrences: [], diagnostics: [] },
    phrase: {
      schema: "readux.phrase-artifact.v1",
      token_identities: [
        { morpheme_index: 0, ginza_token_id: "t0", char_range: [0, 2], bunsetu_position: "SEM_HEAD", identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" } },
        { morpheme_index: 1, ginza_token_id: "t1", char_range: [2, 3], bunsetu_position: "FUNC", identity: { ud_pos: "SCONJ", subkind: "nominalizer", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" } },
        { morpheme_index: 2, ginza_token_id: "t2", char_range: [3, 4], bunsetu_position: "FUNC", identity: { ud_pos: "ADP", subkind: "case", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" } },
        { morpheme_index: 3, ginza_token_id: "t3", char_range: [4, 5], bunsetu_position: "SEM_HEAD", identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" } },
        { morpheme_index: 4, ginza_token_id: "t4", char_range: [5, 6], bunsetu_position: "FUNC", identity: { ud_pos: "AUX", subkind: "tense_modal", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" } },
      ],
      word_formations: [],
      quote_scopes: [],
      logical_sentences: [
        { id: "ls0", char_range: [0, 7], text_ranges: [[0, 7]], bunsetsu_ids: ["b0", "b1"], root_bunsetsu_id: "b1", reconstructed: false, diagnostics: [] },
      ],
      bunsetsu: [
        {
          id: "b0",
          char_range: [0, 4],
          morpheme_indices: [0, 1, 2],
          ginza_token_ids: ["t0", "t1", "t2"],
          head_morpheme_range: [0, 2],
          head_morpheme_indices: [0],
          head_chain_id: null,
          head_identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
          attachments: { case_morpheme_indices: [2], connective_morpheme_indices: [1], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
          is_predicate: true,
          dep_target_bunsetsu_id: "b1",
          dep_label: "obj",
          adjustments: [],
          status: "observed",
        },
        {
          id: "b1",
          char_range: [4, 7],
          morpheme_indices: [3, 4, 5],
          ginza_token_ids: ["t3", "t4", "t5"],
          head_morpheme_range: [4, 5],
          head_morpheme_indices: [3],
          head_chain_id: null,
          head_identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
          attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [4], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [5] },
          is_predicate: true,
          dep_target_bunsetsu_id: null,
          dep_label: "ROOT",
          adjustments: [],
          status: "observed",
        },
      ],
      clauses: [
        { id: "c0", kind: "main", logical_sentence_id: "ls0", quote_scope_id: null, parent_clause_id: null, head_bunsetsu_id: "b1", member_bunsetsu_ids: ["b0", "b1"], text_ranges: [[0, 7]], connective_surface: null, status: "observed" },
      ],
      phrases: [
        { id: "ph0", kind: "nominalized_phrase", overall_identity: { ud_pos: "NOUN", subkind: "formal", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" }, head_bunsetsu_id: "b0", member_bunsetsu_ids: ["b0"], child_phrase_ids: [], char_range: [0, 3], status: "observed" },
      ],
      modifications: [],
      case_relations: [
        {
          id: "cr0",
          argument_bunsetsu_id: "b0",
          argument_phrase_id: "ph0",
          argument_char_range: [0, 4],
          marker_kind: "simple_case",
          marker_surface: "を",
          marker_morpheme_indices: [2],
          role: "direct_object",
          predicate_bunsetsu_id: "b1",
          clause_id: "c0",
          entity_label: null,
          evidence: [],
          status: "observed",
        },
      ],
    },
  };

  const session = {
    plan: {
      schema: "readux.document-plan.v1",
      id: "doc2",
      text_version: "v1",
      prepared: { text, annotations: [], mapping: { schema: "v1", source_text: text, source_sha256: "v1", text_sha256: "v1", origins: [], removed: [] } },
      routing: { version: "v1", requested: "auto", selected: "cwj", runs: [] },
      units: [unitPlan],
    },
    session_id: "s2",
    text_version: "v1",
    generation: 1,
    revision: 1,
    paused: false,
    progress: { total: 1, basic: 1, complete: 1, failed: 0, pending: 0, analysis: { complete: 1, total: 1 }, cache: { complete: 0, total: 0 } },
    units: {
      u0: {
        unit_id: "u0",
        stage: "complete",
        analysis_complete: true,
        analysis_runs: 1,
        cache_reads: 0,
        artifact_revision: 1,
        document: doc,
        lookup: null,
        cache_hit: false,
        providers: [],
        timing: null,
        error: null,
      },
    },
  };

  const store = new L7SessionIndex({ includePhenomena: false });
  const corpus = store.syncSession(session);

  // 焦点落在前项「走るのを」：文节应说明其作直接宾语指向「見」，并拆分准体助词/格助词；词组应说明名化形成与宾语作用
  const argFocus = resolveL7Focus(corpus, [0, 2]);
  assert.ok(argFocus);
  const argView = buildSyntaxPanelView(argFocus, [], 0, corpus);
  assert.ok(argView.bunsetsu);
  assert.equal(argView.bunsetsu.actions[0].roleLabel, "直接宾语");
  assert.equal(argView.bunsetsu.actions[0].marker, "を");
  assert.equal(argView.bunsetsu.actions[0].targetSurface, "見");
  assert.deepEqual(
    argView.bunsetsu.parts.map((p) => [p.roleLabel, p.surface]),
    [["谓语主辞", "走る"], ["准体助词", "の"], ["格助词", "を"]],
  );
  assert.equal(argView.phrases.length, 1);
  assert.equal(argView.phrases[0].roleSummary, "作「直接宾语(を)」→ 見");
  assert.match(argView.phrases[0].formationSummary, /名词化/);
  assert.ok(argView.phrases[0].parts.some((p) => p.roleLabel === "名词化标记"));

  // 焦点落在句根「見た。」：文节应标注句根谓语并列出承接的直接宾语成分，且不把句点纳入附属部件
  const rootFocus = resolveL7Focus(corpus, [4, 5]);
  assert.ok(rootFocus);
  const rootView = buildSyntaxPanelView(rootFocus, [], 0, corpus);
  assert.ok(rootView.bunsetsu);
  assert.equal(rootView.bunsetsu.actions[0].roleLabel, "句根谓语");
  assert.equal(rootView.bunsetsu.incoming.length, 1);
  assert.equal(rootView.bunsetsu.incoming[0].roleLabel, "直宾");
  assert.deepEqual(
    rootView.bunsetsu.parts.map((p) => [p.roleLabel, p.surface]),
    [["谓语主辞", "見"], ["时态/情态助动词", "た"]],
  );
});

test("normalizeSyntaxDisplayOptions 仅保留语法高亮（无/仅焦点）与结构显示两项", () => {
  const normalized = normalizeSyntaxDisplayOptions({ highlight: "sentence", showBunsetsu: true });
  assert.equal(normalized.highlight, "off");
  assert.equal(normalized.showBunsetsu, true);
  assert.equal(normalized.showClauses, false);
});

test("感叹独立语与零标记裸体言在文节构成中区分展示，不再显示指向句根的假关联", () => {
  const text = "えと、わたし食べてて！";
  const unitPlan = {
    id: "u0",
    anchor: { document_id: "doc3", text_version: "v1", char_range: [0, text.length], text_sha256: "sha" },
    context_range: [0, text.length],
    source_range: [0, text.length],
  };
  const doc = {
    schema: "readux.unified-document.v10",
    id: "doc-u0",
    text,
    characters: text.length,
    morphemes: [
      { id: "m0", source_index: 0, surface: "えと", char_range: [0, 2], pos: ["感動詞", "フィラー", null, null], lemma: "えーと", reading: "えーと", query_forms: [] },
      { id: "m1", source_index: 1, surface: "、", char_range: [2, 3], pos: ["補助記号", "読点", null, null], lemma: "、", reading: null, query_forms: [] },
      { id: "m2", source_index: 2, surface: "わたし", char_range: [3, 6], pos: ["代名詞", null, null, null], lemma: "私", reading: "わたし", query_forms: [] },
      { id: "m3", source_index: 3, surface: "食べてて", char_range: [6, 10], pos: ["動詞", "一般", null, null], lemma: "食べる", reading: "たべてて", query_forms: [] },
      { id: "m4", source_index: 4, surface: "！", char_range: [10, 11], pos: ["補助記号", "句点", null, null], lemma: "！", reading: null, query_forms: [] },
    ],
    source: { runs: [], tokens: [] },
    morphology: { schema: "readux.morphology.v1", chains: [], occurrences: [], diagnostics: [] },
    phrase: {
      schema: "readux.phrase-artifact.v1",
      token_identities: [
        { morpheme_index: 0, ginza_token_id: "t0", char_range: [0, 2], bunsetu_position: "SEM_HEAD", identity: { ud_pos: "INTJ", subkind: "filler", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" } },
        { morpheme_index: 2, ginza_token_id: "t2", char_range: [3, 6], bunsetu_position: "SEM_HEAD", identity: { ud_pos: "PRON", subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" } },
      ],
      word_formations: [],
      quote_scopes: [],
      logical_sentences: [
        { id: "ls0", char_range: [0, 11], text_ranges: [[0, 11]], bunsetsu_ids: ["b0", "b1", "b2"], root_bunsetsu_id: "b2", reconstructed: false, diagnostics: [] },
      ],
      bunsetsu: [
        {
          id: "b0", char_range: [0, 3], morpheme_indices: [0, 1], ginza_token_ids: ["t0", "t1"],
          head_morpheme_range: [0, 2], head_morpheme_indices: [0], head_chain_id: null,
          head_identity: { ud_pos: "INTJ", subkind: "filler", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
          attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [1] },
          is_predicate: false, dep_target_bunsetsu_id: "b2", dep_label: "dep", adjustments: [], status: "observed",
        },
        {
          id: "b1", char_range: [3, 6], morpheme_indices: [2], ginza_token_ids: ["t2"],
          head_morpheme_range: [3, 6], head_morpheme_indices: [2], head_chain_id: null,
          head_identity: { ud_pos: "PRON", subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
          attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
          is_predicate: false, dep_target_bunsetsu_id: "b2", dep_label: "obl", adjustments: [], status: "observed",
        },
        {
          id: "b2", char_range: [6, 11], morpheme_indices: [3, 4], ginza_token_ids: ["t3", "t4"],
          head_morpheme_range: [6, 10], head_morpheme_indices: [3], head_chain_id: null,
          head_identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
          attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [4] },
          is_predicate: true, dep_target_bunsetsu_id: null, dep_label: "ROOT", adjustments: [], status: "observed",
        },
      ],
      clauses: [
        { id: "c0", kind: "main", logical_sentence_id: "ls0", quote_scope_id: null, parent_clause_id: null, head_bunsetsu_id: "b2", member_bunsetsu_ids: ["b0", "b1", "b2"], text_ranges: [[0, 11]], connective_surface: null, status: "observed" },
      ],
      phrases: [],
      modifications: [],
      case_relations: [
        {
          id: "cr0", argument_bunsetsu_id: "b1", argument_phrase_id: null, argument_char_range: [3, 6],
          marker_kind: "zero_marked", marker_surface: "", marker_morpheme_indices: [],
          role: "subject", predicate_bunsetsu_id: "b2", clause_id: "c0", entity_label: null,
          evidence: ["zero_marked_bare_nominal_subject"], status: "candidate",
        },
      ],
    },
  };
  const session = {
    plan: {
      schema: "readux.document-plan.v1", id: "doc3", text_version: "v1",
      prepared: { text, annotations: [], mapping: { schema: "v1", source_text: text, source_sha256: "v1", text_sha256: "v1", origins: [], removed: [] } },
      routing: { version: "v1", requested: "auto", selected: "cwj", runs: [] },
      units: [unitPlan],
    },
    session_id: "s3", text_version: "v1", generation: 1, revision: 1, paused: false,
    progress: { total: 1, basic: 1, complete: 1, failed: 0, pending: 0, analysis: { complete: 1, total: 1 }, cache: { complete: 0, total: 0 } },
    units: { u0: { unit_id: "u0", stage: "complete", analysis_complete: true, analysis_runs: 1, cache_reads: 0, artifact_revision: 1, document: doc, lookup: null, cache_hit: false, providers: [], timing: null, error: null } },
  };
  const store = new L7SessionIndex({ includePhenomena: false });
  const corpus = store.syncSession(session);

  const etoFocus = resolveL7Focus(corpus, [0, 2]);
  const etoView = buildSyntaxPanelView(etoFocus, [], 0, corpus);
  assert.equal(etoView.bunsetsu.actions.length, 1);
  assert.equal(etoView.bunsetsu.actions[0].roleLabel, "话语填充语");
  assert.equal(etoView.bunsetsu.actions[0].targetSurface, undefined);

  const bareFocus = resolveL7Focus(corpus, [3, 6]);
  const bareView = buildSyntaxPanelView(bareFocus, [], 0, corpus);
  assert.equal(bareView.bunsetsu.actions[0].roleLabel, "主语");
  assert.equal(bareView.bunsetsu.actions[0].marker, "零标记");
  assert.equal(bareView.bunsetsu.actions[0].targetSurface, "食べてて");
});

test("状语/接续从句在范围托盘中严格保留小句切边界，不因依存链向上拓展吞并前导状语从句", () => {
  const text = "日本国民は行動し、恵沢を確保し、決意し、確定する。";
  const segs = [
    ["b0", 0, 5, "日本国民は", false, "b1", "nsubj"],
    ["b1", 5, 9, "行動し、", true, "b3", "advcl"],
    ["b2", 9, 12, "恵沢を", false, "b3", "obj"],
    ["b3", 12, 16, "確保し、", true, "b4", "advcl"],
    ["b4", 16, 20, "決意し、", true, "b5", "advcl"],
    ["b5", 20, 25, "確定する。", true, null, "ROOT"],
  ];
  const bunsetsu = segs.map(([id, s, e, surf, isPred, tgt, dep]) => ({
    id,
    unitId: "u0",
    unitIndex: 0,
    globalKey: `u0:${id}`,
    char_range: [s, e],
    globalRange: [s, e],
    globalHeadRange: [s, e],
    globalAttachmentRange: null,
    morpheme_indices: [],
    ginza_token_ids: [],
    head_morpheme_range: [s, e],
    head_morpheme_indices: [],
    head_chain_id: null,
    head_identity: { ud_pos: isPred ? "VERB" : "NOUN", subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
    attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
    is_predicate: isPred,
    dep_target_bunsetsu_id: tgt,
    dep_label: dep,
    adjustments: [],
    status: "observed",
    surface: surf,
    headSurface: surf,
    headBaseSurface: surf,
    attachmentSurface: "",
    targetGlobalKey: tgt ? `u0:${tgt}` : null,
    constituentRanges: [[s, e]],
    constituentMarkerRanges: [],
    constituentSurface: surf,
  }));

  const sentence = {
    id: "ls0",
    unitId: "u0",
    unitIndex: 0,
    globalKey: "u0:ls0",
    char_range: [0, text.length],
    globalRange: [0, text.length],
    text_ranges: [[0, text.length]],
    globalTextRanges: [[0, text.length]],
    bunsetsu_ids: segs.map(([id]) => id),
    bunsetsuGlobalKeys: segs.map(([id]) => `u0:${id}`),
    root_bunsetsu_id: "b5",
    rootGlobalKey: "u0:b5",
    reconstructed: false,
    diagnostics: [],
    surface: text,
  };

  const clauses = [
    {
      id: "sc0", unitId: "u0", unitIndex: 0, globalKey: "u0:sc0", kind: "adverbial",
      logical_sentence_id: "ls0", logicalSentenceGlobalKey: "u0:ls0", quote_scope_id: null, quoteScopeGlobalKey: null,
      parent_clause_id: "sc1", parentGlobalKey: "u0:sc1", head_bunsetsu_id: "b1", headGlobalKey: "u0:b1",
      member_bunsetsu_ids: ["b0", "b1"], memberGlobalKeys: ["u0:b0", "u0:b1"],
      text_ranges: [[0, 9]], globalTextRanges: [[0, 9]], globalRange: [0, 9], segments: ["日本国民は行動し、"],
      connective_surface: "し", status: "observed",
    },
    {
      id: "sc1", unitId: "u0", unitIndex: 0, globalKey: "u0:sc1", kind: "adverbial",
      logical_sentence_id: "ls0", logicalSentenceGlobalKey: "u0:ls0", quote_scope_id: null, quoteScopeGlobalKey: null,
      parent_clause_id: "sc2", parentGlobalKey: "u0:sc2", head_bunsetsu_id: "b3", headGlobalKey: "u0:b3",
      member_bunsetsu_ids: ["b2", "b3"], memberGlobalKeys: ["u0:b2", "u0:b3"],
      text_ranges: [[9, 16]], globalTextRanges: [[9, 16]], globalRange: [9, 16], segments: ["恵沢を確保し、"],
      connective_surface: "し", status: "observed",
    },
    {
      id: "sc2", unitId: "u0", unitIndex: 0, globalKey: "u0:sc2", kind: "adverbial",
      logical_sentence_id: "ls0", logicalSentenceGlobalKey: "u0:ls0", quote_scope_id: null, quoteScopeGlobalKey: null,
      parent_clause_id: "sc3", parentGlobalKey: "u0:sc3", head_bunsetsu_id: "b4", headGlobalKey: "u0:b4",
      member_bunsetsu_ids: ["b4"], memberGlobalKeys: ["u0:b4"],
      text_ranges: [[16, 20]], globalTextRanges: [[16, 20]], globalRange: [16, 20], segments: ["決意し、"],
      connective_surface: "し", status: "observed",
    },
    {
      id: "sc3", unitId: "u0", unitIndex: 0, globalKey: "u0:sc3", kind: "main",
      logical_sentence_id: "ls0", logicalSentenceGlobalKey: "u0:ls0", quote_scope_id: null, quoteScopeGlobalKey: null,
      parent_clause_id: null, parentGlobalKey: null, head_bunsetsu_id: "b5", headGlobalKey: "u0:b5",
      member_bunsetsu_ids: ["b5"], memberGlobalKeys: ["u0:b5"],
      text_ranges: [[20, 25]], globalTextRanges: [[20, 25]], globalRange: [20, 25], segments: ["確定する。"],
      connective_surface: null, status: "observed",
    },
  ];

  // 即使后端提供了向左侧整条依存子树展开的 fullModifierRanges，状语/接续从句也不得向外扩张
  const modifications = [
    {
      id: "m0", unitId: "u0", unitIndex: 0, globalKey: "u0:m0",
      method: "clausal_adverbial", marker_surface: "し",
      modifier_bunsetsu_id: "b3", modifierGlobalKey: "u0:b3",
      head_bunsetsu_id: "b4", headGlobalKey: "u0:b4",
      modifier_range: [12, 16], globalModifierRange: [12, 16], globalModifierAnchorRange: [12, 16],
      modifier_constituent_ranges: [[0, 16]], fullModifierRanges: [[0, 16]], markerRanges: [],
      head_range: [16, 20], globalHeadRange: [16, 20], globalHeadAnchorRange: [16, 20],
      modifierSurface: "確保し、", fullModifierSurface: "日本国民は行動し、恵沢を確保し、", headSurface: "決意し、",
      evidence: [], status: "observed",
    },
    {
      id: "m1", unitId: "u0", unitIndex: 0, globalKey: "u0:m1",
      method: "clausal_adverbial", marker_surface: "し",
      modifier_bunsetsu_id: "b4", modifierGlobalKey: "u0:b4",
      head_bunsetsu_id: "b5", headGlobalKey: "u0:b5",
      modifier_range: [16, 20], globalModifierRange: [16, 20], globalModifierAnchorRange: [16, 20],
      modifier_constituent_ranges: [[0, 20]], fullModifierRanges: [[0, 20]], markerRanges: [],
      head_range: [20, 25], globalHeadRange: [20, 25], globalHeadAnchorRange: [20, 25],
      modifierSurface: "決意し、", fullModifierSurface: "日本国民は行動し、恵沢を確保し、決意し、", headSurface: "確定する。",
      evidence: [], status: "observed",
    },
  ];

  const trays = buildSentenceScopeTrays({
    sentence,
    bunsetsu,
    clauses,
    phrases: [],
    modifications,
    caseRelations: [],
  });
  const byKey = new Map(trays.map((t) => [t.key, t]));

  assert.equal(text.slice(...byKey.get("scope-cl:u0:sc0").charRanges[0]), "日本国民は行動し、");
  assert.equal(text.slice(...byKey.get("scope-cl:u0:sc1").charRanges[0]), "恵沢を確保し、");
  assert.equal(text.slice(...byKey.get("scope-cl:u0:sc2").charRanges[0]), "決意し、");
  assert.equal(text.slice(...byKey.get("scope-cl:u0:sc3").charRanges[0]), "確定する。");
  // 「日本国民は」仅归属首个状语从句 sc0，不再叠出多层重复状语托盘
  const traysContainingSubject = trays.filter((t) => t.memberKeys.has("u0:b0"));
  assert.deepEqual(traysContainingSubject.map((t) => t.key), ["scope-cl:u0:sc0"]);
});

test("L7SessionIndex 投影 L9 v3 三角色并感知 schema 变更重建缓存", () => {
  const index = new L7SessionIndex();
  const v2Session = makeSessionFixture(1, 1);
  const v2Doc = v2Session.units.u0.document;
  v2Doc.construction = {
    schema: "readux.construction-artifact.v2",
    occurrences: [],
    clause_relations: [],
    morpheme_index: {},
    category_index: {},
    shadowed_l4_operator_ids: [],
    diagnostics: [],
  };

  const c1 = index.syncSession(v2Session);
  assert.equal(c1.relationExplanations.length, 0);
  assert.equal(c1.morphologyGroups.length, 0);

  const v3Session = makeSessionFixture(1, 1);
  v3Session.units.u0.document.construction = {
    schema: "readux.construction-artifact.v3",
    occurrences: [],
    relation_explanations: [
      {
        id: "rel:cr0",
        target_kind: "case_relation",
        l7_ref_id: "cr0",
        entry_id: "relation.stack.to_dake_ha",
        short_label: "对比",
        refined_role_title: "排他共同主题",
        preserves_l7_label: false,
        status: "observed",
        resolved_sense_id: "exclusive_comitative_topic",
        candidate_sense_ids: [],
        representative_surface: "とだけは",
        representative_range: [4, 8],
        representative_morpheme_indices: [2, 3, 4],
        source_surface: "王塚真唯",
        source_range: [0, 4],
        source_morpheme_indices: [0, 1],
        target_surface: "合わせない",
        target_range: [10, 15],
        target_morpheme_indices: [7],
        particle_stack: [
          {
            surface: "と",
            lemma: "と",
            role: "case",
            role_label: "格关系",
            entry_id: "relation.case.to",
            char_range: [4, 5],
            morpheme_indices: [2],
          },
          {
            surface: "だけ",
            lemma: "だけ",
            role: "limitative",
            role_label: "范围限定",
            entry_id: null,
            char_range: [5, 7],
            morpheme_indices: [3],
          },
          {
            surface: "は",
            lemma: "は",
            role: "topic_contrast",
            role_label: "主题与对比",
            entry_id: "relation.case.ha",
            char_range: [7, 8],
            morpheme_indices: [4],
          },
        ],
        related_l4_operator_ids: [],
        related_occurrence_id: null,
        clause_relation_kind: null,
        evidence: ["rule:r1.stack.to_dake_ha"],
      },
    ],
    morphology_groups: [
      {
        id: "mg0",
        rule_id: "e1.negative",
        entry_id: "mgroup.negative",
        chain_id: "c0",
        group_kind: "aspect_tense",
        row_label: "否定形",
        status: "observed",
        resolved_sense_id: null,
        candidate_sense_ids: [],
        surface: "合わせない",
        char_range: [10, 15],
        morpheme_indices: [7, 8],
        encloses_operator_ids: ["c0:op0"],
        evidence: [],
      },
    ],
    clause_relations: [],
    morpheme_index: {},
    grammar_index: {
      2: [
        {
          target_kind: "relation",
          target_id: "rel:cr0",
          entry_id: "relation.stack.to_dake_ha",
          rule_or_l7_id: "cr0",
          hit_role: "representative",
        },
      ],
    },
    category_index: {},
    shadowed_l4_operator_ids: [],
    diagnostics: [],
  };

  const c2 = index.syncSession(v3Session);
  assert.equal(c2.relationExplanations.length, 1);
  assert.equal(c2.relationExplanations[0].globalKey, "u0:rel:cr0");
  assert.equal(c2.morphologyGroups.length, 1);
  assert.equal(c2.morphologyGroups[0].globalKey, "u0:mg0");
  assert.equal(c2.relationByKey?.get("u0:rel:cr0")?.entryId, "relation.stack.to_dake_ha");
  assert.equal(c2.morphologyGroupByKey?.get("u0:mg0")?.ruleId, "e1.negative");

  const b0Key = resolveBunsetsuGrammarKey({
    bunsetsu: c2.bunsetsu[0],
    constructions: c2.constructions,
    relationExplanations: c2.relationExplanations,
    morphologyGroups: c2.morphologyGroups,
  });
  assert.equal(b0Key, "u0:rel:cr0");

  // 托盘接入 grammarKey 绑定（scope-cl:u0:c0 主辞为 b2，命中连续活用 u0:mg0）
  const trays = buildSentenceScopeTrays({
    sentence: c2.logicalSentences[0],
    bunsetsu: c2.bunsetsu,
    clauses: c2.clauses,
    phrases: c2.phrases,
    modifications: c2.modifications,
    caseRelations: [
      {
        id: "cr0",
        unitId: "u0",
        unitIndex: 0,
        globalKey: "u0:cr0",
        argument_bunsetsu_id: "b0",
        argumentBunsetsuGlobalKey: "u0:b0",
        argument_phrase_id: null,
        argumentPhraseGlobalKey: null,
        argument_char_range: [0, 4],
        marker_kind: "topic_focus",
        marker_surface: "とだけは",
        marker_morpheme_indices: [2, 3, 4],
        role: "oblique",
        predicate_bunsetsu_id: "b2",
        predicateBunsetsuGlobalKey: "u0:b2",
        clause_id: "c0",
        clauseGlobalKey: "u0:c0",
        entity_label: "Person",
        evidence: [],
        status: "observed",
        globalArgumentRange: [0, 4],
        globalArgumentAnchorRange: [0, 4],
        fullArgumentRanges: [[0, 8]],
        markerRanges: [[4, 8]],
        globalPredicateRange: [10, 16],
        argumentSurface: "王塚真唯",
        fullArgumentSurface: "王塚真唯とだけは",
        predicateSurface: "合わせない。",
      },
    ],
    relationExplanations: c2.relationExplanations,
    morphologyGroups: c2.morphologyGroups,
  });
  const mainTray = trays.find((t) => t.key === "scope-cl:u0:c0");
  assert.equal(mainTray?.headGlobalKey, "u0:b2");
  assert.equal(mainTray?.grammarKey, "u0:mg0");
  assert.deepEqual(mainTray?.anchorRange, [10, 16]);
});
