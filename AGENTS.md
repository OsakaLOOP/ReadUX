# ReadUX 仓库开发与 Agent 工程指引

本文件为公开引擎仓 `ReadUX` 日常开发与 Agent 协作的权威入口。项目对外介绍见 [README.zh-CN.md](README.zh-CN.md)，模块文档总索引见 [docs/README.md](docs/README.md)，运行期资产包协议见 [docs/pack_format.md](docs/pack_format.md)，当前活跃待办见 [docs/TODO.md](docs/TODO.md)。

---

## 1. 项目概述与可见域边界

ReadUX 是面向日文原版阅读的桌面与静态 Web 应用。公开仓库托管**通用语言分析与推理引擎、阅读器前端、Tauri 2 桌面宿主、WebAssembly 运行时、通用资产包编译器与内嵌 Free 基线包（`packs/free.rkpack`）**：
- **纯 Rust 语言与推理内核**：
  - `readux-pack`（`crates/readux-pack/`，`.rkpack`/`.rmpack`/`.rgpack` 标准 ZIP 容器、ABI 协商、SHA-256 校验、Ed25519 验签与内嵌 `packs/free.rkpack`）；
  - `readux-nlp`（`crates/readux-nlp/`，L1–L3 坐标对齐与 UniDic/Vibrato 分词、L4 活用状态机、L7 文节/小句/词组/基础格）；
  - `readux-construction`（`crates/readux-construction/`，L9 统一句级语法解释 `v3` 与可拆分消歧回流算子）；
  - `readux-system1`（`crates/readux-system1/`，本地 ONNX 消歧推理运行时，完全离线透明）。
- **应用核心与宿主**：`readux-core`（会话、SQLite WAL 书库/阅读状态、`cache_v2` Zstd 缓存、知识包装配）、`readux-dictionary`（`.kdict` 适配）、`readux-import`、`readux-storage`、`readux-wasm`、`readux-cli` 与 `src-tauri/`。
- **前端界面**：Vue 3 + TypeScript + D3（`src/`），运行期通过 `src/reader/knowledgePack.ts` 水合知识包前端展示段，主 JS bundle 不静态打包规则 JSON。
- **资产隔离边界**：完整规则源码、训练/蒸馏脚本、标注审校工作台、全量回归语料及语法指南原稿不存放于本公开仓；本仓仅依赖 `packs/free.rkpack` 与 `tests/fixtures/` 即可独立完成全部编译、单测、桌面与 WASM 构建。

---

## 2. Context 控制与低噪音边界（强制执行）

### 2.1 目录检索与文件读取
- **列目录一律使用 `git ls-files`**，禁止无过滤全仓递归扫描（`node_modules/`、`target/`、`experiments/`、`packages/`、`release-resources/`、`.agents/` 体积巨大）。
- **全文检索使用 `git grep -n`** 并默认排除归档与原始 JSON：
  ```powershell
  git grep -n "<pattern>" -- ":!docs/archive" ":!docs/language_analysis/archive" ":!*.json"
  ```
- **大文件禁止整文件通读**：以下核心文件超过 1,300 行，必须先用 `git grep -n` 定位函数/符号行号，再按 `100–150` 行分段读取：
  - `crates/readux-core/src/{frozen_sources,document_session,analysis_engine}.rs`
  - `crates/readux-nlp/src/phrase/{clause,bunsetsu,identity}.rs`
  - `src/components/reader/ReaderDocumentView.vue` / `src/components/reader/paged/PagedReaderView.vue` / `src/components/reader/LibraryHome.vue`
  - `src/reader/syntax/{model,corpusIndex}.ts` / `src/reader/construction/model.ts` / `src/l7-inspector/{L7InspectorApp,ParagraphSyntaxOverlay}.vue`

### 2.2 Diff 核查与单句诊断
- **先看统计再看代码**：执行 `git diff --stat`，核查源码改动时显式排除 JSON：
  ```powershell
  git diff -- ":!*.json"
  ```
- **禁止直接打印 `readux-nlp inspect` 200+ KB 原始 JSON 到上下文**。排查单句 L4/L7/L9 输出一律先用低噪音摘要脚本（加 `--ginza` 启用 GiNZA 依存；可通过 `READUX_KNOWLEDGE_PACK` 指定外部 `.rkpack`）：
  ```powershell
  python -X utf8 scripts/inspect_l9_sentence.py "例句"
  python -X utf8 scripts/inspect_l9_sentence.py --ginza "例句"
  ```

### 2.3 简略测试与编译输出
- 日常校验一律使用静默/汇总模式，仅在失败时查看详细报错：
  - 知识包编译器与契约：`npm run pack:check`
  - 前端单测：`npm run test:ui:quiet`（仅输出 `PASS: N/N passed` 或失败堆栈）
  - 后端单测：`npm run test:backend:quiet`
  - Rust 单测：`cargo test -p readux-pack -p readux-nlp -p readux-construction --lib -q`、`cargo test -p readux-core --lib -q`
  - 类型检查：`npx vue-tsc --noEmit`

---

## 3. 常用指令速查

| 用途 | 指令 | 说明 |
| --- | --- | --- |
| 知识包编译器与契约校验 | `npm run pack:check` | 基于 `tests/fixtures/pack-schema-sample/` 验证 `build_knowledge_pack.py` 与 `tiers.json` 裁剪逻辑 |
| 大文件开发资源同步 | `npm run setup:dev` / `npm run setup:worktree` | 从 `resources-v1` 或本机共享缓存硬链接 UniDic / 词典快照 |
| 统一分级校验 | `npm run check:fast` / `npm run check:rust` / `npm run check:full` | 分别为编译器+前端快检、Rust 库单测+Tauri 检查、全量集成+WASM |
| 前端与后端静默测试 | `npm run test:ui:quiet`、`npm run test:backend:quiet` | 预加载 `packs/free.rkpack`（或 `READUX_KNOWLEDGE_PACK`）；通过时仅输出 1 行汇总 |
| Rust 核心测试与编译检查 | `cargo test -p readux-pack -p readux-nlp -p readux-construction --lib -q`、`cargo check -p readux-core -q`、`npm run check:tauri` | 默认加载内嵌 `packs/free.rkpack`；设置 `READUX_KNOWLEDGE_PACK` 可切换外部包 |
| 前端类型检查与构建 | `npx vue-tsc --noEmit`、`npm run build` | 构建输出自动复制 `.rkpack` 与前端水合 JSON 至 `dist/packs/` |
| WASM 构建与一致性检查 | `npm run wasm:build`、`npm run wasm:verify` | 构建 `readux-wasm` 并验证 `.rkpack` 热装载与分析等价性 |
| 本地预览与调试 | `npm run frontend:dev` / `npm run l7:dev` / `npm run acceptance` / `npm run dev` | 分别为静态前端、L7 观察台、NLP bridge、Windows 桌面开发渠道 |
| 低噪音单句诊断 | `python -X utf8 scripts/inspect_l9_sentence.py [--ginza] "例句"` | 紧凑打印 Morphemes 与 L4/L7/L9 核心字段 |

---

## 4. 核心文件入口

| 领域 | 核心源码与配置路径 |
| --- | --- |
| **资产包容器与发现链** | `crates/readux-pack/src/{lib,container,manifest,loaders,discovery,embedded}.rs`、`packs/free.rkpack` |
| **通用编译器与契约夹具** | `scripts/build_knowledge_pack.py`、`scripts/build_{morphology_config,construction_catalog,grammar_catalog}.py`、`tests/fixtures/pack-schema-sample/` |
| **统一协议与装配** | `crates/readux-nlp/src/{model,unify}.rs`、`crates/readux-construction/src/{model,unify}.rs`、`src/types/nlp.ts` |
| **L4 活用状态机** | `crates/readux-nlp/src/morphology.rs`、`morphology_machine/`、`morphology_config.rs` |
| **L7 句法结构** | `crates/readux-nlp/src/phrase/{mod,identity,word_formation,bunsetsu,clause}.rs`、`phrase/structure/`、`lexicon.rs` |
| **L9 句级语法解释 (`v3`)** | `crates/readux-construction/src/{construction/,construction_relations/,construction_morphology_groups.rs,disambiguation.rs}` |
| **L10 本地 ONNX 消歧** | `crates/readux-system1/src/{lib,model}.rs` |
| **核心引擎与子域库** | `crates/readux-core/src/{analysis_engine,document_session,cache_v2,frozen_sources,knowledge_pack}.rs`、`crates/readux-dictionary/`、`crates/readux-import/`、`crates/readux-storage/`、`crates/readux-cli/` |
| **共用阅读器与句法层** | `src/components/reader/{ReaderExplanationDock,ReaderSettingsModals,ReaderFindModal}.vue`、`src/components/reader/syntax/SyntaxOverlaySvg.vue`、`src/reader/syntax/overlayLayout/` |
| **滚动 / 分页阅读器端** | `src/components/reader/ReaderDocumentView.vue`、`src/composables/reader/scroll/`、`src/components/reader/paged/PagedReaderView.vue`、`src/composables/reader/paged/` |
| **前端知识水合与投影** | `src/reader/knowledgePack.ts`、`src/reader/syntax/model.ts`、`src/reader/construction/model.ts`、`src/components/reader/syntax/ReaderGrammarPanel.vue`、`src/reader/{morphologyBubble,morphologyGraph,lookupPresentation}.ts` |
| **Web / WASM 服务** | `src/services/webWasmDriver.ts` 与 `src/services/webWasm/{types,stateStore,vaultStorage,frozenStore,workerPool,sessionManager,router}.ts` |

---

## 5. 工作流程与代码规范

1. **公私边界约束**：禁止向本公开仓提交完整规则源码、标注工作台、训练/蒸馏脚本、私有语料回归集或超过 5 MiB 的二进制资源；测试代码在无外部全量包时须能基于 `packs/free.rkpack` 独立通过（全量包断言使用 `readux_pack::is_full_tier_active()` 或 `isFullTierKnowledgePack()` 区分）。
2. **滚动端 vs 分页端同步约束**：阅读器当前存在滚动与分页双端视图。凡涉及焦点仲裁、简要/完整切换、句法短标签、弧线/托盘点击、词典/活用气泡、选中文本、快捷键与状态恢复的修改，必须同步核对两端并在验证中覆盖。
3. **代码与文档规范**：使用中文撰写代码注释、文档与 plan，保持客观中性、术语一致；UI 文案简洁专业，防溢出与窄屏适配；不在任务外改动无关模块。
4. **开发前默认不测试**：开始修改代码前默认不运行基线测试，尤其是当工作区无未提交改动时。

---

## 6. 分支、Worktree、大文件与 Git 提交合并规范

### 6.1 分支与 `git worktree` 隔离规范
- **单主题短寿命分支**：`docs/<topic>`、`feat/<domain>-<topic>`、`fix/<domain>-<topic>`、`chore/<topic>`、`ci/<topic>`、`refactor/<topic>`。
- **多线并行强制使用 `git worktree`**：使用 `git worktree add .worktrees/<name> -b <branch>` 隔离工作区。
- **大文件与跨 worktree 共享规则**：禁止提交大于 5 MiB 的二进制、三方词典与大型外部快照（清单见 `configs/dev-resources-manifest.json`），本机通过 `%LOCALAPPDATA%/ReadUX/resource-cache`（或 `~/.cache/readux/resource-cache`）硬链接共享。

### 6.2 本地轻量验证与子阶段原子提交
- 每完成一个独立层级并跑通该层轻量校验后立即提交，保证每个 commit 独立可编译。
- 本地 `pre-commit`（`lefthook.yml`）执行大文件拦截、`pack:check` 契约校验与 `rustfmt` 棘轮校验；`pre-push` 执行前端 `vue-tsc` + `test:ui:quiet` + `test:backend:quiet`。
- **Commit Message 格式**：`<type>(<scope>): <简明中文说明>`。
  允许的 `scope` 白名单：`morphology`、`l9-catalog`、`readux-nlp`、`readux-core`、`wasm`、`desktop`、`reader-grammar`、`reader-ui`、`annotation`、`system1`、`dev-tools`、`ci`、`docs`。

### 6.3 推送、Draft PR 与合并策略
- 新分支首次 `git push` 后尽早开启 Draft PR 触发云端 CI 路径路由并行验证。
- 子层清晰的 PR 采用 **Rebase and Merge**；探索性多次试错 PR 采用 **Squash and Merge**。
