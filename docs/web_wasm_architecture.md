# ReadUX 正式静态 Web 与 WASM 运行时架构设计

更新日期：2026-11-27。本文档为正式静态 Web 生产部署的工程设计规范，与[语言分析与产品总体规划](language_analysis_and_product_roadmap.md)第 7 章配套，重点明确**与原有测试用静态站点的独立隔离边界**、**`readux-wasm` 核心拆分与浏览器运行时设计**、**段落级纯文本指纹（SHA-256 / SimHash）协议**、**OPFS 词典块读取与适配器复用**，以及**以 EdgeOne 静态构建为主体、外部 OAuth/邮件网关与极简工单后端协同**的完整架构。

---

## 1. 模式隔离与系统定位

### 1.1 原有静态测试站点与正式静态 Web 的独立边界

仓库现有的静态快照方案（见 [static_library.md](static_library.md)）服务于前端 UI 回归验证、L7 句法观察台（`/l7-inspector.html`）以及预设示范书预览，**必须保持独立运行且不被正式 Web 架构破坏或覆盖**。两套运行模式通过构建入口与前端服务路由彻底隔离：

| 对比维度 | 原有静态测试版（`StaticSnapshotMode`） | 正式静态 Web 版（`WebWasmMode`） |
| :--- | :--- | :--- |
| **定位与用途** | 内部测试、预览、回归验证、L7 观察台 | 面向终端用户的正式商用静态 Web 部署（EdgeOne Pages） |
| **前端入口与驱动** | 保持 [staticLibrary.ts](file:///d:/PROJ/GIT/kotoclip/src/services/staticLibrary.ts) 与 [staticAnalysis.ts](file:///d:/PROJ/GIT/kotoclip/src/services/staticAnalysis.ts) 原样独立 | 新增 `WebWasmCloudDriver`，实现与桌面端 Tauri 等价的 `nlpRequest` / `readerRequest` 契约 |
| **构建模式与命令** | 保留 `npm run frontend:dev`、`npm run l7:dev`、测试快照构建脚本 [generate_static_library.py](file:///d:/PROJ/GIT/kotoclip/scripts/generate_static_library.py) | 独立构建标识（如 `VITE_READUX_WEB_MODE=wasm`）与正式 EdgeOne 生产发布流水线 |
| **资源来源与合规** | 读取预烘焙的 `public/library/` 测试快照（含预生成 `queries/*.json.gz`） | **BYOB + BYOD**：不托管受版权书目正文与商业词典；用户自行导入 EPUB/TXT 与 `.kdict`，静态侧仅分发公开资源与去标识化冻结注解索引 |
| **后处理与交互** | 仅消费静态快照，禁用导入、禁用手动选区 `analyze_routed` | 运行 `readux-wasm`（Web Worker），恢复手动范围选择、本地全文检索、OPFS 词典解析与桌面级 L4–L9 交互 |

### 1.2 总体四方协作架构

正式 Web 系统由 **EdgeOne 静态分发层**、**浏览器 WASM 本地运行时**、**极简后端控制面** 与 **外部 OAuth/邮件网关** 四部分组成：

```mermaid
flowchart TB
    subgraph EdgeOne["EdgeOne Pages 静态构建与边缘 CDN（主分发载体）"]
        AppShell["Vue 3 正式前端 + readux-wasm (.wasm / worker.js)"]
        PublicPacks["签名 .rkpack 规则包 + 裁剪版 UniDic 词法包 + JMdict 开源回退包 + 示范书/语法指南"]
        FrozenStatic["静态冻结产物分片: frozen-v1/sha256/*.pack + frozen-v1/simhash/*.idx"]
    end

    subgraph Browser["浏览器本地运行时（Web Worker + OPFS + IndexedDB）"]
        Driver["WebWasmCloudDriver (统一服务接口)"]
        WasmWorker["ReaduxWasmWorker (readux-wasm)"]
        OPFS["OPFS: 用户导入 EPUB / 自备 .kdict / ExactIndex / UniDic 缓存"]
        IDB["IndexedDB: 词法状态 / 阅读进度 / 摘录 / Sync Outbox"]
        Driver <--> WasmWorker
        WasmWorker <--> OPFS
        Driver <--> IDB
    end

    subgraph ExtGW["外部 OAuth 与邮件网关（接口边界预留，具体协议待补充）"]
        OAuthGW["外部 OAuth 登录与身份认证网关"]
        MailGW["外部邮件投递网关"]
    end

    subgraph Backend["极简后端控制面（仅动态调度与状态同步）"]
        SessionAuth["网关令牌校验 & 用户权益 (Entitlements) / 管理台"]
        SyncAPI["跨端增量状态同步 API & 私有空间预签名"]
        TicketQueue["工单队列管理 (按 para_sha256 去重排队 / 配额预扣)"]
        ColabSched["定时 / 满队列调度器 -> Colab L4/A100 推理"]
        IngestRebuild["冻结产物入库校验 -> 提交触发 EdgeOne 重建 -> 调用邮件网关"]
    end

    EdgeOne -->|"静态资源 & 冻结分片 CDN 直连"| Driver
    Browser <-->|"登录跳转 / Token 获取"| OAuthGW
    Driver -->|"携带网关身份令牌"| SessionAuth
    Driver --> SyncAPI
    Driver --> TicketQueue
    TicketQueue --> ColabSched
    ColabSched --> IngestRebuild
    IngestRebuild -->|"Git Commit / Deploy Hook"| EdgeOne
    IngestRebuild -->|"投递构建就绪通知"| MailGW
    MailGW -.->|"发送提醒邮件"| Browser
```

---

## 2. `readux-wasm` 架构拆分与浏览器运行时设计

### 2.1 Cargo Workspace 分层拆分方案

核查现有仓库结构：
- [readux-nlp](file:///d:/PROJ/GIT/kotoclip/crates/readux-nlp/Cargo.toml) 仅依赖 `serde`、`serde_json`、`sha2`、`thiserror`、`csv` 与 `vibrato`，属于纯 Rust 计算 crate，可直接以 `wasm32-unknown-unknown` 为编译目标；
- [readux-core](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/Cargo.toml) 当前耦合了桌面独占依赖（`rusqlite`、`windows-sys`、`providers.rs` 外部 Python 子进程、`std::fs` 路径扫描）。

为保持桌面端与 Web 端的核心逻辑同源一致，将 `readux-core` 的纯计算与内存流模块抽离至中间共享层（`crates/readux-shared` 或在 `readux-core` 中以 `--no-default-features --features wasm-core` 条件编译控制），并新增 **`crates/readux-wasm`** 作为面向浏览器的 `cdylib`（通过 `wasm-bindgen` 导出）：

| 所属原模块 | 在 WASM 中的处置方式 | 依赖与技术边界说明 |
| :--- | :--- | :--- |
| **`readux-nlp` 全量模块** | **直接整库复用** | 包含 `prepare`、`routing`、`kyujitai`、`ruby`、`morphology`、`morphology_machine`、`adverb`、`phrase`、`unify`、`projection` 等 L1–L9 核心管线 |
| [import/epub.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/import/epub.rs) | **抽离复用（内存流接口）** | `zip::ZipArchive<R: Read + Seek>` 与 `roxmltree` 均为纯 Rust，只需将 `Path` 入参改为 `Cursor<&[u8]>`（或流式切片读取），即可在浏览器内存解析用户 EPUB |
| [reader_markdown.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/reader_markdown.rs) | **直接复用** | `compile_analysis_text` 仅依赖 `regex`（纯 Rust），保证浏览器生成的 `analysisText` 与桌面端字符级一致 |
| [document_plan.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/document_plan.rs) | **直接复用** | `DocumentPlan::new`（`UNIT_CHARACTERS = 768`、`CONTEXT_CHARACTERS = 192`）依赖 `unicode-segmentation`，保证切分单元边界与桌面端同构 |
| [dictionary/adapters/*](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/dictionary/adapters/mod.rs) | **直接复用** | 保留 `daijirin`、`shogakukan`、`crown`、`common` 全部适配器及 `html.rs` / `bubble_html.rs` / `presentation.rs` / `model.rs` |
| [dictionary/exact_index.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/dictionary/exact_index.rs) | **抽离复用（内存/字节加载）** | `ExactExistenceIndex`（`RDXEX001` 128-bit 双指纹 + 24-bit 路由位图）与 `rusqlite` 解耦，改为从 OPFS/内存字节流加载构建 |
| [dictionary/targets.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/dictionary/targets.rs) & `lookup.rs` | **抽象 Trait 后复用核心算法** | 将 SQL 查询点抽离为 `DictionaryBackend` Trait；多粒度发现、`lookup_matrix_profiled` 排序与形态证据聚合逻辑全量复用 |
| `providers.rs` / `frozen_sources.rs` / `analysis_cache.rs` / `reader_state.rs` | **保留在桌面端 `readux-core`** | 桌面端独有的本地 Python 子进程管理与本机 SQLite 持久化层，WASM 端由 OPFS/IndexedDB 驱动替代 |

### 2.2 核心抽象 Trait 与异构存储适配

```rust
/// 词典查询后端抽象：桌面端由 SqliteDictionaryBackend 实现，WASM 端由 OpfsKdictBackend 实现
pub trait DictionaryBackend {
    fn contains_exact_batch(&self, keys: &[String]) -> Result<Vec<ExactRouteMask>, String>;
    fn load_target_metadata_batch(
        &self,
        keys: &[String],
    ) -> Result<HashMap<String, Vec<TargetMetaEntry>>, String>;
    fn lookup_entries_by_key(
        &self,
        dict_idx: usize,
        key_kind: KeyKind,
        normalized_value: &str,
    ) -> Result<Vec<RawDictRecordMeta>, String>;
    fn read_definition_block(&self, dict_idx: usize, block_id: u32) -> Result<Vec<u8>, String>;
}
```

- 在 WASM 端，`OpfsKdictBackend` 通过 Worker 内注入的 JS Host Bridge（直接调用同步 `FileSystemSyncAccessHandle.read`）读取 `.kdict` 单个压缩块，避免把数百 MB 词典全量读入 WASM 线性内存。

### 2.3 Web Worker 运行时与内存管理

1. **独立专用 Worker（`ReaduxWasmWorker`）**：
   - `FileSystemSyncAccessHandle` 仅在 Web Worker 中可用且为同步排他锁访问；将 `readux-wasm` 运行在独立 Worker 内，既可支撑 OPFS 同步块读取，又不会阻塞浏览器 UI 主线程的排版与滚动。
   - 借助浏览器 `DecompressionStream('gzip')`（或 WASM 内 `flate2`）解压静态冻结分片与 `.rkpack`。
2. **线性内存预算与生命周期控制（`wasm32` 4 GB 寻址与浏览器实战上限）**：
   - **UniDic 词法词典按需加载**：仅当遇到未命中 `para_sha256` 冻结产物的单元或触发未知文本手动选区时，才从 EdgeOne CDN 拉取裁剪版现代日语 UniDic Vibrato 词典（并缓存至 OPFS），分析完成后支持按空闲超时释放 Vibrato 词典实例内存，常驻阅读仅需维护轻量的 `ExactExistenceIndex`（数十 MB）与活跃视口单元（`MAX(4, visible_chunks)`）。
   - **数据跨线程传递优化**：长文本、EPUB 原始字节流与大体积 `.kdict` 通过 `Transferable` (`ArrayBuffer`) 零拷贝移交 Worker，避免主线程与 Worker 之间发生结构化克隆（Structured Clone）内存峰值翻倍。

### 2.4 WASM Worker 对外统一命令集

`WebWasmCloudDriver` 通过 Promise RPC 调用 `ReaduxWasmWorker`，对外维持与桌面端 `AnalysisEngine` / `DocumentSession` 对等的协议契约：

| 命令名称 | 职责与数据流 | 对应桌面端能力 |
| :--- | :--- | :--- |
| `wasm_import_book` | 接收用户拖入的 EPUB/TXT `ArrayBuffer`，内存解析生成 `ReaderDocument`、图片 Blob URL 与 `DocumentPlan`，并持久化至 OPFS | `reader_import` + `DocumentPlan::new` |
| `wasm_compute_fingerprints` | 按自然段剥离排版并计算全书 `(para_sha256, para_simhash)` 列表 | 段落指纹管线（Web 专有前置步） |
| `wasm_mount_kdict` / `wasm_unmount_dict` | 扫描 OPFS `.kdict`（或开源回退包）构建 `ExactExistenceIndex` 与轻量键索引 | `bundle::prepare_dictionary_sources` |
| `wasm_open_document` / `wasm_request_range` | 针对当前可见字符区间，结合 OPFS/EdgeOne 拉取的冻结产物与 `.rkpack`，实时执行 `unify_with_sources` + L4–L9 后处理 + `lookup_targets_group_for` | `open_document` / `request_range` |
| `wasm_analyze_selection` | 承接手动选区（合并拖动 / `Shift` 自由范围），生成 `selectionDocument` 与 `mergedLookupTarget` | `analyze_routed` + `mergedLookupTarget` |
| `wasm_query_lookup_document` / `wasm_search` | 在挂载的用户词典与开源回退词典中按表记矩阵查询，按需解压 `definition_block` 并调用适配器结构化渲染 | `query_lookup_document` / `search` |
| `wasm_concordance_query` / `wasm_build_apkg` | 基于本地 OPFS 书库索引执行全书句法/格搭配共现检索，并生成 Anki `.apkg` 导出包 | 共现检索 & Anki 导出 |

---

## 3. 段落级纯文本指纹与预推理资源匹配协议

### 3.1 标准化口径：段落级 · 纯文本 · 忽略排版差异

不同来源的同一日语作品（青空文库、商业 EPUB 各个发行版、TXT 转换版）存在大量HTML 标签、`<ruby>` 注音、全/半角空白、换行缩进与装饰符号差异。为使 `SHA-256` 与 `SimHash` 彻底免疫排版变化：

1. **提取粒度**：在 `compile_analysis_text` 产出的自然段（Paragraph）边界上逐段提取；单字/极短行（如低于最小字符阈值，例如 `< 8` 个有效非标点字符的独立章节标题或空行）不单独触发 SimHash 召回，仅作 `para_sha256` 或跟随所在章节上下文。
2. **去排版规范化函数 `normalize_paragraph_for_fingerprint(raw_para: &str) -> String`**：
   - 剥离全部内联 HTML 标签及 `漢字《かな》` / `<ruby><rt>` 中的注音文本，仅保留正文基底字符；
   - 执行 Unicode NFC 规范化；
   - 剔除所有 Unicode `White_Space` 字符（半角空格、全角空格 `\u{3000}`、`\t`、`\r`、`\n`）；
   - 剔除纯排版性装饰字符（如行首项目符号、重复虚线分隔符、旁注修饰符），保留实际汉字、假名、数字、字母与核心标点。

### 3.2 `SHA-256` 精确匹配 vs `SimHash` 相似版本提醒

```mermaid
flowchart TD
    Import["用户本地导入 EPUB/TXT -> 段落标准化纯文本"] --> Calc["WASM 计算每段 para_sha256 & 64-bit para_simhash"]
    Calc --> FetchPrefix["按 para_sha256 前缀从 EdgeOne 静态分片拉取匹配索引"]
    FetchPrefix --> HitCheck{"段落 para_sha256 命中?"}
    HitCheck -- "是" --> LoadFrozen["拉取对应静态冻结产物 -> WASM unify_with_sources 高精度渲染"]
    HitCheck -- "否" --> SimCheck["对未命中段落查询 EdgeOne 静态 simhash 桶索引 (d_H <= 3)"]
    SimCheck --> SimFound{"全书存在高比例相似段落指向同一预推理书目?"}
    SimFound -- "是 (如 >= 60% 段落相似)" --> AlertUser["向用户弹出相似版本提醒:\n云端可能存在另一排版/修订版的完整预推理资源\n建议重新下载该版本文件导入; 或确认提交当前缺失段落工单"]
    SimFound -- "否" --> LocalRead["立即以 WASM 轻量词法模式打开阅读 (支持手动选区查词)"]
    AlertUser --> LocalRead
    LocalRead --> SubmitOpt["用户可选: 一键将未命中 para_sha256 段落提交至后端推理工单"]
```

- **严格对齐原则**：
  - 只有 **`para_sha256` 完全一致**的段落，才加载其冻结 `SourceArtifact` 与 `FrozenUniDicSource` 并在 `unify_with_sources` 中组装 L4–L9 结构。
  - **`para_simhash` 不用于直接映射或强行迁移异版本的注解坐标**，仅作为版本查重信号向用户发出提醒，避免字词微改造成不可控的标注错位，同时防止用户误将近似版本当全新书提交导致工单算力浪费。

### 3.3 EdgeOne 静态冻结分片存储结构

为完全由 EdgeOne Pages 静态 CDN 高效分发，公共预推理产物按内容摘要前缀分桶打包（与测试用 `public/library/` 物理隔离，置于独立路径如 `frozen-v1/`）：

```text
frozen-v1/
  manifest.json                  # 当前静态冻结库版本号、分桶规则 (prefix_len=2)、统计摘要
  sha256/
    <2-hex>.idx.bin              # 该前缀下所有可用 para_sha256 -> pack_file_id + offset 索引
    <pack_id>.msgpack.gz         # 按 ~512 KiB–1 MiB 打包的冻结段落产物 (FrozenUniDicSource + SourceArtifact)
  simhash/
    buckets.bin.gz               # 4×16-bit Multi-Index Hashing 倒排桶: subkey -> [(book_sig_id, para_simhash)]
    book_hints.json.gz           # 非原文脱敏书目版本特征摘要 (仅含段落数、版本指纹与特征提示，不含出版物全文)
```

---

## 4. 手动选区恢复与桌面级交互统一

### 4.1 现行静态模式限制的根因与解除方案

在现行 [ReaderDocumentView.vue](file:///d:/PROJ/GIT/kotoclip/src/components/reader/ReaderDocumentView.vue#L2827-L2863) 中，当用户拖动合并多个胶囊或按住 `Shift` 自由拖选字符范围（经 [mergeLookup.ts](file:///d:/PROJ/GIT/kotoclip/src/reader/mergeLookup.ts) 的 `constrainMergeRange` 约束边界）时，逻辑判断 `!isStaticReader` 才调用 `nlpRequest({ command: "analyze_routed", ... })` 以获取 `selectionDocument` 与 `mergedLookupTarget`。旧静态测试模式因缺乏本地分析引擎而被迫跳过该步，导致手选词形无法还原原形与活用链。

在 `WebWasmMode` 下，解除该限制并执行双通道实时还原：

1. **快速通道（优先复用已加载单元上下文）**：
   - 若用户手选范围完全落入当前已加载的 `UnifiedDocument` 单元内，WASM `wasm_analyze_selection` 直接根据选中起止偏移截取区间内的 UniDic 词素与 `SourceArtifact` 上下文（若存在），局部重跑 L4 活用状态机与 `mergedLookupTarget` 聚合，耗时 `< 2 ms`。
2. **即时词法通道（未命中冻结产物或跨单元边界）**：
   - 若当前段落处于轻量词法模式或选区跨越既有词素切分边界，WASM Worker 对选区及其前后各半句上下文即时运行 Vibrato 分词 + L4 活用状态机，构建完整 `selectionDocument`（含 `morphemes`、`morphology.chains` 与 `lookup_forms`）。
3. **统一查词与气泡投影**：
   - 前端拿到 `selectionDocument` 后，与其他词条一样完整渲染 `ReaderMorphologyGraph` / 活用气泡，并以还原后的 `lookup_forms` 调用 `wasm_search_dictionary` 查询用户 OPFS 词典或开源回退词典，同时支持保存为 `SavedSelection` 摘录并同步至云端。

### 4.2 全量交互对齐清单

| 交互能力 | 实现方式 |
| :--- | :--- |
| **竖排排版（`vertical-rl`）与分页** | 共享同一套 `RichDocumentAST` 与 CSS Columns 排版组件，WASM 产出的字符坐标与桌面端一致 |
| **L7/L8/L9 句法弧线、折叠缩骨器与助词栈** | WASM 端实时输出完整 L7–L9 结构，复用 `ParagraphSyntaxOverlay`、`LogicalSentenceDrawer` 与 `src/reader/syntax/` |
| **全文查找（`Ctrl+F`）与书内共现检索** | 在 Worker 内存中直接遍历已编译的 `prepared.text` 与 OPFS 倒排索引 |
| **Anki 导出闭环** | 浏览器本地导出结构化 JSON 或打包生成 `.apkg`；支持通过配置开关请求用户本机 `http://127.0.0.1:8765`（AnkiConnect） |

---

## 5. 浏览器端 OPFS 词典存储、适配器与开源回退

### 5.1 `.kdict` 零膨胀按块读取架构

桌面端 [bundle.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/dictionary/bundle.rs) 将 `.kdict` 解压导入本机 SQLite 数据库会产生约 2 倍存储膨胀。浏览器端利用 **OPFS（Origin Private File System）** 与 **`FileSystemSyncAccessHandle`** 实现原地读取：

1. **文件存储布局（OPFS `/dicts/` 目录）**：
   - `/dicts/<bundle_id>.kdict`：用户上传的原始 `.kdict` 文件（或浏览器端将用户 `.mdx`/`.txt` 流式转码生成的 `.kdict`）。
   - `/dicts/<bundle_id>.keys.bin`：首次挂载时单次顺序扫描 `.kdict` 头部提取的紧凑键表（`entries` 偏移表、`entry_keys`、`aliases` 及 `definition_block_id / offset / length` 定位元组）。
   - `/dicts/exact-index.v1.bin`：与 [exact_index.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/dictionary/exact_index.rs) 完全同构的 `RDXEX001` 路由位图索引，使 WASM `targets::build_profiled` 无需扫描词典正文即可完成词典目标构建。
2. **按需解压查询**：
   - 查词命中后，根据 `definition_block_id` 通过 `FileSystemSyncAccessHandle.read(buf, { at: block_offset })` 读取单个 zlib 压缩块并在内存解压提取切片，由 Worker 内置适配器实时解析返回，同时在 Worker 内存维护容量为 64 个块的 LRU 缓存。

### 5.2 特定词典适配器保留与开源基础词典回退

1. **内置适配器全量编译入 WASM**：
   - [adapters/mod.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/dictionary/adapters/mod.rs) 路由逻辑原样保留在 `readux-wasm` 中：`大辞林`（`daijirin.rs`）、`小学館/小学馆`（`shogakukan.rs`）、`CROWN/Crown`（`crown.rs`）以及通用安全清洗回退（`common.rs`）。
   - 前端直接复用 [DictionaryContent.vue](file:///d:/PROJ/GIT/kotoclip/src/components/dictionary/DictionaryContent.vue) 与各专属 CSS（`daijirin.css`、`shogakukan.css`、`crown.css`、`generic.css`）。
2. **开源基础词典默认回退**：
   - **数据源与许可**：静态站点按需加载基于 **JMdict / EDICT2**（EDRDG 发布，遵循 **CC BY-SA 4.0**）精简转换的 `.kdict` 分片包，合并 [create_starter_dict.py](file:///d:/PROJ/GIT/kotoclip/scripts/create_starter_dict.py) 词条及内置《ReadUX 助词/助动词语法词条》。站点页脚与设置面板保留完整的 EDRDG 署名与 CC BY-SA 4.0 许可声明。
   - **回退策略**：优先查询用户自行上传且启用的 `.kdict`（遵循 `readux.reader.dictionaryOrder`）；仅当用户未上传自定义词典或所有自定义词典均未收录当前目标时，自动展示开源回退结果并标注 `[开源基础词典 · JMdict]`。

---

## 6. 极简后端、外部 OAuth/邮件网关边界与 Colab 工单调度

### 6.1 外部 OAuth 与邮件网关抽象边界（接口占位，待补充具体协议）

系统不在 ReadUX 后端内自建重型身份提供商或自建 SMTP 发信集群，**OAuth 登录认证与邮件提醒统一对接用户指定的外部网关**。ReadUX 后端仅定义如下抽象边界契约（具体端点路径、签名算法与字段格式待外部网关说明提供后对齐落地）：

| 外部网关接口边界 | 调用方向 | 交互职责与最小数据契约 |
| :--- | :--- | :--- |
| **`ExternalOAuthGateway`** | 前端/桌面端 ↔ 外部网关；外部网关/前端 → ReadUX 后端 | 完成用户第三方或统一 OAuth 认证；ReadUX 后端仅校验网关签发的身份令牌/断言（提取稳定 `external_uid`、显示邮箱摘要及凭证有效期），映射为 ReadUX 内部 `user_id` 与权益档位（`free`/`plus`/`pro`）。 |
| **`ExternalMailGateway`** | ReadUX 后端 → 外部网关 | 当某批次推理工单经 Colab 入库并触发 EdgeOne 静态构建发布就绪后，ReadUX 后端向网关发送通知载荷（关联 `external_uid` / 接收标识、工单完成摘要、命中版本提示与跳转入口 URL），由外部网关完成实际邮件渲染与投递。 |

### 6.2 后端核心职责与状态流转

极简后端仅承载以下四项核心状态与调度服务：

1. **权益映射与基础管理**：基于 `external_uid` 维护订阅档位、`buyout_snapshot`、token 配额与私有存储配额；管理台支持配额调整、异常刷库封禁及 `.rkpack` 发布。
2. **跨端增量状态同步**：接收客户端 Outbox 增量推送，同步词汇熟悉度（累加曝光）、阅读进度、摘录笔记与偏好设置，并为 Plus/Pro 私有书架与 `.kdict` 下发对象存储预签名上传/下载链接。
3. **推理工单队列管理（过渡期核心）**：
   - `POST /v1/tickets`：接收缺失段落的 `{ para_sha256, normalized_text, token_estimate }`，校验并预扣用户配额；按 `para_sha256` 在工单表做全局去重（相同段落仅排队一次，关联多个 `ticket_id`）。
   - **触发条件（定时 + 满队列）**：后台调度器按**定时巡检**（如固定周期）或**队列积压水位**（待算 token 达到设定阈值）唤醒 Colab 批处理作业，拉取去重后的 `colab_units.jsonl.gz` 执行 `ja_ginza_bert_large`。
4. **入库提交触发 EdgeOne 重新构建与邮件通知**：
   - Colab 回传冻结包后，后端执行 `SourceArtifact::validate` 与摘要核对，将新产出的段落注解合入静态冻结仓库（更新 `frozen-v1/sha256/` 与 `frozen-v1/simhash/` 分片清单），并**立即物理删除工单队列中的临时原文文本**；
   - 后端自动提交变更至托管仓库或调用 **EdgeOne Pages Deploy Hook** 触发静态重新构建；
   - 待收到 EdgeOne 构建部署就绪状态（或构建完成回调）后，结算扣减用户 token 并调用 **`ExternalMailGateway`** 向相关工单用户发送完成提醒邮件。
