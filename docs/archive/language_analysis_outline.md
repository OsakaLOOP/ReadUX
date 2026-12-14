# 语言分析（Deprecated 历史提纲）

> **状态：Deprecated（历史归档提纲）**。本文保留早期整体设计提纲，现行语言分析架构、已实现模块（L0–L7、L11）及后续阶段草案（L8–L10）已全部迁移至 [语言分析总览](language_analysis/README.md) 与 [L1 分析流程与模块协作](language_analysis/pipeline.md)。文内涉及 `P4` 阶段代号与旧 `grammar`/`expression` 整体流程的表述不再作为现行开发依据。

## 历史对象与现行文档对应

| 原提纲对象 | 现行文档入口 |
| --- | --- |
| 形态素与输入坐标 | [L2 正文、分词与基础身份](language_analysis/lexical_input.md) |
| GiNZA 对齐与结构索引 | [L3 GiNZA 与 UD 对齐](language_analysis/ud_alignment.md) |
| 活用链与状态机 | [L4 活用状态机](language_analysis/morphology.md)、[L5 活用规则与配置维护](language_analysis/morphology_configuration.md) |
| 词条、内置资源与解说 | [L6 词条、用法与解说资源](language_analysis/entries.md) |
| 词元身份、构词、文节、小句与词组 | [L7 词组范围、修饰与并列](language_analysis/phrases.md) |
| 格关系与句中成分 | [L8 格关系、句中成分与基本依存](language_analysis/case_dependencies.md) |
| 登记语法模式与非连续呼应 | [L9 登记语法模式的识别与提取](language_analysis/grammar_patterns.md) |
| 上下文消歧与用法选择 | [L10 上下文消歧与多义用法选择](language_analysis/matching_usage.md) |
| 正文胶囊、词典与界面投影 | [L11 分析结果、解说与界面投影](language_analysis/presentation.md) |

## 相关代码入口

- 活用与基础结构：[morphology.rs](../crates/readux-nlp/src/morphology.rs)、[formation.rs](../crates/readux-nlp/src/formation.rs)、[phrase/mod.rs](../crates/readux-nlp/src/phrase/mod.rs)、[bunsetsu.rs](../crates/readux-nlp/src/bunsetsu.rs)、[clause.rs](../crates/readux-nlp/src/clause.rs) 与 [grammar.rs](../crates/readux-nlp/src/grammar.rs)。
- 语法知识目录资源：[resources/grammar/](../crates/readux-core/resources/grammar/)。
