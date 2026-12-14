# L7 问题与目标基线（已归档）

> **状态：已归档（Archived Baseline，2026-11-23）**。本文登记的 `I1`–`I8` 问题与 `G1`–`G8` 目标已在 L7.0–L7.4 中全部实施。现行架构、规则与数据结构请直接阅读 [L7 实现说明](phrases.md)，交付接口与验证命令见 [L7 阶段交接](l7_handoff.md)，语料样本统计见 [GiNZA 观测记录](ginza_dependency_audit_2026-11-21.md)。

## 问题类别与目标对应总表

| 编号 | 原有问题定位 | 对应实现目标 | 现行落地位置 |
| --- | --- | --- | --- |
| `I1` → `G1` | GiNZA 适配器缺少 `BasicPhrase`、`bunsetu_bi_label`、`reading_form`、`clause_head` 与子词 `tag`/`inf`/`norm`；旧对齐模块（`alignment.rs`、`structure_graph.rs`）未被主分析链路消费 | 补全适配器字段；在 `DocumentPlan` 标注窗口外层句界；建立双向来源对齐索引 `SourceAlignmentIndex` 供 L4 与 L7–L9 共同查询 | [nlp_adapters.py](../../scripts/nlp_adapters.py)、[document_plan.rs](../../crates/readux-core/src/document_plan.rs)、[source_alignment.rs](../../crates/readux-nlp/src/source_alignment.rs) |
| `I2` → `G2` | 词元语法身份单一依赖 UniDic 静态四级词性，未结合 GiNZA `pos_`/`tag_`、ENE 实体与 L4 状态进行上下文区分 | 定义对齐 UD 的 `UdPos` 与功能子类 `GrammaticalIdentity`，建立符号前置、L4 优先、`fixed`/`cc` 聚合与双层校验五步判定流水线 | [phrase/identity.rs](../../crates/readux-nlp/src/phrase/identity.rs) |
| `I3` → `G3` | 名词后提示助词 `は`/`も` 被纳入 L4 插入成分；句首话语接续词（`だから`、`それでも` 等）缺乏整体身份与交互胶囊；无边界 `と` 拼接导致跨词误合并 | 收紧 `InsertionExecutor` 作用条件；聚合独立话语接续词为 `CCONJ(discourse)`；移除无边界 `と` 通用拼接，在 `targets.rs` 暴露功能词与孤立功能链交互目标 | [morphology_machine.rs](../../crates/readux-nlp/src/morphology_machine.rs)、[targets.rs](../../crates/readux-core/src/dictionary/targets.rs) |
| `I4` → `G4` | 接头辞、接尾辞与未收录整词的复合名词直接继承首/末语素静态词性（输出 `接頭辞`/`接尾辞`），并与词典整词收录耦合 | 独立于词典收录状态推导 `PrefixedWord`、`SuffixedWord` 与 `CompoundNominal` 整体词类，保留 Sudachi B/A 级子词查词边界，同步修复 `接尾辞-形状詞的` 活用连接 | [phrase/word_formation.rs](../../crates/readux-nlp/src/phrase/word_formation.rs)、[formation.rs](../../crates/readux-nlp/src/formation.rs) |
| `I5` → `G5` | 此前仅存在面向旧胶囊展示与表面标点断句的 `bunsetsu.rs`/`clause.rs` 映射，缺少语法文节与句法小句结构 | 构建分离主辞与附属成分的 `NormalizedBunsetsu`（三项边界修正），构建基于 `QuoteScope` 范围树与 `LogicalSentence` 重整的谓语中心 `SyntacticClause`（保留多段 `text_ranges`） | [phrase/bunsetsu.rs](../../crates/readux-nlp/src/phrase/bunsetsu.rs)、[phrase/clause.rs](../../crates/readux-nlp/src/phrase/clause.rs) |
| `I6` → `G6` | GiNZA 修饰边与并列边未消费；词组缺乏闭合范围与整体词类；口语倒装与呼语易被误闭合为连体修饰 | 解析八类修饰关系、闭合七类 `PhraseUnit` 并推导整体身份；加入终助词/命令形/独立请求て形＋顿号＋体言的倒装例外条件 | [phrase/structure.rs](../../crates/readux-nlp/src/phrase/structure.rs) |
| `I7` → `G7` | 词典查词目标、构词范围、语法文节、活用展示与正文胶囊职责耦合 | 明确各层职责边界：语法文节与胶囊范围分离，词典收录不决定整体词类，`lookupPresentation.ts` 消费 `document.phrase` 整体词类过滤异常活用卡片 | [targets.rs](../../crates/readux-core/src/dictionary/targets.rs)、[lookupPresentation.ts](../../src/reader/lookupPresentation.ts) |
| `I8` → `G8` | 下游 L8–L11 缺乏词组整体范围、格标记分类、范围树与候选降级结构 | 交付稳定协议 `readux.phrase-artifact.v1`（含基础格关系 `BasicCaseRelation`）及 `Observed`/`Candidate` 统一状态输出 | [phrase/mod.rs](../../crates/readux-nlp/src/phrase/mod.rs) |

## 三方数据源职责边界（现行原则）

| 来源模块 | 承担职责 | 边界限制 |
| --- | --- | --- |
| **UniDic（CWJ/CSJ）** | 形态素切分、四级 POS、`cType`/`cForm`、词元、读法与音变，单语素查词基础 | 不单独决定句中同形助词子类、复合表达群组与句法结构 |
| **L4 活用状态机** | 用言屈折、助动词连续接续、判断词尾、补助递归父子链、文言活用与链内焦点插入 | 不吸收名词后常规提示助词，不为独立话语接续词或非活用接头辞建立活用链 |
| **GiNZA（UD + Sudachi + ENE）** | 长单位词界与 A/B 级子词、`BasicPhrase` 与位置角色、句法级词类与有向依存、ENE 命名实体 | 符号类别、偶发单字段 `pos_` 偏差、破碎句界与口语倒装边由 L7 规则按优先级修正或过滤 |
