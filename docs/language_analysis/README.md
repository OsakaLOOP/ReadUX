# 语言分析总览

更新日期：2026-12-05。本文、L1–L7 及 L11 当前投影根据代码和资源整理，范围见[文档更新总计划](../documentation_update_plan.md)。

## 阅读入口

语言分析将正文转换为带词法身份、范围、接续状态、句法结构与来源证据的对象，再与词典及解说结合，形成阅读界面中的查询和关系图。当前已完成 L1–L7（含 L7.0 来源对齐重建、L7.1 词元身份与接辞构词、L7.2 语法文节、L7.3 句法小句、L7.4 词组范围、基础修饰、并列与基础格关系）。

| 编号 | 文档 | 主要问题 |
| --- | --- | --- |
| L0 | 本文 | 各种身份和对象怎样协作，现有能力与后续模块怎样划分 |
| L1 | [分析流程与模块协作](pipeline.md) | 本机分析、来源整合、查询及静态快照的实际调用 |
| L2 | [正文、分词与基础身份](lexical_input.md) | 正文坐标、UniDic 字段、语域、旧字与作者注音 |
| L3 | [GiNZA 与 UD 对齐](ud_alignment.md) | GiNZA 适配器采集字段、统一来源对齐索引 `SourceAlignmentIndex` 及局部查询接口 |
| L4 | [活用状态机](morphology.md) | 主体、状态、执行器、父子链、具体路径和 occurrence |
| L5 | [活用规则与配置维护](morphology_configuration.md) | 字段编排、限定集合、执行器生效范围及编译约束；配套[规则分类](morphology_rule_categories.md)与[显示规范](morphology_display_conventions.md) |
| L6 | [词条、用法与解说资源](entries.md) | operator 到 concept、内置词条、解说及例句的读取 |
| L7 | [词组范围、修饰与并列](phrases.md) | L7.0–L7.4 已实现架构、数据结构、规则与下游联动；配套[问题与目标基线（已归档）](l7_issues_and_goals.md)、[L7 阶段交接](l7_handoff.md)及[L7 观察台与正式接入计划](../l7_ui_inspector_and_integration.md) |
| L11 | [分析结果、解说与界面投影](presentation.md) | 正文范围、词汇目标、活用详情、句中组成、规则树及高亮的对应 |

初次阅读依次查看 L0、L1，再按词法输入、来源对齐、状态机、配置和词条的顺序深入。修改规则时从 L5 定位源文件，并同时核对 L4 的执行语义和 L6 的内容依赖。

结果到界面的现用映射见 [L11](presentation.md)，视图布局见 [M3](../explanation_layout.md)，D3 绘制见 [M4](../analysis_graphs.md)。[显示规范](morphology_display_conventions.md) 中的名称、用途及七组前接树修订属于后续实施目标；L11 和 M4 同时记录当前消费关系。

## 界面呈现与分析对象的对应

阅读界面的不同布局视图对应同一分析链路的不同字段与结构对象：

| 正文及界面 | 分析与查询的对应关系 |
| --- | --- |
| 「女の子でした」的右侧栏 | 「女の子」进入词汇查询；「でし＋た」形成 `copula_past`，显示断定过去、局部变化和接续树 |
| 「諦めてくれ」的侧栏 | 「諦め」对应「諦める」的词汇与连用形；句中图继续展示「て」及「くれる→くれ」的补助接续 |
| 「諦め」的窄屏抽屉 | 使用同一词典查询与说明内容，布局切换改变容器、尺寸和滚动方式 |
| 「済んだ」附近的浮动面板 | 词汇查询「済む」与过去说明并列组织，图中显示「済む→済ん」及「た→だ」的实际词形 |

词典中的中文义项、活用词条的功能摘要、句中接续图和可用接续规则树各有来源。正文中选择一个位置后，界面根据查询目标和活用命中取得相关内容；同一词法单位可以关联词汇查询及多个活用步骤。

## 身份、状态与规则

| 名称 | 含义 | 当前例子 |
| --- | --- | --- |
| 底层词性 | 来源 token 的词法分类，UniDic 保留四级 POS | `助動詞`、`名詞／普通名詞` |
| 词元身份 | 来源词元及其读法、ID，另保存本句出现形式 | `lemma`、`lForm`、`lemma_id` |
| 实体类别 | 状态机对语言对象的分类 | 动词循环类、插入语类等六类 |
| 词汇／功能角色 | 活用链在当前组合中的所有权 | 词汇「読む」与功能补助「いる」 |
| 活用状态 | 当前类别、连接形、精确活用型及原始活用形 | 动词连用形、形容词连用形 |
| operator 种类 | 已登记的语言操作 | `past`、`te_kureru`、`copula_past` |
| operator 实例 | 本次分析中一步操作及其实际范围、状态和证据 | 某处「た」的过去操作 |
| 接续路径 | 在规则组内确认的具体前接条件 | 五段动词的撥音便连用接续 |
| concept | 规则关联的知识及解说身份 | `morphology.tense.past` |
| occurrence | 正文中可解释的一次出现 | 带连接器及成员的补助构式命中 |
| 查询目标 | 词典服务或前端可选择的对象 | 整体词、内部词、活用或助词范围 |

原始 POS、状态机类别和显示名称分别保存。例如名词接判断词尾后形成名词谓语，接续许可可使用判断实体身份；原始名词身份继续用于词典和图示。六类实体、九种执行器分派值及六种接续结构分类分别服务语言分类、状态执行和路径组织，详见 L4、L5。

## 当前能力及实现边界

UniDic/Vibrato 提供形态素切分及活用字段，GiNZA 提供正式词元、Sudachi B/A 级子词、文节主辞短语（`BasicPhrase`）、UD 依存、文节、句子、小句与 ENE 命名实体。两者在准备后的正文坐标中经 [source_alignment.rs](../../crates/readux-nlp/src/source_alignment.rs) 建立双向对齐索引。活用状态机消费词法和局部结构证据，输出链、步骤、路径和 occurrence。

L7 模块（[phrase/mod.rs](../../crates/readux-nlp/src/phrase/mod.rs) 及子模块）已完成词元基础语法身份判定、接辞与复合构词整体词类推导、规范化语法文节构建、嵌套范围树与逻辑句重整、句法小句构建、八类修饰关系分类、七类词组闭合及基础格依存关系输出，并驱动 `formation.rs`、`bunsetsu.rs`、`clause.rs`、`dictionary/targets.rs` 及前端投影。

普通统一分析中的 `grammar` 保存基础功能语素候选，`expression` 初始为空，`application` 使用默认空对象。通用 grammar 规则应用保留独立实现，规则预览有调用入口。活用识别及其词条说明已进入阅读路径。原 grammar 整体流程和语法库界面设计的状态见 [L6](entries.md#现有查询服务与过时设计)。

## 后续语言分析

| 计划模块 | 当前状态与方向 | 配套基线与可用基础 |
| --- | --- | --- |
| [L7 词组范围、修饰与并列](phrases.md) | **已完成实施**：L7.0 来源对齐重建、L7.1 词元身份判定与接辞构词、L7.2 语法文节、L7.3 范围树与句法小句、L7.4 词组闭合、修饰并列、口语倒装例外处理与基础格关系，及查词与前端联动 | [问题与目标基线](l7_issues_and_goals.md)、[L7 阶段交接](l7_handoff.md)、[GiNZA 观测记录](ginza_dependency_audit_2026-11-21.md) |
| [L8 格关系与句中成分](case_dependencies.md) | **职责已并入 L9（2026-12-06 定位调整）**：格助词语义细分、助词叠加栈与 UD 关系细化不再作为独立 L8 层实现，统一并入 [L9 统一句级语法解释架构与计划](l9_unified_grammar_design_and_plan.md) | 原 L8 设计草案保留参考 |
| [L9 统一句级语法解释](l9_unified_grammar_design_and_plan.md) | **v2.0 架构与 M1–M6 核心实现已完成**：协议升级至 `readux.construction-artifact.v3`（257 条 G1–G7 构式规则、42 条 R1–R2 句法关系与格助词/叠加栈规则、35 条 E1 连续活用分组规则、335 条词条与 69 条回归用例），包含 Rust 关系与连续活用子引擎、双态右侧 `ReaderGrammarPanel.vue`、接续图同行分组融合、正文叠加层短标签选择性精化与无行距简化装饰；语料覆盖率基线见 [2026-12-06 审计报告](l9_corpus_audit_2026-12-06.md) | [construction.rs](../../crates/readux-nlp/src/construction.rs)、[construction_relations.rs](../../crates/readux-nlp/src/construction_relations.rs)、[construction_morphology_groups.rs](../../crates/readux-nlp/src/construction_morphology_groups.rs)、[schema_registry.json](../../configs/unidic-nlp/constructions/source/schema_registry.json) 与 [l9_construction_regression.rs](../../crates/readux-core/tests/l9_construction_regression.rs) |
| [L10 上下文消歧与用法选择](matching_usage.md) | 规划中：统一三个模块的同形、多用法和组合消歧接口 | L7–L9 统一的 `AnalysisStatus::Candidate` 输出与主选/候选列表 |

L7 已完成交付并形成 [L7 阶段交接](l7_handoff.md)，作为 L8–L9 的前置实现基础。L11 已同步接入 L7 整体词类以过滤非活用构词的异常活用卡片，并保留后续结果的显示要求。文档编号 L0–L11 表示本目录的模块划分，不对应源码中的历史阶段命名（如 `P4`）。

## 代码与维护顺序

分析装配入口为 [unify.rs](../../crates/readux-nlp/src/unify.rs)，统一协议为 [model.rs](../../crates/readux-nlp/src/model.rs)。本机调度在 [analysis_engine.rs](../../crates/readux-core/src/analysis_engine.rs)，前端对应类型在 [nlp.ts](../../src/types/nlp.ts)。字段变更需同时核对本机产物、查询服务、静态制作及前端消费。

规则维护顺序为真实输入与来源字段核实、规则与状态设计、词条及解说维护、配置编译、相关分析快照更新、最终针对性验证。纯文档整理集中检查内容依据、路径和引用。

L0–L6说明结构与主要契约。规则细节进一步整理为[分类与编写指南](morphology_rule_categories.md)及[显示规范与修订设计](morphology_display_conventions.md)，覆盖学校语法与功能细类、同形区别、内部字段和样例、名称讲解及前接树编排。后续实施项见 [L5](morphology_configuration.md#规则细节交接)。
