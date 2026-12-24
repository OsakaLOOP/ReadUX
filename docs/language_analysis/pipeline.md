# 分析流程与模块协作

更新日期：2026-12-23。本文说明公开引擎仓 `ReadUX` 语言分析 pipeline 的调用入口、阶段顺序、运行期知识包装载、缓存分层与对象边界。概念总览见[语言分析总览](README.md)。

## 本机分析入口

[AnalysisService](../../crates/readux-core/src/analysis.rs) 分派请求，[AnalysisEngine](../../crates/readux-core/src/analysis_engine.rs) 管理词法 provider、外部结构 provider、运行期 `.rkpack`/`.rmpack` 资产包、分段缓存与词典查询。调用入口决定执行的阶段范围：

| 入口 | 输入与实际执行 | 主要产物 |
| --- | --- | --- |
| `Analyze`；CLI `inspect`、`repl`（`readux-cli`） | 准备正文、路由语域、UniDic 分词并执行统一装配（可附带外部结构或规则覆盖） | 基础 `UnifiedDocument` |
| `Enrich` | 对已有文档调用 GiNZA，复用原 UniDic 结果重新装配，保留允许继续使用的覆盖数据 | 更新后的文档及 provider 诊断 |
| 文档会话完整单元 | `analyze_complete` 查询分段缓存，未命中时顺序执行 UniDic、GiNZA、统一装配（L4–L10）与词典目标构建 | 文档、查询目标组及阶段状态 |
| 静态书籍与指南 | 制作脚本调用本机服务生成分析与查询资源，浏览器按单元范围读取 | 静态发布或课节快照 |

基础 `Analyze` 可在无 GiNZA 来源时独立生成词法、活用与基础结构结果；`analyze_complete` 要求外部来源进程正常响应，进程通信异常或输入坐标不匹配时返回单元错误。对于来源内部的多义或结构分歧，流水线按优先级输出主选结果并保留候选与诊断，不中断分析过程。

## 数据依赖流

```mermaid
flowchart TD
    Pack[.rkpack 运行期资产包<br/>l4 / l7_lexicon / l9 / grammar] --> Engine[AnalysisEngine 与热装载状态]
    Model[.rmpack / System 1 模型] --> Disambig
    Input[输入文本与作者注音] --> Prepare[正文准备与原文映射]
    Prepare --> Route[语域路由]
    Route --> UniDic[UniDic / Vibrato]
    Prepare --> GiNZA[GiNZA 正式词元与结构]
    UniDic --> Unified[共同正文与统一词元]
    GiNZA --> Align[L7.0 来源对齐索引 SourceAlignmentIndex]
    Unified --> Align
    Align --> Morph[L4 活用状态机]
    Align --> Phrase[L6.5 掩码 / L7.1–L7.4 句法结构]
    Morph --> Phrase
    Engine --> Morph
    Engine --> Phrase
    Morph --> L9[L9 统一句级语法解释 readux-construction]
    Phrase --> L9
    L9 --> Disambig[L10 联合消歧与回流 readux-system1]
    Morph --> Candidates[词典候选与查询目标]
    Phrase --> Candidates
    L9 --> View[L11 活用与结构投影]
    Morph --> View
    Candidates --> View
    Entries[L6 知识包前端段与内置讲解] --> View
    View --> Reader[正文胶囊、侧栏、抽屉及关系图]
```

## 统一装配顺序

[readux_construction::unify::unify_with_sources](../../crates/readux-construction/src/unify.rs) 负责完整装配（底层基础装配见 [`readux_nlp::unify`](../../crates/readux-nlp/src/unify.rs)）；`build_layer_b1` 与 `run_l9_disambiguation_only` 提供仅重跑 L9+L10 的轻量入口。完整单元 `assemble` 的执行顺序如下：

| 顺序 | 阶段与入口 | 产出与下游用途 |
| --- | --- | --- |
| 1 | 校验 UniDic token 与正文 | 核对字符范围、表面串与顺序；记录 token 间的 `gaps` |
| 2 | 建立 `MorphemeToken` | 生成 `m<index>`、四级 POS、词元、假名及 `QueryForm`（含可能动词优先词元） |
| 3 | 校验作者 ruby | 计算作者注音与观测读法的对应状态及修正范围 |
| 4 | 建立 L7.0 来源对齐索引 | 通过 `SourceAlignmentIndex::build` 消费完整 `SourceArtifact`，构建双向形态素、子词、主辞短语、实体与依存索引 |
| 5 | 兼容结构图选择（deprecated） | 保留旧 `structure_graph` 与 `provider_token_alignments`，供调试面板及 `syntax_import` 兼容路径使用 |
| 6 | L4 活用分析 | `collect_with_external` 生成原子链并执行状态机（消费 `.rkpack` `l4_morphology`、局部结构上下文）、谓语关联、接续路径与 occurrence |
| 7 | L6.5 掩码与 L7 句法基础分析 | `phrase::analyze` 顺序执行 L7.1 词元身份判定、L6.5 `MorphemeShield`、接辞构词、L7.2 语法文节、L7.3 范围树与句法小句、L7.4 词组闭合、修饰并列及基础格关系，输出 `UnifiedDocument.phrase` |
| 8 | 构式与结构协议同步 | `collect_formations_with_sources` 收集构词节点，`attach_words_with_formations` 同步 L7 接辞与复合构词的整体词类 |
| 9 | L9 统一句级解释与 L10 两阶段裁决 | `readux-construction` 执行构式（G1–G7）、关系与叠加栈（R1–R2）、连续活用分组（E1），结合 `readux-system1` 执行 L7 挂靠修复、构式优先裁决、`literal_split` 休眠回流与剩余义项/语态裁决 |
| 10 | 文节与小句协议输出 | 常规路径由 `bunsetsu::from_phrase_artifact` 与 `clause::from_phrase_artifact` 写入 L7 结果；`syntax_import` 模式保留兼容映射 |
| 11 | 词典候选与基础投影 | `collect_dictionary_candidates`、`add_morphology_candidates`、`grammar::collect_functional_candidates`、`projection::from_layers` |

统一文档协议为 `readux.unified-document.v10`（含 `phrase: PhraseArtifact`，协议 `readux.phrase-artifact.v1`，以及 `construction: ConstructionArtifact`，协议 `readux.construction-artifact.v3`），完整单元缓存协议为 `readux.complete-unit.v6`。

## 各层对象的职责划分

- `SourceAnalysis.tokens` 与 `morphemes`（L2）：保存 UniDic 29 列原始字段、成本及正文出现坐标。
- `external_sources` 与 `SourceAlignmentIndex`（L3 / L7.0）：保存 GiNZA 完整节点、有向依存、ENE 实体、A/B 级子词及双向索引。
- `morphology`（L4）：保存用言活用链、助动词连续接续、判断结构、补助父子链、文言活用、链内插入与 `MorphologyOccurrence`。
- `phrase`（L7）：保存词元句中语法身份 `token_identities`、词级构词 `word_formations`、嵌套范围 `quote_scopes`、逻辑句 `logical_sentences`、规范化文节 `bunsetsu`、句法小句 `clauses`、闭合词组 `phrases`、修饰关系 `modifications` 与基础格关系 `case_relations`。
- `construction`（L9）：保存构式实例 `occurrences`、句法关系解释 `relation_explanations`、连续活用整行分组 `morphology_groups` 与统一索引 `grammar_index`。
- `dictionary/targets/`（[targets/mod.rs](../../crates/readux-dictionary/src/dictionary/targets/mod.rs)）：结合词典收录与 `phrase` 构词/身份生成 `LookupTargetGroup`，决定外层目标、内部子词目标、语法目标与排除范围。
- 前端投影（L11）：[knowledgePack.ts](../../src/reader/knowledgePack.ts)、[lookupPresentation.ts](../../src/reader/lookupPresentation.ts)、[morphologyBubble.ts](../../src/reader/morphologyBubble.ts) 与 [unifiedGrammar.ts](../../src/reader/construction/unifiedGrammar.ts) 消费文档、目标组、构式产物与水合展示段，生成正文胶囊、词条内容、接续图与高亮范围。

## 文档单元、坐标与分段缓存

[DocumentPlan](../../crates/readux-import/src/document_plan.rs) 完成全文准备与语域路由后，按 `anchor.char_range` 与 `context_range` 划分单元，并在 `boundary_diagnostics` 中记录上下文边界是否落入未闭合句子或引号内部。单元内部所有分析对象均使用相对该单元 `context` 起点的 Unicode scalar 半开区间 `[start, end)`，转换契约见 [L2](lexical_input.md#正文坐标与来源引用)。

[cache_v2.rs](../../crates/readux-core/src/cache_v2.rs) 与 [knowledge_pack.rs](../../crates/readux-core/src/knowledge_pack.rs) 按 `.rkpack` 分段 SHA-256 实施正交缓存失效：
- **Layer A**：GiNZA/UniDic 冻结来源，永不因更换 `.rkpack` / `.rmpack` 失效；
- **Layer B1（`layer_b1_units`）**：L4 + L7 产物，仅随 `l4_morphology`、`l7_lexicon` 摘要、引擎修订号或 `repair` 开关失效；
- **Layer B2（`linguistic_units`）**：L9 + L10 产物，随 `l9_matcher` 摘要与 System 1 模型摘要/冻结状态失效；
- **前端展示段（`l9_entries`、`grammar_catalog`、`morphology_frontend`、`grammar_frontend`）**：变更实现零分析缓存失效。

更多协议与入口细节见 [L9 架构设计](l9_unified_grammar_design_and_plan.md) 与 [L10 本地 ONNX 协议](system1.md)。

## 兼容与 Deprecated 路径

- `language_analysis::apply` 与 `refresh_language`（deprecated）：保留通用规则到应用层的历史实现，当前主分析链路与完整单元均不调用；规则预览仍通过 `language_analysis::preview` 执行。
- `alignment.rs`、`alignment_group.rs`、`structure_graph.rs` 与 `SourceArtifact::syntax()`（deprecated）：仅保留用于调试面板展示及 `syntax_import` 单段跨度兼容导入，主分析链路已迁移至 `SourceAlignmentIndex`。

## 主要代码入口

| 范围 | 代码位置 |
| --- | --- |
| 运行期资产包装载 | [crates/readux-pack/](../../crates/readux-pack/src/lib.rs)、[knowledge_pack.rs](../../crates/readux-core/src/knowledge_pack.rs)、[knowledgePack.ts](../../src/reader/knowledgePack.ts) |
| 统一装配与轻重入口 | [readux-construction/src/unify.rs](../../crates/readux-construction/src/unify.rs)、[readux-nlp/src/unify.rs](../../crates/readux-nlp/src/unify.rs)、[model.rs](../../crates/readux-nlp/src/model.rs) |
| L7.0 来源对齐索引 | [source_alignment.rs](../../crates/readux-nlp/src/source_alignment.rs)、[linguistic_context.rs](../../crates/readux-nlp/src/linguistic_context.rs) |
| L6.5 / L7.1–L7.4 句法基础层 | [phrase/mod.rs](../../crates/readux-nlp/src/phrase/mod.rs)、[shield.rs](../../crates/readux-nlp/src/phrase/shield.rs)、[lexicon.rs](../../crates/readux-nlp/src/lexicon.rs)、[phrase/structure/mod.rs](../../crates/readux-nlp/src/phrase/structure/mod.rs) |
| L9 统一句级语法解释 | [construction/mod.rs](../../crates/readux-construction/src/construction/mod.rs)、[construction_relations/mod.rs](../../crates/readux-construction/src/construction_relations/mod.rs)、[construction_morphology_groups.rs](../../crates/readux-construction/src/construction_morphology_groups.rs) |
| L10 本地消歧与协议 | [crates/readux-system1/](../../crates/readux-system1/src/lib.rs)、[crates/readux-nlp/src/disambiguation/](../../crates/readux-nlp/src/disambiguation/mod.rs)、[readux-construction/src/disambiguation.rs](../../crates/readux-construction/src/disambiguation.rs) |
| 构词与词典候选 | [formation.rs](../../crates/readux-nlp/src/formation.rs)、[lexical.rs](../../crates/readux-nlp/src/lexical.rs)、[targets/mod.rs](../../crates/readux-dictionary/src/dictionary/targets/mod.rs) |
| 服务、计划与会话调度 | [analysis_engine.rs](../../crates/readux-core/src/analysis_engine.rs)、[cache_v2.rs](../../crates/readux-core/src/cache_v2.rs)、[document_session.rs](../../crates/readux-core/src/document_session.rs)、[document_plan.rs](../../crates/readux-import/src/document_plan.rs) |
