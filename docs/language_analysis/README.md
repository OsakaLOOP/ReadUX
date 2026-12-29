# 语言分析总览

更新日期：2026-12-07。本文为语言分析 `L0–L11` 的现行索引；已归档的早期设计草案与阶段交接见 [archive/](archive/)。

## 模块索引

语言分析将正文转换为带词法身份、范围、接续状态、句法结构与来源证据的对象，再与词典及解说结合形成阅读交互。当前已完成 `L1–L7`、`L9 v2.0`（含原 `L8` 职责）与 `L11` 界面投影。

| 编号 | 文档 | 主要内容 |
| --- | --- | --- |
| L0 | 本文 | 模块划分、概念关系与代码维护顺序 |
| L1 | [分析流程与模块协作](pipeline.md) | 本机分析、来源整合、查询及静态快照的实际调用 |
| L2 | [正文、分词与基础身份](lexical_input.md) | 正文坐标、UniDic 字段、语域、旧字与作者注音 |
| L3 | [GiNZA 与 UD 对齐](ud_alignment.md) | GiNZA 适配器采集、`SourceAlignmentIndex` 双向索引 |
| L4 | [活用状态机](morphology.md) | 主体、状态、执行器、父子链、路径和 occurrence；配套[常见关西方言支持与预处理修复记录](kansai_dialect_support_plan.md) |
| L5 | [活用规则与配置维护](morphology_configuration.md) | 字段编排、限定集合与编译约束；配套[规则分类](morphology_rule_categories.md)、[显示规范](morphology_display_conventions.md)、[规则清洗规范](morphology_cleaning_standard.md)与[清洗追踪](morphology_cleaning_tracker.md) |
| L6 | [词条、用法与解说资源](entries.md) | operator 到 concept、内置词条、解说及例句的读取 |
| L7 | [词组范围、修饰与并列](phrases.md) | L7.0–L7.4 已实现架构、数据结构、规则与下游联动（[问题基线](archive/l7_issues_and_goals.md)与[阶段交接](archive/l7_handoff.md)已归档） |
| L9 | [统一句级语法解释架构（v2.0）](l9_unified_grammar_design_and_plan.md) | 原 L8 并入 L9；四大正交子域、`v3` 协议、UI 规范与 M0–M6 实施记录；配套 [L9 编写规范](l9_authoring_standard.md)、[v3 语料复测报告](l9_corpus_audit_v3_2026-12-07.md)与[源文件手册](../../configs/unidic-nlp/constructions/source/README.md) |
| L10 | [联合消歧与局部挂靠修复](system1.md) | 两轮裁决协议、模型与训练数据入口；配套[消歧义全链路入链、词条重构与词典面板融合方案](disambiguation_ui_and_dictionary_integration_plan.md) |
| L11 | [分析结果、解说与界面投影](presentation.md) | 正文范围、词汇目标、活用详情、句中组成与高亮映射 |

> 注：`grammar_patterns.md` 仍保留作为通用模式补充参考；原 L9 v1.2（[construction_patterns_v1.2.md](archive/construction_patterns_v1.2.md)）、原 L8 草案（[case_dependencies_l8_draft.md](archive/case_dependencies_l8_draft.md)）与 v2 基线审计（[l9_corpus_audit_2026-12-06.md](archive/l9_corpus_audit_2026-12-06.md)）已归档。

## 核心代码与协议入口

| 职责 | 核心入口 |
| --- | --- |
| 统一协议与装配 | `crates/readux-nlp/src/model.rs`、`crates/readux-nlp/src/unify.rs`、`src/types/nlp.ts` |
| 来源对齐与上下文 | `crates/readux-nlp/src/source_alignment.rs`、`linguistic_context.rs` |
| L4 活用状态机 | `crates/readux-nlp/src/morphology.rs`、`morphology_machine/`、`morphology_config.rs` |
| L7 词法与句法结构 | `crates/readux-nlp/src/phrase/{mod,identity,word_formation,bunsetsu,clause}.rs`、`phrase/structure/` |
| L9 统一句级语法解释 | `crates/readux-nlp/src/construction/`、`construction_relations/`、`construction_morphology_groups.rs` |
| 规则与词条源 | `configs/unidic-nlp/morphology/source/`、`configs/unidic-nlp/constructions/source/` |
| 本机调度与缓存 | `crates/readux-core/src/analysis_engine.rs`、`document_session.rs` |
