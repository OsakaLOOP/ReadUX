# 语言分析总览

更新日期：2026-12-21。本文为公开引擎仓语言分析 `L0–L11` 的现行索引；已归档的早期设计草案与阶段交接见 [archive/](archive/)。

## 模块索引

语言分析将正文转换为带词法身份、范围、接续状态、句法结构与来源证据的对象，再与词典及解说结合形成阅读交互。所有规则与词表数据均通过 `readux-pack` 在运行期从 `.rkpack` 装载（默认基线包为 `packs/free.rkpack`，见 [运行期资产包协议](../pack_format.md)）。

| 编号 | 文档 | 主要内容 |
| --- | --- | --- |
| L0 | 本文 | 模块划分、概念关系与代码维护顺序 |
| L1 | [分析流程与模块协作](pipeline.md) | 本机分析、来源整合、查询及静态快照的实际调用 |
| L2 | [正文、分词与基础身份](lexical_input.md) | 正文坐标、UniDic 字段、语域、旧字与作者注音 |
| L3 | [GiNZA 与 UD 对齐](ud_alignment.md) | GiNZA 适配器采集、`SourceAlignmentIndex` 双向索引 |
| L4 | [活用状态机](morphology.md) | 主体、状态、执行器、父子链、路径和 occurrence |
| L5 | [活用规则与配置维护](morphology_configuration.md) | Schema 协议、字段编排与编译约束；配套[规则分类](morphology_rule_categories.md)、[显示规范](morphology_display_conventions.md)、[规则清洗规范](morphology_cleaning_standard.md) |
| L6 | [词条、用法与解说资源](entries.md) | operator 到 concept、助词词条、解说及例句的读取接口 |
| L7 | [词组范围、修饰与并列](phrases.md) | L7.0–L7.4 已实现架构、数据结构、结构词表槽位与下游联动 |
| L9 | [统一句级语法解释架构（v2.0）](l9_unified_grammar_design_and_plan.md) | 原 L8 并入 L9；四大正交子域、`v3` 协议与 UI 规范；配套 [L9 编写规范](l9_authoring_standard.md) |
| L10 | [联合消歧与局部挂靠修复](system1.md) | 两阶段裁决协议、可拆分回流语义与本地 ONNX 运行时接口 |
| L11 | [分析结果、解说与界面投影](presentation.md) | 正文范围、词汇目标、活用详情、句中组成与高亮映射 |

## 核心代码与协议入口

| 职责 | 核心入口 |
| --- | --- |
| 运行期资产包装载 | `crates/readux-pack/src/`、`crates/readux-core/src/knowledge_pack.rs`、`packs/free.rkpack` |
| 统一协议与装配 | `crates/readux-nlp/src/{model,unify}.rs`、`crates/readux-construction/src/{model,unify}.rs`、`src/types/nlp.ts` |
| 来源对齐与上下文 | `crates/readux-nlp/src/source_alignment.rs`、`linguistic_context.rs` |
| L4 活用状态机 | `crates/readux-nlp/src/morphology.rs`、`morphology_machine/`、`morphology_config.rs` |
| L7 词法与句法结构 | `crates/readux-nlp/src/phrase/{mod,identity,word_formation,bunsetsu,clause}.rs`、`phrase/structure/`、`lexicon.rs` |
| L9 统一句级语法解释 | `crates/readux-construction/src/{construction/,construction_relations/,construction_morphology_groups.rs,disambiguation.rs}` |
| L10 本地 ONNX 消歧 | `crates/readux-system1/src/{lib,model}.rs` |
| 本机调度与缓存 | `crates/readux-core/src/analysis_engine.rs`、`document_session.rs`、`cache_v2.rs` |
