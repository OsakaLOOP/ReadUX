# 实施追踪与待办（TODO）

更新日期：2026-12-07。本文仅追踪**当前活跃任务、已完成里程碑基线与待推进路线图**；历史阶段清单已归档于 [archive/](archive/) 与 [language_analysis/archive/](language_analysis/archive/)。Agent 工作规范与指令入口见 [AGENTS.md](../AGENTS.md)。

## 已交付基线

| 阶段 / 轨道 | 交付范围 | 现行参考文档 |
| --- | --- | --- |
| **`P0–P7` 桌面基线** | 统一协议、GiNZA provider、来源对齐、增量文档会话、L4 活用状态机、多词典矩阵、书库导入、阅读器与 `reader-state.sqlite` | [总体架构](architecture.md)、[开发说明](development.md)、[用户状态](user_state.md) |
| **L7 句法分析与主阅读器接入** | 词元身份、构词推导、语法文节、`QuoteScope`、小句、词组闭合、基础格关系及滚动/分页叠加层 | [L7 实现说明](language_analysis/phrases.md)、[L7 观察台与接入](l7_ui_inspector_and_integration.md) |
| **L9 v2.0 统一句级语法解释（`M0–M6`）** | 原 L8 并入 L9；`v3` 协议（263 条 G1–G7、66 条 R1–R2、36 条 E1、352 条词条、78 条回归用例）、`ReaderGrammarPanel.vue`、双端简化装饰与多体裁复测（边精化率 95.05%） | [L9 统一架构与实施记录](language_analysis/l9_unified_grammar_design_and_plan.md)、[v3 语料复测报告](language_analysis/l9_corpus_audit_v3_2026-12-07.md) |
| **Web / WASM 原型** | `crates/readux-wasm`、`dictionary/kdict/`、段落指纹、`services/webWasm/` 与 `server/` 控制面原型 | [Web 与 WASM 架构](web_wasm_architecture.md) |
| **分页阅读器设计** | `PagedReaderView.vue` / `PagedSyntaxOverlay.vue`、共用 `overlayLayout/` / `ReaderExplanationDock.vue` 与全屏分页特性 | [分页阅读器设计](paged_reader_design.md)、[分页通用特性设计](paged_reader_general_features_design.md) |

---

## 当前活跃待办

### 1. Phase 0.5 · 整合清洗、结构解耦与显示收尾
- [x] **前置分析管线解耦与消歧标注系统重构**：按[重构方案](language_analysis/pipeline_and_annotation_refactoring.md)完成 `annotation.rs` 模块拆分（单文件均低于 1,150 行）、`anchor_id`/SQLite v6 迁移与多 worktree 写保护、Layer B1/B2 缓存拆分与 `audit-entry` 只读审计、共享词表 `SharedLexicon` 与 JSON Entry Bundle、`CompiledExpr` / L6.5 Morpheme Shield / L9 `suppressions` 解耦。
- [x] **查词模块闭包解耦与索引重构**：按[重构方案](lookup_architecture_refactoring.md)完成单本词典只读元数据索引（`DictMetaIndex` / `.kmeta.bin` 与 `.kdict` v2）、三阶段解耦（`UnitLookupSkeleton` / `resolve_skeleton` / 无状态 `query_target_spec`）、桌面 `cache-v2` 与 Web IndexedDB 彻底解除词典绑定，退役联合 8 库 `ExactExistenceIndex`、双份 `TargetMetaCache`、`LightweightTargetSource` 与 Web `NeedMeta` 跨 Worker 挂起机制，并同步滚动/分页双端 `lookup_revision` 增量热更新。
- [ ] **长尾语料清洗**：处理 `v3` 审计中剩余 `relation.stack.general` 高频三元/二元助词叠用与句末悬置 `だけど` 的依存边界。
- [x] **源码模块化拆解（防双端漏同步）**：完成 Rust 词典共享查询后端抽离（`target_source.rs` + `lookup/`、`kdict/`、`targets/`）、Rust NLP 子模块拆分（`morphology_machine/`、`phrase/structure/`、`construction/`、`construction_relations/`、`tests/morphology_reconstruction/`）、`webWasm/` 服务分模块、滚动/分页双端共用 SVG 句法层（`SyntaxOverlaySvg.vue` + `overlayLayout/`）、共用说明/设置容器（`ReaderExplanationDock.vue`、`ReaderSettingsModals.vue`、`ReaderFindModal.vue`）及双端 composables（`composables/reader/{scroll,paged}/`）与 `L7InspectorApp` 投影分离，全仓源码文件均降至 2,000 行以下。
- [ ] **显示细节优化**：虚拟化行高重测同步、窄屏抽屉与侧栏去重、B/A 级子词与候选对照展示，以及[显示规范](language_analysis/morphology_display_conventions.md)待修订名称清单。

### 2. Phase 1–4 后续产品路线（详表见[总体规划与进度测算](language_analysis_and_product_roadmap.md)）
- [ ] **Phase 1（句法增强）**：句法折叠缩骨器（`Syntactic Telescoping`）、全书首次注音记忆与人物/专名设定集。
- [ ] **Phase 2（词表与 `.rkpack`）**：独立签名 `.rkpack` 规则资源包拆分与按需加载。
- [ ] **Phase 3（阅读体验与 Anki）**：`vertical-rl` 原生竖排、全书 Concordancer 共现检索、自他/复合动词矩阵、章前 `i+1` 导览与 Anki 双向同步。
- [ ] **Phase 4（Web 商业化与 `L10`/`P8`）**：Web/WASM 手动选区与预分析分片闭环、Desktop Lite、L10 上下文消歧、`P8` 词典助手及外部 OAuth/存储/Colab 联调。

### 3. 按需单列（`P9` / `P10`）
- [ ] **`P9` 质量审计与性能基准**：按需恢复 `crates/readux-quality-audit` 双侧对比执行器与端到端性能基线（入口：`scripts/language_quality.py`）。
- [ ] **`P10` 桌面发行验收**：冷启动、离线 UniDic/GiNZA、UTF-8 路径与便携包（`npm run insider`）整套桌面验收。
