# L7 阶段交接

更新日期：2026-11-23。本文记录语言分析 L7（L7.0–L7.4 及查词与前端联动）的核心能力交付、面向 L8/L9/L10 的接口契约及回归验证状态。详细设计与数据结构见 [L7 实现说明](phrases.md)。

## 1. 交付能力与关键改进

1. **L7.0 来源对齐索引与边界标注**：
   - [nlp_adapters.py](../../scripts/nlp_adapters.py) 补采 `BasicPhrase`、Sudachi A/B 级 `sub_tokens`（`tag`/`inf`/`norm`）、`bunsetu_bi_label`、`reading_form` 与 `clause_head`。
   - [document_plan.rs](../../crates/readux-core/src/document_plan.rs) 为分析单元增加 `boundary_diagnostics`，上下文窗口优先对齐外层完整句界。
   - [source_alignment.rs](../../crates/readux-nlp/src/source_alignment.rs) 实现 `SourceAlignmentIndex`，直接消费完整 `SourceArtifact` 建立双向索引与全量结构查询，替代原有扁平化消费方式；[linguistic_context.rs](../../crates/readux-nlp/src/linguistic_context.rs) 底层委托至该索引。
2. **L7.1 词元身份判定、构词推导与 L4 协同**：
   - [identity.rs](../../crates/readux-nlp/src/phrase/identity.rs) 实现五步多源优先级判定，结合 `fixed`/`cc` 聚合与双层 `pos_`/`tag_` 校验，识别独立话语接续词（`だから`、`だけど`、`だが`、`なのに`、`なので`、`それでも` 等）及口语「って」的同位/引用/接续子类。
   - [word_formation.rs](../../crates/readux-nlp/src/phrase/word_formation.rs) 与 [formation.rs](../../crates/readux-nlp/src/formation.rs) 独立于词典整词收录状态推导 `PrefixedWord`、`SuffixedWord` 与 `CompoundNominal` 整体词类，保留 B/A 级子词查词边界。
   - [morphology_machine.rs](../../crates/readux-nlp/src/morphology_machine.rs) 协同完成：`接尾辞-形状詞的` 映射为 `形状詞`；`nominal_suffix` 中「は」「も」仅在后接合法链内续接时纳入插入；句首无宿主话语接续词不再生成孤立功能活用链；新增 `recover_colloquial_particles` 还原口语「って」；形态规则库（当前编译为 157 个 operator、95 组规则、474 条路径）补充连用形接 `させる`、形容词/动词＋`じゃ＋ない` 及缩约 `contracted_te_iku`。
3. **L7.2–L7.4 语法文节、句法小句、词组与基础格关系**：
   - [phrase/bunsetsu.rs](../../crates/readux-nlp/src/phrase/bunsetsu.rs) 与 [bunsetsu.rs](../../crates/readux-nlp/src/bunsetsu.rs) 实现主辞短语与附属成分分离的 `NormalizedBunsetsu`，执行标点切分、含动词 `compound` 拆分与跨文节复合助词合并。
   - [phrase/clause.rs](../../crates/readux-nlp/src/phrase/clause.rs) 与 [clause.rs](../../crates/readux-nlp/src/clause.rs) 构建 `QuoteScope` 嵌套范围树与 `LogicalSentence` 重整（断开相邻对话 `」「`、恢复被引号/括号/破折号切分的外层句），产出保留多段区间的谓语中心 `SyntacticClause`。
   - [structure.rs](../../crates/readux-nlp/src/phrase/structure.rs) 实现八类修饰关系、七类词组闭合、口语倒装/呼语例外处理，以及包含复合助词角色覆写、引用「と」归并与引号范围约束的基础格关系 `BasicCaseRelation`。
4. **下游查词与前端投影联动**：
   - [analysis_engine.rs](../../crates/readux-core/src/analysis_engine.rs) 完整单元缓存版本为 `readux.complete-unit.v6`，[unify.rs](../../crates/readux-nlp/src/unify.rs) 装配写入 `UnifiedDocument.phrase`。
   - [targets.rs](../../crates/readux-core/src/dictionary/targets.rs) 移除无边界「と」通用拼接，为连续序列增加文节边界约束，暴露词级构词整体与 B/A 级子词目标、独立话语接续词及无词汇父链的孤立功能链（`orphan_functional_chain`）。
   - [lookupPresentation.ts](../../src/reader/lookupPresentation.ts) 接入 `document.phrase` 整体词类过滤非活用构词的异常活用卡片。

## 2. 面向 L8–L10 的输出契约

下游模块直接消费 `UnifiedDocument.phrase`（`readux.phrase-artifact.v1`）与 `SourceAlignmentIndex`：

| 下游模块 | 已就绪的 L7 输入 | 下游待补充能力 |
| --- | --- | --- |
| **[L8 格关系](case_dependencies.md)** | `token_identities`（`ADP` 子类、ENE 实体标签）、`bunsetsu`、`quote_scopes`/`logical_sentences`/`clauses`、`phrases` 与基础 `case_relations` | 同格重复检查（区分主题「は」＋主语「が」双主语）、跨从句优先级与降级候选、`configs/grammar/particles.json` 格义项缩窄及中文解说生成 |
| **[L9 登记语法模式](grammar_patterns.md)** | `fixed_group`、`CCONJ(discourse/coordinating)`、`NormalizedBunsetsu` 边界、`QuoteScope` 与 `SyntacticClause` 层级、`word_formations`/`phrases` 整体词类 | 复合功能表达（`fixed` 优先＋规则双路径）、含格助词惯用搭配及受范围树约束的非连续呼应匹配 |
| **[L10 上下文消歧](matching_usage.md)** | `AnalysisStatus::Candidate` 及 `candidate_identities`（覆盖双源词性分歧与口语倒装右侧体言） | 汇总 L7–L9 多义或结构竞争项，在置信度达标时覆盖默认主选结果 |

## 3. 验证状态

L7 交付已完成对应功能验证：
- Rust 语言分析与核心服务测试集：`cargo test -p readux-nlp`（含 `morphology_reconstruction`、`morphology_stages_5_6` 与 `source_alignment` 单测）及 `cargo test -p readux-core`（含核心库单测、`p4_samples` 与 `l7_foundation` 真实 GiNZA + UniDic 端到端测试）通过；
- 配置、前端测试与构建：`npm run morphology:build`、`npm run morphology:check`、`npm run test:ui`、`npm run build` 及 Python GiNZA 适配器联调通过；
- 静态指南资源已使用新版 `readux-nlp.exe` 重新生成并纳入验证（非标点语素全部具备可交互胶囊入口）；静态书籍快照待 CI 工作流触发同步。
