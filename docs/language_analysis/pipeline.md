# 分析流程与模块协作

更新日期：2026-11-23。本文说明语言分析 pipeline 的调用入口、阶段顺序、数据协议与对象边界。概念总览见[语言分析总览](README.md)。

## 本机分析入口

[AnalysisService](../../crates/readux-core/src/analysis.rs) 分派请求，[AnalysisEngine](../../crates/readux-core/src/analysis_engine.rs) 管理词法 provider、外部结构 provider、缓存与词典查询。调用入口决定执行的阶段范围：

| 入口 | 输入与实际执行 | 主要产物 |
| --- | --- | --- |
| `Analyze`；CLI `inspect`、`repl` | 准备正文、路由语域、UniDic 分词并执行统一装配（可附带外部结构或规则覆盖） | 基础 `UnifiedDocument` |
| `Enrich` | 对已有文档调用 GiNZA，复用原 UniDic 结果重新装配，保留允许继续使用的覆盖数据 | 更新后的文档及 provider 诊断 |
| 文档会话完整单元 | `analyze_complete` 查询缓存，未命中时顺序执行 UniDic、GiNZA、统一装配与词典目标构建 | 文档、查询目标组及阶段状态 |
| 静态书籍与指南 | 制作脚本调用本机服务生成分析与查询资源，浏览器按单元范围读取 | 静态发布或课节快照 |

基础 `Analyze` 可在无 GiNZA 来源时独立生成词法、活用与基础结构结果；`analyze_complete` 要求外部来源进程正常响应，进程通信异常或输入坐标不匹配时返回单元错误。对于来源内部的多义或结构分歧，流水线按优先级输出主选结果并保留候选与诊断，不中断分析过程。

## 数据依赖流

```mermaid
flowchart TD
    Input[输入文本与作者注音] --> Prepare[正文准备与原文映射]
    Prepare --> Route[语域路由]
    Route --> UniDic[UniDic / Vibrato]
    Prepare --> GiNZA[GiNZA 正式词元与结构]
    UniDic --> Unified[共同正文与统一词元]
    GiNZA --> Align[L7.0 来源对齐索引 SourceAlignmentIndex]
    Unified --> Align
    Align --> Morph[L4 活用状态机]
    Align --> Phrase[L7.1–L7.4 身份、构词、文节、小句与词组]
    Morph --> Phrase
    Morph --> Candidates[词典候选与查询目标]
    Phrase --> Candidates
    Morph --> View[L11 活用与结构投影]
    Candidates --> View
    Entries[L6 内置词条与概念解说] --> View
    View --> Reader[正文胶囊、侧栏、抽屉及关系图]
```

## 统一装配顺序

[unify_with_sources](../../crates/readux-nlp/src/unify.rs) 在核对来源正文身份与坐标范围后调用 `assemble` 执行统一装配；`unify_with_external` 用于兼容连续跨度导入（`syntax_import`）。`assemble` 内部的执行顺序如下：

| 顺序 | 阶段与入口 | 产出与下游用途 |
| --- | --- | --- |
| 1 | 校验 UniDic token 与正文 | 核对字符范围、表面串与顺序；记录 token 间的 `gaps` |
| 2 | 建立 `MorphemeToken` | 生成 `m<index>`、四级 POS、词元、假名及 `QueryForm`（含可能动词优先词元） |
| 3 | 校验作者 ruby | 计算作者注音与观测读法的对应状态及修正范围 |
| 4 | 建立 L7.0 来源对齐索引 | 通过 `SourceAlignmentIndex::build` 消费完整 `SourceArtifact`，构建双向形态素、子词、主辞短语、实体与依存索引 |
| 5 | 兼容结构图选择（deprecated） | 保留旧 `structure_graph` 与 `provider_token_alignments`，供调试面板及 `syntax_import` 兼容路径使用 |
| 6 | L4 活用分析 | `collect_with_external` 生成原子链并执行状态机（消费局部结构上下文）、谓语关联、接续路径与 occurrence |
| 7 | L7 句法基础分析 | `phrase::analyze` 顺序执行 L7.1 词元身份判定与接辞构词、L7.2 语法文节、L7.3 范围树与句法小句、L7.4 词组闭合、修饰并列及基础格关系，输出 `UnifiedDocument.phrase` |
| 8 | 构词与结构协议同步 | `collect_formations_with_sources` 收集构词节点，`attach_words_with_formations` 同步 L7 接辞与复合构词的整体词类 |
| 9 | 文节与小句协议输出 | 常规路径由 `bunsetsu::from_phrase_artifact` 与 `clause::from_phrase_artifact` 写入 L7 结果；`syntax_import` 模式保留兼容映射 |
| 10 | 词典候选与基础功能候选 | `collect_dictionary_candidates`、`add_morphology_candidates` 与 `grammar::collect_functional_candidates` |
| 11 | 基础投影与默认字段 | 建立空 `expression`、`projection::from_layers` 与默认 `application` |

统一文档协议为 `readux.unified-document.v10`（含 `phrase: PhraseArtifact`，协议 `readux.phrase-artifact.v1`），完整单元缓存协议为 `readux.complete-unit.v6`。`Analyze` 与 `Enrich` 支持在装配后按请求合并覆盖数据，该合并过程不自动重建 `projection`。

## 各层对象的职责划分

- `SourceAnalysis.tokens` 与 `morphemes`（L2）：保存 UniDic 29 列原始字段、成本及正文出现坐标。
- `external_sources` 与 `SourceAlignmentIndex`（L3 / L7.0）：保存 GiNZA 完整节点、有向依存、ENE 实体、A/B 级子词及双向索引。
- `morphology`（L4）：保存用言活用链、助动词连续接续、判断结构、补助父子链、文言活用、链内插入与 `MorphologyOccurrence`。
- `phrase`（L7）：保存词元句中语法身份 `token_identities`、词级构词 `word_formations`、嵌套范围 `quote_scopes`、逻辑句 `logical_sentences`、规范化文节 `bunsetsu`、句法小句 `clauses`、闭合词组 `phrases`、修饰关系 `modifications` 与基础格关系 `case_relations`。
- `dictionary/targets.rs`（[targets.rs](../../crates/readux-core/src/dictionary/targets.rs)）：结合词典收录与 `phrase` 构词/身份生成 `LookupTargetGroup`，决定外层目标、内部子词目标、语法目标与排除范围。
- 前端投影（L11）：[lookupPresentation.ts](../../src/reader/lookupPresentation.ts) 与 [morphologyBubble.ts](../../src/reader/morphologyBubble.ts) 消费文档、目标组与 `phrase` 词类，生成正文胶囊、词条内容、接续图与高亮范围。

## 文档单元与坐标

[DocumentPlan](../../crates/readux-core/src/document_plan.rs) 完成全文准备与语域路由后，按 `anchor.char_range` 与 `context_range` 划分单元，并在 `boundary_diagnostics` 中记录上下文边界是否落入未闭合句子或引号内部。

单元内部所有分析对象均使用相对该单元 `context` 起点的 Unicode scalar 半开区间 `[start, end)`；前端会话在展示与持久化时换算为全文坐标。跨单元引用须同时记录单元身份。UTF-8 字节范围与 DOM UTF-16 偏移转换规范见 [L2](lexical_input.md#正文坐标与来源引用)。

## 缓存、静态资源与后续扩展

完整单元缓存同时保存 `document` 与 `lookup`，存储在内存及 `analysis-cache/*.msgpack`，缓存键包含协议版本、文本摘要、语域、活用配置与词典版本。静态书籍与语法指南的制作入口分别为 [generate_static_library.py](../../scripts/generate_static_library.py) 与 [generate_grammar_guide_analysis.py](../../scripts/generate_grammar_guide_analysis.py)。

后续阶段在 L7 `PhraseArtifact` 之上推进：[L8](case_dependencies.md) 处理同格重复检查、跨从句降级与格助词义项映射；[L9](grammar_patterns.md) 处理登记语法模式与跨文节呼应；[L10](matching_usage.md) 提供面向多义候选的上下文消歧与用法选择接口。

## 兼容与 Deprecated 路径

- `language_analysis::apply` 与 `refresh_language`（deprecated）：保留通用规则到应用层的历史实现，当前主分析链路与完整单元均不调用；规则预览仍通过 `language_analysis::preview` 执行。
- `alignment.rs`、`alignment_group.rs`、`structure_graph.rs` 与 `SourceArtifact::syntax()`（deprecated）：仅保留用于调试面板展示及 `syntax_import` 单段跨度兼容导入，主分析链路已迁移至 `SourceAlignmentIndex`。

## 主要代码入口

| 范围 | 代码位置 |
| --- | --- |
| 统一装配 | [unify.rs](../../crates/readux-nlp/src/unify.rs)、[model.rs](../../crates/readux-nlp/src/model.rs) |
| L7.0 来源对齐索引 | [source_alignment.rs](../../crates/readux-nlp/src/source_alignment.rs)、[linguistic_context.rs](../../crates/readux-nlp/src/linguistic_context.rs) |
| L7.1–L7.4 句法基础层 | [phrase/mod.rs](../../crates/readux-nlp/src/phrase/mod.rs)、[identity.rs](../../crates/readux-nlp/src/phrase/identity.rs)、[word_formation.rs](../../crates/readux-nlp/src/phrase/word_formation.rs)、[bunsetsu.rs](../../crates/readux-nlp/src/phrase/bunsetsu.rs)、[clause.rs](../../crates/readux-nlp/src/phrase/clause.rs)、[structure.rs](../../crates/readux-nlp/src/phrase/structure.rs) |
| 构词与词典候选 | [formation.rs](../../crates/readux-nlp/src/formation.rs)、[lexical.rs](../../crates/readux-nlp/src/lexical.rs)、[targets.rs](../../crates/readux-core/src/dictionary/targets.rs) |
| 文节与小句协议适配 | [bunsetsu.rs](../../crates/readux-nlp/src/bunsetsu.rs)、[clause.rs](../../crates/readux-nlp/src/clause.rs) |
| 服务与会话调度 | [analysis_engine.rs](../../crates/readux-core/src/analysis_engine.rs)、[document_session.rs](../../crates/readux-core/src/document_session.rs) |
