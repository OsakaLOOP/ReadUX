# L9 识别・规则・代表范围修复与规范制订交接文档

日期：2026-12-07  
范围约束：按用户指令，本轮优先完成**识别逻辑、规则及代表/连续范围提取修复**，随后制订**独立的 L9 编写规范（非 L4+L9 统一文档）**，**暂不在编译脚本中新增门禁拦截规则**。

---

## 1. 本轮已完成修改清单

### 1.1 L4 词法插入许可与连续否定链（`そうでもない` / `そうではない`）
- [configs/unidic-nlp/morphology/source/rules/insertion.json](configs/unidic-nlp/morphology/source/rules/insertion.json)
  - 新增 `copula_de_focus` 插入位置（`categories: ["形状詞", "名詞", "代名詞"]`、`forms: ["continuative"]`、`bases: ["は", "も", "さえ", "こそ"]`）。
- [configs/unidic-nlp/morphology/source/paths/explicit.json](configs/unidic-nlp/morphology/source/paths/explicit.json)
  - 在 `insertion` 下新增 `copula_de_focus_na` 与 `copula_de_focus_noun` 两条路径（`previous_operators: ["copula_de"]`、`evidence: ["insertion_position:copula_de_focus"]`、`exact_category: true`）。
- [crates/readux-nlp/src/morphology_machine.rs](crates/readux-nlp/src/morphology_machine.rs)
  - 在 `InsertionExecutor::position` 中为 `copula_de_focus` 增加约束：必须紧承 `copula_de`，且在连续插入助词后紧邻 `ない／無い／ある／有る／いる／居る／おる／いい／よい／良い／なる／成る／たまる／堪る`（避免吞入 `静かでも構わない` 等普通谓语前的让步 `でも`）。
- 已执行 `npm run morphology:build` 与 `npm run morphology:check`，均通过（155 个 operator，151 组规则，656 条路径）。

### 1.2 L9 引擎识别、分支感知与范围/代表提取
- [crates/readux-nlp/src/construction/schema.rs](crates/readux-nlp/src/construction/schema.rs)
  - `ALGORITHM_REVISION` 由 `4` 递增至 `5`。
  - 新增 `MorphologyGroupBranchSpec`（`last_op_kinds`、`last_cforms`、`sentence_final`、`row_label`、`entry_id`、`sense_id`），并添加到 `MorphologyGroupRuleSpec.sense_branches`。
- [crates/readux-nlp/src/construction_morphology_groups.rs](crates/readux-nlp/src/construction_morphology_groups.rs) & [crates/readux-nlp/src/construction/mod.rs](crates/readux-nlp/src/construction/mod.rs)
  - `build_morphology_groups` 接入 `source_tokens`，支持依据末尾算子类型、UniDic `cForm` 前缀与句末位置执行 `sense_branches` 分支覆盖；已同步更新该文件单测调用签名。
- [scripts/build_construction_catalog.py](scripts/build_construction_catalog.py)
  - 在编译 `morphology_group_rules` 时透传 `sense_branches` 字段（未新增门禁校验）。
- [crates/readux-nlp/src/construction/local_pass.rs](crates/readux-nlp/src/construction/local_pass.rs) & [crates/readux-nlp/src/construction/context.rs](crates/readux-nlp/src/construction/context.rs)
  - 新增 `require_non_sentence_final` 排除条件。
  - 修复 `classify_antecedent_kind`：判定 `is_nominal_head` 与 `is_pred_head` 时不再直接从所属 `bunsetsu` 借用 `head_identity` / `is_predicate`（避免颗粒 `の` 在 `薔薇のように` 误命中 `clause`、以及 `だ` 在 `女同士だって` 误命中 `nominal`）。
  - 新增 `interrogative_clause` 前接类别（`か` / `かしら`），并在 `expand_antecedent_slot` 的 `clause_or_phrase` 分支中兼容展开疑问小句。
- [crates/readux-nlp/src/construction_relations.rs](crates/readux-nlp/src/construction_relations.rs)
  - `eval_atomic_condition` 新增 `pred_absent`、`pred_present`、`dep_is_root_or_cop`、`marker_is_copula_de`、`sentence_final`。
  - `explain_case_relation`：
    - 当 `cr.argument_phrase_id` 为空且 `head_morpheme_range` 与 `marker_ms` 之间存在同文节连续非标点词素时，连续扩展 `source_range` 与 `source_morpheme_indices`，消除跳词截断。
    - 对命中的格关系补充检查 `ConstructionCategory::CorrelativeFrame`（G4），关联 `related_occurrence_id`。
  - `explain_modification`：
    - `ModificationMethod::AdverbialDirect` 在存在显式标记词（如 `と`）时不再用 `source_range` 覆盖 `eff_rep_range`，而是将 `representative` 准确指向标记词（`と`），并将 `source_range` 收敛至标记词之前。

### 1.3 L9 规则、词条与回归用例更新
- [configs/unidic-nlp/constructions/source/schema_registry.json](configs/unidic-nlp/constructions/source/schema_registry.json)
  - `short_labels.refined_case` 新增 `"程度"`、`"省略"`；`case_subtypes` 新增 `"ellipsis_or_copula"`、`"temporal_or_ellipsis"`；`antecedent_kinds` 新增 `"interrogative_clause"`；`exclusions` 新增 `"require_non_sentence_final"`。
- [configs/unidic-nlp/constructions/source/rules/g1_postpositions.json](configs/unidic-nlp/constructions/source/rules/g1_postpositions.json) & [entries/g1_postpositions.json](configs/unidic-nlp/constructions/source/entries/g1_postpositions.json)
  - 修复 `g1.wa_tomokaku`：`opt_toshite` 修正为三词元序列 `[と, し/為, て]`，前接扩充为 `["nominal", "interrogative_clause", "clause"]`（`expand: "clause_or_phrase"`）。
  - `g1.tte_topic` 增加 `exclude_preceded_by_surfaces:だ`。
  - 新增 `g1.datte`（词条 `construction.datte_concessive`，避免与 `g6.datte` 的 `construction.datte` 冲突），拦截名词后 `だって` 被误拆为 `だ + って` 口语话题。
- [configs/unidic-nlp/constructions/source/rules/g2_connectives.json](configs/unidic-nlp/constructions/source/rules/g2_connectives.json) & [entries/g2_connectives.json](configs/unidic-nlp/constructions/source/entries/g2_connectives.json)
  - 收紧 `g2.you_ni_purpose` 前接为 `["verb_dict", "verb_negative"]`（移除宽泛 `"clause"`），清理其 `usage_notes` 中的内部实现描述。
  - 新增 `g2.you_ni_simile`（`priority: 108`、`construction.you_ni_simile`）覆盖「名词＋の＋ように／用言连体形＋ように」比况比喻用法。
- [configs/unidic-nlp/constructions/source/rules/e1_morphology_groups.json](configs/unidic-nlp/constructions/source/rules/e1_morphology_groups.json) & [entries/e1_morphology_groups.json](configs/unidic-nlp/constructions/source/entries/e1_morphology_groups.json)
  - 将 `e1.passive_past_te` 拆分为 `e1.passive_past`（`mgroup.passive_past`，`被动过去`）与 `e1.passive_te`（`mgroup.passive_te`，`被动连接`）；为 `e1.causative_passive` 增加 `sense_branches` 区分过去与连接。
- [configs/unidic-nlp/constructions/source/rules/r1_case_and_stacks.json](configs/unidic-nlp/constructions/source/rules/r1_case_and_stacks.json) & [entries/r1_case_and_stacks.json](configs/unidic-nlp/constructions/source/entries/r1_case_and_stacks.json)
  - `r1.case.de` 新增 `pred_absent & arg_time_entity_or_hint` 与 `pred_absent | (marker_is_copula_de & !pred_present)` 分支；`relation.case.de` 补充相应义项并移除空 `「」` 模板问题。
  - 新增 `r1.case.hodo`（`relation.case.hodo`，`short_label` 使用已登记的 `"基准"` / `"程度"`）。
- [configs/unidic-nlp/constructions/source/rules/r2_clause_and_mod.json](configs/unidic-nlp/constructions/source/rules/r2_clause_and_mod.json) & [entries/r2_clause_and_mod.json](configs/unidic-nlp/constructions/source/entries/r2_clause_and_mod.json)
  - 新增 `r2.mod.adverbial_to`（`relation.mod.adverbial_to`），针对 `AdverbialDirect` 含显式 `と` 的副词（如 `のたのたと`）提供专门解释。
- [configs/unidic-nlp/constructions/source/regression/cases.json](configs/unidic-nlp/constructions/source/regression/cases.json)
  - 新增 `reg.m7.you_ni_simile_nominal`、`reg.m7.wa_tomokaku_interrogative`、`reg.m7.datte_concessive_not_topic`。

### 1.4 前端代表范围与助词弹窗抑制对齐
- [src/reader/paged/syntaxHelpers.ts](src/reader/paged/syntaxHelpers.ts) & [src/reader/paged/l9Integration.test.mjs](src/reader/paged/l9Integration.test.mjs)
  - 更新 `shouldSuppressPagedParticlePopover`：停靠模式下当 `resolution.mode === "full"` 且存在 `resolution.full`（含 `construction`、`relation`、`morphology_group`）时均抑制冗余的内置 `ParticleGrammarPopover`（如 `あんたほど` 命中 `g4.hodo_nai` 时不再上方叠加 `一般句法依存` 卡片）。
- [src/reader/construction/unifiedGrammar.ts](src/reader/construction/unifiedGrammar.ts)
  - 新增 `renderSummaryTemplate`：若模板引用了空变量（如 `{target}` 为空），直接回退至 `generic` 释义，防止界面出现空引号 `「」`。

---

## 2. 尚未执行与待完成事项（下轮接续步骤）

### 2.1 编译与回归验证（紧接执行）
1. **编译 L9 目录**：
   ```powershell
   npm run constructions:build
   npm run constructions:check
   ```
   （上一次运行因 `construction.datte` 与 `"比较"` 报错，均已在源 JSON 中修正，尚未重跑验证。）
2. **补充测试并运行 Rust 单测与端到端回归**：
   - 核对 [crates/readux-core/tests/l9_construction_regression.rs](crates/readux-core/tests/l9_construction_regression.rs) 与 [crates/readux-nlp/src/construction_relations.rs](crates/readux-nlp/src/construction_relations.rs) / [crates/readux-nlp/src/morphology_machine.rs](crates/readux-nlp/src/morphology_machine.rs) 单测，补充覆盖以下 8 句例的断言：
     - `牽制のつもりで放ったはずのジャブは、見事に受け止められた。`（`e1.passive_past` 而非「连接」）
     - `しかも昨日のきょうで。`（`r1.case.de` 命中 `temporal_or_ellipsis` / `ellipsis_or_copula`，不落入 `location_action` 且无空 `「」`）
     - `風に吹かれ、金髪の一房を薔薇のように咥えて不敵に微笑む真唯に、`（`g2.you_ni_simile` 命中，`g2.you_ni_purpose` 排除，且 `antecedent` 不吞入 `金髪の一房を`）
     - `いや、わたし自身が好きかどうかはともかくとしてね？`（`g1.wa_tomokaku` 命中，包含完整 `ともかくとして` 与 `shadow_l4_inside`）
     - `長身ハーフのモデルである真唯が相手なら、女同士だって構わないって思う子は少なからずいると思う。`（`g1.datte` 命中，`g1.tte_topic` 排除）
     - `脈はなさそうでもないな`（L4 单链包含 `copula_de + insertion(も) + negative`，触发 `e1.copula_negative`，不出现跳过 `そうで` 的 `rel:cr1`）
     - `後ろ手にドアを閉めてから、のたのたと端まで到達。`（`AdverbialDirect` 含显式 `と` 时 `representative_range` 落于 `と`、`source_range` 为 `のたのた`、`r2.mod.adverbial_to` 命中且在前端 `resolveUnifiedGrammarFocus` 进入 `full` 态）
     - `あんたほどわたしは自分に自信をもってないよ！`（`g4.hodo_nai` 与 `r1.case.hodo` 关联，`shouldSuppressPagedParticlePopover` 返回 `true`）
   - 执行：
     ```powershell
     cargo test -p readux-nlp --lib -q
     cargo test -p readux-core --test l9_construction_regression -q
     ```
     （注意：若桌面端或 bridge 正在运行导致 `target\debug\readux-nlp.exe` 被占用，仅运行 `cargo test` 即可，勿覆盖运行中的 `readux-nlp.exe`。）
3. **运行前端检查**：
   ```powershell
   npm run test:ui:quiet
   npx vue-tsc --noEmit
   ```

### 2.2 制订独立 L9 编写规范文档
- 按用户要求，在以上识别/规则/代表范围修复验证通过后，**新建独立的 L9 编写规范文档**（例如 `docs/language_analysis/l9_authoring_standard.md`，**非** L4+L9 统一文档），并在 [docs/README.md](docs/README.md) 登记入口。
- 规范需明确覆盖：
  1. **语言学与结构编写约束**：`G1–G7` 骨架序列/前接 `accept`（不得依赖文节级属性越权放行助词）/排除条件、`R1–R2` UD 依存与无谓语兜底分支约束、`E1` 末算子与 `cForm`/句末分支划分、L4/L7/L9 边界归属（黏着否定与插入回归 L4、复合副助词整体吸收）、`representative_range` 与连续 `source_range` 提取契约。
  2. **词典级自然汉语解说体例**（参考大辞林/小学馆等词典结构与 [morphology_rule_authoring_guide.md](docs/language_analysis/morphology_rule_authoring_guide.md) 风格原则）：废除「以『X』标示『Y』…」机械模板、禁止与「句中构成」芯片重复、禁止 `{target}` 等空槽位回退失效、禁止泄露内部规则约束、用法与辨析采用直白客观的语言学对照说明与典型例句。
  3. **暂不做编译门禁改造**：规范文档中明确哪些属于编写准则，不修改 `scripts/build_construction_catalog.py` 增加阻断性文案 lint（待后续专项全量清洗词条时再评估）。
  4. **L9 界面呈现对齐原则（供后续 UI 专项参考）**：[ReaderGrammarPanel.vue](src/components/reader/syntax/ReaderGrammarPanel.vue) 信息分层、折叠降噪与冗余弹窗抑制规则。
