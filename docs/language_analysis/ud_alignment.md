# GiNZA 与 UD 对齐

更新日期：2026-11-23。本文说明 GiNZA 适配器采集协议、统一来源对齐索引 `SourceAlignmentIndex`、局部结构查询接口以及保留兼容的旧版对齐模块。基础文本坐标见 [L2](lexical_input.md)。

## GiNZA 适配器输入与输出

[providers.rs](../../crates/readux-core/src/providers.rs) 管理 GiNZA 进程配置与调度，[nlp_provider.py](../../scripts/nlp_provider.py) 维护常驻服务，[nlp_adapters.py](../../scripts/nlp_adapters.py) 的 `GinzaAdapter` 生成来源产物。默认模型为 `ja_ginza`，实际模型与词典由运行配置指定。

适配器接收经 `prepare_text` 处理后的共同正文，保存恒等正文映射，输出协议为 `readux.source-analysis.v1`，包含 provider 清单、正文身份、节点列表、有向关系、诊断与耗时：

| 节点或关系 | 适配器采集内容 |
| --- | --- |
| 正式 token（`Token`） | `t<index>`，字符范围、`lemma`、`norm`、通用 POS（`pos_`）、日文四级标签（`tag_`）、`morph`、`reading_form`、`bunsetu_position`、`bunsetu_bi_label`（`B`/`I`）、`clause_head` 及 Sudachi A/B 级 `sub_tokens`（含 `surface`/`lemma`/`reading`/`tag`/`inf`/`norm`） |
| 构词与主辞短语（`Compound` / `BasicPhrase`） | 正式 token 内多子词的 `Compound` 节点；基于 `ginza.bunsetu_phrase_spans(doc)` 的文节自立语主辞短语 `BasicPhrase`（范围、成员与主辞引用） |
| 文节（`Bunsetsu`）与句子（`Sentence`） | `ginza.bunsetu_span` 与 `doc.sents` 的范围、成员、主辞及 `clause_heads` |
| 小句（`Clause`） | `doc.user_data["clauses"]` 的成员、主辞与多段 `text_ranges` |
| 命名实体（`Entity`） | `doc.ents` 的范围、成员与 ENE 细粒度实体标签 |
| 有向依存（`Dependency`） | 各正式 token 指向 `token.head` 的边及 `dep_` 标签，句根指向 `Root` |

协议同时定义 `PredicateArgument`、`Coreference`、`Bridging` 与 `Discourse` 关系类型，当前适配器仅生成 `Dependency`，其余类型作为扩展预留。

## 主辞与依存方向

结构节点的 `head` 指向该结构内部主辞。有向依存边的 `source` 为从属词元，`target` 为其主辞词元（即 `从属项 → 主辞`）；句根的 `target` 为 `Root`。例如助词通过 `case` 边指向所附着名词时，助词为 `source`，名词为 `target`。

## 统一双向对齐索引 `SourceAlignmentIndex`

由于 UniDic（短单位）与 GiNZA（Sudachi C 模式长单位）存在 `1:1`、`1:n`、`n:1` 与 `n:m` 粒度差异，主分析链路通过 [source_alignment.rs](../../crates/readux-nlp/src/source_alignment.rs) 的 `SourceAlignmentIndex::build` 直接读取完整 `SourceArtifact`（保留多段 `text_ranges` 而不经过单段截断投影），建立 UniDic `MorphemeToken` 与 GiNZA 正式词元的双向索引：

- **`AlignedGinzaToken`**：按正文范围相交关联至 `morpheme_indices`，同时记录是否完整覆盖（`exact_morpheme_coverage`），并直接挂载 `pos`、`tag`、`lemma`、`norm`、`reading_form`、`inflection`、`bunsetu_position`、`bunsetu_bi_label`、`clause_head_id`、A/B 级 `SubTokenInfo`、所属文节与 `BasicPhrase` 索引、ENE 实体标签索引、出入边 `DependencyEdge` 以及 `fixed` 群组索引。
- **`AlignedSpanNode`**：统一索引原始文节、`BasicPhrase`、句子与小句，原生保留 `text_ranges: Vec<[usize; 2]>` 多段非连续区间。
- **消费者**：L4 状态机通过 `linguistic_context::Context` 委托查询；L7（L7.1–L7.4）直接读取 `SourceAlignmentIndex` 执行词元身份判定、构词推导、语法文节、句法小句与词组分析。

## 局部结构查询接口与 UD 消费

[linguistic_context.rs](../../crates/readux-nlp/src/linguistic_context.rs) 中的 `Context` 委托 `SourceAlignmentIndex` 为 L4 提供局部结构查询：

| 接口 | 查询语义 |
| --- | --- |
| `tokens(range)` / `evidence(range)` | 返回与字符范围相交的正式 token 及其 `SourceEvidence` |
| `relation(left, right, labels)` | 检查两端范围是否存在指定标签的无向关联 |
| `depends_on(dependent, head, labels)` | 定向检查 `从属范围 → 主辞范围` 依存及标签集合 |
| `same_word` / `same_bunsetsu` | 检查单一正式 token 或单一来源文节是否完整包含左右范围 |
| `auxiliary` / `functional_position` | 检查相交 token 的通用 POS 是否为 `AUX`，或文节位置是否为 `SYN_HEAD`/`FUNC` |
| `tag` / `inflection` | 精确匹配同范围正式 token 的日文 `tag_` 或 `Inflection` |
| `verb_core` / `core_members` | 按动词 `tag_`、词元前缀与连续覆盖条件提取复合动词核心成员 |

L4 状态机中，常规连接规则使用 `auxiliary_relation` 检查 `aux`/`cop` 关系，使用 `functional` 综合判定非自立 POS、`AUX`、功能位置或辅助依存，并在 UniDic 缺失活用形时由同范围 GiNZA `Inflection` 补充。对于「読んではいる」等て形插入补助，在存在 GiNZA 来源时，`confirms_inserted_support` 额外要求以下定向依存条件同时成立：

| 从属范围 | 主辞范围 | 允许标签 |
| --- | --- | --- |
| て／で连接器 | 前项词汇核心 | `mark` |
| 补助词 | 同一前项核心 | `advcl`、`aux`、`xcomp` |
| 每个插入成员 | 同一前项核心 | `case`、`mark` |

不存在 GiNZA 来源时（如基础 `Analyze` 调用），`bridge_support_for_position` 按词法与位置规则继续处理。

## 冲突与异常边界处理

`unify_with_sources` 在装配前校验来源协议与文本身份，格式或坐标越界输入返回错误。对于合法来源内部的跨度差异、覆盖不完整或结构竞争，流水线不中断分析：

- 状态机检测到辅助依存与本地连接条件冲突时，记录 `source_connection_conflict` 诊断并将对应链标为 `candidate`；路径零命中或多命中按规则优先级选取默认路径并保留诊断。
- 局部规则与双层信号无法唯一收束词元身份时，L7.1 按优先级输出主选结果，同时保留备选列表至后续流程处理。

## Deprecated 模块与兼容协议

以下模块已由 `SourceAlignmentIndex` 替代，在主分析链路中不再作为结构或语法分析数据源，仅保留用于调试视图与历史兼容：

- **[alignment.rs](../../crates/readux-nlp/src/alignment.rs)、[alignment_group.rs](../../crates/readux-nlp/src/alignment_group.rs) 与 [structure_graph.rs](../../crates/readux-nlp/src/structure_graph.rs)（deprecated）**：仅保留生成 `provider_token_alignments` 与 `structure_graph`，供调试面板（`ProviderPanel.vue`）展示以及兼容旧版单段跨度模式。
- **[syntax.rs](../../crates/readux-nlp/src/syntax.rs) `readux.syntax-artifact.v2` 与 `SourceArtifact::syntax()`（deprecated/compat）**：仅用于独立 `syntax_import` 跨度导入路径（`SourceArtifact::from_syntax`）；因该投影会扁平化截断多段非连续区间，主分析链路直接读取完整 `SourceArtifact`。
