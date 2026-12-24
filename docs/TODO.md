# 实施追踪与待办（TODO）

更新日期：2026-12-21。本文追踪公开引擎仓 `ReadUX` 的**已完成里程碑基线与当前活跃待办**；历史阶段清单已归档于 [archive/](archive/) 与 [language_analysis/archive/](language_analysis/archive/)。Agent 工作规范与指令入口见 [AGENTS.md](../AGENTS.md)。

## 已交付基线

| 阶段 / 轨道 | 交付范围 | 现行参考文档 |
| --- | --- | --- |
| **`P0–P7` 桌面基线** | 统一协议、GiNZA provider、来源对齐、增量文档会话、L4 活用状态机、多词典矩阵、书库导入、阅读器与 `reader-state.sqlite` | [总体架构](architecture.md)、[开发说明](development.md)、[用户状态](user_state.md) |
| **L7 句法分析与主阅读器接入** | 词元身份、构词推导、语法文节、`QuoteScope`、小句、词组闭合、基础格关系及滚动/分页叠加层 | [L7 实现说明](language_analysis/phrases.md)、[L7 观察台与接入](l7_ui_inspector_and_integration.md) |
| **L9 v2.0 统一句级语法解释（`M0–M6`）** | 原 L8 并入 L9；`v3` 协议、`ReaderGrammarPanel.vue`、双端简化装饰与可拆分消歧回流算子 | [L9 统一架构与实施记录](language_analysis/l9_unified_grammar_design_and_plan.md) |
| **Web / WASM 运行时** | `crates/readux-wasm`、`dictionary/kdict/`、段落指纹、`services/webWasm/` 与 `server/` 控制面原型 | [Web 与 WASM 架构](web_wasm_architecture.md) |
| **分页阅读器** | `PagedReaderView.vue` / `PagedSyntaxOverlay.vue`、共用 `overlayLayout/` / `ReaderExplanationDock.vue` 与全屏分页特性 | [分页阅读器设计](paged_reader_design.md)、[分页通用特性设计](paged_reader_general_features_design.md) |
| **运行期资产包与公私解耦（Phase 0–2）** | 主应用剥离标注与训练设施；落地 `crates/readux-pack` 容器与验签内核、通用编译器 `build_knowledge_pack.py`、`tiers.json` 裁剪契约；Rust/前端全链路切换至运行期 `.rkpack` 热装载与分段缓存摘要；抽离硬编码结构词表并以 `packs/free.rkpack` 作为公开仓基线包 | [运行期资产包协议](pack_format.md)、[L10 本地 ONNX 消歧协议](language_analysis/system1.md) |

---

## 当前活跃待办

### 1. 运行期资产包与分发闭环（Phase 3）
- [ ] **设置页资产包管理界面**：在桌面端与 Web 端设置面板增加「语言规则包与消歧模型」配置区（展示当前 `.rkpack` / `.rmpack` 版本、层级、签名状态与分段摘要，支持本地离线导入与在线更新）。
- [ ] **控制面按版本签发下载链接**：在 `server/` 接入按账号订阅与快照版本号签发短期预签名下载 URL 的接口。

### 2. 显示细节与阅读器增强
- [ ] **显示细节优化**：虚拟化行高重测同步、窄屏抽屉与侧栏去重、B/A 级子词与候选对照展示，以及待修订显示名称清单（规则命名约定维护于 `ReadUX-Studio/docs/language_analysis/morphology_display_conventions.md`）。
- [ ] **句法增强**：句法折叠缩骨器（`Syntactic Telescoping`）、全书首次注音记忆与人物/专名设定集。
- [ ] **阅读体验与外部生态**：`vertical-rl` 原生竖排、全书 Concordancer 共现检索、自他/复合动词矩阵、章前 `i+1` 导览与 Anki 双向同步。
- [ ] **Web/WASM 与桌面发行收尾**：Web/WASM 手动选区与预分析分片闭环、Desktop Lite 及便携包（`npm run insider`）整套桌面验收。
