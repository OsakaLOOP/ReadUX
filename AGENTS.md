# ReadUX 仓库开发与 Agent 工程指引

本文件为日常开发与 Agent 协作的唯一权威入口。项目对外介绍见 [README.zh-CN.md](README.zh-CN.md)，模块文档总索引见 [docs/README.md](docs/README.md)，当前活跃待办见 [docs/TODO.md](docs/TODO.md)。

---

## 1. 项目概述

ReadUX 是面向日文原版阅读的桌面与静态 Web 应用，将多层次语言分析前置到缓存与构建阶段，并与多粒度词典查询及阅读界面联动：
- **桌面宿主**：Tauri 2（`src-tauri/`）+ 应用核心 `readux-core`（`crates/readux-core/`，文档会话、SQLite 书库/阅读状态、`cache_v2` Zstd 缓存、`.kdict` 词典适配）。
- **纯 Rust 语言管线**：`readux-nlp`（`crates/readux-nlp/`，L1–L3 坐标对齐与 UniDic/Vibrato 分词、L4 活用状态机、L7 文节/小句/词组/基础格、L9 统一句级语法解释 `v3`）与 `readux-wasm`（`crates/readux-wasm/`）。
- **可选句法服务**：GiNZA Python provider（`scripts/nlp_provider.py` + `nlp_adapters.py`）。
- **前端界面**：Vue 3 + TypeScript + D3（`src/`），包含书架、滚动/分页双端阅读器、右侧文法/词典/接续面板与语法指南。

---

## 2. Context 控制与低噪音边界（强制执行）

为防止长目录列表、大体积 JSON 和全量测试日志挤占上下文窗口，操作工作区必须遵守以下边界：

### 2.1 目录检索与文件读取
- **列目录一律使用 `git ls-files`**，禁止无过滤全仓递归扫描（`node_modules/`、`target/`、`target-lookup-review/`、`experiments/`、`packages/`、`release-resources/`、`.agents/` 体积巨大）。
- **全文检索使用 `git grep -n`** 并默认排除归档与原始 JSON：
  ```powershell
  git grep -n "<pattern>" -- ":!docs_backup" ":!docs/archive" ":!docs/language_analysis/archive" ":!*.json"
  ```
- **大文件禁止整文件通读**：以下核心文件均超过 1,300 行，必须先用 `git grep -n` 定位函数/符号行号，再按 `100–150` 行分段读取：
  - `crates/readux-core/src/{frozen_sources,document_session,analysis_engine}.rs`、`crates/readux-core/src/dictionary/lookup/mod.rs`
  - `crates/readux-nlp/src/phrase/{clause,bunsetsu,identity}.rs`
  - `src/components/reader/ReaderDocumentView.vue` / `src/components/reader/paged/PagedReaderView.vue` / `src/components/reader/LibraryHome.vue`
  - `src/reader/syntax/{model,corpusIndex}.ts` / `src/reader/construction/model.ts` / `src/l7-inspector/{L7InspectorApp,ParagraphSyntaxOverlay}.vue`

### 2.2 Diff 核查与 JSON 规则解析
- **先看统计再看代码**：执行 `git diff --stat`，核查源码改动时显式排除 JSON：
  ```powershell
  git diff -- ":!*.json"
  ```
- **禁止直接通读大体积 JSON 或 raw JSON diff**（含 `configs/unidic-nlp/**`、`crates/readux-core/resources/grammar/**`、`src/grammar-guide/*.json`、`data/validation/*.json`）。必须使用摘要脚本提取规则 ID、增删改计数与具体条目：
  ```powershell
  python -X utf8 scripts/inspect_json_summary.py --git-diff
  python -X utf8 scripts/inspect_json_summary.py --file configs/unidic-nlp/constructions/source/rules/g3_predicates.json
  python -X utf8 scripts/inspect_json_summary.py --id r1.stack.quote_focus
  ```
- **禁止直接打印 `readux-nlp inspect` 200+ KB 原始 JSON 到上下文**。排查单句 L4/L7/L9 误判一律先用低噪音摘要脚本（`inspect` 不运行 GiNZA；排查依赖 GiNZA 依存的问题请加 `--ginza`）：
  ```powershell
  python -X utf8 scripts/inspect_l9_sentence.py "例句"
  python -X utf8 scripts/inspect_l9_sentence.py --ginza "例句"
  ```

### 2.3 简略测试与编译输出
- **禁止默认使用冗长的逐条通过输出**（如 `npm run test:ui` 默认打印近 200 条用例或 `cargo test` 全量 `Compiling ...` 刷屏）；日常校验一律使用静默/汇总模式，仅在失败时查看详细报错：
  - 前端单测：`npm run test:ui:quiet`（仅输出 `PASS: N/N passed` 或失败堆栈）
  - 后端单测：`npm run test:backend:quiet`
  - Rust 单测：`cargo test -p readux-nlp --lib -q`、`cargo test -p readux-core --lib -q`
  - 规则编译校验：`npm run morphology:check`、`npm run constructions:check`
  - 类型检查：`npx vue-tsc --noEmit`

---

## 3. 常用指令速查

| 用途 | 指令 | 说明 |
| --- | --- | --- |
| 活用规则编译 / 校验 | `npm run morphology:build` / `npm run morphology:check` | 将 `configs/unidic-nlp/morphology/source/` 编译为 `morphology.json` |
| L9 构式与关系编译 / 校验 | `npm run constructions:build` / `npm run constructions:check` | 编译 `configs/unidic-nlp/constructions/source/` 并校验文案纯净度 |
| 大文件资源同步 | `npm run setup:dev` / `npm run setup:worktree` | 从 `resources-v1` 或本机共享缓存硬链接 UniDic / 词典 / 指南快照 |
| 统一分级校验 | `npm run check:fast` / `npm run check:rust` / `npm run check:full` | 分别为前端+规则快检（~10s）、Rust 库单测+检查、全量集成+WASM |
| 前端与后端静默测试 | `npm run test:ui:quiet`、`npm run test:backend:quiet` | 通过时仅输出 1 行汇总；CI 兼容入口为 `test:ui` / `test:backend` |
| Rust 核心测试与编译检查 | `cargo test -p readux-nlp -p readux-construction --lib -q`、`cargo check -p readux-core -q`、`npm run check:tauri` | 编译或更改规则配置前须先执行对应 `*:build` |
| 前端类型检查与构建 | `npx vue-tsc --noEmit`、`npm run build` | `build` 自动执行规则编译与静态资源打包 |
| WASM 构建与一致性检查 | `npm run wasm:build`、`npm run wasm:verify` | 构建 `readux-wasm` 并核验协议对齐 |
| 本地预览与调试 | `npm run frontend:dev` / `npm run l7:dev` / `npm run acceptance` / `npm run dev` | 分别为静态前端、L7 观察台、NLP bridge、Windows 桌面开发渠道 |
| 低噪音单句诊断 | `python -X utf8 scripts/inspect_l9_sentence.py [--ginza] "例句"` | 紧凑打印 Morphemes 与 L4/L7/L9 核心字段（加 `--ginza` 启用 GiNZA 依存；改源码后加 `--build`） |
| 规则/词条精准查询 | `python -X utf8 scripts/inspect_json_summary.py --id <id>` | 按规则或词条 ID 抽取源 JSON，避免通读大文件 |
| 原始单句 JSON（按需） | `cargo run -p readux-cli --bin readux-nlp -- inspect cwj "例句"` | 仅在需导出全量 `UnifiedDocument` 供脚本读取时使用 |

---

## 4. 核心文件入口

| 领域 | 核心源码与配置路径 |
| --- | --- |
| **统一协议与装配** | `crates/readux-nlp/src/{model,unify}.rs`、`crates/readux-construction/src/{model,unify}.rs`、`src/types/nlp.ts` |
| **L4 活用状态机** | `crates/readux-nlp/src/morphology.rs`、`morphology_machine/{mod,state,executors,insertion,paths,tests}.rs`、`morphology_config.rs` |
| **L7 句法结构** | `crates/readux-nlp/src/phrase/{mod,identity,word_formation,bunsetsu,clause}.rs`、`phrase/structure/` |
| **L9 句级语法解释 (`v3`)** | `crates/readux-construction/src/{construction/,construction_relations/,construction_morphology_groups.rs,disambiguation.rs}` |
| **规则与词条数据源** | `configs/unidic-nlp/morphology/source/`（[README](configs/unidic-nlp/morphology/source/README.md)）、`configs/unidic-nlp/constructions/source/`（[README](configs/unidic-nlp/constructions/source/README.md)） |
| **核心引擎与子域库** | `crates/readux-core/src/{analysis_engine,document_session,cache_v2,frozen_sources}.rs`、`crates/readux-dictionary/`、`crates/readux-import/`、`crates/readux-storage/`、`crates/readux-system1/`、`crates/readux-annotation/`、`crates/readux-cli/` |
| **共用阅读器与句法层** | `src/components/reader/{ReaderExplanationDock,ReaderSettingsModals,ReaderFindModal}.vue`、`src/components/reader/syntax/SyntaxOverlaySvg.vue`、`src/reader/syntax/overlayLayout/` |
| **滚动阅读器端** | `src/components/reader/ReaderDocumentView.vue`、`src/composables/reader/scroll/`、`src/components/reader/syntax/ParagraphSyntaxOverlay.vue` |
| **分页阅读器端** | `src/components/reader/paged/PagedReaderView.vue`、`src/composables/reader/paged/`、`src/components/reader/paged/PagedSyntaxOverlay.vue` |
| **Web / WASM 服务** | `src/services/webWasmDriver.ts`（入口转发）与 `src/services/webWasm/{types,stateStore,vaultStorage,frozenStore,workerPool,sessionManager,router}.ts` |
| **前端投影与文法面板** | `src/reader/syntax/model.ts`、`src/reader/construction/model.ts`、`src/components/reader/syntax/ReaderGrammarPanel.vue`、`src/reader/{morphologyBubble,morphologyGraph,lookupPresentation}.ts` |
| **内置助词与语法指南** | `configs/grammar/{particles,auxiliaries}.json`、`src/grammar/particleEntries.ts`、`src/grammar-guide/` |

---

## 5. 工作流程与代码规范

1. **配置与代码联动闭环**：修改 `morphology/source/` 或 `constructions/source/` 后，必须先运行对应的 `npm run *:build` 与 `npm run *:check`，再运行 Rust 相关测试；`constructions/source/entries/` 严禁出现内部术语（`L4/L7/L9`、`UD`、`GiNZA`、`G1–G7`、`R1/R2`、`E1` 等）。
2. **滚动端 vs 分页端同步约束**：阅读器当前存在滚动与分页双端视图。凡涉及以下修改，必须同步核对两端并在验证中覆盖：
   - 语法焦点仲裁、简要提示/完整解释切换、右侧面板自动展开与定位；
   - 句法短标签、弧线/托盘点击下钻、无行距简化装饰与高亮范围；
   - 词典/活用气泡触发、选中文本、快捷键与状态恢复。
3. **代码与文档规范**：
   - 使用中文撰写代码注释、文档与 plan，保持客观中性、术语一致，不添加过度防御或冗余封装层。
   - UI 文案须简洁专业，注意防溢出与窄屏适配。
   - 不在任务外改动无关模块，不对超大单文件做无计划的顺手改写。
4. **开发前默认不测试**：
   - 默认在开始修改代码前不运行基线测试，尤其是当工作区无未提交改动时。
   - 即使工作区存在未提交改动，也应先结合当前完成情况与改动耦合度评估是否有必要运行局部检查，避免无意义的重复编译与测试开销。

---

## 6. 分支、Worktree、大文件与 Git 提交合并规范

### 6.1 分支与 `git worktree` 隔离规范
- **单主题短寿命分支**：每条分支只对应一个 1–3 天可闭环的主题，严禁在文档分支混写业务代码：
  - `docs/<topic>`：纯文档与设计稿，随时快合；
  - `feat/<domain>-<topic>` / `fix/<domain>-<topic>`：如 `feat/l9-splittable-construction`、`fix/reader-paged-scroll-sync`；
  - `chore/<topic>` / `ci/<topic>` / `refactor/<topic>`：工程配置、CI 或局部重构。
- **多线并行强制使用 `git worktree`**：需要并行推进不同任务时，使用 `git worktree add .worktrees/<name> -b <branch>`（或独立兄弟目录）隔离工作区，禁止在同一脏工作区堆叠多条线的修改。
- **大文件与跨 worktree 共享规则**：
  - 仓库禁止提交大于 5 MiB 的二进制、三方词典（`daijirin/shogakukan/crown.kdict`）、指南分析/词典大型快照（`src/grammar-guide/*-{analysis,dictionary}.json`）和章节 bunsetsu 基线（`data/baselines/chapter-*.bunsetsu.json`），以上资源统一托管于 Release `resources-v1`（清单见 `configs/dev-resources-manifest.json`）。
  - 本机跨 worktree 通过共享缓存（`%LOCALAPPDATA%/ReadUX/resource-cache` 或 `~/.cache/readux/resource-cache`）以硬链接零占用分发；`post-checkout` 钩子自动执行 `--link-only` 同步，Rust 测试与 `ResourcePaths::development` 亦会自动回退到主 worktree 与共享缓存。

### 6.2 本地轻量验证与子阶段原子提交
- **默认一项任务完成即整理提交（子阶段原子提交）**：
  - 严禁长期堆积大体积跨模块 Diff 或在任务末尾数秒内连续拆分未经独立编译/测试的 commit。
  - 每完成一个独立层级并跑通该层轻量校验后立即提交，保证每个 commit 独立可编译：
    1. `feat(l9-catalog)` / `fix(morphology)`：规则、词条与回归用例 JSON 及 compiled 产物（通过 `constructions:check` / `morphology:check` 后提交）；
    2. `feat(readux-nlp)` / `fix(readux-core)`：Rust 分析引擎、协议与单测（通过对应 `--lib -q` 或定向单测后提交）；
    3. `feat(reader-grammar)` / `feat(reader-ui)`：前端投影模型、组件与双端 UI 同步（通过 `vue-tsc` + `test:ui:quiet` 后提交）；
    4. `docs(...)` / `chore(...)` / `ci(...)`：文档、脚本与配置调整。
- **本地与云端分工（减少本地重型编译）**：
  - 本地 `pre-commit`（`lefthook.yml`）仅执行 5 秒内轻量门禁（大文件拦截、规则编译产物一致性、新增/原已规范 `.rs` 文件的 `rustfmt` 棘轮校验）；`commit-msg` 校验 Conventional Commits 格式。
  - 本地 `pre-push`（`lefthook.yml`）仅运行前端 `vue-tsc` 与 Node 单测（`test:ui:quiet`、`test:backend:quiet`），不执行任何需要编译的检查（`cargo test` / `cargo check` / `check:tauri`）；Rust 侧校验按需手动运行 `check:rust` 或受影响的 `--lib -q`，全量跨平台回归（Windows + Linux 集成测试、`wasm:build` / `wasm:verify`、`web:build`）与 Nightly macOS 编译/Clippy 审计移交 GitHub Actions 云端 CI 执行。
- **Commit Message 格式与 `scope` 白名单**：
  - 格式：`<type>(<scope>): <简明中文说明>`（`type` 常用 `feat`、`fix`、`refactor`、`docs`、`test`、`ci`、`chore`）。
  - 允许的 `scope` 白名单（`lefthook` `commit-msg` 强制校验）：`morphology`、`l9-catalog`、`readux-nlp`、`readux-core`、`wasm`、`desktop`、`reader-grammar`、`reader-ui`、`annotation`、`system1`、`dev-tools`、`ci`、`docs`。
- **提交前核对清单**：
  1. `git status -s`：确认无 `.agents/` 调试文件、临时截图、日志或未跟踪构建产物混入；
  2. `git diff --stat` 与 `python -X utf8 scripts/inspect_json_summary.py --git-diff`：核对改动范围；
  3. 运行与改动范围匹配的快检入口后立即提交。

### 6.3 推送、Draft PR 与合并策略
- **尽早开启 Draft PR**：新分支首次 `git push` 后即创建 Draft PR，使每次后续 `git push` 自动触发云端 CI 的路径路由并行验证。
- **合并策略**：
  - 按子层整理清晰、每个 commit 独立可编译的 PR → **Rebase and Merge**；
  - 探索性强、包含多次试错或内部重构的 PR → **Squash and Merge**，收口为单个语义完整的主题 commit 后删除源分支。
