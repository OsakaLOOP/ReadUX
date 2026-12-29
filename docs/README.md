# 文档索引

更新日期：2026-12-07。本索引仅列出**现行有效**文档；已归档的历史设计、阶段交接与旧基线位于 [archive/](archive/) 与 [language_analysis/archive/](language_analysis/archive/)，默认检索应排除归档目录与 `docs_backup/`。

## 必读入口

| 文档 | 内容 |
| --- | --- |
| [AGENTS.md](../AGENTS.md) | 仓库工程指引、Context 控制边界、常用命令、代码规范与 Commit 纪律 |
| [实施追踪与待办](TODO.md) | 已交付基线与 Phase 0.5–4 当前活跃待办 |
| [总体架构](architecture.md) | 系统组成、分析链路、规则与词条、说明视图、D3 图及数据所有权 |
| [开发说明](development.md) | 环境准备、CLI/stdio 协议、规则与快照制作、构建发行与验证矩阵 |
| [语言分析、创新与商业化总体规划](language_analysis_and_product_roadmap.md) | 长期产品路线图、创新能力、商业矩阵与排期测算 |
| [正式静态 Web 与 WASM 架构](web_wasm_architecture.md) | `readux-wasm` 边界、OPFS `.kdict`、段落指纹与控制面设计 |

## 模块文档

| 范围 | 现行文档 |
| --- | --- |
| 语言分析总览（`L0–L11`） | [L0 总览](language_analysis/README.md)（含 L1–L7、L9 统一句级解释、[L10 联合消歧](language_analysis/system1.md)、[消歧义入链与词典面板融合方案](language_analysis/disambiguation_ui_and_dictionary_integration_plan.md)与 L11 投影） |
| L9 统一句级语法解释 | [L9 架构设计与实施记录（v2.0）](language_analysis/l9_unified_grammar_design_and_plan.md)、[L9 编写规范](language_analysis/l9_authoring_standard.md)、[v3 语料复测报告](language_analysis/l9_corpus_audit_v3_2026-12-07.md)、[规则源文件手册](../configs/unidic-nlp/constructions/source/README.md)、[单条目消歧整治标准流程](language_analysis/disambiguation_entry_workflow.md)、[前置分析管线解耦与标注系统重构方案](language_analysis/pipeline_and_annotation_refactoring.md) |
| 规则编写与显示规范 | [活用规则配置](language_analysis/morphology_configuration.md)、[规则分类](language_analysis/morphology_rule_categories.md)、[显示规范](language_analysis/morphology_display_conventions.md)、[Wiki 编写标准](language_analysis/morphology_rule_authoring_guide.md)、[规则清洗规范](language_analysis/morphology_cleaning_standard.md) |
| 运行入口与协议 | [桌面端](desktop.md)、[静态 Web 与部署](static_library.md)、[CLI 与本机请求](cli.md)、[冻结来源与 Colab 管线](frozen_source_pipeline.md) |
| 书架与阅读器 | [书架与导入](library.md)、[滚动阅读器](reader.md)、[会话与调度](reader_engine.md)、[分页阅读器设计](paged_reader_design.md)、[分页通用特性设计](paged_reader_general_features_design.md) |
| 查词、解释与图组件 | [词典与查询目标](dictionary.md)、[查词模块闭包解耦与索引重构方案](lookup_architecture_refactoring.md)、[查询问题追踪](lookup_issue_tracking.md)、[气泡、侧栏与抽屉](explanation_layout.md)、[D3 分析图](analysis_graphs.md)、[L7 句法观察台与接入](l7_ui_inspector_and_integration.md) |
| 指南、状态与质量 | [语法指南展示](grammar_guide_display.md)、[指南 1.1 规格](grammar_guide_1_1.md)、[收藏与导出](user_state.md)、[质量验证](quality.md)、[独立桌面发行](standalone_distribution.md) |

## 研究与外部来源

- 研究原文保留于 [research/](research/)（含 GiNZA CUDA/GPU 优化、后处理优化、静态存储测量、云端 SaaS 与 Web 策略）。
- 外部资料与事实核查索引维护在 [sources.md](../sources.md)。
