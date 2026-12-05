// ============================================================================
// ReadUX · L9 构式规则查看、整理与编辑工作台
// 架构对齐：configs/unidic-nlp/constructions/rules.json & construction.rs
// ============================================================================

const RW_SLOT_ROLE_META = {
  prefix:            { label: "接头辞", color: "#0891b2" },
  core:              { label: "核心词", color: "#2563eb" },
  formal_noun:       { label: "形式名词", color: "#7c3aed" },
  particle:          { label: "助词", color: "#d97706" },
  auxiliary:         { label: "助动词", color: "#ea580c" },
  optional_particle: { label: "可选后缀", color: "#64748b" },
  variant_marker:    { label: "变体标记", color: "#be123c" },
};

const RW_MATCHER_KIND_META = {
  local_skeleton: { label: "局部骨架", short: "Skeleton", desc: "按序槽位序列 + 前后引数槽 + L4 尾活用" },
  collocation:    { label: "格框架搭配", short: "Colloc", desc: "体言词元 + 容错格/焦点助词 + 谓语词元" },
  correlative:    { label: "非连续呼应", short: "Correl", desc: "同引号域 1–2 跳小句内的前后呼应与对称框架" },
};

const RW_DEP_CLASS_OPTIONS = [
  { value: "any_connected",         short: "任意连通", label: "any_connected（任意非标点连通/邻接）" },
  { value: "case_or_fixed",         short: "格/固定", label: "case_or_fixed（格助词/fixed/obj/obl）" },
  { value: "adnominal_or_compound", short: "连体/复合", label: "adnominal_or_compound（连体/从句/复合）" },
  { value: "nominal_modifier",      short: "体言修饰", label: "nominal_modifier（右侧体言修饰）" },
  { value: "argument_to_predicate", short: "论元→谓语", label: "argument_to_predicate（论元→谓语）" },
];

const RW_ACCEPT_OPTIONS = [
  { value: "nominal",           label: "体言/名词" },
  { value: "clause",            label: "小句/普通形" },
  { value: "verb_past",         label: "动词た形" },
  { value: "sahen_nominal_no",  label: "サ变名词+の" },
  { value: "verb_volitional",   label: "动词意向形" },
  { value: "verb_irrealis",     label: "动词未然形" },
  { value: "verb_continuative", label: "动词连用形" },
  { value: "clause_negative",   label: "否定小句" },
];

const RW_EXPAND_OPTIONS = [
  { value: "phrase",           short: "闭合词组", label: "phrase（L7 闭合词组）" },
  { value: "clause",           short: "句法小句", label: "clause（L7 句法小句）" },
  { value: "clause_or_phrase", short: "小句/词组", label: "clause_or_phrase（优先小句回退词组）" },
  { value: "head_chain",       short: "前接活用链", label: "head_chain（前接谓语活用链）" },
  { value: "head",             short: "直接核心词", label: "head（仅直接核心词）" },
];

const RW_EXCLUSION_PRESETS = [
  {
    key: "exclude_skeleton_verb_with_obj",
    type: "flag",
    title: "排除带独立宾语 (obj) 的字面动词",
    desc: "拦截「本を手に取る」「席につく」等实义动宾结构",
  },
  {
    key: "exclude_antecedent_pos:",
    type: "param",
    placeholder: "如 NUM",
    defaultVal: "NUM",
    title: "排除指定前接词性 (UPOS)",
    desc: "如 NUM 用于拦截「5人以上」类数量基准",
  },
  {
    key: "exclude_trailing_surfaces:",
    type: "param",
    placeholder: "如 だ,です,だった",
    defaultVal: "だ,です,だった",
    title: "排除指定后接表层",
    desc: "如拦截句末判断「せいだ」「ためだ」或「どころではない」",
  },
  {
    key: "require_clause_initial",
    type: "flag",
    title: "限定句首 / 分句首位置",
    desc: "用于 G6 话语接续词，要求位于句首或标点/并列连词后",
  },
  {
    key: "exclude_preceded_by_case_ni",
    type: "flag",
    title: "排除前接格助词「に」",
    desc: "区分句首「したがって」(G6) 与「指示に従って」(G1)",
  },
  {
    key: "exclude_antecedent_volitional",
    type: "flag",
    title: "排除前接动词意向形",
    desc: "防止「として」(G1) 误吞「〜(よ)うとする」(G3)",
  },
  {
    key: "exclude_if_followed_by_noun",
    type: "flag",
    title: "排除后紧接体言名词",
    desc: "区分逆接接续「ものの」与定语修饰实词用法",
  },
  {
    key: "exclude_followed_by_case_wo_ga",
    type: "flag",
    title: "排除后接格助词「を / が」",
    desc: "区分从句接续「た結果」与实词主宾语「その結果が」",
  },
];

const RW_CORR_MODE_META = {
  advmod_to_tail:                   { label: "陈述副词 → 尾端呼应", desc: "沿副词 advmod 边定位尾谓语构式或 L4 极性（必ずしも〜とは限らない）" },
  focus_particle_to_predicate:      { label: "限定助词 → 否定谓语", desc: "沿带焦点助词的论元边定位谓语否定（Nしか〜ない）" },
  wh_to_concessive_tail:            { label: "疑问词 → 让步句末", desc: "同小句或父小句内配对疑问词与让步尾形（どんな〜(よ)うと）" },
  construction_to_sibling_particle: { label: "前构式 → 兄弟提示助词", desc: "前项构式与后续兄弟小句中的呼应助词配对（だけでなく〜も）" },
  paired_constructions:             { label: "成对对称构式并列", desc: "相邻小句中成对出现的同类构式升级合并（にせよ〜にせよ）" },
  particle_to_construction:         { label: "前助词 → 后构式区间", desc: "起止助词与后续构式组成区间框架（AからBにかけて）" },
  particle_pair_in_clause:          { label: "同小句起止助词对", desc: "同小句内的成对推移/方向助词框架（AからBへと）" },
  reduplicative_same_lemma:         { label: "同动词重复框架", desc: "开启 same_lemma 配对同词元前后项（読めば読むほど / 行くには行ったが）" },
};

const RW_CONN_COND_PRESETS = [
  "nominal", "clause", "default", "verb_past", "sahen_nominal_no",
  "verb_volitional", "verb_irrealis", "verb_continuative", "clause_negative", "antecedent_negative",
];

const RW_SEM_COND_PRESETS = [
  "default", "antecedent_is_clause", "antecedent_non_volitional", "antecedent_past_or_nominal",
];

const RW_RULE_TEMPLATES = [
  {
    id: "tpl_g1",
    cat: "compound_postposition",
    pass: "pass1_local_core",
    title: "G1 复合格助词",
    desc: "体言 + 格助词 + 语法化动词/名词，默认启用内部 L4 屏蔽与宾语反例排除",
    build: (seq) => ({
      rule_id: `g1.custom_${seq}`,
      concept_id: `grammar.construction.custom_${seq}`,
      pass: "pass1_local_core",
      category: "compound_postposition",
      priority: 100,
      matcher: {
        kind: "local_skeleton",
        anchors: { fixed_surfaces: ["に関して"], lemmas: ["関する"] },
        skeleton: [
          { name: "case_ni", role: "particle", label: "格助词", alternatives: [[{ surfaces: ["に"] }]] },
          { name: "verb_core", role: "core", label: "语法化动词", alternatives: [[{ surfaces: ["関し"] }, { surfaces: ["て"] }]] },
          {
            name: "outer_mod", role: "optional_particle", label: "连体/提示后缀", optional: true,
            alternatives: [
              [{ surfaces: ["の"], variant_tag: "连体形" }],
              [{ surfaces: ["は"], variant_tag: "提示对比" }],
            ],
          },
        ],
        antecedent: { accept: ["nominal"], dep_class: "case_or_fixed", expand: "phrase" },
        exclusions: ["exclude_skeleton_verb_with_obj"],
        shadow_l4_inside: true,
        refined_role_label: "相关领域(に関して)",
      },
      entry: {
        canonical_form: "〜に関して",
        title: "相关主题与领域（〜に関して）",
        register: "书面/通用",
        jlpt_level: "N3",
        formula_template: "[{antecedent}] + {skeleton}",
        dynamic_summary_template: "围绕与「{antecedent}」相关的方面展开说明（关于……）。{variant_note}",
        connection_branches: [{ id: "nom", label: "名词 + に関して（は・も）", condition: "nominal" }],
        usage_notes: ["较「について」更偏书面，涵盖对象外围相关事项。"],
        contrast_notes: [],
        examples: [{ ja: "この件に関して詳しい説明を求めた。", zh: "就此事要求做出详细说明。" }],
      },
    }),
  },
  {
    id: "tpl_g2",
    cat: "clausal_connective",
    pass: "pass2_cross_bunsetsu",
    title: "G2 形式名词接续",
    desc: "Pass 2 跨文节从句接续，容错 adnominal_or_compound 与小句展开",
    build: (seq) => ({
      rule_id: `g2.custom_${seq}`,
      concept_id: `grammar.construction.custom_${seq}`,
      pass: "pass2_cross_bunsetsu",
      category: "clausal_connective",
      priority: 105,
      matcher: {
        kind: "local_skeleton",
        anchors: { lemmas: ["際", "さい"] },
        skeleton: [
          { name: "fn_core", role: "formal_noun", label: "形式名词", alternatives: [[{ surfaces: ["際", "さい"] }]] },
          { name: "case_ni", role: "particle", label: "格助词", optional: true, alternatives: [[{ surfaces: ["に"] }]] },
        ],
        antecedent: { accept: ["clause", "nominal"], dep_class: "adnominal_or_compound", expand: "clause_or_phrase" },
        exclusions: ["exclude_followed_by_case_wo_ga"],
        shadow_l4_inside: false,
        refined_role_label: "时机条件(際に)",
      },
      entry: {
        canonical_form: "〜際（に）",
        title: "正式场合时机（〜際に）",
        register: "书面/正式",
        jlpt_level: "N2",
        formula_template: "[{antecedent}] + {skeleton}",
        dynamic_summary_template: "在「{antecedent}」发生或进行之时（在……之际）。",
        connection_branches: [
          { id: "clause", label: "动词辞书形/た形 + 際（に）", condition: "clause" },
          { id: "nom", label: "名词 + の + 際（に）", condition: "nominal" },
        ],
        usage_notes: ["多用于正式通知、公告或礼貌提示。"],
        contrast_notes: [],
        examples: [{ ja: "お帰りの際はお忘れ物にご注意ください。", zh: "离场时请注意不要遗漏随身物品。" }],
      },
    }),
  },
  {
    id: "tpl_g3_pred",
    cat: "functional_predicate",
    pass: "pass1_local_core",
    title: "G3 句末功能谓语",
    desc: "挂载 tail_inflection_slot 复用 L4 尾活用，并启用 L7 从句折叠",
    build: (seq) => ({
      rule_id: `g3.custom_${seq}`,
      concept_id: `grammar.construction.custom_${seq}`,
      pass: "pass1_local_core",
      category: "functional_predicate",
      priority: 115,
      matcher: {
        kind: "local_skeleton",
        anchors: { lemmas: ["はず", "筈"] },
        skeleton: [
          { name: "fn_hazu", role: "formal_noun", label: "形式名词", alternatives: [[{ surfaces: ["はず", "筈"] }]] },
          { name: "pt_ga", role: "particle", label: "主格助词", alternatives: [[{ surfaces: ["が"] }]] },
          { name: "aux_nai", role: "auxiliary", label: "否定谓语", alternatives: [[{ lemmas: ["ない", "無い"] }]] },
        ],
        antecedent: { accept: ["clause"], dep_class: "adnominal_or_compound", expand: "clause" },
        tail_inflection_slot: "aux_nai",
        exclusions: [],
        shadow_l4_inside: false,
        clause_folding: true,
        refined_role_label: "强烈否定推论(はずがない)",
      },
      entry: {
        canonical_form: "〜はずがない",
        title: "绝无可能（〜はずがない）",
        register: "通用",
        jlpt_level: "N3",
        formula_template: "[{antecedent}] + {skeleton}",
        dynamic_summary_template: "从情理或依据推断「{antecedent}」绝不可能成立（不可能……）。{tail_note}",
        connection_branches: [{ id: "clause", label: "用言连体形 + はずがない", condition: "clause" }],
        usage_notes: ["尾部「ない」可继续 L4 活用为「はずがなかった」「はずがありません」。"],
        contrast_notes: [],
        examples: [{ ja: "真面目な彼が遅刻するはずがない。", zh: "认真的他不可能迟到。" }],
      },
    }),
  },
  {
    id: "tpl_g3_keigo",
    cat: "functional_predicate",
    pass: "pass1_local_core",
    title: "G3 框式敬语",
    desc: "接头辞 + 动词/サ变核心 + 敬语尾槽，复用尾部 L4 活用",
    build: (seq) => ({
      rule_id: `g3.keigo_custom_${seq}`,
      concept_id: `grammar.construction.keigo_custom_${seq}`,
      pass: "pass1_local_core",
      category: "functional_predicate",
      priority: 115,
      matcher: {
        kind: "local_skeleton",
        anchors: { surfaces: ["お", "ご"] },
        skeleton: [
          { name: "pref", role: "prefix", label: "敬语接头辞", alternatives: [[{ surfaces: ["お", "ご"], pos_major: ["接頭辞"] }]] },
          { name: "core_act", role: "core", label: "动作核心", alternatives: [[{ pos_major: ["動詞", "名詞"] }]] },
          { name: "aux_tail", role: "auxiliary", label: "敬语尾谓语", alternatives: [[{ lemmas: ["願う", "ねがう"] }]] },
        ],
        tail_inflection_slot: "aux_tail",
        exclusions: [],
        shadow_l4_inside: false,
        clause_folding: false,
      },
      entry: {
        canonical_form: "お／ご〜願う",
        title: "敬语请求框架（お／ご〜願う）",
        register: "敬语",
        jlpt_level: "N2",
        formula_template: "お/ご + [{core_act}] + 願う",
        dynamic_summary_template: "以礼貌敬语框架请求对方实施「{core_act}」。{tail_note}",
        connection_branches: [{ id: "keigo", label: "お+动词连用形 / ご+サ变名词 + 願う", condition: "default" }],
        usage_notes: ["常以「〜願います」「〜願えますか」形式出现。"],
        contrast_notes: [],
        examples: [{ ja: "ご確認のほどお願い申し上げます。", zh: "敬请予以确认。" }],
      },
    }),
  },
  {
    id: "tpl_g4_adv",
    cat: "correlative_frame",
    pass: "pass3_correlative_frame",
    title: "G4 陈述副词呼应",
    desc: "Pass 3 同引号域 1–2 跳小句，沿 advmod 呼应尾端构式或否定极性",
    build: (seq) => ({
      rule_id: `g4.custom_adv_${seq}`,
      concept_id: `grammar.construction.custom_adv_${seq}`,
      pass: "pass3_correlative_frame",
      category: "correlative_frame",
      priority: 135,
      matcher: {
        kind: "correlative",
        mode: "advmod_to_tail",
        head_lemmas: ["まるで"],
        tail_rule_ids: [],
        tail_l4_operators: ["simile_youda"],
        max_clause_hops: 2,
        supersedes_tail: false,
      },
      entry: {
        canonical_form: "まるで〜ようだ",
        title: "比喻呼应（まるで〜ようだ）",
        register: "通用",
        jlpt_level: "N3",
        formula_template: "[{head}] … [{tail}]",
        dynamic_summary_template: "前导副词「{head}」与尾端「{tail}」呼应，强调高度相似的比喻效果（宛如……一般）。",
        connection_branches: [{ id: "corr", label: "まるで + … + ようだ／みたいだ", condition: "default" }],
        usage_notes: ["常与比喻类尾谓语搭配，加强主观形象感。"],
        contrast_notes: [],
        examples: [{ ja: "まるで夢を見ているようだ。", zh: "宛如在做梦一般。" }],
      },
    }),
  },
  {
    id: "tpl_g4_dup",
    cat: "correlative_frame",
    pass: "pass3_correlative_frame",
    title: "G4 同动词重复框架",
    desc: "开启 require_same_lemma，匹配同词元前后对称重复构式",
    build: (seq) => ({
      rule_id: `g4.custom_dup_${seq}`,
      concept_id: `grammar.construction.custom_dup_${seq}`,
      pass: "pass3_correlative_frame",
      category: "correlative_frame",
      priority: 140,
      matcher: {
        kind: "correlative",
        mode: "reduplicative_same_lemma",
        head_l4_operators: ["conditional_ba"],
        tail_following_surfaces: ["ほど"],
        require_same_lemma: true,
        max_clause_hops: 1,
        supersedes_tail: true,
      },
      entry: {
        canonical_form: "VばVほど",
        title: "同动词递进重复（〜ば〜ほど）",
        register: "通用",
        jlpt_level: "N3",
        formula_template: "[{head}] ＋ [{tail}]",
        dynamic_summary_template: "重复同一谓语词元，表示随着「{head}」程度加深，后项变化同步递增（越……越……）。",
        connection_branches: [{ id: "dup", label: "同一动词/形容词ば形 + 辞书形 + ほど", condition: "default" }],
        usage_notes: ["前后两项必须为同一词元（same_lemma）。"],
        contrast_notes: [],
        examples: [{ ja: "読めば読むほど面白くなる。", zh: "越读越有趣。" }],
      },
    }),
  },
  {
    id: "tpl_g7",
    cat: "idiomatic_collocation",
    pass: "pass2_cross_bunsetsu",
    title: "G7 格框架惯用搭配",
    desc: "指定体言与谓语词元 + 允许格/焦点替换助词，容忍中间插入副词",
    build: (seq) => ({
      rule_id: `g7.custom_${seq}`,
      concept_id: `grammar.collocation.custom_${seq}`,
      pass: "pass2_cross_bunsetsu",
      category: "idiomatic_collocation",
      priority: 110,
      matcher: {
        kind: "collocation",
        arg_lemmas: ["気", "き"],
        allowed_particles: ["を", "は", "も", "だけ"],
        pred_lemmas: ["遣う", "使う", "つかう"],
        predicate_polarity: "any",
        dep_class: "argument_to_predicate",
      },
      entry: {
        canonical_form: "気を遣う",
        title: "惯用搭配：费心/顾虑（気を遣う）",
        register: "通用",
        jlpt_level: "N3",
        formula_template: "[{arg}] … {pred}",
        dynamic_summary_template: "惯用格框架搭配，意为「顾虑他人感受、留心照料」。{tail_note}",
        connection_branches: [{ id: "colloc", label: "（对象 + に）+ 気を（可插副词/提示助词）+ 遣う", condition: "default" }],
        usage_notes: ["中间可插入副词或焦点助词（如「気だけは常に遣っている」）。"],
        contrast_notes: [],
        examples: [{ ja: "周囲に気を遣って発言した。", zh: "顾虑着周围人的感受发了言。" }],
      },
    }),
  },
];

function rwClone(obj) {
  return JSON.parse(JSON.stringify(obj));
}

const ruleState = {
  initialized: false,
  viewMode: "workbench", // workbench | matrix | conflicts
  editing: false,        // 默认只读浏览态；点击「编辑规则」进入就地编辑态
  showTemplates: false,
  showAllExclusions: false,
  search: "",
  groupBy: "category",   // category | pass | kind | jlpt | flat
  sortBy: "default",     // default | priority | hits | id
  passFilter: "all",
  catFilter: "all",
  statusFilter: "all",   // all | hit | unhit | excluded | semantic | tail
  collapsedGroups: new Set(),
  selectedRuleId: null,
  selectedSlotKey: "slot:0", // antecedent | consequent | slot:i
  editorTab: "struct",   // struct | json | diff
  rightTab: "preview",   // preview | verify
  previewStyle: "panel", // panel | modal
  previewOccIdx: 0,      // number | "mock"
  matrixSortCol: "default",
  matrixSortDir: "asc",
  jsonDraft: "",
  jsonError: "",
  catalog: null,
  originalById: new Map(),
  seqCounter: 1,
};

function initRuleWorkbenchState() {
  if (ruleState.initialized) return;
  ruleState.initialized = true;
  const raw = VIEWER_DATA.rules_catalog || { schema: "readux.construction-rules.v1", version: "1.0.0", rules: [] };
  ruleState.catalog = rwClone(raw);
  ruleState.originalById = new Map();
  (raw.rules || []).forEach((r) => {
    ruleState.originalById.set(r.rule_id, JSON.stringify(r, null, 2));
  });
  ruleState.selectedRuleId = ruleState.catalog.rules[0]?.rule_id || null;
  ruleState.selectedSlotKey = defaultSlotKeyForRule(ruleState.catalog.rules[0] || null);
}

function getSelectedRule() {
  initRuleWorkbenchState();
  const rules = ruleState.catalog.rules;
  return rules.find((r) => r.rule_id === ruleState.selectedRuleId) || rules[0] || null;
}

function defaultSlotKeyForRule(rule) {
  if (!rule || rule.matcher?.kind !== "local_skeleton") return "slot:0";
  return (rule.matcher.skeleton || []).length > 0 ? "slot:0" : "antecedent";
}

function isRuleDirty(rule) {
  if (!rule) return false;
  const orig = ruleState.originalById.get(rule.rule_id);
  if (orig === undefined) return true;
  return JSON.stringify(rule, null, 2) !== orig;
}

function countDirtyRules() {
  initRuleWorkbenchState();
  const currentIds = new Set(ruleState.catalog.rules.map((r) => r.rule_id));
  let dirty = 0;
  ruleState.catalog.rules.forEach((r) => { if (isRuleDirty(r)) dirty++; });
  ruleState.originalById.forEach((_, id) => { if (!currentIds.has(id)) dirty++; });
  return dirty;
}

let _rwCorpusCache = null;
function getRuleCorpusStats() {
  if (_rwCorpusCache) return _rwCorpusCache;
  const byRule = new Map();
  const ensure = (rid) => {
    if (!byRule.has(rid)) byRule.set(rid, { hits: [], excluded: [], superseded: 0 });
    return byRule.get(rid);
  };
  VIEWER_DATA.samples.forEach((s, si) => {
    (s.construction?.occurrences || []).forEach((o) => {
      const st = ensure(o.rule_id);
      st.hits.push({ si, sampleId: s.id, sampleTitle: s.title, text: s.text, occ: o });
      if (o.superseded_by_occurrence_id) st.superseded++;
    });
    (s.construction?.diagnostics || []).forEach((d) => {
      if (d.outcome === "excluded") {
        ensure(d.rule_id).excluded.push({ si, sampleId: s.id, sampleTitle: s.title, diag: d });
      }
    });
  });
  _rwCorpusCache = byRule;
  return byRule;
}

function getAllowedPlaceholders(rule) {
  const vars = new Set(["skeleton", "variant_note", "tail_note", "semantic_branch_desc"]);
  const m = rule?.matcher;
  if (!m) return Array.from(vars);
  if (m.kind === "local_skeleton") {
    if (m.antecedent) vars.add("antecedent");
    if (m.consequent) vars.add("consequent");
    (m.skeleton || []).forEach((s) => {
      if (s.role === "core" || s.role === "prefix") vars.add(s.name);
    });
  } else if (m.kind === "collocation") {
    vars.add("arg");
    vars.add("pred");
  } else if (m.kind === "correlative") {
    vars.add("head");
    vars.add("tail");
  }
  return Array.from(vars);
}

function extractTemplateVars(str) {
  const out = [];
  const re = /\{([a-zA-Z0-9_]+)\}/g;
  let m;
  while ((m = re.exec(String(str || ""))) !== null) {
    if (!out.includes(m[1])) out.push(m[1]);
  }
  return out;
}

function renderTemplateHighlighted(str, allowedSet) {
  const raw = String(str || "");
  if (!raw) return `<span class="rw-hint">（未填写）</span>`;
  return esc(raw).replace(/\{([a-zA-Z0-9_]+)\}/g, (_, v) => {
    const ok = allowedSet.has(v);
    return `<span class="rw-tpl-var ${ok ? "" : "invalid"}" title="${ok ? "已声明槽位占位符" : "未在当前规则槽位中定义"}">{${v}}</span>`;
  });
}

function lintRule(rule, allRules) {
  const issues = [];
  if (!rule) return issues;
  const idCount = allRules.filter((r) => r.rule_id === rule.rule_id).length;
  if (!rule.rule_id || !rule.rule_id.trim()) issues.push({ level: "err", msg: "缺少 rule_id 唯一标识" });
  else if (idCount > 1) issues.push({ level: "err", msg: `rule_id「${rule.rule_id}」与规则库中其他条目重复` });

  if (!rule.entry?.canonical_form) issues.push({ level: "err", msg: "缺少教育语法规范型 (canonical_form)" });
  if (!rule.entry?.formula_template) issues.push({ level: "warn", msg: "缺少代入公式模板 (formula_template)" });

  const m = rule.matcher || {};
  if (m.kind === "local_skeleton") {
    const anc = m.anchors || {};
    const ancCnt = (anc.fixed_surfaces?.length || 0) + (anc.lemmas?.length || 0) + (anc.surfaces?.length || 0) + (anc.l4_operators?.length || 0);
    if (ancCnt === 0) issues.push({ level: "err", msg: "编译期倒排锚点为空，引擎无法在 O(N) 索引中唤醒" });
    if (!(m.skeleton || []).length) issues.push({ level: "err", msg: "骨架槽位序列为空" });
    if (m.tail_inflection_slot && !(m.skeleton || []).some((s) => s.name === m.tail_inflection_slot)) {
      issues.push({ level: "err", msg: `tail_inflection_slot「${m.tail_inflection_slot}」未指向有效骨架槽位` });
    }
  } else if (m.kind === "collocation") {
    if (!(m.arg_lemmas || []).length || !(m.pred_lemmas || []).length) {
      issues.push({ level: "err", msg: "格框架搭配需同时声明体言词元与谓语词元" });
    }
  } else if (m.kind === "correlative") {
    const idSet = new Set(allRules.map((r) => r.rule_id));
    [...(m.head_rule_ids || []), ...(m.tail_rule_ids || []), ...(m.supersedes_tail_rule_ids || [])].forEach((refId) => {
      if (!idSet.has(refId)) issues.push({ level: "err", msg: `引用的前层规则「${refId}」不存在` });
    });
  }

  const allowed = new Set(getAllowedPlaceholders(rule));
  const used = [...extractTemplateVars(rule.entry?.formula_template), ...extractTemplateVars(rule.entry?.dynamic_summary_template)];
  used.forEach((v) => {
    if (!allowed.has(v)) issues.push({ level: "warn", msg: `模板占位符 {${v}} 未在当前规则槽位中声明` });
  });

  if (!(rule.entry?.connection_branches || []).length) {
    issues.push({ level: "warn", msg: "未填写学校语法接续分支 (connection_branches)" });
  }
  const st = getRuleCorpusStats().get(rule.rule_id);
  if (!st || (st.hits.length === 0 && st.excluded.length === 0)) {
    issues.push({ level: "warn", msg: "当前 35 句基准语料暂无命中或反例拦截记录" });
  }
  if (!issues.length) {
    issues.push({ level: "ok", msg: "Schema 结构完整，且已在当前基准语料中完成实测验证" });
  }
  return issues;
}

function collectRuleAnchorTokens(rule) {
  const m = rule.matcher || {};
  const list = [];
  if (m.kind === "local_skeleton") {
    const a = m.anchors || {};
    (a.fixed_surfaces || []).forEach((v) => list.push({ kind: "fixed_surface", val: v }));
    (a.lemmas || []).forEach((v) => list.push({ kind: "lemma", val: v }));
    (a.surfaces || []).forEach((v) => list.push({ kind: "surface", val: v }));
    (a.l4_operators || []).forEach((v) => list.push({ kind: "l4_operator", val: v }));
  } else if (m.kind === "collocation") {
    (m.arg_lemmas || []).forEach((v) => list.push({ kind: "arg_lemma", val: v }));
    (m.pred_lemmas || []).forEach((v) => list.push({ kind: "pred_lemma", val: v }));
  } else if (m.kind === "correlative") {
    (m.head_lemmas || []).forEach((v) => list.push({ kind: "head_lemma", val: v }));
    (m.focus_particles || []).forEach((v) => list.push({ kind: "focus_particle", val: v }));
    (m.head_rule_ids || []).forEach((v) => list.push({ kind: "ref_rule", val: v }));
    (m.tail_rule_ids || []).forEach((v) => list.push({ kind: "ref_rule", val: v }));
  }
  return list;
}

function getRuleRelations(rule, allRules) {
  const refsOut = [];
  const refsIn = [];
  const m = rule.matcher || {};
  if (m.kind === "correlative") {
    (m.head_rule_ids || []).forEach((id) => refsOut.push({ id, rel: "前导引用" }));
    (m.tail_rule_ids || []).forEach((id) => refsOut.push({ id, rel: "尾端引用" }));
    (m.supersedes_tail_rule_ids || []).forEach((id) => refsOut.push({ id, rel: "升级覆盖" }));
  }
  allRules.forEach((other) => {
    if (other.rule_id === rule.rule_id || other.matcher?.kind !== "correlative") return;
    const om = other.matcher;
    if ((om.head_rule_ids || []).includes(rule.rule_id)) refsIn.push({ id: other.rule_id, rel: "被前导引用" });
    if ((om.tail_rule_ids || []).includes(rule.rule_id)) refsIn.push({ id: other.rule_id, rel: "被尾端引用" });
    if ((om.supersedes_tail_rule_ids || []).includes(rule.rule_id)) refsIn.push({ id: other.rule_id, rel: "被升级覆盖" });
  });

  const myVals = new Set(collectRuleAnchorTokens(rule).map((t) => t.val));
  const sharedAnchor = [];
  allRules.forEach((other) => {
    if (other.rule_id === rule.rule_id) return;
    const common = collectRuleAnchorTokens(other).map((t) => t.val).filter((v) => myVals.has(v));
    if (common.length) {
      sharedAnchor.push({ rule: other, common: Array.from(new Set(common)) });
    }
  });
  sharedAnchor.sort((a, b) => (b.rule.priority || 0) - (a.rule.priority || 0));
  return { refsOut, refsIn, sharedAnchor };
}

function buildAnchorConflictClusters(allRules) {
  const map = new Map();
  allRules.forEach((r) => {
    const seenKeys = new Set();
    collectRuleAnchorTokens(r).forEach((t) => {
      const k = `${t.kind}:${t.val}`;
      if (seenKeys.has(k)) return;
      seenKeys.add(k);
      if (!map.has(k)) map.set(k, { kind: t.kind, val: t.val, rules: [] });
      map.get(k).rules.push(r);
    });
  });
  return Array.from(map.values())
    .filter((g) => g.rules.length >= 2)
    .map((g) => ({
      ...g,
      rules: [...g.rules].sort((a, b) => (b.priority || 0) - (a.priority || 0) || a.pass.localeCompare(b.pass)),
    }))
    .sort((a, b) => b.rules.length - a.rules.length || a.val.localeCompare(b.val));
}

function getFilteredRules() {
  initRuleWorkbenchState();
  const stats = getRuleCorpusStats();
  const q = ruleState.search.trim().toLowerCase();
  const rules = ruleState.catalog.rules.filter((r) => {
    if (ruleState.passFilter !== "all" && r.pass !== ruleState.passFilter) return false;
    if (ruleState.catFilter !== "all" && r.category !== ruleState.catFilter) return false;
    const st = stats.get(r.rule_id) || { hits: [], excluded: [] };
    if (ruleState.statusFilter === "hit" && st.hits.length === 0) return false;
    if (ruleState.statusFilter === "unhit" && st.hits.length > 0) return false;
    if (ruleState.statusFilter === "excluded" && st.excluded.length === 0) return false;
    if (ruleState.statusFilter === "semantic" && !(r.entry?.semantic_branches || []).length) return false;
    if (ruleState.statusFilter === "tail" && !r.matcher?.tail_inflection_slot) return false;
    if (q) {
      const m = r.matcher || {};
      const hay = [
        r.rule_id, r.concept_id, r.entry?.canonical_form, r.entry?.title,
        r.entry?.jlpt_level, r.entry?.register,
        ...(m.anchors?.fixed_surfaces || []), ...(m.anchors?.lemmas || []), ...(m.anchors?.surfaces || []),
        ...(m.arg_lemmas || []), ...(m.pred_lemmas || []), ...(m.head_lemmas || []),
        ...(r.entry?.examples || []).map((e) => e.ja + " " + e.zh),
      ].join(" ").toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  const sorted = [...rules];
  if (ruleState.sortBy === "priority") {
    sorted.sort((a, b) => (b.priority || 0) - (a.priority || 0) || a.rule_id.localeCompare(b.rule_id));
  } else if (ruleState.sortBy === "hits") {
    sorted.sort((a, b) => ((stats.get(b.rule_id)?.hits.length || 0) - (stats.get(a.rule_id)?.hits.length || 0)) || (b.priority || 0) - (a.priority || 0));
  } else if (ruleState.sortBy === "id") {
    sorted.sort((a, b) => a.rule_id.localeCompare(b.rule_id));
  }
  return sorted;
}

function summarizeRuleAnchors(rule) {
  const m = rule.matcher || {};
  if (m.kind === "local_skeleton") {
    const a = m.anchors || {};
    const parts = [];
    if (a.fixed_surfaces?.length) parts.push(a.fixed_surfaces.slice(0, 2).join("/"));
    if (a.lemmas?.length) parts.push(`‹${a.lemmas.slice(0, 2).join("/")}›`);
    if (a.surfaces?.length) parts.push(a.surfaces.slice(0, 2).join("/"));
    if (a.l4_operators?.length) parts.push(`L4:${a.l4_operators.join("/")}`);
    return parts.join(" · ") || "无锚点";
  }
  if (m.kind === "collocation") {
    return `${(m.arg_lemmas || []).slice(0, 2).join("/")} → ${(m.pred_lemmas || []).slice(0, 2).join("/")}`;
  }
  if (m.kind === "correlative") {
    return RW_CORR_MODE_META[m.mode]?.label || m.mode;
  }
  return "-";
}

function summarizeSlotCompact(slot) {
  const alts = slot.alternatives || [];
  if (!alts.length) return "(空)";
  const first = alts[0].map((tok) => {
    if (tok.surfaces?.length) return tok.surfaces.slice(0, 2).join("/");
    if (tok.lemmas?.length) return `‹${tok.lemmas[0]}›`;
    if (tok.pos_major?.length) return tok.pos_major.join("/");
    if (tok.ud_pos?.length) return tok.ud_pos.join("/");
    return "*";
  }).join("");
  return alts.length > 1 ? `${first} 等${alts.length}支` : first;
}

function describeExclusion(exStr) {
  for (const p of RW_EXCLUSION_PRESETS) {
    if (p.type === "flag" && exStr === p.key) {
      return { title: p.title, desc: p.desc, param: "" };
    }
    if (p.type === "param" && exStr.startsWith(p.key)) {
      return { title: p.title, desc: p.desc, param: exStr.slice(p.key.length) };
    }
  }
  return { title: exStr, desc: "自定义排除规则", param: "" };
}

// ============================================================================
// 原生矢量 SVG 匹配拓扑图绘制（支持点击节点聚焦槽位明细）
// ============================================================================

function measureSvgLabelWidth(str, minW = 92, maxW = 168) {
  let units = 0;
  for (const ch of String(str || "")) units += ch.charCodeAt(0) > 127 ? 12.5 : 7.2;
  return Math.max(minW, Math.min(maxW, Math.round(units + 24)));
}

function truncText(str, maxLen = 14) {
  const s = String(str || "");
  return s.length > maxLen ? s.slice(0, maxLen - 1) + "…" : s;
}

function renderTopologySvg(rule) {
  const m = rule.matcher || {};
  const defs = `
    <defs>
      <marker id="rw-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
        <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="#64748b" />
      </marker>
      <marker id="rw-arrow-accent" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
        <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="#2563eb" />
      </marker>
      <marker id="rw-arrow-green" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
        <path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="#15803d" />
      </marker>
    </defs>`;

  if (m.kind === "local_skeleton") {
    const items = [];
    if (m.antecedent || ruleState.editing) {
      const ant = m.antecedent;
      const accTxt = ant ? (ant.accept || []).map((k) => RW_ACCEPT_OPTIONS.find((o) => o.value === k)?.label || k).slice(0, 2).join(" / ") : "未启用";
      const depShort = ant ? (RW_DEP_CLASS_OPTIONS.find((o) => o.value === (ant.dep_class || "any_connected"))?.short || ant.dep_class) : "";
      items.push({
        key: "antecedent",
        kind: "ext",
        enabled: Boolean(ant),
        badge: "前接引数",
        badgeColor: "#ca8a04",
        title: truncText(accTxt, 13),
        sub: ant ? (RW_EXPAND_OPTIONS.find((o) => o.value === (ant.expand || "phrase"))?.short || ant.expand) : "点击启用",
        edgeOut: ant ? depShort : "",
        w: measureSvgLabelWidth(accTxt, 108, 152),
      });
    }
    (m.skeleton || []).forEach((s, i) => {
      const rm = RW_SLOT_ROLE_META[s.role] || { label: s.role, color: "#475569" };
      const sum = summarizeSlotCompact(s);
      items.push({
        key: `slot:${i}`,
        kind: "slot",
        enabled: true,
        optional: Boolean(s.optional),
        gap: s.allow_gap_tokens || 0,
        isTail: m.tail_inflection_slot === s.name,
        badge: rm.label,
        badgeColor: rm.color,
        title: truncText(sum, 13),
        sub: truncText(s.label || s.name, 12),
        w: measureSvgLabelWidth(sum, 96, 150),
      });
    });
    if (m.consequent || ruleState.editing) {
      const cons = m.consequent;
      const depShort = cons ? (RW_DEP_CLASS_OPTIONS.find((o) => o.value === (cons.dep_class || "nominal_modifier"))?.short || cons.dep_class) : "";
      items.push({
        key: "consequent",
        kind: "cons",
        enabled: Boolean(cons),
        badge: "后项体言",
        badgeColor: "#7c3aed",
        title: cons ? "被修饰名词" : "未启用",
        sub: cons ? depShort : "点击启用",
        edgeIn: cons ? depShort : "",
        w: 108,
      });
    }

    const gapX = 34;
    const padX = 16;
    const nodeY = 24;
    const nodeH = 58;
    let curX = padX;
    items.forEach((it, idx) => {
      const extraGap = (it.gap > 0 || (idx > 0 && items[idx - 1].edgeOut) || it.edgeIn) ? 26 : 0;
      if (idx > 0) curX += gapX + extraGap;
      it.x = curX;
      curX += it.w;
    });
    const hasTail = items.some((it) => it.isTail);
    const totalW = Math.max(540, curX + padX);
    const totalH = hasTail ? 132 : 98;

    let edgesSvg = "";
    for (let i = 0; i < items.length - 1; i++) {
      const a = items[i];
      const b = items[i + 1];
      const x1 = a.x + a.w;
      const x2 = b.x;
      const y = nodeY + nodeH / 2;
      const midX = (x1 + x2) / 2;
      const lbl = a.edgeOut || b.edgeIn || (b.gap ? `插词≤${b.gap}` : "");
      const dashed = !a.enabled || !b.enabled || b.gap > 0;
      edgesSvg += `<line x1="${x1 + 2}" y1="${y}" x2="${x2 - 4}" y2="${y}" stroke="${b.gap ? "#d97706" : "#94a3b8"}" stroke-width="1.5" ${dashed ? 'stroke-dasharray="4 3"' : ""} marker-end="url(#rw-arrow)" />`;
      if (lbl) {
        edgesSvg += `<text x="${midX}" y="${y - 7}" text-anchor="middle" font-size="10" fill="${b.gap ? "#b45309" : "#64748b"}" font-family="var(--font-ui)">${esc(lbl)}</text>`;
      }
    }

    let nodesSvg = "";
    items.forEach((it) => {
      const isSel = ruleState.selectedSlotKey === it.key;
      const stroke = isSel ? "#2563eb" : it.kind === "ext" ? "#ca8a04" : it.kind === "cons" ? "#7c3aed" : "#cbd5e1";
      const fill = isSel ? "#eff6ff" : it.kind === "ext" ? "#fffdf5" : it.kind === "cons" ? "#faf5ff" : "#ffffff";
      const dash = (!it.enabled || it.optional || it.kind !== "slot") ? 'stroke-dasharray="4 3"' : "";
      const op = it.enabled ? 1 : 0.5;
      nodesSvg += `
        <g class="rw-svg-node ${isSel ? "selected" : ""}" data-rw-slot="${esc(it.key)}" opacity="${op}">
          <rect class="node-box" x="${it.x}" y="${nodeY}" width="${it.w}" height="${nodeH}" rx="7" fill="${fill}" stroke="${stroke}" stroke-width="${isSel ? 2 : 1.3}" ${dash} />
          <rect x="${it.x + 8}" y="${nodeY + 7}" width="${Math.min(it.w - 16, it.badge.length * 10 + 12)}" height="16" rx="4" fill="${it.badgeColor}" />
          <text x="${it.x + 14}" y="${nodeY + 18.5}" font-size="9.5" font-weight="700" fill="#ffffff" font-family="var(--font-ui)">${esc(it.badge)}</text>
          ${it.optional ? `<text x="${it.x + it.w - 8}" y="${nodeY + 18}" text-anchor="end" font-size="9.5" fill="#64748b">可选</text>` : ""}
          <text x="${it.x + 8}" y="${nodeY + 37}" font-size="12" font-weight="700" fill="#0f172a" font-family="var(--font-ja)">${esc(it.title)}</text>
          <text x="${it.x + 8}" y="${nodeY + 51}" font-size="10" fill="#64748b" font-family="var(--font-ui)">${esc(it.sub)}</text>
        </g>`;

      if (it.isTail) {
        const cx = it.x + it.w / 2;
        const yStart = nodeY + nodeH;
        const yEnd = yStart + 22;
        nodesSvg += `
          <path d="M ${cx} ${yStart + 1} L ${cx} ${yEnd - 3}" stroke="#15803d" stroke-width="1.5" stroke-dasharray="3 2" marker-end="url(#rw-arrow-green)" />
          <rect x="${cx - 56}" y="${yEnd}" width="112" height="22" rx="11" fill="#f0fdf4" stroke="#86efac" stroke-width="1.2" />
          <text x="${cx}" y="${yEnd + 14.5}" text-anchor="middle" font-size="10.5" font-weight="600" fill="#166534">+ 1层 L4 尾活用</text>`;
      }
    });

    return `<svg class="rw-topo-svg" width="${totalW}" height="${totalH}" viewBox="0 0 ${totalW} ${totalH}">${defs}${edgesSvg}${nodesSvg}</svg>`;
  }

  if (m.kind === "collocation") {
    const argRaw = (m.arg_lemmas || []).join(" / ") || "体言";
    const ptRaw = (m.allowed_particles || []).join("・") || "格助词";
    const predRaw = (m.pred_lemmas || []).join(" / ") || "谓语";
    const argTxt = truncText(argRaw, 14);
    const ptTxt = truncText(`助词：${ptRaw}`, 16);
    const predTxt = truncText(predRaw, 14);
    const polTxt = m.predicate_polarity === "negative" ? "限定否定极性" : m.predicate_polarity === "positive" ? "限定肯定极性" : "不限极性";
    const depTxt = m.dep_class || "argument_to_predicate";
    const leftW = Math.max(196, Math.min(236, measureSvgLabelWidth(ptTxt, 196, 236)));
    const rightW = Math.max(188, Math.min(226, measureSvgLabelWidth(predTxt, 188, 226)));
    const bridgeW = 216;
    const padX = 16;
    const leftX = padX;
    const rightX = leftX + leftW + bridgeW;
    const midX = leftX + leftW + bridgeW / 2;
    const totalW = rightX + rightW + padX;
    const totalH = 114;
    return `<svg class="rw-topo-svg" width="${totalW}" height="${totalH}" viewBox="0 0 ${totalW} ${totalH}">
      ${defs}
      <rect x="${leftX}" y="38" width="${leftW}" height="60" rx="7" fill="#ffffff" stroke="#059669" stroke-width="1.5" />
      <rect x="${leftX + 8}" y="45" width="56" height="16" rx="4" fill="#059669" />
      <text x="${leftX + 36}" y="56.5" text-anchor="middle" font-size="9.5" font-weight="700" fill="#fff">体言论元</text>
      <text x="${leftX + 8}" y="76" font-size="13" font-weight="700" fill="#0f172a" font-family="var(--font-ja)">${esc(argTxt)}</text>
      <text x="${leftX + 8}" y="91" font-size="10" fill="#64748b" font-family="var(--font-ja)">${esc(ptTxt)}</text>

      <path d="M ${leftX + leftW} 58 Q ${midX} 10 ${rightX - 2} 58" fill="none" stroke="#059669" stroke-width="1.8" marker-end="url(#rw-arrow-green)" />
      <rect x="${midX - 84}" y="14" width="168" height="20" rx="10" fill="#ecfdf5" stroke="#a7f3d0" />
      <text x="${midX}" y="27.5" text-anchor="middle" font-size="10.5" font-weight="600" fill="#047857">${esc(depTxt)}</text>
      <text x="${midX}" y="75" text-anchor="middle" font-size="10" fill="#64748b">允许中间插词与焦点助词替换</text>

      <rect x="${rightX}" y="38" width="${rightW}" height="60" rx="7" fill="#ffffff" stroke="#2563eb" stroke-width="1.5" />
      <rect x="${rightX + 8}" y="45" width="56" height="16" rx="4" fill="#2563eb" />
      <text x="${rightX + 36}" y="56.5" text-anchor="middle" font-size="9.5" font-weight="700" fill="#fff">谓语核心</text>
      <text x="${rightX + 8}" y="76" font-size="13" font-weight="700" fill="#0f172a" font-family="var(--font-ja)">${esc(predTxt)}</text>
      <text x="${rightX + 8}" y="91" font-size="10" fill="#64748b">${esc(polTxt)} · 复用 L4</text>
    </svg>`;
  }

  if (m.kind === "correlative") {
    const headParts = [
      ...(m.head_lemmas || []),
      ...(m.focus_particles || []),
      ...(m.head_particles || []),
      ...(m.head_rule_ids || []),
      ...(m.head_l4_operators || []).map((x) => `L4:${x}`),
    ];
    const tailParts = [
      ...(m.tail_rule_ids || []),
      ...(m.tail_l4_operators || []).map((x) => `L4:${x}`),
      ...(m.sibling_particles || []),
      ...(m.tail_particles || []),
      ...(m.tail_forms || []),
      ...(m.tail_following_surfaces || []),
    ];
    const headTxt = truncText(headParts.join(" / ") || "前导端", 18);
    const tailTxt = truncText(tailParts.join(" / ") || "呼应尾端", 18);
    const modeLbl = RW_CORR_MODE_META[m.mode]?.label || m.mode;
    const supFlags = [];
    if (m.supersedes_both) supFlags.push("升级覆盖两端前层构式");
    else {
      if (m.supersedes_head) supFlags.push("覆盖前导构式");
      if (m.supersedes_tail) supFlags.push("覆盖尾端构式");
    }
    if ((m.supersedes_tail_rule_ids || []).length) supFlags.push(`指定覆盖 ${m.supersedes_tail_rule_ids.join(", ")}`);
    const totalW = 640;
    const totalH = supFlags.length ? 132 : 108;

    return `<svg class="rw-topo-svg" width="${totalW}" height="${totalH}" viewBox="0 0 ${totalW} ${totalH}">
      ${defs}
      <rect x="12" y="10" width="${totalW - 24}" height="${totalH - 20}" rx="9" fill="#fafaff" stroke="#c4b5fd" stroke-dasharray="5 3" />
      <text x="24" y="25" font-size="10.5" font-weight="600" fill="#6d28d9">同一 QuoteScope 引号域 · 跨小句 ≤ ${m.max_clause_hops ?? 2} 跳${m.require_same_lemma ? " · 要求同词元 (same_lemma)" : ""}</text>

      <rect x="28" y="36" width="206" height="54" rx="7" fill="#ffffff" stroke="#7c3aed" stroke-width="1.5" />
      <rect x="36" y="43" width="60" height="16" rx="4" fill="#7c3aed" />
      <text x="66" y="54.5" text-anchor="middle" font-size="9.5" font-weight="700" fill="#fff">前导端 Head</text>
      <text x="36" y="76" font-size="12.5" font-weight="700" fill="#0f172a" font-family="var(--font-ja)">${esc(headTxt)}</text>

      <line x1="238" y1="63" x2="400" y2="63" stroke="#7c3aed" stroke-width="1.8" stroke-dasharray="4 3" marker-end="url(#rw-arrow-accent)" />
      <rect x="254" y="44" width="132" height="18" rx="9" fill="#f3e8ff" stroke="#d8b4fe" />
      <text x="320" y="56" text-anchor="middle" font-size="10" font-weight="600" fill="#6b21a8">${esc(truncText(modeLbl, 13))}</text>

      <rect x="406" y="36" width="206" height="54" rx="7" fill="#ffffff" stroke="#2563eb" stroke-width="1.5" />
      <rect x="414" y="43" width="60" height="16" rx="4" fill="#2563eb" />
      <text x="444" y="54.5" text-anchor="middle" font-size="9.5" font-weight="700" fill="#fff">呼应端 Tail</text>
      <text x="414" y="76" font-size="12.5" font-weight="700" fill="#0f172a" font-family="var(--font-ja)">${esc(tailTxt)}</text>

      ${supFlags.length ? `<text x="320" y="110" text-anchor="middle" font-size="10.5" font-weight="600" fill="#b45309">Pass 3 升级策略：${esc(supFlags.join(" · "))}</text>` : ""}
    </svg>`;
  }

  return `<div class="rw-empty-note">暂无对应拓扑图</div>`;
}

// ============================================================================
// 动态词条预览构造与行级 Diff
// ============================================================================

function buildSimulatedOccurrence(rule) {
  const stats = getRuleCorpusStats().get(rule.rule_id);
  const hits = stats?.hits || [];
  const useReal = ruleState.previewOccIdx !== "mock" && hits[ruleState.previewOccIdx];
  const baseOcc = useReal ? hits[ruleState.previewOccIdx].occ : null;

  const vars = {};
  const m = rule.matcher || {};
  let actualSurface = "";
  let constituents = [];
  let variantTags = [];
  let tailInflection = null;

  if (baseOcc) {
    (baseOcc.slots || []).forEach((s) => { vars[s.name] = s.surface; });
    actualSurface = baseOcc.contextual?.actual_surface || "";
    constituents = baseOcc.constituents || [];
    variantTags = baseOcc.variant_tags || [];
    tailInflection = baseOcc.tail_inflection || null;
  } else if (m.kind === "local_skeleton") {
    const skelParts = [];
    (m.skeleton || []).forEach((s) => {
      if (s.optional) return;
      const firstSeq = (s.alternatives || [])[0] || [];
      const surf = firstSeq.map((t) => t.surfaces?.[0] || t.lemmas?.[0] || (t.pos_major?.[0] === "動詞" ? "読み" : "語")).join("");
      skelParts.push(surf);
      constituents.push({ slot_name: s.name, role: s.role, label: s.label, surface: surf, lemma: firstSeq[0]?.lemmas?.[0] || surf });
      if (s.role === "core" || s.role === "prefix") vars[s.name] = surf;
    });
    actualSurface = skelParts.join("") || rule.entry?.canonical_form || "";
    if (m.antecedent) {
      vars.antecedent = (m.antecedent.accept || []).includes("clause") ? "条件を満たす" : "対象名詞";
    }
    if (m.consequent) vars.consequent = "後ろの名詞";
  } else if (m.kind === "collocation") {
    vars.arg = `${m.arg_lemmas?.[0] || "体言"}${m.allowed_particles?.[0] || "を"}`;
    vars.pred = m.pred_lemmas?.[0] || "謂語";
    actualSurface = `${vars.arg}…${vars.pred}`;
    constituents = [
      { slot_name: "arg", role: "core", label: "搭配论元", surface: vars.arg, lemma: m.arg_lemmas?.[0] || "" },
      { slot_name: "pred", role: "core", label: "搭配谓语", surface: vars.pred, lemma: m.pred_lemmas?.[0] || "" },
    ];
  } else if (m.kind === "correlative") {
    vars.head = m.head_lemmas?.[0] || m.focus_particles?.[0] || "前項";
    vars.tail = m.tail_following_surfaces?.[0] || "後項";
    actualSurface = `${vars.head}…${vars.tail}`;
    constituents = [
      { slot_name: "head", role: "core", label: "呼应前项", surface: vars.head, lemma: vars.head },
      { slot_name: "tail", role: "core", label: "呼应后项", surface: vars.tail, lemma: vars.tail },
    ];
  }

  if (!vars.skeleton) vars.skeleton = actualSurface || rule.entry?.canonical_form || "";
  vars.variant_note = variantTags.length ? `当前变体：${variantTags.join("、")}。` : "";
  vars.tail_note = tailInflection ? `尾部实际活用：${tailInflection.summary_label}。` : "";

  const interp = (tpl) => {
    let out = String(tpl || "");
    Object.entries(vars).forEach(([k, v]) => { out = out.split(`{${k}}`).join(v); });
    return out;
  };

  const sems = rule.entry?.semantic_branches || [];
  let resolvedSem = null;
  let candSems = [];
  if (sems.length) {
    const matchedId = baseOcc?.contextual?.resolved_semantic_branch?.id;
    const picked = sems.find((b) => b.id === matchedId) || sems[0];
    resolvedSem = { id: picked.id, label: picked.label, description: interp(picked.desc) };
    candSems = sems.filter((b) => b.id !== picked.id).map((b) => ({ id: b.id, label: b.label, description: interp(b.desc) }));
    vars.semantic_branch_desc = resolvedSem.description;
  } else {
    vars.semantic_branch_desc = "";
  }

  const matchedConnId = baseOcc?.contextual?.matched_connection_branch_id || rule.entry?.connection_branches?.[0]?.id;
  const connViews = (rule.entry?.connection_branches || []).map((cb) => ({
    id: cb.id,
    label: cb.label,
    matched: cb.id === matchedConnId,
  }));

  return {
    id: baseOcc?.id || `preview:${rule.rule_id}`,
    rule_id: rule.rule_id,
    concept_id: rule.concept_id,
    pass: rule.pass,
    category: rule.category,
    canonical_form: rule.entry?.canonical_form || "(未命名)",
    title: rule.entry?.title || "",
    register: rule.entry?.register || "",
    jlpt_level: rule.entry?.jlpt_level || "",
    status: baseOcc?.status || "observed",
    constituents,
    variant_tags: variantTags,
    tail_inflection: tailInflection,
    contextual: {
      actual_surface: vars.skeleton,
      instantiated_formula: interp(rule.entry?.formula_template || "{skeleton}"),
      rendered_summary: interp(rule.entry?.dynamic_summary_template || ""),
      matched_connection_branch_id: matchedConnId,
      connection_branches: connViews,
      resolved_semantic_branch: resolvedSem,
      candidate_semantic_branches: candSems,
      usage_notes: rule.entry?.usage_notes || [],
      contrast_notes: rule.entry?.contrast_notes || [],
      examples: rule.entry?.examples || [],
    },
    _vars: vars,
  };
}

function computeLineDiff(oldText, newText) {
  const a = oldText.split("\n");
  const b = newText.split("\n");
  const m = a.length, n = b.length;
  const dp = Array.from({ length: m + 1 }, () => new Int32Array(n + 1));
  for (let i = m - 1; i >= 0; i--) {
    for (let j = n - 1; j >= 0; j--) {
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }
  const out = [];
  let i = 0, j = 0, added = 0, removed = 0;
  while (i < m && j < n) {
    if (a[i] === b[j]) { out.push({ type: "eq", line: a[i] }); i++; j++; }
    else if (dp[i + 1][j] >= dp[i][j + 1]) { out.push({ type: "del", line: a[i] }); removed++; i++; }
    else { out.push({ type: "add", line: b[j] }); added++; j++; }
  }
  while (i < m) { out.push({ type: "del", line: a[i++] }); removed++; }
  while (j < n) { out.push({ type: "add", line: b[j++] }); added++; }
  return { lines: out, added, removed };
}

function openRuleInWorkbench(ruleId) {
  initRuleWorkbenchState();
  const exists = ruleState.catalog.rules.some((r) => r.rule_id === ruleId);
  if (exists) {
    ruleState.selectedRuleId = ruleId;
    ruleState.selectedSlotKey = defaultSlotKeyForRule(getSelectedRule());
    ruleState.previewOccIdx = 0;
    ruleState.viewMode = "workbench";
    ruleState.jsonError = "";
  }
  state.tab = "rules";
  renderAll();
}

// ============================================================================
// 主视图渲染：顶部控制栏 + 三大视角（规则工作台 / 整理总表 / 锚点与冲突）
// ============================================================================

function renderRulesView() {
  initRuleWorkbenchState();
  const container = document.getElementById("view-rules");
  const ed = ruleState.editing;
  const dirtyCnt = countDirtyRules();
  const totalCnt = ruleState.catalog.rules.length;
  const conflictCnt = buildAnchorConflictClusters(ruleState.catalog.rules).length;

  const tplDrawerHtml = (ed && ruleState.showTemplates) ? `
    <div class="rw-tpl-bar">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
        <strong style="font-size:12px;color:#0f172a;">从标准构式模板新建规则</strong>
        <button class="rw-btn xs ghost" id="rw-close-tpl">关闭</button>
      </div>
      <div class="rw-tpl-grid">
        ${RW_RULE_TEMPLATES.map((t) => {
          const cm = catMeta(t.cat);
          const pm = passMeta(t.pass);
          return `<button class="rw-tpl-card" data-rw-tpl="${t.id}">
            <div class="rw-tpl-title">
              <span class="cat-tag" style="background:${cm.color}">${cm.code}</span>
              <span class="pass-tag">${pm.code}</span>
              <span>${esc(t.title)}</span>
            </div>
            <div class="rw-tpl-desc">${esc(t.desc)}</div>
          </button>`;
        }).join("")}
      </div>
    </div>` : "";

  container.innerHTML = `
    <div class="rw-shell">
      <div class="rw-topbar">
        <div class="rw-topbar-left">
          <div class="rw-seg" role="tablist" aria-label="规则整理视角">
            <button class="rw-seg-btn ${ruleState.viewMode === "workbench" ? "active" : ""}" data-rw-view="workbench">规则工作台</button>
            <button class="rw-seg-btn ${ruleState.viewMode === "matrix" ? "active" : ""}" data-rw-view="matrix">整理总表 (${totalCnt})</button>
            <button class="rw-seg-btn ${ruleState.viewMode === "conflicts" ? "active" : ""}" data-rw-view="conflicts">锚点与冲突 (${conflictCnt})</button>
          </div>
          <span class="rw-status-note ${ed ? "editing" : ""}">
            <span class="rw-dot" style="background:${ed ? "#d97706" : "#64748b"}"></span>
            ${ed ? "编辑态 · 静态页变更保留在当前会话，可导出 rules.json" : "只读浏览 · 支持 ↑/↓ 快速切换规则"}
          </span>
          <span id="rw-dirty-badge">${dirtyCnt > 0 ? `<span class="badge badge-warn">已改 ${dirtyCnt} 条</span>` : ""}</span>
        </div>

        <div class="rw-topbar-right">
          ${ed ? `
            <button class="rw-btn" id="rw-btn-new-tpl">+ 新建规则</button>
            <button class="rw-btn" id="rw-btn-dup">复制当前</button>
            <button class="rw-btn danger ${dirtyCnt > 0 ? "" : "hidden"}" id="rw-btn-reset-all">还原全部</button>
          ` : ""}
          <button class="rw-btn ${ed ? "primary" : ""}" id="rw-toggle-edit">${ed ? "完成编辑" : "编辑规则"}</button>
          <button class="rw-btn" id="rw-btn-export">导出 rules.json</button>
        </div>
      </div>
      ${tplDrawerHtml}
      <div id="rw-body"></div>
    </div>`;

  container.querySelectorAll("[data-rw-view]").forEach((btn) => {
    btn.onclick = () => { ruleState.viewMode = btn.dataset.rwView; renderRulesView(); };
  });
  container.querySelector("#rw-toggle-edit").onclick = () => {
    ruleState.editing = !ruleState.editing;
    if (!ruleState.editing) ruleState.showTemplates = false;
    renderRulesView();
  };
  container.querySelector("#rw-btn-new-tpl")?.addEventListener("click", () => {
    ruleState.showTemplates = !ruleState.showTemplates;
    renderRulesView();
  });
  container.querySelector("#rw-close-tpl")?.addEventListener("click", () => {
    ruleState.showTemplates = false;
    renderRulesView();
  });
  container.querySelectorAll("[data-rw-tpl]").forEach((btn) => {
    btn.onclick = () => {
      const tpl = RW_RULE_TEMPLATES.find((t) => t.id === btn.dataset.rwTpl);
      if (!tpl) return;
      const newRule = tpl.build(ruleState.seqCounter++);
      ruleState.catalog.rules.unshift(newRule);
      ruleState.selectedRuleId = newRule.rule_id;
      ruleState.selectedSlotKey = defaultSlotKeyForRule(newRule);
      ruleState.previewOccIdx = "mock";
      ruleState.showTemplates = false;
      ruleState.viewMode = "workbench";
      ruleState.editorTab = "struct";
      renderRulesView();
    };
  });
  container.querySelector("#rw-btn-dup")?.addEventListener("click", () => {
    const cur = getSelectedRule();
    if (!cur) return;
    const copy = rwClone(cur);
    const seq = ruleState.seqCounter++;
    copy.rule_id = `${cur.rule_id}_copy_${seq}`;
    copy.concept_id = `${cur.concept_id}_copy_${seq}`;
    copy.entry.title = `${cur.entry.title}（副本）`;
    const idx = ruleState.catalog.rules.findIndex((r) => r.rule_id === cur.rule_id);
    ruleState.catalog.rules.splice(idx + 1, 0, copy);
    ruleState.selectedRuleId = copy.rule_id;
    ruleState.selectedSlotKey = defaultSlotKeyForRule(copy);
    ruleState.previewOccIdx = "mock";
    renderRulesView();
  });
  container.querySelector("#rw-btn-reset-all")?.addEventListener("click", () => {
    const raw = VIEWER_DATA.rules_catalog || { schema: "readux.construction-rules.v1", version: "1.0.0", rules: [] };
    ruleState.catalog = rwClone(raw);
    if (!ruleState.catalog.rules.some((r) => r.rule_id === ruleState.selectedRuleId)) {
      ruleState.selectedRuleId = ruleState.catalog.rules[0]?.rule_id || null;
    }
    ruleState.selectedSlotKey = defaultSlotKeyForRule(getSelectedRule());
    ruleState.jsonError = "";
    renderRulesView();
  });
  container.querySelector("#rw-btn-export").onclick = () => {
    const blob = new Blob([JSON.stringify(ruleState.catalog, null, 2)], { type: "application/json;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "rules.json";
    a.click();
    URL.revokeObjectURL(url);
  };

  if (ruleState.viewMode === "matrix") renderRuleMatrixView();
  else if (ruleState.viewMode === "conflicts") renderRuleConflictsView();
  else renderRuleWorkbenchBody();
}

// ============================================================================
// 视角 1：三栏规则工作台
// ============================================================================

function renderRuleWorkbenchBody() {
  const host = document.getElementById("rw-body");
  const allRules = ruleState.catalog.rules;
  const catCounts = {};
  const passCounts = {};
  allRules.forEach((r) => {
    catCounts[r.category] = (catCounts[r.category] || 0) + 1;
    passCounts[r.pass] = (passCounts[r.pass] || 0) + 1;
  });

  host.innerHTML = `
    <div class="rw-grid">
      <aside class="card rw-sticky-col rw-sidebar-col">
        <div class="card-header" style="padding:7px 10px;">
          <div class="card-title">规则目录 <span class="mono" id="rw-list-count" style="color:var(--text-muted)"></span></div>
          <button class="rw-btn xs ghost" id="rw-clear-filters">重置</button>
        </div>
        <div class="rw-filter-box">
          <input class="rw-input" id="rw-search" type="search" placeholder="检索 ID、规范型、锚点或例句…" value="${esc(ruleState.search)}" />
          <div class="rw-filter-row">
            <select class="rw-select" id="rw-group-by" title="分组维度">
              <option value="category" ${ruleState.groupBy === "category" ? "selected" : ""}>按 G1–G7 类别</option>
              <option value="pass" ${ruleState.groupBy === "pass" ? "selected" : ""}>按 Pass 分层</option>
              <option value="kind" ${ruleState.groupBy === "kind" ? "selected" : ""}>按匹配拓扑</option>
              <option value="jlpt" ${ruleState.groupBy === "jlpt" ? "selected" : ""}>按 JLPT 等级</option>
              <option value="flat" ${ruleState.groupBy === "flat" ? "selected" : ""}>平铺列表</option>
            </select>
            <select class="rw-select" id="rw-sort-by" title="排序方式">
              <option value="default" ${ruleState.sortBy === "default" ? "selected" : ""}>默认顺序</option>
              <option value="priority" ${ruleState.sortBy === "priority" ? "selected" : ""}>优先级 ↓</option>
              <option value="hits" ${ruleState.sortBy === "hits" ? "selected" : ""}>命中数 ↓</option>
              <option value="id" ${ruleState.sortBy === "id" ? "selected" : ""}>Rule ID</option>
            </select>
          </div>
          <div class="rw-filter-row">
            <select class="rw-select" id="rw-pass-select" title="按 Pass 筛选">
              <option value="all" ${ruleState.passFilter === "all" ? "selected" : ""}>全部 Pass (${allRules.length})</option>
              <option value="pass1_local_core" ${ruleState.passFilter === "pass1_local_core" ? "selected" : ""}>Pass 1 核心 (${passCounts.pass1_local_core || 0})</option>
              <option value="pass2_cross_bunsetsu" ${ruleState.passFilter === "pass2_cross_bunsetsu" ? "selected" : ""}>Pass 2 跨文节 (${passCounts.pass2_cross_bunsetsu || 0})</option>
              <option value="pass3_correlative_frame" ${ruleState.passFilter === "pass3_correlative_frame" ? "selected" : ""}>Pass 3 呼应 (${passCounts.pass3_correlative_frame || 0})</option>
            </select>
            <select class="rw-select" id="rw-status-filter" title="按验证与特性筛选">
              <option value="all" ${ruleState.statusFilter === "all" ? "selected" : ""}>全部状态</option>
              <option value="hit" ${ruleState.statusFilter === "hit" ? "selected" : ""}>已命中样本</option>
              <option value="unhit" ${ruleState.statusFilter === "unhit" ? "selected" : ""}>暂未覆盖</option>
              <option value="excluded" ${ruleState.statusFilter === "excluded" ? "selected" : ""}>有反例拦截</option>
              <option value="semantic" ${ruleState.statusFilter === "semantic" ? "selected" : ""}>多义分支</option>
              <option value="tail" ${ruleState.statusFilter === "tail" ? "selected" : ""}>启用尾活用</option>
            </select>
          </div>
          <div class="rw-pill-strip" id="rw-cat-pills">
            <button class="rw-chip-filter ${ruleState.catFilter === "all" ? "active" : ""}" data-rw-cat="all">全类</button>
            ${Object.entries(CONST_CAT_META).map(([k, m]) =>
              `<button class="rw-chip-filter ${ruleState.catFilter === k ? "active" : ""}" data-rw-cat="${k}" title="${esc(m.name)}">
                <span class="rw-dot" style="background:${m.color}"></span>${m.code}
              </button>`
            ).join("")}
          </div>
        </div>
        <div class="rw-list-scroll" id="rw-rule-list"></div>
      </aside>

      <section class="card rw-editor-col" id="rw-editor-panel"></section>
      <aside class="card rw-sticky-col rw-preview-col" id="rw-preview-panel"></aside>
    </div>`;

  host.querySelector("#rw-search").oninput = (e) => { ruleState.search = e.target.value; renderRuleSidebarList(); };
  host.querySelector("#rw-group-by").onchange = (e) => { ruleState.groupBy = e.target.value; renderRuleSidebarList(); };
  host.querySelector("#rw-sort-by").onchange = (e) => { ruleState.sortBy = e.target.value; renderRuleSidebarList(); };
  host.querySelector("#rw-pass-select").onchange = (e) => { ruleState.passFilter = e.target.value; renderRuleSidebarList(); };
  host.querySelector("#rw-status-filter").onchange = (e) => { ruleState.statusFilter = e.target.value; renderRuleSidebarList(); };
  host.querySelector("#rw-clear-filters").onclick = () => {
    ruleState.search = "";
    ruleState.passFilter = "all";
    ruleState.catFilter = "all";
    ruleState.statusFilter = "all";
    renderRuleWorkbenchBody();
  };
  host.querySelectorAll("[data-rw-cat]").forEach((btn) => {
    btn.onclick = () => {
      ruleState.catFilter = btn.dataset.rwCat;
      host.querySelectorAll("[data-rw-cat]").forEach((b) => b.classList.toggle("active", b === btn));
      renderRuleSidebarList();
    };
  });

  renderRuleSidebarList();
  renderRuleEditorPanel();
  renderRulePreviewPanel();
}

function renderRuleSidebarList() {
  const listEl = document.getElementById("rw-rule-list");
  const countEl = document.getElementById("rw-list-count");
  if (!listEl) return;

  const filtered = getFilteredRules();
  const stats = getRuleCorpusStats();
  if (countEl) countEl.textContent = `${filtered.length}/${ruleState.catalog.rules.length}`;

  if (!filtered.length) {
    listEl.innerHTML = `<div class="rw-empty-note">当前筛选条件下无匹配规则</div>`;
    return;
  }

  const groups = new Map();
  const addGroup = (key, label, color) => {
    if (!groups.has(key)) groups.set(key, { key, label, color, items: [] });
    return groups.get(key);
  };

  filtered.forEach((r) => {
    if (ruleState.groupBy === "category") {
      const cm = catMeta(r.category);
      addGroup(r.category, `${cm.code} · ${cm.name}`, cm.color).items.push(r);
    } else if (ruleState.groupBy === "pass") {
      const pm = passMeta(r.pass);
      addGroup(r.pass, pm.label, "#2563eb").items.push(r);
    } else if (ruleState.groupBy === "kind") {
      const km = RW_MATCHER_KIND_META[r.matcher?.kind] || { label: r.matcher?.kind || "其他" };
      addGroup(r.matcher?.kind || "other", km.label, "#475569").items.push(r);
    } else if (ruleState.groupBy === "jlpt") {
      const lvl = r.entry?.jlpt_level || "未分级";
      addGroup(lvl, `JLPT ${lvl}`, "#0d9488").items.push(r);
    } else {
      addGroup("all", "全部规则", "#475569").items.push(r);
    }
  });

  const renderItem = (r) => {
    const cm = catMeta(r.category);
    const pm = passMeta(r.pass);
    const st = stats.get(r.rule_id) || { hits: [], excluded: [] };
    const isSel = r.rule_id === ruleState.selectedRuleId;
    const dirty = isRuleDirty(r);
    return `<button class="rw-rule-item ${isSel ? "active" : ""}" style="--item-cat-color:${cm.color}" data-rw-rid="${esc(r.rule_id)}">
      <div class="rw-ri-top">
        <span class="rw-ri-form">${esc(r.entry?.canonical_form || r.rule_id)}</span>
        <span class="rw-ri-meta">
          ${dirty ? `<span class="rw-dirty-dot" title="已修改"></span>` : ""}
          <span>${pm.code}·${r.priority ?? 100}</span>
          <span class="rw-hit-num ${st.hits.length ? "pos" : "zero"}" title="基准语料命中次数">${st.hits.length}</span>
          ${st.excluded.length ? `<span class="rw-hit-num excl" title="反例拦截次数">×${st.excluded.length}</span>` : ""}
        </span>
      </div>
      <div class="rw-ri-sub">
        <span class="rw-ri-title">${esc(r.entry?.title || "")}</span>
        <span class="mono" style="flex-shrink:0;color:var(--text-muted)">${esc(r.rule_id)}</span>
      </div>
    </button>`;
  };

  if (ruleState.groupBy === "flat") {
    listEl.innerHTML = `<div class="rw-group-items">${filtered.map(renderItem).join("")}</div>`;
  } else {
    listEl.innerHTML = Array.from(groups.values()).map((g) => {
      const collapsed = ruleState.collapsedGroups.has(g.key);
      return `<div>
        <div class="rw-group-hdr" data-rw-grp-toggle="${esc(g.key)}">
          <span style="display:inline-flex;align-items:center;gap:5px;">
            <span>${collapsed ? "▸" : "▾"}</span>
            <span class="rw-dot" style="background:${g.color}"></span>
            <span>${esc(g.label)}</span>
          </span>
          <span class="mono">${g.items.length}</span>
        </div>
        ${collapsed ? "" : `<div class="rw-group-items">${g.items.map(renderItem).join("")}</div>`}
      </div>`;
    }).join("");
  }

  listEl.querySelectorAll("[data-rw-grp-toggle]").forEach((hdr) => {
    hdr.onclick = () => {
      const k = hdr.dataset.rwGrpToggle;
      if (ruleState.collapsedGroups.has(k)) ruleState.collapsedGroups.delete(k);
      else ruleState.collapsedGroups.add(k);
      renderRuleSidebarList();
    };
  });
  listEl.querySelectorAll("[data-rw-rid]").forEach((btn) => {
    btn.onclick = () => {
      ruleState.selectedRuleId = btn.dataset.rwRid;
      const rule = getSelectedRule();
      ruleState.selectedSlotKey = defaultSlotKeyForRule(rule);
      ruleState.previewOccIdx = 0;
      ruleState.showAllExclusions = false;
      ruleState.jsonError = "";
      renderRuleSidebarList();
      renderRuleEditorPanel();
      renderRulePreviewPanel();
      if (window.scrollY > 12) window.scrollTo({ top: 0, behavior: "auto" });
    };
  });
}

// ============================================================================
// 中栏：SVG 拓扑图 + 结构化详情（浏览态） / 就地表单（编辑态）
// ============================================================================

function renderTagEditor(idKey, items, { cls = "ja", placeholder = "输入后回车添加…", clickableRuleRef = false } = {}) {
  const arr = items || [];
  return `<div class="rw-tag-list" data-tag-box="${esc(idKey)}">
    ${arr.map((val, i) => `
      <span class="rw-pill ${clickableRuleRef ? "link mono" : cls}" ${clickableRuleRef ? `data-jump-rule="${esc(val)}"` : ""}>
        <span>${esc(val)}</span>
        <button type="button" class="rw-tag-del" data-tag-del="${esc(idKey)}" data-tag-idx="${i}" title="移除">×</button>
      </span>`).join("")}
    <input class="rw-tag-input" data-tag-add="${esc(idKey)}" placeholder="${esc(placeholder)}" />
  </div>`;
}

function renderRuleEditorPanel() {
  const panel = document.getElementById("rw-editor-panel");
  if (!panel) return;
  const rule = getSelectedRule();
  if (!rule) {
    panel.innerHTML = `<div class="rw-empty-note">当前规则库为空</div>`;
    return;
  }

  const ed = ruleState.editing;
  const cm = catMeta(rule.category);
  const pm = passMeta(rule.pass);
  const km = RW_MATCHER_KIND_META[rule.matcher?.kind] || { label: rule.matcher?.kind || "-" };
  const dirty = isRuleDirty(rule);
  const origStr = ruleState.originalById.get(rule.rule_id);

  let bodyHtml = "";
  if (ruleState.editorTab === "json") {
    const jsonTxt = ruleState.jsonDraft || JSON.stringify(rule, null, 2);
    bodyHtml = `
      <div class="rw-editor-body">
        <div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;">
          <span class="rw-hint">声明式规则 JSON（schema: readux.construction-rules.v1）</span>
          <div class="btn-group">
            <button class="rw-btn sm" id="rw-copy-rule-json">复制 JSON</button>
            ${ed ? `<button class="rw-btn sm primary" id="rw-apply-json">应用到结构视图</button>` : ""}
          </div>
        </div>
        ${ruleState.jsonError ? `<div class="rw-lint-item err">${esc(ruleState.jsonError)}</div>` : ""}
        ${ed
          ? `<textarea class="rw-textarea mono-edit" id="rw-json-editor">${esc(jsonTxt)}</textarea>`
          : `<pre class="rw-diff-box" id="rw-json-readonly">${esc(jsonTxt)}</pre>`}
      </div>`;
  } else if (ruleState.editorTab === "diff") {
    const curStr = JSON.stringify(rule, null, 2);
    if (origStr === curStr) {
      bodyHtml = `<div class="rw-editor-body"><div class="rw-lint-item ok">与当前基线 rules.json 完全一致，无未保存差异。</div></div>`;
    } else {
      const diff = computeLineDiff(origStr || "", curStr);
      bodyHtml = `
        <div class="rw-editor-body">
          <div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;">
            <span class="mono">差异：<span style="color:#15803d">+${diff.added}</span> / <span style="color:#dc2626">-${diff.removed}</span>${origStr === undefined ? "（新增条目）" : ""}</span>
            ${ed && origStr !== undefined ? `<button class="rw-btn sm danger" id="rw-revert-one">还原此条</button>` : ""}
          </div>
          <pre class="rw-diff-box">${diff.lines.map((l) => {
            if (l.type === "add") return `<span class="rw-diff-add">+ ${esc(l.line)}</span>`;
            if (l.type === "del") return `<span class="rw-diff-del">- ${esc(l.line)}</span>`;
            return `  ${esc(l.line)}\n`;
          }).join("")}</pre>
        </div>`;
    }
  } else {
    bodyHtml = `
      <div class="rw-editor-body">
        <div class="rw-topo-card">
          <div class="rw-topo-head">
            <span>匹配拓扑图 · ${esc(km.label)}</span>
            <span class="rw-sec-sub">${rule.matcher?.kind === "local_skeleton" ? "点击图中槽位节点查看明细" : esc(km.desc)}</span>
          </div>
          <div class="rw-topo-canvas">${renderTopologySvg(rule)}</div>
        </div>
        ${renderRouteAndAnchorsCard(rule, ed)}
        ${renderMatcherDetailCard(rule, ed)}
        ${renderEntryCard(rule, ed)}
      </div>`;
  }

  panel.innerHTML = `
    <div class="rw-editor-head">
      <div class="rw-editor-ident">
        <div class="rw-editor-title-line">
          <span class="cat-tag" style="background:${cm.color}">${cm.code} ${esc(cm.name)}</span>
          <span class="rw-editor-canonical">${esc(rule.entry?.canonical_form || "(未命名)")}</span>
          ${dirty ? `<span class="badge badge-warn">已修改</span>` : ""}
        </div>
        <div class="rw-editor-subtitle">
          <span>${esc(rule.entry?.title || "")}</span>
          <span>·</span>
          <span class="mono">${esc(rule.rule_id)}</span>
          <span>·</span>
          <span class="pass-tag">${pm.code}</span>
          <span class="mono">P${rule.priority ?? 100}</span>
        </div>
      </div>
      <div class="btn-group">
        <div class="rw-seg">
          <button class="rw-seg-btn ${ruleState.editorTab === "struct" ? "active" : ""}" data-rw-etab="struct">结构</button>
          <button class="rw-seg-btn ${ruleState.editorTab === "json" ? "active" : ""}" data-rw-etab="json">JSON</button>
          <button class="rw-seg-btn ${ruleState.editorTab === "diff" ? "active" : ""}" data-rw-etab="diff">差异${dirty ? " •" : ""}</button>
        </div>
        ${ed ? `<button class="rw-btn sm danger" id="rw-btn-delete">删除</button>` : ""}
      </div>
    </div>
    ${bodyHtml}`;

  bindRuleEditorEvents(panel, rule);
}

function renderRouteAndAnchorsCard(rule, ed) {
  const m = rule.matcher || {};
  const cm = catMeta(rule.category);
  const pm = passMeta(rule.pass);

  if (!ed) {
    const anc = m.anchors || {};
    const ancRows = [];
    if (m.kind === "local_skeleton") {
      if (anc.fixed_surfaces?.length) ancRows.push(["fixed_surfaces", anc.fixed_surfaces, "ja"]);
      if (anc.lemmas?.length) ancRows.push(["lemmas", anc.lemmas, "ja"]);
      if (anc.surfaces?.length) ancRows.push(["surfaces", anc.surfaces, "ja"]);
      if (anc.l4_operators?.length) ancRows.push(["l4_operators", anc.l4_operators, "mono"]);
    }
    return `
      <div class="rw-sec">
        <div class="rw-sec-head">
          <span>一、执行路由与唤醒索引</span>
          <span class="rw-sec-sub">${esc(pm.label)}</span>
        </div>
        <div class="rw-sec-body">
          <div class="rw-spec-grid">
            <div class="rw-spec-row"><span class="rw-spec-k">规则标识 (rule_id)</span><span class="rw-spec-v mono">${esc(rule.rule_id)}</span></div>
            <div class="rw-spec-row"><span class="rw-spec-k">概念标识 (concept_id)</span><span class="rw-spec-v mono">${esc(rule.concept_id)}</span></div>
            <div class="rw-spec-row"><span class="rw-spec-k">构式范畴</span><span class="rw-spec-v">${cm.code} · ${esc(cm.name)}（<span class="mono">${esc(rule.category)}</span>）</span></div>
            <div class="rw-spec-row"><span class="rw-spec-k">冲突优先级</span><span class="rw-spec-v mono">priority = ${rule.priority ?? 100}</span></div>
            ${m.kind === "local_skeleton" ? `
              <div class="rw-spec-row full">
                <span class="rw-spec-k">编译期倒排锚点 (anchors)</span>
                <div class="rw-chip-row" style="margin-top:3px;">
                  ${ancRows.length ? ancRows.map(([k, vals, cls]) =>
                    `<span class="rw-hint mono">${k}:</span>` + vals.map((v) => `<span class="rw-pill ${cls}">${esc(v)}</span>`).join("")
                  ).join(`<span style="color:var(--border-strong)">|</span>`) : `<span class="rw-hint">（未配置锚点）</span>`}
                </div>
              </div>` : ""}
          </div>
        </div>
      </div>`;
  }

  const anc = m.anchors || {};
  return `
    <div class="rw-sec">
      <div class="rw-sec-head">
        <span>一、执行路由与唤醒索引</span>
        <span class="rw-sec-sub">控制分层顺序、冲突胜出优先级与 O(N) 锚点索引</span>
      </div>
      <div class="rw-sec-body">
        <div class="rw-form-grid">
          <div class="rw-field">
            <label class="rw-label">rule_id</label>
            <input class="rw-input mono" data-rw-field="rule_id" value="${esc(rule.rule_id)}" />
          </div>
          <div class="rw-field">
            <label class="rw-label">concept_id</label>
            <input class="rw-input mono" data-rw-field="concept_id" value="${esc(rule.concept_id)}" />
          </div>
          <div class="rw-field">
            <label class="rw-label">执行分层 (pass)</label>
            <select class="rw-select" data-rw-field="pass">
              ${Object.entries(PASS_META).map(([k, p]) => `<option value="${k}" ${rule.pass === k ? "selected" : ""}>${esc(p.label)}</option>`).join("")}
            </select>
          </div>
          <div class="rw-field">
            <label class="rw-label">构式范畴 (category)</label>
            <select class="rw-select" data-rw-field="category">
              ${Object.entries(CONST_CAT_META).map(([k, c]) => `<option value="${k}" ${rule.category === k ? "selected" : ""}>${c.code} · ${esc(c.name)}</option>`).join("")}
            </select>
          </div>
          <div class="rw-field full">
            <label class="rw-label"><span>冲突优先级 (priority)</span><span class="rw-hint">同骨架跨度冲突时高者优先</span></label>
            <div style="display:flex;align-items:center;gap:6px;">
              <input class="rw-input mono" type="number" style="width:92px;flex:0 0 auto;" data-rw-field="priority" value="${rule.priority ?? 100}" />
              ${[95, 100, 115, 130, 140].map((v) =>
                `<button type="button" class="rw-btn xs ${(rule.priority ?? 100) === v ? "primary" : ""}" data-rw-prio="${v}">${v}</button>`
              ).join("")}
            </div>
          </div>
        </div>
        ${m.kind === "local_skeleton" ? `
          <div class="rw-form-grid" style="padding-top:6px;border-top:1px solid var(--border);">
            <div class="rw-field"><label class="rw-label">fixed_surfaces（固定表层）</label>${renderTagEditor("anc.fixed_surfaces", anc.fixed_surfaces, { placeholder: "如 について" })}</div>
            <div class="rw-field"><label class="rw-label">lemmas（词元）</label>${renderTagEditor("anc.lemmas", anc.lemmas, { placeholder: "如 わけ, 訳" })}</div>
            <div class="rw-field"><label class="rw-label">surfaces（单表层）</label>${renderTagEditor("anc.surfaces", anc.surfaces, { placeholder: "如 お, ご" })}</div>
            <div class="rw-field"><label class="rw-label">l4_operators（L4 算子）</label>${renderTagEditor("anc.l4_operators", anc.l4_operators, { cls: "mono", placeholder: "如 volitional" })}</div>
          </div>` : ""}
      </div>
    </div>`;
}

function renderMatcherDetailCard(rule, ed) {
  const m = rule.matcher || {};
  if (m.kind === "local_skeleton") return renderLocalSkeletonCard(rule, m, ed);
  if (m.kind === "collocation") return renderCollocationCard(rule, m, ed);
  if (m.kind === "correlative") return renderCorrelativeCard(rule, m, ed);
  return "";
}

function renderLocalSkeletonCard(rule, m, ed) {
  const skel = m.skeleton || [];
  const ant = m.antecedent || null;
  const cons = m.consequent || null;
  const exclList = m.exclusions || [];

  // 当前选中槽位详情区
  let focusHtml = "";
  if (ruleState.selectedSlotKey === "antecedent" || ruleState.selectedSlotKey === "consequent") {
    const isAnt = ruleState.selectedSlotKey === "antecedent";
    const ext = isAnt ? ant : cons;
    const extKey = isAnt ? "antecedent" : "consequent";
    const extTitle = isAnt ? "前接引数槽 (antecedent)" : "后项被修饰槽 (consequent)";

    if (!ed) {
      focusHtml = `
        <div class="rw-slot-focus">
          <div class="rw-slot-focus-head">
            <strong style="font-size:12px;">${extTitle}</strong>
            <span class="badge ${ext ? "badge-ok" : "badge-scope-intra"}">${ext ? "已启用" : "未启用"}</span>
          </div>
          ${ext ? `
            <div class="rw-spec-grid">
              <div class="rw-spec-row full">
                <span class="rw-spec-k">学校语法允许接续 (accept)</span>
                <div class="rw-chip-row" style="margin-top:3px;">
                  ${(ext.accept || []).map((k) => {
                    const opt = RW_ACCEPT_OPTIONS.find((o) => o.value === k);
                    return `<span class="rw-pill">${esc(opt ? opt.label : k)} <span class="mono" style="opacity:.65">${esc(k)}</span></span>`;
                  }).join("")}
                </div>
              </div>
              <div class="rw-spec-row">
                <span class="rw-spec-k">容错 UD 边类 (dep_class)</span>
                <span class="rw-spec-v mono">${esc(ext.dep_class || "any_connected")}</span>
              </div>
              <div class="rw-spec-row">
                <span class="rw-spec-k">范围展开策略 (expand)</span>
                <span class="rw-spec-v">${esc(RW_EXPAND_OPTIONS.find((o) => o.value === (ext.expand || "phrase"))?.label || ext.expand || "phrase")}</span>
              </div>
            </div>` : `<div class="rw-hint">当前规则不绑定${isAnt ? "前接引数" : "右侧被修饰体言"}。</div>`}
        </div>`;
    } else {
      focusHtml = `
        <div class="rw-slot-focus">
          <div class="rw-slot-focus-head">
            <strong style="font-size:12px;">${extTitle}</strong>
            <label class="rw-check-chip ${ext ? "on" : ""}">
              <input type="checkbox" data-rw-ext-toggle="${extKey}" ${ext ? "checked" : ""} />
              ${ext ? "已启用" : "启用槽位"}
            </label>
          </div>
          ${ext ? `
            <div class="rw-field">
              <label class="rw-label">允许的学校语法接续形态 (accept)</label>
              <div class="rw-chip-row">
                ${RW_ACCEPT_OPTIONS.map((opt) => {
                  const on = (ext.accept || []).includes(opt.value);
                  return `<label class="rw-check-chip ${on ? "on" : ""}">
                    <input type="checkbox" data-rw-ext-accept="${extKey}" value="${opt.value}" ${on ? "checked" : ""} />
                    ${esc(opt.label)}
                  </label>`;
                }).join("")}
              </div>
            </div>
            <div class="rw-form-grid">
              <div class="rw-field">
                <label class="rw-label">容错 UD 边类 (dep_class)</label>
                <select class="rw-select" data-rw-ext-field="${extKey}.dep_class">
                  ${RW_DEP_CLASS_OPTIONS.map((o) => `<option value="${o.value}" ${(ext.dep_class || "any_connected") === o.value ? "selected" : ""}>${esc(o.label)}</option>`).join("")}
                </select>
              </div>
              <div class="rw-field">
                <label class="rw-label">范围展开策略 (expand)</label>
                <select class="rw-select" data-rw-ext-field="${extKey}.expand">
                  ${RW_EXPAND_OPTIONS.map((o) => `<option value="${o.value}" ${(ext.expand || "phrase") === o.value ? "selected" : ""}>${esc(o.label)}</option>`).join("")}
                </select>
              </div>
            </div>` : `<div class="rw-hint">勾选上方开关以启用此外部槽位。</div>`}
        </div>`;
    }
  } else {
    const si = Math.min(Number(ruleState.selectedSlotKey.split(":")[1] || 0), Math.max(0, skel.length - 1));
    const slot = skel[si];
    if (slot) {
      const rm = RW_SLOT_ROLE_META[slot.role] || { label: slot.role, color: "#475569" };
      const isTail = m.tail_inflection_slot === slot.name;
      if (!ed) {
        focusHtml = `
          <div class="rw-slot-focus">
            <div class="rw-slot-focus-head">
              <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
                <span class="cat-tag" style="background:${rm.color}">${esc(rm.label)}</span>
                <strong style="font-size:12.5px;">槽位 #${si + 1} · ${esc(slot.label)}</strong>
                <span class="mono" style="color:var(--text-muted)">${esc(slot.name)}</span>
              </div>
              <div class="rw-chip-row">
                ${slot.optional ? `<span class="badge badge-scope-intra">可选槽位</span>` : `<span class="badge badge-scope-inter">必选槽位</span>`}
                ${slot.allow_gap_tokens ? `<span class="badge badge-warn">允许前插词 ≤ ${slot.allow_gap_tokens}</span>` : ""}
                ${isTail ? `<span class="badge badge-ok">挂载 L4 尾活用</span>` : ""}
              </div>
            </div>
            <table class="rw-subtable">
              <thead><tr><th style="width:52px;">分支</th><th>词素匹配序列（按序局部连通）</th><th style="width:160px;">变体标签 (variant_tag)</th></tr></thead>
              <tbody>
                ${(slot.alternatives || []).map((seq, ai) => {
                  const vtags = seq.map((t) => t.variant_tag).filter(Boolean);
                  const toksHtml = seq.map((tok) => {
                    const parts = [];
                    if (tok.surfaces?.length) parts.push(`<strong class="ja">${esc(tok.surfaces.join(" / "))}</strong>`);
                    if (tok.lemmas?.length) parts.push(`<span class="ja">词元:${esc(tok.lemmas.join("/"))}</span>`);
                    if (tok.pos_major?.length) parts.push(`<span class="mono">POS:${esc(tok.pos_major.join("/"))}</span>`);
                    if (tok.ud_pos?.length) parts.push(`<span class="mono">UPOS:${esc(tok.ud_pos.join("/"))}</span>`);
                    if (tok.not_surfaces?.length) parts.push(`<span style="color:#991b1b">≠${esc(tok.not_surfaces.join("/"))}</span>`);
                    return `<span class="rw-pill">${parts.join(" · ") || "*"}</span>`;
                  }).join(`<span style="color:#94a3b8;margin:0 3px;">+</span>`);
                  return `<tr>
                    <td class="mono">#${ai + 1}</td>
                    <td><div class="rw-chip-row">${toksHtml}</div></td>
                    <td>${vtags.length ? vtags.map((v) => `<span class="badge badge-excl">${esc(v)}</span>`).join(" ") : `<span class="rw-hint">-</span>`}</td>
                  </tr>`;
                }).join("")}
              </tbody>
            </table>
          </div>`;
      } else {
        focusHtml = `
          <div class="rw-slot-focus">
            <div class="rw-slot-focus-head">
              <strong style="font-size:12px;">编辑槽位 #${si + 1} · <span class="mono" style="color:var(--accent)">${esc(slot.name)}</span></strong>
              <div class="btn-group">
                <button type="button" class="rw-btn xs" id="rw-add-slot">+ 新增槽位</button>
                <button type="button" class="rw-btn xs" data-rw-slot-move="${si}:-1" ${si === 0 ? "disabled" : ""}>← 左移</button>
                <button type="button" class="rw-btn xs" data-rw-slot-move="${si}:1" ${si === skel.length - 1 ? "disabled" : ""}>右移 →</button>
                <button type="button" class="rw-btn xs danger" data-rw-slot-del="${si}" ${skel.length <= 1 ? "disabled" : ""}>删除</button>
              </div>
            </div>
            <div class="rw-form-grid-3">
              <div class="rw-field"><label class="rw-label">槽位标识 (name)</label><input class="rw-input mono" data-rw-slot-prop="${si}.name" value="${esc(slot.name)}" /></div>
              <div class="rw-field"><label class="rw-label">中文组成名 (label)</label><input class="rw-input" data-rw-slot-prop="${si}.label" value="${esc(slot.label)}" /></div>
              <div class="rw-field">
                <label class="rw-label">组成角色 (role)</label>
                <select class="rw-select" data-rw-slot-prop="${si}.role">
                  ${Object.entries(RW_SLOT_ROLE_META).map(([k, r]) => `<option value="${k}" ${slot.role === k ? "selected" : ""}>${esc(r.label)} (${k})</option>`).join("")}
                </select>
              </div>
            </div>
            <div style="display:flex;flex-wrap:wrap;align-items:center;gap:8px;">
              <label class="rw-check-chip ${slot.optional ? "on" : ""}">
                <input type="checkbox" data-rw-slot-bool="${si}.optional" ${slot.optional ? "checked" : ""} />可选槽位
              </label>
              <label class="rw-check-chip ${isTail ? "on" : ""}">
                <input type="checkbox" data-rw-slot-tail="${si}" ${isTail ? "checked" : ""} />挂载尾部 L4 活用
              </label>
              <span style="display:inline-flex;align-items:center;gap:5px;font-size:11.5px;color:var(--text-secondary);">
                允许前插词数:
                <input class="rw-input mono" type="number" min="0" max="5" style="width:56px;" data-rw-slot-num="${si}.allow_gap_tokens" value="${slot.allow_gap_tokens || 0}" />
              </span>
            </div>
            <div class="rw-field">
              <label class="rw-label">
                <span>内联变体路径 (alternatives · ${(slot.alternatives || []).length})</span>
                <button type="button" class="rw-btn xs" data-rw-alt-add="${si}">+ 新增分支</button>
              </label>
              <div style="display:flex;flex-direction:column;gap:6px;">
                ${(slot.alternatives || []).map((seq, ai) => `
                  <div class="rw-alt-branch">
                    <div style="display:flex;align-items:center;justify-content:space-between;gap:6px;">
                      <span class="mono" style="color:var(--text-secondary);font-weight:600;">分支 #${ai + 1}</span>
                      <div class="btn-group">
                        <button type="button" class="rw-btn xs" data-rw-tok-add="${si}:${ai}">+ 词素</button>
                        <button type="button" class="rw-btn xs danger" data-rw-alt-del="${si}:${ai}" ${(slot.alternatives || []).length <= 1 ? "disabled" : ""}>删分支</button>
                      </div>
                    </div>
                    ${seq.map((tok, ti) => `
                      <div class="rw-alt-tok-row">
                        <div class="rw-field"><span class="rw-hint">surfaces</span><input class="rw-input ja" data-rw-tok="${si}:${ai}:${ti}:surfaces" value="${esc((tok.surfaces || []).join(", "))}" placeholder="逗号隔开" /></div>
                        <div class="rw-field"><span class="rw-hint">lemmas</span><input class="rw-input ja" data-rw-tok="${si}:${ai}:${ti}:lemmas" value="${esc((tok.lemmas || []).join(", "))}" placeholder="可选" /></div>
                        <div class="rw-field"><span class="rw-hint">POS / UD:POS</span><input class="rw-input mono" data-rw-tok="${si}:${ai}:${ti}:pos" value="${esc([...(tok.pos_major || []), ...(tok.ud_pos || []).map((u) => "UD:" + u)].join(", "))}" placeholder="動詞 / UD:CCONJ" /></div>
                        <div class="rw-field"><span class="rw-hint">not_surfaces</span><input class="rw-input ja" data-rw-tok="${si}:${ai}:${ti}:not_surfaces" value="${esc((tok.not_surfaces || []).join(", "))}" placeholder="可选" /></div>
                        <div class="rw-field">
                          <span class="rw-hint">variant_tag</span>
                          <div style="display:flex;gap:4px;">
                            <input class="rw-input" data-rw-tok="${si}:${ai}:${ti}:variant_tag" value="${esc(tok.variant_tag || "")}" placeholder="可选" />
                            ${seq.length > 1 ? `<button type="button" class="rw-btn xs danger" data-rw-tok-del="${si}:${ai}:${ti}">×</button>` : ""}
                          </div>
                        </div>
                      </div>`).join("")}
                  </div>`).join("")}
              </div>
            </div>
          </div>`;
      }
    }
  }

  // 跨层协同 + 负向排除区
  const collabHtml = !ed ? `
    <div class="rw-spec-grid" style="padding-top:6px;border-top:1px solid var(--border);">
      <div class="rw-spec-row">
        <span class="rw-spec-k">L4 / L7 跨层协同</span>
        <div class="rw-chip-row" style="margin-top:3px;">
          ${m.tail_inflection_slot ? `<span class="rw-pill ok">尾活用复用: ${esc(m.tail_inflection_slot)}</span>` : ""}
          ${m.shadow_l4_inside ? `<span class="rw-pill mono">屏蔽内部 L4 伪活用</span>` : ""}
          ${m.clause_folding ? `<span class="rw-pill mono">L7 从句折叠</span>` : ""}
          ${!m.tail_inflection_slot && !m.shadow_l4_inside && !m.clause_folding ? `<span class="rw-hint">无额外跨层标记</span>` : ""}
        </div>
      </div>
      <div class="rw-spec-row">
        <span class="rw-spec-k">L7 精化角色标签 (refined_role_label)</span>
        <span class="rw-spec-v">${esc(m.refined_role_label || "（未指定）")}</span>
      </div>
    </div>` : `
    <div class="rw-form-grid-3" style="padding-top:6px;border-top:1px solid var(--border);">
      <div class="rw-field">
        <label class="rw-label">L7 精化角色标签</label>
        <input class="rw-input" data-rw-mfield="refined_role_label" value="${esc(m.refined_role_label || "")}" placeholder="如 主题/对象(について)" />
      </div>
      <div class="rw-field">
        <label class="rw-label">L4 尾活用挂载槽</label>
        <select class="rw-select mono" data-rw-mfield="tail_inflection_slot">
          <option value="">（不复用尾活用）</option>
          ${skel.map((s) => `<option value="${esc(s.name)}" ${m.tail_inflection_slot === s.name ? "selected" : ""}>${esc(s.name)}（${esc(s.label)}）</option>`).join("")}
        </select>
      </div>
      <div class="rw-field">
        <label class="rw-label">跨层开关</label>
        <div class="rw-chip-row">
          <label class="rw-check-chip ${m.shadow_l4_inside ? "on" : ""}"><input type="checkbox" data-rw-mbool="shadow_l4_inside" ${m.shadow_l4_inside ? "checked" : ""} />屏蔽内部 L4</label>
          <label class="rw-check-chip ${m.clause_folding ? "on" : ""}"><input type="checkbox" data-rw-mbool="clause_folding" ${m.clause_folding ? "checked" : ""} />L7 从句折叠</label>
        </div>
      </div>
    </div>`;

  let exclHtml = "";
  if (!ed && !ruleState.showAllExclusions) {
    exclHtml = `
      <div style="padding-top:6px;border-top:1px solid var(--border);display:flex;flex-direction:column;gap:6px;">
        <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
          <span class="rw-spec-k">负向排除约束（已启用 ${exclList.length} 项）</span>
          <button type="button" class="rw-btn xs ghost" id="rw-toggle-all-excl">查看全部 8 项内置排除条件</button>
        </div>
        ${exclList.length ? `<div class="rw-excl-active-list">
          ${exclList.map((ex) => {
            const info = describeExclusion(ex);
            return `<div class="rw-excl-row">
              <div>
                <strong>${esc(info.title)}</strong>${info.param ? ` <span class="badge badge-excl">${esc(info.param)}</span>` : ""}
                <div class="rw-excl-desc">${esc(info.desc)}</div>
              </div>
              <code class="mono" style="color:#991b1b;flex-shrink:0;">${esc(ex)}</code>
            </div>`;
          }).join("")}
        </div>` : `<div class="rw-hint">当前规则未配置负向排除条件。</div>`}
      </div>`;
  } else {
    exclHtml = `
      <div style="padding-top:6px;border-top:1px solid var(--border);display:flex;flex-direction:column;gap:6px;">
        <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
          <span class="rw-label">负向排除条件矩阵（已启用 ${exclList.length} / 8）</span>
          ${!ed ? `<button type="button" class="rw-btn xs ghost" id="rw-toggle-all-excl">收起未启用项</button>` : ""}
        </div>
        <div class="rw-excl-grid">
          ${RW_EXCLUSION_PRESETS.map((p) => {
            const matched = exclList.find((e) => (p.type === "param" ? e.startsWith(p.key) : e === p.key));
            const isOn = Boolean(matched);
            const paramVal = matched && p.type === "param" ? matched.slice(p.key.length) : p.defaultVal || "";
            return `<div class="rw-excl-card ${isOn ? "on" : ""}">
              <label class="rw-excl-head">
                <input type="checkbox" data-rw-excl-toggle="${esc(p.key)}" data-rw-excl-type="${p.type}" ${isOn ? "checked" : ""} ${ed ? "" : "disabled"} />
                <span>${esc(p.title)}</span>
              </label>
              <div class="rw-excl-desc">${esc(p.desc)}</div>
              ${p.type === "param" && isOn ? (ed
                ? `<input class="rw-input mono" data-rw-excl-param="${esc(p.key)}" value="${esc(paramVal)}" placeholder="${esc(p.placeholder)}" />`
                : `<span class="badge badge-excl">${esc(paramVal)}</span>`) : ""}
            </div>`;
          }).join("")}
        </div>
      </div>`;
  }

  return `
    <div class="rw-sec">
      <div class="rw-sec-head">
        <span>二、槽位明细、跨层协同与反例排除</span>
        <span class="rw-sec-sub">共 ${skel.length} 个骨架槽位${ant ? " · 含前接引数" : ""}${cons ? " · 含后项体言" : ""}</span>
      </div>
      <div class="rw-sec-body">
        ${focusHtml}
        ${collabHtml}
        ${exclHtml}
      </div>
    </div>`;
}

function renderCollocationCard(rule, m, ed) {
  if (!ed) {
    return `
      <div class="rw-sec">
        <div class="rw-sec-head"><span>二、格框架搭配约束（Pass 2）</span><span class="rw-sec-sub">自动跳过已被 G1 吸收的论元文节</span></div>
        <div class="rw-sec-body">
          <div class="rw-spec-grid">
            <div class="rw-spec-row">
              <span class="rw-spec-k">体言词元 (arg_lemmas)</span>
              <div class="rw-chip-row" style="margin-top:3px;">${(m.arg_lemmas || []).map((v) => `<span class="rw-pill ja">${esc(v)}</span>`).join("")}</div>
            </div>
            <div class="rw-spec-row">
              <span class="rw-spec-k">谓语词元 (pred_lemmas)</span>
              <div class="rw-chip-row" style="margin-top:3px;">${(m.pred_lemmas || []).map((v) => `<span class="rw-pill ja">${esc(v)}</span>`).join("")}</div>
            </div>
            <div class="rw-spec-row">
              <span class="rw-spec-k">允许格助词与焦点替换 (allowed_particles)</span>
              <div class="rw-chip-row" style="margin-top:3px;">${(m.allowed_particles || []).map((v) => `<span class="rw-pill ja">${esc(v)}</span>`).join("")}</div>
            </div>
            <div class="rw-spec-row">
              <span class="rw-spec-k">容错边类与谓语极性</span>
              <span class="rw-spec-v mono">${esc(m.dep_class || "argument_to_predicate")} · polarity=${esc(m.predicate_polarity || "any")}</span>
            </div>
          </div>
        </div>
      </div>`;
  }

  return `
    <div class="rw-sec">
      <div class="rw-sec-head"><span>二、格框架搭配约束（Pass 2）</span></div>
      <div class="rw-sec-body">
        <div class="rw-form-grid">
          <div class="rw-field"><label class="rw-label">体言词元 (arg_lemmas)</label>${renderTagEditor("col.arg_lemmas", m.arg_lemmas, { placeholder: "如 耳, みみ" })}</div>
          <div class="rw-field"><label class="rw-label">谓语词元 (pred_lemmas)</label>${renderTagEditor("col.pred_lemmas", m.pred_lemmas, { placeholder: "如 傾ける" })}</div>
          <div class="rw-field"><label class="rw-label">允许格/焦点助词 (allowed_particles)</label>${renderTagEditor("col.allowed_particles", m.allowed_particles, { placeholder: "如 を, は, も" })}</div>
          <div class="rw-field">
            <label class="rw-label">谓语极性与容错边类</label>
            <div class="rw-form-grid">
              <select class="rw-select" data-rw-mfield="predicate_polarity">
                <option value="any" ${(m.predicate_polarity || "any") === "any" ? "selected" : ""}>极性：不限 (any)</option>
                <option value="negative" ${m.predicate_polarity === "negative" ? "selected" : ""}>极性：必须否定</option>
                <option value="positive" ${m.predicate_polarity === "positive" ? "selected" : ""}>极性：必须肯定</option>
              </select>
              <select class="rw-select" data-rw-mfield="dep_class">
                ${RW_DEP_CLASS_OPTIONS.map((o) => `<option value="${o.value}" ${(m.dep_class || "argument_to_predicate") === o.value ? "selected" : ""}>${esc(o.short)}</option>`).join("")}
              </select>
            </div>
          </div>
        </div>
      </div>
    </div>`;
}

function renderCorrelativeCard(rule, m, ed) {
  const modeInfo = RW_CORR_MODE_META[m.mode] || { label: m.mode, desc: "" };
  const seqStr = (m.head_following_sequences || []).map((seq) => seq.join("+")).join(", ");

  if (!ed) {
    const headRows = [
      ["前导词元", m.head_lemmas, "ja", false],
      ["前导助词", m.head_particles, "ja", false],
      ["焦点助词", m.focus_particles, "ja", false],
      ["前导引用规则", m.head_rule_ids, "mono", true],
      ["前导 L4 算子", m.head_l4_operators, "mono", false],
      ["前项后续序列", (m.head_following_sequences || []).map((s) => s.join("+")), "ja", false],
    ].filter(([, arr]) => (arr || []).length > 0);

    const tailRows = [
      ["尾端引用规则", m.tail_rule_ids, "mono", true],
      ["尾端 L4 算子", m.tail_l4_operators, "mono", false],
      ["兄弟提示助词", m.sibling_particles, "ja", false],
      ["尾端助词", m.tail_particles, "ja", false],
      ["尾端形态", m.tail_forms, "mono", false],
      ["尾端后续表层", m.tail_following_surfaces, "ja", false],
    ].filter(([, arr]) => (arr || []).length > 0);

    const supTags = [];
    if (m.supersedes_both) supTags.push("覆盖两端前层构式 (supersedes_both)");
    if (m.supersedes_head) supTags.push("覆盖前导构式 (supersedes_head)");
    if (m.supersedes_tail) supTags.push("覆盖尾端构式 (supersedes_tail)");

    return `
      <div class="rw-sec">
        <div class="rw-sec-head">
          <span>二、非连续呼应约束（Pass 3）</span>
          <span class="rw-sec-sub">${esc(modeInfo.label)}</span>
        </div>
        <div class="rw-sec-body">
          <div class="rw-spec-grid">
            <div class="rw-spec-row">
              <span class="rw-spec-k">呼应子模式 (mode)</span>
              <span class="rw-spec-v"><strong>${esc(modeInfo.label)}</strong> <span class="mono" style="color:var(--text-muted)">(${esc(m.mode)})</span></span>
            </div>
            <div class="rw-spec-row">
              <span class="rw-spec-k">作用域边界</span>
              <span class="rw-spec-v">同 QuoteScope · 最大 ${m.max_clause_hops ?? 2} 跳小句${m.require_same_lemma ? " · 同词元 (same_lemma)" : ""}</span>
            </div>
            <div class="rw-spec-row">
              <span class="rw-spec-k">前端触发条件 (Head)</span>
              <div style="display:flex;flex-direction:column;gap:4px;margin-top:3px;">
                ${headRows.length ? headRows.map(([lbl, arr, cls, isRef]) => `
                  <div class="rw-chip-row"><span class="rw-hint">${lbl}:</span>${arr.map((v) =>
                    isRef ? `<button type="button" class="rw-pill link mono" data-jump-rule="${esc(v)}">${esc(v)} →</button>`
                          : `<span class="rw-pill ${cls}">${esc(v)}</span>`
                  ).join("")}</div>`).join("") : `<span class="rw-hint">（无）</span>`}
              </div>
            </div>
            <div class="rw-spec-row">
              <span class="rw-spec-k">后端呼应条件 (Tail)</span>
              <div style="display:flex;flex-direction:column;gap:4px;margin-top:3px;">
                ${tailRows.length ? tailRows.map(([lbl, arr, cls, isRef]) => `
                  <div class="rw-chip-row"><span class="rw-hint">${lbl}:</span>${arr.map((v) =>
                    isRef ? `<button type="button" class="rw-pill link mono" data-jump-rule="${esc(v)}">${esc(v)} →</button>`
                          : `<span class="rw-pill ${cls}">${esc(v)}</span>`
                  ).join("")}</div>`).join("") : `<span class="rw-hint">（无）</span>`}
              </div>
            </div>
            <div class="rw-spec-row full" style="padding-top:6px;border-top:1px solid var(--border);">
              <span class="rw-spec-k">Pass 3 升级覆盖前层策略</span>
              <div class="rw-chip-row" style="margin-top:3px;">
                ${supTags.map((t) => `<span class="badge badge-warn">${esc(t)}</span>`).join("")}
                ${(m.supersedes_tail_rule_ids || []).map((id) => `<button type="button" class="rw-pill link mono" data-jump-rule="${esc(id)}">覆盖 ${esc(id)} →</button>`).join("")}
                ${!supTags.length && !(m.supersedes_tail_rule_ids || []).length ? `<span class="rw-hint">平级并存，不覆盖前层构式</span>` : ""}
              </div>
            </div>
          </div>
        </div>
      </div>`;
  }

  return `
    <div class="rw-sec">
      <div class="rw-sec-head"><span>二、非连续呼应约束（Pass 3）</span></div>
      <div class="rw-sec-body">
        <div class="rw-form-grid-3">
          <div class="rw-field" style="grid-column:span 2;">
            <label class="rw-label">呼应子模式 (mode)</label>
            <select class="rw-select" data-rw-mfield="mode">
              ${Object.entries(RW_CORR_MODE_META).map(([k, info]) => `<option value="${k}" ${m.mode === k ? "selected" : ""}>${esc(info.label)} (${k})</option>`).join("")}
            </select>
          </div>
          <div class="rw-field">
            <label class="rw-label">小句跳数与同词元</label>
            <div style="display:flex;align-items:center;gap:6px;">
              <input class="rw-input mono" type="number" min="0" max="4" style="width:62px;" data-rw-mnum="max_clause_hops" value="${m.max_clause_hops ?? 2}" />
              <label class="rw-check-chip ${m.require_same_lemma ? "on" : ""}"><input type="checkbox" data-rw-mbool="require_same_lemma" ${m.require_same_lemma ? "checked" : ""} />same_lemma</label>
            </div>
          </div>
        </div>
        <div class="rw-form-grid">
          <div class="rw-field"><label class="rw-label">head_lemmas</label>${renderTagEditor("corr.head_lemmas", m.head_lemmas, { placeholder: "如 必ず" })}</div>
          <div class="rw-field"><label class="rw-label">tail_rule_ids</label>${renderTagEditor("corr.tail_rule_ids", m.tail_rule_ids, { clickableRuleRef: true, placeholder: "如 g3.towa_kagiranai" })}</div>
          <div class="rw-field"><label class="rw-label">head_rule_ids</label>${renderTagEditor("corr.head_rule_ids", m.head_rule_ids, { clickableRuleRef: true, placeholder: "如 g2.dake_de_naku" })}</div>
          <div class="rw-field"><label class="rw-label">tail_l4_operators</label>${renderTagEditor("corr.tail_l4_operators", m.tail_l4_operators, { cls: "mono", placeholder: "如 negative" })}</div>
          <div class="rw-field"><label class="rw-label">focus_particles / head_particles</label>${renderTagEditor("corr.focus_particles", m.focus_particles, { placeholder: "focus 如 しか" })}${renderTagEditor("corr.head_particles", m.head_particles, { placeholder: "head 如 から" })}</div>
          <div class="rw-field"><label class="rw-label">sibling_particles / tail_particles</label>${renderTagEditor("corr.sibling_particles", m.sibling_particles, { placeholder: "sibling 如 も" })}${renderTagEditor("corr.tail_particles", m.tail_particles, { placeholder: "tail 如 へと" })}</div>
          <div class="rw-field"><label class="rw-label">head_l4_operators & 后续序列</label>${renderTagEditor("corr.head_l4_operators", m.head_l4_operators, { cls: "mono", placeholder: "如 conditional_ba" })}<input class="rw-input ja" data-rw-corr-seqs="head_following_sequences" value="${esc(seqStr)}" placeholder="以 + 连词素，逗号分隔" /></div>
          <div class="rw-field"><label class="rw-label">tail_forms & tail_following_surfaces</label>${renderTagEditor("corr.tail_forms", m.tail_forms, { cls: "mono", placeholder: "temo, volitional_to" })}${renderTagEditor("corr.tail_following_surfaces", m.tail_following_surfaces, { placeholder: "如 ほど, が" })}</div>
        </div>
        <div class="rw-field" style="padding-top:6px;border-top:1px solid var(--border);">
          <label class="rw-label">升级覆盖策略</label>
          <div class="rw-chip-row">
            <label class="rw-check-chip ${m.supersedes_head ? "on" : ""}"><input type="checkbox" data-rw-mbool="supersedes_head" ${m.supersedes_head ? "checked" : ""} />supersedes_head</label>
            <label class="rw-check-chip ${m.supersedes_tail ? "on" : ""}"><input type="checkbox" data-rw-mbool="supersedes_tail" ${m.supersedes_tail ? "checked" : ""} />supersedes_tail</label>
            <label class="rw-check-chip ${m.supersedes_both ? "on" : ""}"><input type="checkbox" data-rw-mbool="supersedes_both" ${m.supersedes_both ? "checked" : ""} />supersedes_both</label>
          </div>
          ${renderTagEditor("corr.supersedes_tail_rule_ids", m.supersedes_tail_rule_ids, { clickableRuleRef: true, placeholder: "supersedes_tail_rule_ids 如 g2.hodo" })}
        </div>
      </div>
    </div>`;
}

function renderEntryCard(rule, ed) {
  const e = rule.entry || {};
  const allowedVars = getAllowedPlaceholders(rule);
  const allowedSet = new Set(allowedVars);

  if (!ed) {
    return `
      <div class="rw-sec">
        <div class="rw-sec-head">
          <span>三、教育语法词条与动态模板</span>
          <span class="rw-sec-sub">${esc(e.jlpt_level || "未分级")} · ${esc(e.register || "通用")}</span>
        </div>
        <div class="rw-sec-body">
          <div class="rw-spec-grid">
            <div class="rw-spec-row full">
              <span class="rw-spec-k">本句代入公式模板 (formula_template)</span>
              <div class="rw-tpl-render ja" style="margin-top:2px;">${renderTemplateHighlighted(e.formula_template, allowedSet)}</div>
            </div>
            <div class="rw-spec-row full">
              <span class="rw-spec-k">动态语境摘要模板 (dynamic_summary_template)</span>
              <div class="rw-tpl-render" style="margin-top:2px;">${renderTemplateHighlighted(e.dynamic_summary_template, allowedSet)}</div>
            </div>
          </div>

          <div>
            <div class="rw-spec-k" style="margin-bottom:4px;">学校语法接续分支 (${(e.connection_branches || []).length})</div>
            <table class="rw-subtable">
              <thead><tr><th style="width:90px;">分支 ID</th><th>接续说明</th><th style="width:165px;">命中条件</th></tr></thead>
              <tbody>
                ${(e.connection_branches || []).length ? (e.connection_branches || []).map((b) => `
                  <tr>
                    <td class="mono">${esc(b.id)}</td>
                    <td class="ja">${esc(b.label)}</td>
                    <td class="mono" style="color:#1e40af">${esc(b.condition)}</td>
                  </tr>`).join("") : `<tr><td colspan="3" class="rw-hint">（未配置）</td></tr>`}
              </tbody>
            </table>
          </div>

          ${(e.semantic_branches || []).length ? `
          <div>
            <div class="rw-spec-k" style="margin-bottom:4px;">多义语义分支 (${e.semantic_branches.length})</div>
            <table class="rw-subtable">
              <thead><tr><th style="width:120px;">分支</th><th style="width:155px;">触发条件</th><th>动态解说</th></tr></thead>
              <tbody>
                ${e.semantic_branches.map((b) => `
                  <tr>
                    <td><strong>${esc(b.label)}</strong><div class="mono rw-hint">${esc(b.id)}</div></td>
                    <td class="mono" style="color:#1e40af">${esc(b.condition)}</td>
                    <td>${renderTemplateHighlighted(b.desc, allowedSet)}</td>
                  </tr>`).join("")}
              </tbody>
            </table>
          </div>` : ""}

          ${(e.usage_notes?.length || e.contrast_notes?.length) ? `
          <div class="rw-spec-grid">
            ${e.usage_notes?.length ? `
              <div class="rw-spec-row ${!e.contrast_notes?.length ? "full" : ""}">
                <span class="rw-spec-k">用法要点</span>
                <ul style="margin:4px 0 0;padding-left:16px;font-size:12px;color:var(--text-secondary);">
                  ${e.usage_notes.map((n) => `<li>${esc(n)}</li>`).join("")}
                </ul>
              </div>` : ""}
            ${e.contrast_notes?.length ? `
              <div class="rw-spec-row ${!e.usage_notes?.length ? "full" : ""}">
                <span class="rw-spec-k">近义语感辨析</span>
                <div class="note-box" style="margin-top:4px;">${e.contrast_notes.map((n) => `<div>${esc(n)}</div>`).join("")}</div>
              </div>` : ""}
          </div>` : ""}

          ${(e.examples || []).length ? `
          <div>
            <div class="rw-spec-k" style="margin-bottom:4px;">典型例句 (${e.examples.length})</div>
            <div style="display:flex;flex-direction:column;gap:5px;">
              ${e.examples.map((ex) => `
                <div style="padding:6px 9px;border-radius:6px;background:#f8fafc;border:1px solid var(--border);">
                  <div class="ja" style="font-weight:500;">${esc(ex.ja)}</div>
                  <div style="font-size:11.5px;color:var(--text-secondary);">${esc(ex.zh)}</div>
                </div>`).join("")}
            </div>
          </div>` : ""}
        </div>
      </div>`;
  }

  return `
    <div class="rw-sec">
      <div class="rw-sec-head"><span>三、教育语法词条与动态模板</span></div>
      <div class="rw-sec-body">
        <div class="rw-form-grid">
          <div class="rw-field"><label class="rw-label">规范型 (canonical_form)</label><input class="rw-input ja" data-rw-efield="canonical_form" value="${esc(e.canonical_form || "")}" /></div>
          <div class="rw-field"><label class="rw-label">中文标题 (title)</label><input class="rw-input" data-rw-efield="title" value="${esc(e.title || "")}" /></div>
          <div class="rw-field"><label class="rw-label">语域 (register)</label><input class="rw-input" data-rw-efield="register" value="${esc(e.register || "")}" /></div>
          <div class="rw-field">
            <label class="rw-label">JLPT 等级</label>
            <select class="rw-select" data-rw-efield="jlpt_level">
              ${["N5", "N4", "N3", "N2", "N1", ""].map((lv) => `<option value="${lv}" ${(e.jlpt_level || "") === lv ? "selected" : ""}>${lv || "未分级"}</option>`).join("")}
            </select>
          </div>
        </div>
        <div class="rw-field"><label class="rw-label">代入公式模板 (formula_template)</label><input class="rw-input ja" data-rw-efield="formula_template" value="${esc(e.formula_template || "")}" /></div>
        <div class="rw-field">
          <label class="rw-label">动态语境摘要模板 (dynamic_summary_template)</label>
          <textarea class="rw-textarea" data-rw-efield="dynamic_summary_template">${esc(e.dynamic_summary_template || "")}</textarea>
          <div class="rw-chip-row">
            <span class="rw-hint">点击插入可用槽位：</span>
            ${allowedVars.map((v) => `<button type="button" class="rw-pill link mono" data-rw-insert-var="{${v}}">{${v}}</button>`).join("")}
          </div>
        </div>
        <div class="rw-field">
          <label class="rw-label"><span>学校语法接续分支</span><button type="button" class="rw-btn xs" id="rw-add-conn">+ 新增分支</button></label>
          <table class="rw-subtable">
            <thead><tr><th style="width:86px;">ID</th><th>展示说明</th><th style="width:165px;">命中条件</th><th style="width:38px;"></th></tr></thead>
            <tbody>
              ${(e.connection_branches || []).map((b, i) => `
                <tr>
                  <td><input class="rw-input mono" data-rw-conn="${i}:id" value="${esc(b.id)}" /></td>
                  <td><input class="rw-input ja" data-rw-conn="${i}:label" value="${esc(b.label)}" /></td>
                  <td><input class="rw-input mono" list="rw-conn-cond-list" data-rw-conn="${i}:condition" value="${esc(b.condition)}" /></td>
                  <td><button type="button" class="rw-btn xs danger" data-rw-conn-del="${i}">×</button></td>
                </tr>`).join("")}
            </tbody>
          </table>
          <datalist id="rw-conn-cond-list">${RW_CONN_COND_PRESETS.map((c) => `<option value="${c}"></option>`).join("")}</datalist>
        </div>
        <div class="rw-field">
          <label class="rw-label"><span>多义语义分支</span><button type="button" class="rw-btn xs" id="rw-add-sem">+ 新增语义分支</button></label>
          ${(e.semantic_branches || []).length ? `
          <table class="rw-subtable">
            <thead><tr><th style="width:78px;">ID</th><th style="width:120px;">标签</th><th style="width:145px;">条件</th><th>解说</th><th style="width:38px;"></th></tr></thead>
            <tbody>
              ${e.semantic_branches.map((b, i) => `
                <tr>
                  <td><input class="rw-input mono" data-rw-sem="${i}:id" value="${esc(b.id)}" /></td>
                  <td><input class="rw-input" data-rw-sem="${i}:label" value="${esc(b.label)}" /></td>
                  <td><input class="rw-input mono" list="rw-sem-cond-list" data-rw-sem="${i}:condition" value="${esc(b.condition)}" /></td>
                  <td><input class="rw-input" data-rw-sem="${i}:desc" value="${esc(b.desc)}" /></td>
                  <td><button type="button" class="rw-btn xs danger" data-rw-sem-del="${i}">×</button></td>
                </tr>`).join("")}
            </tbody>
          </table>
          <datalist id="rw-sem-cond-list">${RW_SEM_COND_PRESETS.map((c) => `<option value="${c}"></option>`).join("")}</datalist>` : `<div class="rw-hint">当前为单义构式，可按需添加多义语义分支。</div>`}
        </div>
        <div class="rw-form-grid">
          <div class="rw-field"><label class="rw-label">用法要点（每行一条）</label><textarea class="rw-textarea" data-rw-elines="usage_notes">${esc((e.usage_notes || []).join("\n"))}</textarea></div>
          <div class="rw-field"><label class="rw-label">近义辨析（每行一条）</label><textarea class="rw-textarea" data-rw-elines="contrast_notes">${esc((e.contrast_notes || []).join("\n"))}</textarea></div>
        </div>
        <div class="rw-field">
          <label class="rw-label"><span>典型双语例句</span><button type="button" class="rw-btn xs" id="rw-add-ex">+ 新增例句</button></label>
          <table class="rw-subtable">
            <thead><tr><th>日文 (ja)</th><th>中文 (zh)</th><th style="width:38px;"></th></tr></thead>
            <tbody>
              ${(e.examples || []).map((ex, i) => `
                <tr>
                  <td><input class="rw-input ja" data-rw-ex="${i}:ja" value="${esc(ex.ja)}" /></td>
                  <td><input class="rw-input" data-rw-ex="${i}:zh" value="${esc(ex.zh)}" /></td>
                  <td><button type="button" class="rw-btn xs danger" data-rw-ex-del="${i}">×</button></td>
                </tr>`).join("")}
            </tbody>
          </table>
        </div>
      </div>
    </div>`;
}

function getTagArrayRef(rule, key) {
  const [ns, field] = key.split(".");
  if (ns === "anc") {
    rule.matcher.anchors = rule.matcher.anchors || {};
    rule.matcher.anchors[field] = rule.matcher.anchors[field] || [];
    return rule.matcher.anchors[field];
  }
  rule.matcher[field] = rule.matcher[field] || [];
  return rule.matcher[field];
}

function refreshDirtyIndicators() {
  const cnt = countDirtyRules();
  const badgeEl = document.getElementById("rw-dirty-badge");
  if (badgeEl) badgeEl.innerHTML = cnt > 0 ? `<span class="badge badge-warn">已改 ${cnt} 条</span>` : "";
  const resetBtn = document.getElementById("rw-btn-reset-all");
  if (resetBtn) resetBtn.classList.toggle("hidden", cnt === 0);
}

function bindRuleEditorEvents(panel, rule) {
  const syncAfterEdit = (full = false) => {
    ruleState.jsonDraft = "";
    if (full) renderRulesView();
    else {
      refreshDirtyIndicators();
      renderRuleSidebarList();
      renderRulePreviewPanel();
    }
  };

  panel.querySelectorAll("[data-rw-etab]").forEach((btn) => {
    btn.onclick = () => {
      ruleState.editorTab = btn.dataset.rwEtab;
      ruleState.jsonDraft = "";
      ruleState.jsonError = "";
      renderRuleEditorPanel();
    };
  });
  panel.querySelectorAll("[data-rw-slot]").forEach((node) => {
    node.onclick = () => {
      ruleState.selectedSlotKey = node.dataset.rwSlot;
      renderRuleEditorPanel();
    };
  });
  panel.querySelectorAll("[data-jump-rule]").forEach((el) => {
    el.onclick = (e) => {
      if (e.target.closest(".rw-tag-del")) return;
      openRuleInWorkbench(el.dataset.jumpRule);
    };
  });
  panel.querySelector("#rw-toggle-all-excl")?.addEventListener("click", () => {
    ruleState.showAllExclusions = !ruleState.showAllExclusions;
    renderRuleEditorPanel();
  });
  panel.querySelector("#rw-copy-rule-json")?.addEventListener("click", () => {
    const txt = panel.querySelector("#rw-json-editor")?.value || JSON.stringify(rule, null, 2);
    navigator.clipboard?.writeText(txt);
  });

  if (!ruleState.editing) return;

  panel.querySelector("#rw-btn-delete")?.addEventListener("click", () => {
    const idx = ruleState.catalog.rules.findIndex((r) => r.rule_id === rule.rule_id);
    if (idx >= 0) {
      ruleState.catalog.rules.splice(idx, 1);
      ruleState.selectedRuleId = ruleState.catalog.rules[Math.min(idx, ruleState.catalog.rules.length - 1)]?.rule_id || null;
      ruleState.selectedSlotKey = defaultSlotKeyForRule(getSelectedRule());
      renderRulesView();
    }
  });
  panel.querySelector("#rw-revert-one")?.addEventListener("click", () => {
    const orig = ruleState.originalById.get(rule.rule_id);
    if (!orig) return;
    const idx = ruleState.catalog.rules.findIndex((r) => r.rule_id === rule.rule_id);
    if (idx >= 0) { ruleState.catalog.rules[idx] = JSON.parse(orig); renderRulesView(); }
  });
  panel.querySelector("#rw-apply-json")?.addEventListener("click", () => {
    const raw = panel.querySelector("#rw-json-editor")?.value || "";
    try {
      const parsed = JSON.parse(raw);
      if (!parsed.rule_id || !parsed.matcher || !parsed.entry) {
        throw new Error("必须包含 rule_id、matcher 与 entry 字段");
      }
      const idx = ruleState.catalog.rules.findIndex((r) => r.rule_id === rule.rule_id);
      if (idx >= 0) {
        ruleState.catalog.rules[idx] = parsed;
        ruleState.selectedRuleId = parsed.rule_id;
        ruleState.jsonError = "";
        ruleState.jsonDraft = "";
        renderRulesView();
      }
    } catch (err) {
      ruleState.jsonDraft = raw;
      ruleState.jsonError = `JSON 解析失败：${err.message}`;
      renderRuleEditorPanel();
    }
  });

  panel.querySelectorAll("[data-rw-field]").forEach((el) => {
    const fn = () => {
      const f = el.dataset.rwField;
      if (f === "priority") rule.priority = Number(el.value) || 0;
      else if (f === "rule_id") { rule.rule_id = el.value.trim(); ruleState.selectedRuleId = rule.rule_id; }
      else rule[f] = el.value;
      syncAfterEdit(el.tagName === "SELECT");
    };
    el.oninput = fn;
    el.onchange = fn;
  });
  panel.querySelectorAll("[data-rw-prio]").forEach((btn) => {
    btn.onclick = () => { rule.priority = Number(btn.dataset.rwPrio); syncAfterEdit(true); };
  });

  panel.querySelectorAll("[data-tag-del]").forEach((btn) => {
    btn.onclick = () => {
      getTagArrayRef(rule, btn.dataset.tagDel).splice(Number(btn.dataset.tagIdx), 1);
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-tag-add]").forEach((inp) => {
    inp.onkeydown = (e) => {
      if (e.key === "Enter" || e.key === ",") {
        e.preventDefault();
        const val = inp.value.trim().replace(/,$/, "");
        if (!val) return;
        const arr = getTagArrayRef(rule, inp.dataset.tagAdd);
        if (!arr.includes(val)) arr.push(val);
        syncAfterEdit(true);
      }
    };
  });

  panel.querySelector("#rw-add-slot")?.addEventListener("click", () => {
    rule.matcher.skeleton = rule.matcher.skeleton || [];
    const idx = rule.matcher.skeleton.length;
    rule.matcher.skeleton.push({ name: `slot_${idx + 1}`, role: "particle", label: "新槽位", alternatives: [[{ surfaces: [""] }]] });
    ruleState.selectedSlotKey = `slot:${idx}`;
    syncAfterEdit(true);
  });
  panel.querySelectorAll("[data-rw-slot-move]").forEach((btn) => {
    btn.onclick = () => {
      const [si, delta] = btn.dataset.rwSlotMove.split(":").map(Number);
      const sk = rule.matcher.skeleton;
      const ni = si + delta;
      if (ni < 0 || ni >= sk.length) return;
      [sk[si], sk[ni]] = [sk[ni], sk[si]];
      ruleState.selectedSlotKey = `slot:${ni}`;
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-slot-del]").forEach((btn) => {
    btn.onclick = () => {
      const si = Number(btn.dataset.rwSlotDel);
      rule.matcher.skeleton.splice(si, 1);
      ruleState.selectedSlotKey = `slot:${Math.max(0, si - 1)}`;
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-slot-prop]").forEach((el) => {
    const [si, prop] = el.dataset.rwSlotProp.split(".");
    const fn = () => {
      const slot = rule.matcher.skeleton[Number(si)];
      const oldName = slot.name;
      slot[prop] = el.value;
      if (prop === "name" && rule.matcher.tail_inflection_slot === oldName) rule.matcher.tail_inflection_slot = el.value;
      syncAfterEdit(el.tagName === "SELECT");
    };
    el.oninput = fn;
    el.onchange = fn;
  });
  panel.querySelectorAll("[data-rw-slot-bool]").forEach((el) => {
    el.onchange = () => {
      const [si, prop] = el.dataset.rwSlotBool.split(".");
      rule.matcher.skeleton[Number(si)][prop] = el.checked;
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-slot-num]").forEach((el) => {
    el.onchange = () => {
      const [si, prop] = el.dataset.rwSlotNum.split(".");
      const v = Math.max(0, Number(el.value) || 0);
      if (v > 0) rule.matcher.skeleton[Number(si)][prop] = v;
      else delete rule.matcher.skeleton[Number(si)][prop];
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-slot-tail]").forEach((el) => {
    el.onchange = () => {
      const slot = rule.matcher.skeleton[Number(el.dataset.rwSlotTail)];
      if (el.checked) rule.matcher.tail_inflection_slot = slot.name;
      else delete rule.matcher.tail_inflection_slot;
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-alt-add]").forEach((btn) => {
    btn.onclick = () => { rule.matcher.skeleton[Number(btn.dataset.rwAltAdd)].alternatives.push([{ surfaces: [""] }]); syncAfterEdit(true); };
  });
  panel.querySelectorAll("[data-rw-alt-del]").forEach((btn) => {
    btn.onclick = () => {
      const [si, ai] = btn.dataset.rwAltDel.split(":").map(Number);
      rule.matcher.skeleton[si].alternatives.splice(ai, 1);
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-tok-add]").forEach((btn) => {
    btn.onclick = () => {
      const [si, ai] = btn.dataset.rwTokAdd.split(":").map(Number);
      rule.matcher.skeleton[si].alternatives[ai].push({ surfaces: [""] });
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-tok-del]").forEach((btn) => {
    btn.onclick = () => {
      const [si, ai, ti] = btn.dataset.rwTokDel.split(":").map(Number);
      rule.matcher.skeleton[si].alternatives[ai].splice(ti, 1);
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-tok]").forEach((el) => {
    el.onchange = () => {
      const [si, ai, ti, prop] = el.dataset.rwTok.split(":");
      const tok = rule.matcher.skeleton[Number(si)].alternatives[Number(ai)][Number(ti)];
      const splitList = (s) => s.split(/[,，]/).map((x) => x.trim()).filter(Boolean);
      if (prop === "variant_tag") {
        if (el.value.trim()) tok.variant_tag = el.value.trim();
        else delete tok.variant_tag;
      } else if (prop === "pos") {
        const items = splitList(el.value);
        const pm = items.filter((x) => !x.startsWith("UD:"));
        const up = items.filter((x) => x.startsWith("UD:")).map((x) => x.slice(3));
        if (pm.length) tok.pos_major = pm; else delete tok.pos_major;
        if (up.length) tok.ud_pos = up; else delete tok.ud_pos;
      } else {
        const arr = splitList(el.value);
        if (arr.length) tok[prop] = arr; else delete tok[prop];
      }
      syncAfterEdit(true);
    };
  });

  panel.querySelectorAll("[data-rw-ext-toggle]").forEach((el) => {
    el.onchange = () => {
      const k = el.dataset.rwExtToggle;
      if (el.checked) rule.matcher[k] = { accept: ["nominal"], dep_class: k === "consequent" ? "nominal_modifier" : "case_or_fixed", expand: "phrase" };
      else delete rule.matcher[k];
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-ext-accept]").forEach((el) => {
    el.onchange = () => {
      const k = el.dataset.rwExtAccept;
      const arr = rule.matcher[k].accept || [];
      if (el.checked) { if (!arr.includes(el.value)) arr.push(el.value); }
      else { const i = arr.indexOf(el.value); if (i >= 0) arr.splice(i, 1); }
      rule.matcher[k].accept = arr;
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-ext-field]").forEach((el) => {
    el.onchange = () => {
      const [k, f] = el.dataset.rwExtField.split(".");
      rule.matcher[k][f] = el.value;
      syncAfterEdit(true);
    };
  });

  panel.querySelectorAll("[data-rw-mfield]").forEach((el) => {
    const fn = () => {
      const f = el.dataset.rwMfield;
      if (el.value.trim()) rule.matcher[f] = el.value.trim();
      else delete rule.matcher[f];
      syncAfterEdit(el.tagName === "SELECT");
    };
    el.oninput = fn;
    el.onchange = fn;
  });
  panel.querySelectorAll("[data-rw-mbool]").forEach((el) => {
    el.onchange = () => { rule.matcher[el.dataset.rwMbool] = el.checked; syncAfterEdit(true); };
  });
  panel.querySelectorAll("[data-rw-mnum]").forEach((el) => {
    el.onchange = () => { rule.matcher[el.dataset.rwMnum] = Number(el.value) || 0; syncAfterEdit(true); };
  });
  panel.querySelectorAll("[data-rw-corr-seqs]").forEach((el) => {
    el.onchange = () => {
      rule.matcher[el.dataset.rwCorrSeqs] = el.value.split(/[,，]/).map((g) => g.split(/[+\s]+/).map((x) => x.trim()).filter(Boolean)).filter((g) => g.length);
      syncAfterEdit(true);
    };
  });

  panel.querySelectorAll("[data-rw-excl-toggle]").forEach((el) => {
    el.onchange = () => {
      const key = el.dataset.rwExclToggle;
      const type = el.dataset.rwExclType;
      const preset = RW_EXCLUSION_PRESETS.find((p) => p.key === key);
      const list = (rule.matcher.exclusions || []).filter((e) => (type === "param" ? !e.startsWith(key) : e !== key));
      if (el.checked) list.push(type === "param" ? `${key}${preset?.defaultVal || ""}` : key);
      rule.matcher.exclusions = list;
      syncAfterEdit(true);
    };
  });
  panel.querySelectorAll("[data-rw-excl-param]").forEach((el) => {
    el.onchange = () => {
      const key = el.dataset.rwExclParam;
      const list = (rule.matcher.exclusions || []).filter((e) => !e.startsWith(key));
      list.push(`${key}${el.value.trim()}`);
      rule.matcher.exclusions = list;
      syncAfterEdit(true);
    };
  });

  panel.querySelectorAll("[data-rw-efield]").forEach((el) => {
    const fn = () => { rule.entry[el.dataset.rwEfield] = el.value; syncAfterEdit(false); };
    el.oninput = fn;
    el.onchange = fn;
  });
  panel.querySelectorAll("[data-rw-elines]").forEach((el) => {
    el.oninput = () => { rule.entry[el.dataset.rwElines] = el.value.split("\n").map((x) => x.trim()).filter(Boolean); syncAfterEdit(false); };
  });
  panel.querySelectorAll("[data-rw-insert-var]").forEach((btn) => {
    btn.onclick = () => {
      const ta = panel.querySelector('[data-rw-efield="dynamic_summary_template"]');
      if (!ta) return;
      const v = btn.dataset.rwInsertVar;
      const s = ta.selectionStart ?? ta.value.length;
      const e = ta.selectionEnd ?? ta.value.length;
      ta.value = ta.value.slice(0, s) + v + ta.value.slice(e);
      rule.entry.dynamic_summary_template = ta.value;
      ta.focus();
      ta.selectionStart = ta.selectionEnd = s + v.length;
      syncAfterEdit(false);
    };
  });

  panel.querySelector("#rw-add-conn")?.addEventListener("click", () => {
    rule.entry.connection_branches = rule.entry.connection_branches || [];
    rule.entry.connection_branches.push({ id: `b${rule.entry.connection_branches.length + 1}`, label: "", condition: "default" });
    syncAfterEdit(true);
  });
  panel.querySelectorAll("[data-rw-conn]").forEach((el) => {
    const [i, f] = el.dataset.rwConn.split(":");
    el.oninput = () => { rule.entry.connection_branches[Number(i)][f] = el.value; syncAfterEdit(false); };
  });
  panel.querySelectorAll("[data-rw-conn-del]").forEach((btn) => {
    btn.onclick = () => { rule.entry.connection_branches.splice(Number(btn.dataset.rwConnDel), 1); syncAfterEdit(true); };
  });

  panel.querySelector("#rw-add-sem")?.addEventListener("click", () => {
    rule.entry.semantic_branches = rule.entry.semantic_branches || [];
    rule.entry.semantic_branches.push({ id: `s${rule.entry.semantic_branches.length + 1}`, label: "", condition: "default", desc: "" });
    syncAfterEdit(true);
  });
  panel.querySelectorAll("[data-rw-sem]").forEach((el) => {
    const [i, f] = el.dataset.rwSem.split(":");
    el.oninput = () => { rule.entry.semantic_branches[Number(i)][f] = el.value; syncAfterEdit(false); };
  });
  panel.querySelectorAll("[data-rw-sem-del]").forEach((btn) => {
    btn.onclick = () => { rule.entry.semantic_branches.splice(Number(btn.dataset.rwSemDel), 1); syncAfterEdit(true); };
  });

  panel.querySelector("#rw-add-ex")?.addEventListener("click", () => {
    rule.entry.examples = rule.entry.examples || [];
    rule.entry.examples.push({ ja: "", zh: "" });
    syncAfterEdit(true);
  });
  panel.querySelectorAll("[data-rw-ex]").forEach((el) => {
    const [i, f] = el.dataset.rwEx.split(":");
    el.oninput = () => { rule.entry.examples[Number(i)][f] = el.value; syncAfterEdit(false); };
  });
  panel.querySelectorAll("[data-rw-ex-del]").forEach((btn) => {
    btn.onclick = () => { rule.entry.examples.splice(Number(btn.dataset.rwExDel), 1); syncAfterEdit(true); };
  });
}

// ============================================================================
// 右栏：词条呈现（Panel / Modal） + 验证与关系（语料实测 / 跨层引用 / 校验）
// ============================================================================

function renderRulePreviewPanel() {
  const panel = document.getElementById("rw-preview-panel");
  if (!panel) return;
  const rule = getSelectedRule();
  if (!rule) {
    panel.innerHTML = `<div class="rw-empty-note">选择规则查看词条呈现与验证记录</div>`;
    return;
  }

  const allRules = ruleState.catalog.rules;
  const stats = getRuleCorpusStats().get(rule.rule_id) || { hits: [], excluded: [], superseded: 0 };
  const lints = lintRule(rule, allRules);
  const rels = getRuleRelations(rule, allRules);
  const issueCnt = lints.filter((l) => l.level !== "ok").length;

  let bodyHtml = "";
  if (ruleState.rightTab === "preview") {
    const simOcc = buildSimulatedOccurrence(rule);
    const prevStyle = state.previewStyle;
    state.previewStyle = ruleState.previewStyle;
    const cardHtml = renderPedagogicalCard(simOcc);
    state.previewStyle = prevStyle;

    const sampleOptions = [
      ...stats.hits.map((h, i) => `<option value="${i}" ${ruleState.previewOccIdx === i ? "selected" : ""}>实测命中 ${h.sampleId}：${esc(h.occ.contextual.actual_surface)}</option>`),
      `<option value="mock" ${ruleState.previewOccIdx === "mock" || !stats.hits.length ? "selected" : ""}>自动模拟槽位代入</option>`,
    ].join("");

    const varEntries = Object.entries(simOcc._vars || {}).filter(([, v]) => Boolean(v));
    bodyHtml = `
      <div style="display:flex;align-items:center;justify-content:space-between;gap:6px;">
        <select class="rw-select" id="rw-preview-src" style="flex:1;" title="选择代入预览的实例">${sampleOptions}</select>
        <div class="btn-group" style="flex-shrink:0;">
          <button class="ctl-btn ${ruleState.previewStyle === "panel" ? "active" : ""}" data-rw-pstyle="panel">Panel</button>
          <button class="ctl-btn ${ruleState.previewStyle === "modal" ? "active" : ""}" data-rw-pstyle="modal">Modal</button>
        </div>
      </div>
      ${cardHtml}
      <div>
        <div class="sec-heading"><span>当前占位符代入映射</span></div>
        <div class="kv-grid">
          ${varEntries.map(([k, v]) => `<div class="kv-k mono">{${esc(k)}}</div><div class="kv-v ja">${esc(v)}</div>`).join("")}
        </div>
      </div>`;
  } else {
    bodyHtml = `
      <div>
        <div class="sec-heading">
          <span>基准语料实测（35 句）</span>
          <span class="mono"><span style="color:#15803d">命中 ${stats.hits.length}</span> · <span style="color:#991b1b">拦截 ${stats.excluded.length}</span></span>
        </div>
        ${stats.hits.length || stats.excluded.length ? `
          <div class="link-list">
            ${stats.hits.map((h) => `
              <button class="link-item" data-rw-jump-si="${h.si}" data-rw-jump-cid="${esc(h.occ.id)}" title="跳转至单句检查器">
                <span style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                  <span class="badge badge-ok">${esc(h.sampleId)}</span>
                  <strong class="ja">${esc(h.occ.contextual.instantiated_formula)}</strong>
                </span>
                <span class="mono" style="color:var(--accent);flex-shrink:0;">检查 →</span>
              </button>`).join("")}
            ${stats.excluded.map((x) => `
              <button class="link-item" data-rw-jump-si="${x.si}" title="${esc(x.diag.reason)}">
                <span style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                  <span class="badge badge-excl">拦 ${esc(x.sampleId)}</span>
                  <span class="ja">${esc(x.diag.surface)}</span>
                  <span style="color:var(--text-muted);font-size:11px;">· ${esc(x.diag.reason)}</span>
                </span>
              </button>`).join("")}
          </div>` : `<div class="rw-hint">当前 35 句基准语料未命中或拦截此规则。</div>`}
      </div>

      <div>
        <div class="sec-heading"><span>3-Pass 跨层引用与同锚点竞争</span></div>
        ${rels.refsOut.length || rels.refsIn.length || rels.sharedAnchor.length ? `
          <div class="link-list">
            ${rels.refsOut.map((r) => `
              <button class="link-item" data-rw-open="${esc(r.id)}">
                <span><span class="badge badge-scope-inter">${esc(r.rel)}</span> <span class="mono">${esc(r.id)}</span></span>
                <span class="mono" style="color:var(--text-muted)">→</span>
              </button>`).join("")}
            ${rels.refsIn.map((r) => `
              <button class="link-item" data-rw-open="${esc(r.id)}">
                <span><span class="badge badge-warn">${esc(r.rel)}</span> <span class="mono">${esc(r.id)}</span></span>
                <span class="mono" style="color:var(--text-muted)">→</span>
              </button>`).join("")}
            ${rels.sharedAnchor.slice(0, 6).map((s) => `
              <button class="link-item" data-rw-open="${esc(s.rule.rule_id)}">
                <span style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                  <span class="badge badge-scope-intra">同锚点 ${esc(s.common.join("/"))}</span>
                  <span class="ja">${esc(s.rule.entry?.canonical_form)}</span>
                </span>
                <span class="mono" style="color:var(--text-muted);flex-shrink:0;">${passMeta(s.rule.pass).code}·P${s.rule.priority ?? 100}</span>
              </button>`).join("")}
          </div>` : `<div class="rw-hint">无跨层引用，且无共享锚点的同层竞争规则。</div>`}
      </div>

      <div>
        <div class="sec-heading"><span>Schema 静态校验</span></div>
        <div class="rw-lint-list">
          ${lints.map((l) => `<div class="rw-lint-item ${l.level}"><span>${l.level === "ok" ? "✓" : l.level === "err" ? "✕" : "!"}</span><span>${esc(l.msg)}</span></div>`).join("")}
        </div>
      </div>`;
  }

  panel.innerHTML = `
    <div class="rw-preview-head">
      <div class="rw-seg" style="width:100%;display:grid;grid-template-columns:1fr 1fr;">
        <button class="rw-seg-btn ${ruleState.rightTab === "preview" ? "active" : ""}" data-rw-rtab="preview">词条呈现</button>
        <button class="rw-seg-btn ${ruleState.rightTab === "verify" ? "active" : ""}" data-rw-rtab="verify">
          验证与关系 (${stats.hits.length}${stats.excluded.length ? `/${stats.excluded.length}拦` : ""}${issueCnt ? ` · !${issueCnt}` : ""})
        </button>
      </div>
    </div>
    <div class="rw-preview-body">${bodyHtml}</div>`;

  panel.querySelectorAll("[data-rw-rtab]").forEach((btn) => {
    btn.onclick = () => { ruleState.rightTab = btn.dataset.rwRtab; renderRulePreviewPanel(); };
  });
  panel.querySelectorAll("[data-rw-pstyle]").forEach((btn) => {
    btn.onclick = () => { ruleState.previewStyle = btn.dataset.rwPstyle; renderRulePreviewPanel(); };
  });
  panel.querySelector("#rw-preview-src")?.addEventListener("change", (e) => {
    ruleState.previewOccIdx = e.target.value === "mock" ? "mock" : Number(e.target.value);
    renderRulePreviewPanel();
  });
  panel.querySelectorAll("[data-rw-jump-si]").forEach((btn) => {
    btn.onclick = () => {
      state.sampleIdx = Number(btn.dataset.rwJumpSi);
      state.groupFilter = "all";
      state.selected = btn.dataset.rwJumpCid
        ? { type: "construction", id: btn.dataset.rwJumpCid }
        : autoSelectPrimaryConstruction(currentSample());
      state.tab = "inspector";
      renderAll();
    };
  });
  panel.querySelectorAll("[data-rw-open]").forEach((btn) => {
    btn.onclick = () => openRuleInWorkbench(btn.dataset.rwOpen);
  });
}

// ============================================================================
// 视角 2：全局整理总表
// ============================================================================

function renderRuleMatrixView() {
  const host = document.getElementById("rw-body");
  const allRules = ruleState.catalog.rules;
  const stats = getRuleCorpusStats();

  const covered = allRules.filter((r) => (stats.get(r.rule_id)?.hits.length || 0) > 0).length;
  const withExcl = allRules.filter((r) => (r.matcher?.exclusions || []).length > 0).length;
  const withTail = allRules.filter((r) => Boolean(r.matcher?.tail_inflection_slot)).length;
  const warnCnt = allRules.filter((r) => lintRule(r, allRules).some((l) => l.level !== "ok")).length;

  let rows = getFilteredRules();
  const col = ruleState.matrixSortCol;
  const dir = ruleState.matrixSortDir === "asc" ? 1 : -1;
  if (col !== "default") {
    rows = [...rows].sort((a, b) => {
      if (col === "id") return a.rule_id.localeCompare(b.rule_id) * dir;
      if (col === "priority") return ((a.priority || 0) - (b.priority || 0)) * dir;
      if (col === "pass") return a.pass.localeCompare(b.pass) * dir;
      if (col === "category") return a.category.localeCompare(b.category) * dir;
      if (col === "jlpt") return (a.entry?.jlpt_level || "Z").localeCompare(b.entry?.jlpt_level || "Z") * dir;
      if (col === "hits") return ((stats.get(a.rule_id)?.hits.length || 0) - (stats.get(b.rule_id)?.hits.length || 0)) * dir;
      return 0;
    });
  }
  const arrow = (c) => (col === c ? (dir === 1 ? " ↑" : " ↓") : "");

  host.innerHTML = `
    <div class="rw-kpi-strip">
      <div class="rw-kpi-mini"><span>规则总数</span><strong>${allRules.length}</strong></div>
      <div class="rw-kpi-mini"><span>语料覆盖</span><strong style="color:#15803d">${covered}/${allRules.length}</strong></div>
      <div class="rw-kpi-mini"><span>启用尾活用</span><strong style="color:#2563eb">${withTail}</strong></div>
      <div class="rw-kpi-mini"><span>含反例排除</span><strong style="color:#be123c">${withExcl}</strong></div>
      <div class="rw-kpi-mini"><span>待核查提醒</span><strong style="color:#b45309">${warnCnt}</strong></div>
    </div>

    <div class="card">
      <div class="toolbar">
        <input class="rw-input" id="rw-mx-search" style="max-width:240px;" type="search" placeholder="筛选 ID、规范型、锚点或例句…" value="${esc(ruleState.search)}" />
        <div class="btn-group">
          ${[["all", "全 Pass"], ["pass1_local_core", "P1"], ["pass2_cross_bunsetsu", "P2"], ["pass3_correlative_frame", "P3"]].map(([k, lbl]) =>
            `<button class="ctl-btn ${ruleState.passFilter === k ? "active" : ""}" data-mx-pass="${k}">${lbl}</button>`
          ).join("")}
        </div>
        <div class="btn-group">
          <button class="ctl-btn ${ruleState.catFilter === "all" ? "active" : ""}" data-mx-cat="all">全类</button>
          ${Object.entries(CONST_CAT_META).map(([k, m]) =>
            `<button class="ctl-btn ${ruleState.catFilter === k ? "active" : ""}" data-mx-cat="${k}">${m.code}</button>`
          ).join("")}
        </div>
        <select class="rw-select" id="rw-mx-status" style="width:auto;">
          <option value="all" ${ruleState.statusFilter === "all" ? "selected" : ""}>全部状态</option>
          <option value="hit" ${ruleState.statusFilter === "hit" ? "selected" : ""}>已覆盖</option>
          <option value="unhit" ${ruleState.statusFilter === "unhit" ? "selected" : ""}>暂未覆盖</option>
          <option value="excluded" ${ruleState.statusFilter === "excluded" ? "selected" : ""}>有反例拦截</option>
          <option value="semantic" ${ruleState.statusFilter === "semantic" ? "selected" : ""}>多义分支</option>
          <option value="tail" ${ruleState.statusFilter === "tail" ? "selected" : ""}>启用尾活用</option>
        </select>
        <span class="mono" style="margin-left:auto;color:var(--text-muted)">${rows.length} 条 · 点击行定位详情</span>
      </div>
      <div class="rw-matrix-wrap">
        <table class="data-table rw-matrix-table">
          <thead><tr>
            <th class="sortable" data-mx-sort="id">Rule ID${arrow("id")}</th>
            <th>规范型与标题</th>
            <th class="sortable" data-mx-sort="pass">Pass${arrow("pass")}</th>
            <th class="sortable" data-mx-sort="category">类别${arrow("category")}</th>
            <th class="sortable" data-mx-sort="priority">优先级${arrow("priority")}</th>
            <th>拓扑与唤醒锚点</th>
            <th>前接 / 排除 / 协同</th>
            <th class="sortable" data-mx-sort="jlpt">级别 / 语域${arrow("jlpt")}</th>
            <th class="sortable" data-mx-sort="hits">语料验证${arrow("hits")}</th>
            <th>校验</th>
          </tr></thead>
          <tbody>
            ${rows.map((r) => {
              const cm = catMeta(r.category);
              const pm = passMeta(r.pass);
              const km = RW_MATCHER_KIND_META[r.matcher?.kind] || { short: r.matcher?.kind };
              const st = stats.get(r.rule_id) || { hits: [], excluded: [] };
              const lints = lintRule(r, allRules);
              const hasErr = lints.some((l) => l.level === "err");
              const hasWarn = lints.some((l) => l.level === "warn");
              const flags = [];
              if (r.matcher?.antecedent?.accept?.length) flags.push(`前:${r.matcher.antecedent.accept.join("/")}`);
              if (r.matcher?.exclusions?.length) flags.push(`排:${r.matcher.exclusions.length}`);
              if (r.matcher?.tail_inflection_slot) flags.push("尾活用");
              if (r.matcher?.shadow_l4_inside) flags.push("蔽L4");
              if (r.matcher?.clause_folding) flags.push("折句");
              if (r.matcher?.require_same_lemma) flags.push("same_lemma");
              return `<tr data-mx-open="${esc(r.rule_id)}" class="${r.rule_id === ruleState.selectedRuleId ? "selected" : ""}">
                <td class="mono"><strong>${esc(r.rule_id)}</strong></td>
                <td><div class="ja" style="font-weight:700;">${esc(r.entry?.canonical_form)}</div><div style="font-size:11px;color:var(--text-secondary)">${esc(r.entry?.title)}</div></td>
                <td><span class="pass-tag">${pm.code}</span></td>
                <td><span class="cat-tag" style="background:${cm.color}">${cm.code} ${esc(cm.name)}</span></td>
                <td class="mono">${r.priority ?? 100}</td>
                <td><span class="badge badge-scope-inter">${esc(km.short)}</span> <span class="ja" style="font-size:11.5px;">${esc(summarizeRuleAnchors(r))}</span></td>
                <td class="mono" style="font-size:11px;color:var(--text-secondary);max-width:210px;word-break:break-word;">${esc(flags.join(" · ") || "-")}</td>
                <td><span class="badge badge-scope-intra">${esc(r.entry?.jlpt_level || "-")}</span> <span style="font-size:11px;color:var(--text-secondary)">${esc(r.entry?.register || "")}</span></td>
                <td class="mono">
                  <span class="rw-hit-num ${st.hits.length ? "pos" : "zero"}">中 ${st.hits.length}</span>
                  ${st.excluded.length ? ` <span class="rw-hit-num excl">拦 ${st.excluded.length}</span>` : ""}
                </td>
                <td>${hasErr ? `<span class="badge badge-excl">错误</span>` : hasWarn ? `<span class="badge badge-warn">提醒</span>` : `<span class="badge badge-ok">通过</span>`}</td>
              </tr>`;
            }).join("")}
          </tbody>
        </table>
      </div>
    </div>`;

  host.querySelector("#rw-mx-search").oninput = (e) => {
    ruleState.search = e.target.value;
    const pos = e.target.selectionStart;
    renderRuleMatrixView();
    const inp = document.getElementById("rw-mx-search");
    if (inp) { inp.focus(); inp.selectionStart = inp.selectionEnd = pos; }
  };
  host.querySelectorAll("[data-mx-pass]").forEach((btn) => {
    btn.onclick = () => { ruleState.passFilter = btn.dataset.mxPass; renderRuleMatrixView(); };
  });
  host.querySelectorAll("[data-mx-cat]").forEach((btn) => {
    btn.onclick = () => { ruleState.catFilter = btn.dataset.mxCat; renderRuleMatrixView(); };
  });
  host.querySelector("#rw-mx-status").onchange = (e) => { ruleState.statusFilter = e.target.value; renderRuleMatrixView(); };
  host.querySelectorAll("[data-mx-sort]").forEach((th) => {
    th.onclick = () => {
      const c = th.dataset.mxSort;
      if (ruleState.matrixSortCol === c) ruleState.matrixSortDir = ruleState.matrixSortDir === "asc" ? "desc" : "asc";
      else { ruleState.matrixSortCol = c; ruleState.matrixSortDir = c === "hits" || c === "priority" ? "desc" : "asc"; }
      renderRuleMatrixView();
    };
  });
  host.querySelectorAll("[data-mx-open]").forEach((tr) => {
    tr.onclick = () => openRuleInWorkbench(tr.dataset.mxOpen);
  });
}

// ============================================================================
// 视角 3：编译期锚点与冲突聚类（整理百条规则时的优先级/消歧巡检视图）
// ============================================================================

function renderRuleConflictsView() {
  const host = document.getElementById("rw-body");
  const allRules = ruleState.catalog.rules;
  const clusters = buildAnchorConflictClusters(allRules);
  const samePassConflicts = clusters.filter((c) => new Set(c.rules.map((r) => r.pass)).size < c.rules.length);

  host.innerHTML = `
    <div class="rw-kpi-strip">
      <div class="rw-kpi-mini"><span>共享锚点分组</span><strong>${clusters.length}</strong></div>
      <div class="rw-kpi-mini"><span>含同 Pass 竞争</span><strong style="color:#b45309">${samePassConflicts.length}</strong></div>
      <div class="rw-kpi-mini"><span>涉及规则总数</span><strong>${new Set(clusters.flatMap((c) => c.rules.map((r) => r.rule_id))).size}</strong></div>
    </div>
    ${clusters.length ? `
    <div class="rw-conflict-grid">
      ${clusters.map((cl) => {
        const hasSamePass = new Set(cl.rules.map((r) => r.pass)).size < cl.rules.length;
        return `<div class="rw-conflict-card">
          <div class="rw-conflict-head">
            <div style="display:flex;align-items:center;gap:6px;min-width:0;">
              <span class="badge badge-scope-inter">${esc(cl.kind)}</span>
              <strong class="ja" style="font-size:13.5px;">${esc(cl.val)}</strong>
            </div>
            <span class="badge ${hasSamePass ? "badge-warn" : "badge-scope-intra"}">${cl.rules.length} 条${hasSamePass ? " · 同层竞争" : " · 跨层关联"}</span>
          </div>
          <div class="rw-conflict-list">
            ${cl.rules.map((r) => {
              const cm = catMeta(r.category);
              const pm = passMeta(r.pass);
              const exclCnt = (r.matcher?.exclusions || []).length;
              return `<button class="rw-conflict-row" data-cf-open="${esc(r.rule_id)}">
                <div style="min-width:0;display:flex;flex-direction:column;gap:2px;">
                  <div style="display:flex;align-items:center;gap:5px;min-width:0;">
                    <span class="cat-tag" style="background:${cm.color}">${cm.code}</span>
                    <span class="pass-tag">${pm.code}</span>
                    <strong class="ja">${esc(r.entry?.canonical_form)}</strong>
                  </div>
                  <span class="mono" style="color:var(--text-muted);font-size:10.5px;">${esc(r.rule_id)}${exclCnt ? ` · 排除:${exclCnt}` : ""}</span>
                </div>
                <span class="mono" style="font-weight:700;color:#0f172a;flex-shrink:0;">P${r.priority ?? 100}</span>
              </button>`;
            }).join("")}
          </div>
        </div>`;
      }).join("")}
    </div>` : `<div class="card rw-empty-note">当前规则库中无共享锚点的规则。</div>`}`;

  host.querySelectorAll("[data-cf-open]").forEach((btn) => {
    btn.onclick = () => openRuleInWorkbench(btn.dataset.cfOpen);
  });
}

// 键盘上下巡检支持（对齐 morphology-review 交互习惯）
window.addEventListener("keydown", (e) => {
  if (state.tab !== "rules" || ruleState.viewMode !== "workbench") return;
  const t = e.target;
  if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT")) return;
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const list = getFilteredRules();
  if (!list.length) return;
  e.preventDefault();
  const idx = list.findIndex((r) => r.rule_id === ruleState.selectedRuleId);
  const nextIdx = idx < 0 ? 0 : Math.min(list.length - 1, Math.max(0, idx + (e.key === "ArrowDown" ? 1 : -1)));
  ruleState.selectedRuleId = list[nextIdx].rule_id;
  ruleState.selectedSlotKey = defaultSlotKeyForRule(getSelectedRule());
  ruleState.previewOccIdx = 0;
  ruleState.showAllExclusions = false;
  renderRuleSidebarList();
  renderRuleEditorPanel();
  renderRulePreviewPanel();
});
