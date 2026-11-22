# L7 阶段交接（Handoff）

更新日期：2026-11-22。本文记录语言分析 L7（L7.0–L7.4 及下游查词与投影联动）的交付内容、代码映射、已知约束与验证基线，作为后续 L8（格关系与句中成分）与 L9（登记语法模式）开发的输入接口说明。

关联文档：[总览](README.md)、[分析流程与模块协作](pipeline.md)、[GiNZA 与 UD 对齐](ud_alignment.md)、[L7 实现说明](phrases.md)、[L7 问题清单与处理目标](l7_issues_and_goals.md)、[L8 格关系设计草案](case_dependencies.md)、[L9 登记语法模式设计草案](grammar_patterns.md)。

---

## 1. 阶段目标与交付范围

L7 完成基础句法分析层的建设，解决 [l7_issues_and_goals.md](l7_issues_and_goals.md) 中登记的 `I1`–`I8` 问题并达成 `G1`–`G8` 目标：

1. **L7.0（GiNZA 适配器补采、输入边界治理与双向来源对齐索引）**：
   - [scripts/nlp_adapters.py](../../scripts/nlp_adapters.py)：`token` 补采 `bunsetu_bi_label`、`reading_form`、`clause_head`；`sub_tokens` 补采 Sudachi A/B 级 `tag`/`inf`/`norm`；新增 `ginza.bunsetu_phrase_spans(doc)` 输出为 `NodeKind::BasicPhrase`（`capabilities` 增加 `"basic_phrase"`）。
   - [crates/readux-core/src/document_plan.rs](../../crates/readux-core/src/document_plan.rs)：`AnalysisUnit` 增加 `boundary_diagnostics`，上下文窗口优先对齐外层完整句界（`breaks`），并标注首尾是否落入未闭合句子或引号内部。
   - [crates/readux-nlp/src/source_alignment.rs](../../crates/readux-nlp/src/source_alignment.rs)：实现 `SourceAlignmentIndex`，直接消费完整 `SourceArtifact`（不经过丢弃多段区间的 `SourceArtifact::syntax()` 扁平化），提供 `MorphemeToken` 与 `AlignedGinzaToken` 的双向索引、A/B 级子词字符范围、`BasicPhrase`、原始文节、ENE 实体标签、依存入出边及 `fixed` 群组查询。
   - [crates/readux-nlp/src/linguistic_context.rs](../../crates/readux-nlp/src/linguistic_context.rs)：底层查询统一委托给 `SourceAlignmentIndex`，保持外部接口兼容。

2. **L7.1（词元基础语法身份仲裁、接辞与复合构词推导及 L4 协同修订）**：
   - [crates/readux-nlp/src/morphology_machine.rs](../../crates/readux-nlp/src/morphology_machine.rs)：
     - `接尾辞-形状詞的` 映射为 `"形状詞"`（实体类 `"ナ形容词判断类"`），修复「基本的 + な」「世界的 + な」断链；
     - 收紧 `InsertionExecutor::position` 对 `nominal_suffix` 中「は」「も」的作用条件：仅在后方紧邻同链助动词、准体助词或非自立「する」（如「読みはしない」）时保留链内插入，常规名词/代词后的「は」「も」回归句法层 `ADP(topic_focus)`；
     - 句首无宿主话语接续词「だから」（及 GiNZA 标注为 `CCONJ + cc + fixed` 的独立接续词）不再进入孤立的 `functional` 活用链（有宿主的「そうだから」「そうなんだから」保持原有判断接续）。
   - [crates/readux-nlp/src/phrase/identity.rs](../../crates/readux-nlp/src/phrase/identity.rs)：实现五步仲裁流程（符号与空白前置固定 → L4 已确认项优先 → GiNZA `fixed`/`cc` 与补充词表 → 双层 `pos_`/`tag_`、ENE 实体与同形助词交叉校验 → 歧义保留 `Candidate`）。
   - [crates/readux-nlp/src/phrase/word_formation.rs](../../crates/readux-nlp/src/phrase/word_formation.rs)：独立于本地词典整词收录状态推导 `PrefixedWord`、`SuffixedWord` 与 `CompoundNominal`，综合消费 `BasicPhrase`、`CONT`/`SEM_HEAD`、B/A 级 `sub_tokens`、`compound` 边与 ENE `Entity`，确保整体词类不输出 `接頭辞` 或 `接尾辞`，并保留 B/A 级子词字符范围 `sub_token_levels`。
   - [crates/readux-nlp/src/formation.rs](../../crates/readux-nlp/src/formation.rs)：新增 `attach_words_with_formations`，同步 L7 构词结果与推导出的整体词类 `output_pos`。

3. **L7.2（规范化语法文节构建）**：
   - [crates/readux-nlp/src/phrase/bunsetsu.rs](../../crates/readux-nlp/src/phrase/bunsetsu.rs)：从零构建 `NormalizedBunsetsu`，执行三项确定性边界修正（句中标点切分与回指 `dep` 失效、含动词 `compound` 审查与形式名词主辞拆分、跨文节复合助词/接续合并），显式分离主辞短语（`head_morpheme_indices`/`head_morpheme_range`/`head_identity`）与附属成分（`BunsetsuAttachments`），确定谓语标记 `is_predicate` 与文节级依存边；无 GiNZA 时提供确定性本地回退构造。
   - [crates/readux-nlp/src/bunsetsu.rs](../../crates/readux-nlp/src/bunsetsu.rs)：新增 `from_phrase_artifact`，在主装配路径中用 L7.2 规范化语法文节替代旧静态跨度转发（仅 `syntax_import` 跨度导入保留旧接口兼容）。

4. **L7.3（嵌套范围树、逻辑句重整与句法小句构建）**：
   - [crates/readux-nlp/src/phrase/clause.rs](../../crates/readux-nlp/src/phrase/clause.rs)：构建 `QuoteScope`（成对引号、书名号、括号与成对破折号插入段）、重整 `LogicalSentence`（切断相邻对话 `」「` 跨界依存，合并被引号/括号内句号或破折号切碎的外层句）、以具备谓语身份的语法文节为中心构建 `SyntacticClause`（过滤无谓语逗号体言短语、划分五类 `ClauseKind`、维护父子关系、通过 `text_ranges: Vec<[usize; 2]>` 原生保留多段非连续区间）。
   - [crates/readux-nlp/src/clause.rs](../../crates/readux-nlp/src/clause.rs)：新增 `from_phrase_artifact`，在主装配路径中由 L7.3 驱动 `UnifiedDocument.clause`。

5. **L7.4（词组范围闭合、基础修饰、并列归组、口语倒装阻断与基础格关系）**：
   - [crates/readux-nlp/src/phrase/structure.rs](../../crates/readux-nlp/src/phrase/structure.rs)：
     - 解析八类基础修饰关系（`NoAttributive`、`AdnominalClause`、`CopulaAttributive`、`AppositiveToiu`、`Determiner`、`AdverbialDirect`、`AdjectivalContinuative`、`ClausalAdverbial`）；
     - 闭合七类词组（`CompoundNominal`、`NominalPhrase`、`NominalizedPhrase`、`CoordinationPhrase`、`AdverbialPhrase`、`PredicatePhrase`、`ClausalModifier`）并推导 `overall_identity`；
     - 实现口语倒装与呼语阻断条件（终助词/命令形/独立请求て形 + 顿号 + 体言不闭合为连体修饰词组，右侧体言标记为 `Candidate`）；
     - 构建 `BasicCaseRelation`，绑定完整闭合论元词组范围，执行复合助词 `obj` → `CompoundOblique` 覆写、引用「と」→ `QuoteComplement` 归并以及引号范围约束修正（`repaired_by:quote_scope_check`）。

6. **统一装配、查词目标与前端投影联动**：
   - [crates/readux-nlp/src/model.rs](../../crates/readux-nlp/src/model.rs) 与 [crates/readux-nlp/src/unify.rs](../../crates/readux-nlp/src/unify.rs)：`UnifiedDocument` 增加 `#[serde(default)] pub phrase: PhraseArtifact`，在 `assemble` 中顺序执行 L7.0–L7.4。
   - [crates/readux-core/src/analysis_engine.rs](../../crates/readux-core/src/analysis_engine.rs)：完整单元缓存协议版本升级至 `readux.complete-unit.v6`。
   - [crates/readux-core/src/dictionary/targets.rs](../../crates/readux-core/src/dictionary/targets.rs)：移除无边界「と」通用拼接（消除「とご」误合并，保留副词+「と」如「ちょこんと」）；连续序列枚举增加语法文节边界约束且禁止用首语素 `接頭辞` 覆写整体词性；消费 `phrase.word_formations`（无整词词典条目时仍保留整体范围与推导词类，B/A 级子词进入 `inner_targets`）；消费 `phrase.token_identities` 将独立话语接续词（如「だから」「それでも」）与复合功能表达暴露为可交互目标。
   - [src/types/nlp.ts](../../src/types/nlp.ts) 与 [src/reader/lookupPresentation.ts](../../src/reader/lookupPresentation.ts)：补全 `PhraseArtifact` 前端类型；活用卡片展示判断改为优先消费 `document.phrase` 整体词类，非活用词类与无后续活用变化的构词不生成活用卡片。

---

## 2. 面向 L8 与 L9 的已就绪契约

下游 L8（[case_dependencies.md](case_dependencies.md)）与 L9（[grammar_patterns.md](grammar_patterns.md)）可直接消费 `UnifiedDocument.phrase`（`readux.phrase-artifact.v1`）与 `SourceAlignmentIndex`：

| 消费方 | 可直接使用的 L7 产物 | 后续阶段待补全项 |
| --- | --- | --- |
| **L8 格关系** | `token_identities`（仲裁后的 `ADP` 子类、ENE `entity_label`）、`bunsetsu`（主辞短语与 `BunsetsuAttachments`）、`quote_scopes` / `logical_sentences` / `clauses`、`phrases`（完整体言与并列论元范围）、`case_relations`（已执行复合助词角色覆写、引用「と」归并及引号范围约束） | 在 `crates/readux-nlp/src/case_dep.rs`（`readux.case-artifact.v1`）上补充：同格重复检查（`DuplicateRoleCheck` 含「象は鼻が長い」双主语区分）、跨强接续边界降级（`CrossClauseDowngrade` 输出多谓语 `target_candidates` 与 `Candidate` 状态）、对接 `configs/grammar/particles.json` 的格用法初判与 `sense_id` 缩窄、结构化中文解说生成 |
| **L9 登记语法模式** | `token_identities[*].identity.fixed_group`、`CCONJ(discourse/coordinating)` 及依存目标、`NormalizedBunsetsu` 边界、`QuoteScope` 嵌套范围树、`SyntacticClause` 父子层级、`word_formations` 与 `phrases` 整体词类 | 基于结构化原语实现复合功能表达（`fixed` 优先 + 规则双路径）、含格助词惯用构式（消费 L8 `CaseArtifact`）、以及受 `QuoteScope`/`SyntacticClause` 约束的跨文节呼应模式匹配 |
| **L10 消歧接口** | `AnalysisStatus::Candidate`（已覆盖词性双源分歧与口语倒装/呼语右侧体言）及 `candidate_identities` | 汇总 L7–L9 全部 `Candidate` 条目为统一消歧任务列表 |

---

## 3. 验证结果与基线说明

- `readux-nlp` 单元测试与集成测试：
  - `source_alignment::tests`、`morphology_reconstruction`（15/15）、`morphology_stages_5_6`（7/7）全部通过；
  - `morphology_machine::adverb_acceptance::real_unidic_adverb_connections_and_boundaries` 中「はっきりしている。」用例在修改前已因 `configs/unidic-nlp/morphology.json` 中 `はっきり` 登记 `flags: 10`（`SURU | TO_SURU`）产生既存差异，不属于本次 L7 改动引入。
- `readux-core` 测试：
  - `document_plan::tests`（3/3）、`unidic_flow`（5/5）、`l7_foundation`（全部 L7 专项与真实 GiNZA 端到端测试）全部通过；
  - `p5_lookup` 中 `p01_direction_and_causative_ranges_are_projected`、`dictionary_backed_adverb_and_to_phrases_keep_whole_targets` 等构词/副词/查词目标测试均通过；`p4_language` 中 `tara_and_dara_are_complete_conditional_forms` 与 `p5_lookup` 中 `recognized_forms_supply_their_own_grammar_query_targets` / `sahen_query_object_covers_the_body_conjugation_and_retains_noun_fallback` 涉及旧规则名称与 `normalized_form`（`"たら"` vs `"だら"`、`"て形接续"` vs `"て形"`）的历史断言差异，属于既有配置变动，待 L5 规则显示修订统一收口。
- 前端测试与类型检查：
  - `npx tsc --noEmit` 通过；
  - `node --test src/reader/*.test.mjs` 89/89 通过（含新增的 L7 非活用构词卡片过滤测试）。
- Python GiNZA 适配器实测：
  - 使用 `experiments/ginza311/Scripts/python.exe` 验证 `scripts/nlp_adapters.py` 正常输出 `basic_phrase`、A/B 级 `sub_tokens`（含 `tag`/`inf`/`norm`）、`bunsetu_bi_label`、`reading_form`、`clause_head`，并与 `readux-core` 真实 GiNZA 管线联调通过。
