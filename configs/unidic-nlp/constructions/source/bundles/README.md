# 单条目自治包（Entry Bundle）规范

本目录存放按单条目聚合的 JSON 源文件（`schema: "readux.entry-bundle.v1"`）。

## 使用方式
- 单个高频多义词条（如 `relation.case.ni`、`relation.case.de`）可将 `entry`（学习者可见词条）、`rule`（含 `suppressions` 与内聚 `id`/`resolution` 的 `sense_branches`）与 `disambiguation` 配置收口在同一 JSON 文件内，避免跨 `entries/`、`rules/`、`disambiguation.json` 多处人工对齐。
- `scripts/build_construction_catalog.py` 优先加载 `bundles/*.json`，并强制校验不得与传统目录中已存在的同 `entry_id` / `rule.id` 重复定义。
- 传统 `rules/*.json`、`entries/*.json` 与 `disambiguation.json` 继续保持向下兼容，可按词条迭代节奏渐进迁入。
