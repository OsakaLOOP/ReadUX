<div align="center">

# ReadUX

### *Reading, brought back to where it belongs.*

日语阅读器与阅读体验的 **Redux**：将全书预分析多层级语言结构、结构化词典检索与句法可视化集成于统一工作台。

[![English](https://img.shields.io/badge/lang-English-1f6feb.svg)](README.md)
[![简体中文](https://img.shields.io/badge/lang-%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-d97706.svg)](README.zh-CN.md)
[![CI](https://github.com/OsakaLOOP/ReadUX/actions/workflows/ci.yml/badge.svg)](https://github.com/OsakaLOOP/ReadUX/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/Rust-Workspace-000000.svg?logo=rust)](Cargo.toml)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.0-24C8DB.svg?logo=tauri&logoColor=white)](src-tauri/tauri.conf.json)
[![Vue 3](https://img.shields.io/badge/Vue-3.5-4FC08D.svg?logo=vue.js&logoColor=white)](package.json)
[![WebAssembly](https://img.shields.io/badge/WebAssembly-readux--wasm-654FF0.svg?logo=webassembly&logoColor=white)](crates/readux-wasm/Cargo.toml)
[![Code License: Apache-2.0](https://img.shields.io/badge/Code-Apache--2.0-blue.svg)](LICENSE)
[![Content: All Rights Reserved](https://img.shields.io/badge/Rules%20%26%20Entries-All%20Rights%20Reserved-red.svg)](LICENSE-CONTENT.md)

</div>

---

## 项目概述

日语文本缺乏词界空格，且包含粘着性活用变化、送假名交替、行内注音（`<ruby>`）以及多层嵌套从句。常规弹窗词典依赖用户手动划词并在点击时即时查询。

**ReadUX** 将语言分析与索引构建前置至导入阶段：在导入 EPUB 或打开文本时，核心引擎结合 **UniDic（基于 Vibrato）**、**GiNZA** Universal Dependencies (UD) 依存分析、有限状态活用机与结构化词典索引，生成并缓存多层级语言学产物。读者在正文中触发查词或语法查看时，系统直接读取已缓存的分析结果，无需在交互阶段重新执行分析。

---

## 语言学方法与语法理论应用

ReadUX 在同一套坐标对齐管线中整合三类日语文法体系：

| 语法体系 | 在本项目中的职责 | 实现依据 |
| --- | --- | --- |
| **学校文法（国文法 / 桥本文法）** | 提供品词分类、活用型（`cType`）、活用形（`cForm`）以及粘着性前接条件（如五段音便规则、未然形/连用形接续许可与文节边界基础）。 | 形式化为有限状态活用机（[`morphology_machine/`](crates/readux-nlp/src/morphology_machine/mod.rs)），由声明式配置文件驱动（[`configs/unidic-nlp/morphology/source/`](configs/unidic-nlp/morphology/source/README.md)，当前包含 157 个 operator、95 组规则与 474 条路径）。 |
| **UD 依存关系（Universal Dependencies / GiNZA）** | 处理跨文节句法关系、复合词边界、引号作用域、命名实体（ENE）及有向依存标签（`nsubj`、`obj`、`obl`、`advcl`、`acl`、`nmod`、`aux`、`cop`、`mark` 等），补足局部词法规则的范围限制。 | 通过 `SourceAlignmentIndex`（[`source_alignment.rs`](crates/readux-nlp/src/source_alignment.rs)）将 GiNZA 与 UniDic 坐标对齐，向活用状态机提供局部句法上下文，并构建 L7 语法文节与小句层级结构（[`phrase/`](crates/readux-nlp/src/phrase/mod.rs)）。 |
| **教育文法（面向二语习得的功能与构式体系）** | 面向学习者组织语法功能分类、同形辨析、复合辞及句型讲解（例如语态、愿望、样态传闻、复合助词与非连续呼应构式）。 | 通过规则 `concept` 标识与内置助词/助动词词条库（[`configs/grammar/`](configs/grammar)、[`resources/grammar/`](crates/readux-core/resources/grammar)）完成教学映射，并在后续 L8/L9 模块中将粗粒度 UD 标签进一步分类为可解释的教育文法细类。 |

**核心设计原则**：
1. **结构条件与功能解说联动**：活用链切分与句法边界基于词法特征与 UD 依存上下文解析，并映射为简洁的学习者功能解说。
2. **统一字符坐标映射**：原文、剥离 `<ruby>` 后的规范正文、UniDic 形态素与 GiNZA 词元共享对齐后的字符区间，使正文胶囊、词典查询目标与句法结构图指向一致边界。

---

## 核心能力与功能范围

### 1. 多层级日语语言分析管线（`L1–L10`）

- **词法输入与注音对齐（`L1–L3`，已实现）**：支持 CWJ 书面语与 CSJ 口语双语域 UniDic 分词、旧字体规范化，以及剥离 `<ruby>` 注音后的原书字符坐标映射。
- **活用状态机（`L4–L6`，已实现）**：解析词内生产性活用链、补助动词递归、口语缩约形式及关联概念解说。
- **基础句法与图投影（`L7`，已实现）**：构建规范语法文节、引号作用域与逻辑句、小句层级树、闭合词组、修饰/并列关系与基础格角色，并在主阅读器中投影为正文高亮、焦点弧线及 D3/SVG 结构图。
- **关系细化与构式识别（`L8–L9`，规划中）**：
  - **L8**：对 `obl`、`nmod`、`advcl`、`acl` 等粗粒度 UD 标签作语义细分；拆解文节末尾叠加助词栈（如 `とだけは`、`なんかとは`）并生成结合前后项的关系说明；基于授受、敬语及接续条件推导隐含主语（零指代）。
  - **L9**：基于编译期锚点倒排索引匹配六类登记构式（复合辞、形式名词接续、句末功能谓语、非连续呼应、话语接续、格框架搭配），并产出 `ClauseFoldingHint` 以折叠嵌套从句托盘。
- **上下文消歧（`L10`，规划中）**：结合上下文解析多义助词、多义构式、词典语境义项及连续对话说话人归属。

### 2. 词典检索与学习工作台

- **结构化词典适配器（已实现）**：内置大辞林、小学馆、Crown 与通用 `.kdict` 适配器，结合常驻内存的 Layer-1 `ExactExistenceIndex` 微索引、整体/内部多粒度查询目标构建及 `cache_v2` Zstd 分层缓存。
- **交互式日语语法指南（已实现）**：内置三课语法指南快照，复用阅读器胶囊、接续规则树与句法结构图组件。
- **阅读器功能（已实现与规划中）**：
  - **已实现**：书架管理（`library.sqlite`）、EPUB 与 Markdown 导入、增量单元调度、全文查找、墨水屏显示模式、虚拟滚动与排版调节。
  - **规划中**：基于同源 `RichDocumentAST` 的原生竖排（`writing-mode: vertical-rl`）与 CSS Multi-Column 左右分页模式。

### 3. 用户状态、词典助手、质量诊断与 AST 扩展功能（`P7–P9` 与路线图）

- **`P7` 用户状态、收藏与导出（核心已实现 / 持续扩展）**：通过独立的 `reader-state.sqlite` 持久化阅读位置、词汇曝光计数、已知状态、摘录笔记及 JSON 导出；后续扩展至 **Anki 双向同步**（`AnkiConnect` / `.apkg` 导出）与跨端增量同步。
- **`P8` 上下文词典助手（`L10` / LLM，规划中）**：可选的辅助模块，基于查询目标与词典词条高亮语境义项并回答单句语法问题；服务不可用时不影响本地查词。
- **`P9` 质量回归与性能诊断（已有骨架 / 按需恢复）**：基于 `crates/readux-quality-audit` 的版本间输出对比与端到端延迟、内存基准测量。
- **基于预分析 AST 的规划功能**：
  - **句法折叠缩骨器（Syntactic Telescoping）**：原地折叠从属小句与长状语，凸显主句主谓宾骨干结构。
  - **全书首次注音记忆（First-Ruby Memory）与角色设定集**：沿用书中首次出场时的作者 `<ruby>` 读音，并汇总人物及专名修饰卡片。
  - **全书/跨书句法搭配共现检索（Concordancer）与章前 `i+1` 导览**：按词元与格框架检索已分析书籍中的原句，并在章前预览高频未掌握词汇与核心构式。
  - **自他动词配对与复合动词图式矩阵**：并列展示对应自他动词格框架与复合动词后项图式语义。

---

## 性能概况

以下为整条管线三大主要阶段的实测表现（GiNZA BERT-large FP16 分别测于 RTX 3050 Laptop 4 GiB 与 Colab L4；后处理部分测于 release 版 `readux-nlp` 对单书及 10 本跨体裁书籍的抽样；按语料实测比例，10 万字小说约合 ~130 个单元、~61,400 个 GiNZA token）：

| 管线阶段与指标项 | 当前实测表现 |
| --- | --- |
| **分析单元粒度** | 约 **768 字符 / 单元**（`DocumentPlan` 分块；实测书籍平均 ~770–830 字/单元） |
| **1. GiNZA GPU 推理（`ja_ginza_bert_large`，FP16）** | • **本地笔记本 GPU（RTX 3050 4 GiB，6 路进程重叠）**：**2,019–2,847 tok/s**（10 万字小说约 **22–30 秒**；PyTorch 峰值显存 `~989–1,042 MiB`；输出与 FP32 一致）<br/>• **云端批处理 GPU（Colab L4）**：**约 25,000 tok/s**（单单元 **~12–20 ms**，10 万字小说约 **2.5 秒**） |
| **2. Rust 后处理管线（`readux-nlp`：UniDic + L4/L7 + 词典目标）** | • **单单元耗时**：**~107–174 ms / 单元**（冷态中位 P50） · **~7 ms / 单元**（热态词典目标构建）<br/>• **整书吞吐与耗时**：**5,432–9,272 字/s**（10 万字小说本地后处理约 **11–18 秒**） · 热缓存重开 10 单元仅约 **0.2 秒**（`45,111 字/s`） |
| **3. 应用内实时查词延迟（`query_lookup_document`）** | **约 8.1 ms**（冷查） · **0.33 ms**（缓存命中） |
| **磁盘缓存占用（`cache-v2.sqlite`，Zstd）** | **每 10 单元约 1.9–2.5 MB**（10 万字整书约 **25–33 MB**；10 本 × 10 单元合计 `25.24 MB`） |
| **常驻内存与显存占用** | **约 20–28 MB** 进程级共享词典索引与缓存（`ExactExistenceIndex` + `CompactMetaCache`）；本地启用 GiNZA FP16 时占用 **~1.0 GiB** 显存 |

---

## 架构总览

ReadUX 在**桌面端应用（Tauri 2）**与**正式静态 Web 运行时（`readux-wasm`）**之间复用同一套 Rust 语言学计算核心：

```mermaid
flowchart LR
    UI["Vue 3 + D3/SVG 阅读器界面"] --> Service["统一前端服务契约 (reader.ts / nlp.ts)"]
    Service -->|桌面端| Tauri["Tauri 2 宿主 (src-tauri)"]
    Service -->|浏览器端| WasmDriver["WebWasmCloudDriver + Worker"]

    Tauri --> Core["readux-core (会话调度 / SQLite / Cache v2 / .kdict)"]
    Core --> NLP["readux-nlp (L1–L9 纯 Rust 分析管线)"]
    Core --> Ginza["GiNZA Python Provider (可选本机进程)"]

    WasmDriver --> Wasm["readux-wasm (readux-nlp + EPUB + .kdict 适配器)"]
    WasmDriver --> LocalWeb["浏览器 OPFS & IndexedDB (BYOB / BYOD)"]
    WasmDriver -.-> Server["控制面服务 (server/ — 状态同步与批处理队列)"]
```

### Workspace 目录结构

| 路径 | 职责 |
| --- | --- |
| [`crates/readux-nlp`](crates/readux-nlp) | 纯 Rust 语言分析核心：正文准备、UniDic/Vibrato 分词、GiNZA 对齐、模块化 L4 活用状态机（`morphology_machine/`）、L7 词组/小句结构图（`phrase/`）、L9 句级解释（`construction/`、`construction_relations/`）与统一导出。 |
| [`crates/readux-core`](crates/readux-core) | 应用核心：`EPUB/Markdown` 导入、`DocumentPlan` 与 `DocumentSession`、`cache_v2` Zstd 缓存、`ExactExistenceIndex`、统一 `DictionaryLookupBackend` 与 SQLite/`.kdict` 引擎（`dictionary/{targets,lookup,kdict}/`）、SQLite 书库/状态与 `readux-nlp` CLI。 |
| [`crates/readux-wasm`](crates/readux-wasm) | 面向浏览器的 `wasm32-unknown-unknown` 绑定，在 Web Worker 中执行共享分析、段落 `SHA-256`/`SimHash` 指纹及 OPFS `.kdict` 读取。 |
| [`crates/readux-quality-audit`](crates/readux-quality-audit) | 回归对比与基准测试 crate（默认从 workspace 编译排除，归入 `P9` 按需恢复）。 |
| [`src-tauri`](src-tauri) | Tauri 2 桌面宿主、原生命令注册、`ReaderEngine` 与桌面便携/安装包构建配置。 |
| [`src`](src) | Vue 3 + TypeScript 前端：书架、滚动与分页阅读器（`composables/reader/{scroll,paged}/`、`ReaderExplanationDock`）、共用句法 SVG 渲染层（`SyntaxOverlaySvg`、`reader/syntax/overlayLayout/`）、Web/WASM 运行时驱动（`services/webWasm/`）、L7 句法观察台（`l7-inspector.html`）、D3 图组件与语法指南。 |
| [`server`](server) | Node.js 控制面原型：网关鉴权校验、增量状态同步与去重批处理推理工单队列。 |
| [`configs`](configs) | 活用规则源文件（`configs/unidic-nlp/morphology/source/`）、编译产物 `morphology.json` 及内置语法词条。 |
| [`scripts`](scripts) | 开发资源拉取、活用/语法编译、静态书库与 EdgeOne 构建、验证及打包脚本。 |

### 桌面端与正式静态 Web 形态

- **桌面完整版与轻便版（`~35 MB` Desktop Lite，规划中）**：完整版支持本机 UniDic 与可选 Python/GiNZA 运行时；Desktop Lite 移除本地 Python/CUDA 依赖以减少磁盘与内存占用。
- **正式静态 Web（EdgeOne + `readux-wasm`，BYOB + BYOD）**：用户自行将 EPUB/TXT 文件与 `.kdict` 词典导入浏览器 **OPFS**（未导入时回退至开源基础词典）。去排版的段落级 `SHA-256` 用于精确匹配预分析注解池，不在静态 CDN 托管受版权保护书籍正文；`SimHash` 用于检测并提示存在相似预分析版本。

---

## 路线图进度

项目同步追踪桌面重构里程碑（[docs/TODO.md](docs/TODO.md) 中的 `P0–P10`）与四阶段产品规划（[docs/language_analysis_and_product_roadmap.md](docs/language_analysis_and_product_roadmap.md)）：

| 阶段 / 轨道 | 覆盖范围 | 当前状态 |
| --- | --- | --- |
| **`P0–P7` 核心基线** | 统一结果协议、GiNZA 接入、来源对齐、增量文档会话、L4 活用链、多词典矩阵、书库导入、阅读器与 `reader-state.sqlite` | **已实现** |
| **L7 与全链路性能优化** | L7 句法分析接入主阅读器（`src/reader/syntax/`）、`cache_v2` Zstd 缓存、精确微索引、多核调度与 Colab 批量预分析管线 | **已实现** |
| **Phase 0.5（整合与清洗）** | `readux-wasm` / `server/` 集成测试、多书语料 L7 长尾边界清洗、虚拟滚动行高重测与窄屏抽屉显示优化 | **进行中** |
| **Phase 1（`L8` + 句法折叠）** | `case_dep.rs`（UD 关系细化、助词叠加栈、隐含主语推导）、句法折叠缩骨器、全书首次注音记忆与人物设定集 | **规划中** |
| **Phase 2（`L9` + `.rkpack`）** | `pattern.rs` 四阶段构式匹配器、`ClauseFoldingHint`、150–250 条 C1–C6 构式规则集与签名 `.rkpack` 拆分 | **规划中** |
| **Phase 3（阅读容器 + Anki）** | `vertical-rl` 竖排与 CSS Columns 分页、Concordancer 共现检索、自他/复合动词矩阵、`i+1` 导览与 Anki 双向同步 | **规划中** |
| **Phase 4（`P8`、Lite 与云服务）** | Web/WASM 手动选区与预分析分片集成、Desktop Lite、`P8` 上下文 LLM 消歧、外部 OAuth/对象存储/Colab/GPU 联调 | **规划中** |
| **`P9` 质量回归与诊断** | 恢复 `readux-quality-audit` 版本对比执行器、界面及端到端性能基准测量 | **按需单列** |

---

## 快速开始

### 前置要求

- **Rust**（`stable`）、**Node.js** `20+`、**Python** `3.11+` 及 Tauri 2 平台编译依赖（Windows 需 MSVC + WebView2；Linux 需 `libwebkit2gtk-4.1-dev` 等）。
- 安装并登录 **[GitHub CLI (`gh`)](https://cli.github.com/)**（`gh auth login`），用于从仓库 Release `resources-v1` 拉取预编译 UniDic Vibrato 词典。

### 初始化与资源准备

```bash
# 1. 克隆仓库
git clone https://github.com/OsakaLOOP/ReadUX.git
cd ReadUX

# 2. 安装前端依赖
npm ci

# 3. 拉取预编译 UniDic CWJ/CSJ Vibrato 词典（来自 release resources-v1）
npm run setup:dev

# 可选：创建 experiments/ginza311 虚拟环境并安装 GiNZA（用于完整句法与依存分析）
python -X utf8 scripts/setup_dev_resources.py --with-ginza
```

### 按模块开发与调试

- **`readux-nlp`（词法、活用与句法管线）**：
  ```bash
  npm run morphology:check
  cargo test -p readux-nlp --lib
  ```
- **`readux-core` 与 `readux-nlp` CLI（分析服务、词典查询、EPUB 与 stdio 协议）**：
  ```bash
  cargo test -p readux-core --lib
  cargo run -p readux-core --bin readux-nlp -- inspect cwj "七日は警察署へ向かった。"
  cargo run -p readux-core --bin readux-nlp -- stdio
  ```
- **`readux-wasm` 与 Web 控制面**：
  ```bash
  npm run wasm:build
  npm run test:backend
  npm run web:dev
  ```
- **`tauri-app`（桌面应用）**：
  ```bash
  # Windows（含 target/ 缓存体积检查）
  npm run dev

  # 跨平台 Tauri 开发入口
  npm run dev:tauri
  ```
- **前端界面与 L7 句法观察台**：
  ```bash
  npm run test:ui
  npm run l7:dev
  ```

Windows 便携包通过 `npm run insider` 构建，产物位于 `packages/ReadUX-insider-portable-win64.zip`。

---

## 文档导航

- [文档总索引](docs/README.md) — 现行架构、语言分析与各应用模块索引。
- [Agent 工程指引](AGENTS.md) — Context 控制边界、常用命令、双端协同与 Commit 规范。
- [开发说明](docs/development.md) — 资源路径、CLI/stdio 协议、规则维护、快照生成与打包流程。
- [总体架构](docs/architecture.md) — 现有系统组成、分析调用链、活用状态机与数据所有权。
- [语言分析与产品总体规划](docs/language_analysis_and_product_roadmap.md) — 产品路线图、AST 扩展功能与 `Phase 0.5–4` 排期。
- [正式静态 Web 与 WASM 架构](docs/web_wasm_architecture.md) — `readux-wasm` 模块边界、OPFS `.kdict` 按块读取与 `SHA-256`/`SimHash` 协议。
- [实施追踪与待办](docs/TODO.md) — 已交付基线（`P0–P7`、`L7`、`L9 v2.0`）与后续 `Phase 0.5–4` 待办。
- [贡献指南](CONTRIBUTING.md) — 协作流程及代码与规则词条的授权边界。

---

## 许可与版权边界

- **软件源代码（[LICENSE](LICENSE)、[NOTICE](NOTICE)）**：采用 **Apache License, Version 2.0**（涵盖 `crates/`、除 `src/grammar-guide/` 外的 `src/`、`src-tauri/`、`server/` 与 `scripts/`）。
- **原创规则、词条与指南内容（[LICENSE-CONTENT.md](LICENSE-CONTENT.md)）**：**保留所有权利（All Rights Reserved）**（涵盖 `configs/unidic-nlp/morphology/`、`configs/grammar/`、`crates/readux-core/resources/grammar/`、`src/grammar-guide/` 与自研 `starter.kdict`）。允许随本仓库源码编译及在本地用于个人非商业学习与研究；未经书面许可禁止提取、修改再分发或用于商业用途。
- **第三方资源（[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)）**：UniDic、GiNZA/Sudachi、Vibrato 及第三方 `.kdict` 词典各自遵循其原版权方许可与声明。
