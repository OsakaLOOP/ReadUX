# 当前工作区状态速览

> 仓库规范、检索边界、常用指令与核心入口已迁至 [AGENTS.md](AGENTS.md)；模块文档总索引见 [docs/README.md](docs/README.md)。本文件仅保留跨模块现行基线与本机约定，不堆积历史修复流水账。

- **当前开发主线与基线（2026-12-07）**：
  - **L9 v2.0（统一句级语法解释）**：原 L8 已并入 L9，现行协议 `readux.construction-artifact.v3`（`ALGORITHM_REVISION = 4`、`catalog_revision = 12dec3bb14d8be85`），含 263 条构式规则（G1–G7）、66 条关系规则（R1–R2）、36 条连续活用分组规则（E1）、352 条词条与 78 条回归用例；多体裁 491 单元复测全量边精化率 **95.05%**。详见 [L9 设计与实施记录](docs/language_analysis/l9_unified_grammar_design_and_plan.md)。
  - **L4 活用状态机**：155 个 operator、151 组规则、654 条路径（`readux.morphology-config.v1`）。
  - **Web / WASM 原型与阅读器**：`crates/readux-wasm`、`server/` 原型与分页阅读器（`PagedReaderView.vue` / `PagedSyntaxOverlay.vue`）已合入，待推进 Phase 0.5 长尾清洗、大文件拆分与显示细节收尾（见 [docs/TODO.md](docs/TODO.md)）。
- **本机运行与数据目录约定**：
  - 桌面书库：`文档/ReadUX Library/library.sqlite` 与 `books/<id>/content.md`；
  - 本机开发、批量标注与 portable 共用 `%APPDATA%/com.readux.app/annotations.sqlite`。按[首轮清单](docs/language_analysis/system1_round1.md)更新书籍分组时直接写入此库，CLI 可用 `--db` 指定。工作台「训练配额与对话标注」按总量和条目权重计算训练目标，所选总量保存在各端的 localStorage。
  - 桌面阅读状态位于 `%APPDATA%/com.readux.app/reader-state.sqlite`。分析缓存 `cache-v2.sqlite` 在 portable 使用同一目录，在开发模式默认使用仓库 `data/`。
  - 开发资源：CWJ/CSJ Vibrato 词典与可选 GiNZA venv 位于 `experiments/`（`npm run setup:dev` 拉取）；
  - Vite 仅忽略 `unidic-cwj-*` / `unidic-csj-*`，`configs/unidic-nlp/` 参与监听热更新。
