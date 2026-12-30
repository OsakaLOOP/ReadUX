# ReadUX 正式静态 Web 与 WASM 运行时架构设计

更新日期：2026-12-30。本文档为正式静态 Web 生产部署（`WebWasmMode`）的工程架构规范，对应仓库当前已落地的 `readux-wasm` 核心引擎、纯化 Analysis Worker 池 + 单份 `.kmeta` Dict Worker 拓扑（`ensureAnalysisReady` 与 `ensureDictReady` 启动解耦，首屏 `open_document` 不等待 OPFS 词典挂载）、单本 `.kmeta.bin`（`dict.worker.ts` 并发读取侧车）与 `.kidx.bin` 侧车缓存、事件驱动推流调度、IndexedDB 闭包 Gzip 缓存（脱离词典签名、单事务 `idbGetUnitCacheBatch` 批量点查并移除 `getAllKeys()` 全表扫描）及阅读器 `lookup_revision` 增量热更新。相关查词架构见 [lookup_architecture_refactoring.md](lookup_architecture_refactoring.md)。

---

## 1. 模式隔离与系统定位

### 1.1 原有静态测试站点与正式静态 Web 的独立边界

仓库现有的静态快照方案（见 [static_library.md](static_library.md)）服务于前端 UI 回归验证、L7 句法观察台（`/l7-inspector.html`）以及预设示范书预览，保持独立运行且不被正式 Web 架构覆盖。两套运行模式通过构建入口与前端服务路由隔离：

| 对比维度 | 原有静态测试版（`StaticSnapshotMode`） | 正式静态 Web 版（`WebWasmMode`） |
| :--- | :--- | :--- |
| **定位与用途** | 内部测试、预览、回归验证、L7 观察台 | 面向终端用户的正式商用静态 Web 部署（EdgeOne Pages） |
| **前端入口与驱动** | 保持 [staticLibrary.ts](file:///d:/PROJ/GIT/kotoclip/src/services/staticLibrary.ts) 与 [staticAnalysis.ts](file:///d:/PROJ/GIT/kotoclip/src/services/staticAnalysis.ts) 独立 | [webWasmDriver.ts](file:///d:/PROJ/GIT/kotoclip/src/services/webWasmDriver.ts)（入口转发）及 `src/services/webWasm/{workerPool,sessionManager,vaultStorage,frozenStore,router,stateStore,types}.ts` 实现与桌面端 Tauri 等价的 `nlpRequest` / `readerRequest` 契约与事件推流 |
| **构建模式与命令** | `npm run frontend:dev`、`npm run l7:dev`、[generate_static_library.py](file:///d:/PROJ/GIT/kotoclip/scripts/generate_static_library.py) | `npm run web:dev`、`npm run web:build`、`npm run wasm:build` |
| **资源来源与合规** | 读取预烘焙的 `public/library/` 测试快照 | **BYOB + BYOD**：不托管受版权书目正文与商业词典；用户自行导入 EPUB/TXT 与 `.kdict`，静态侧仅分发公开资源与去标识化冻结注解索引 |
| **后处理与交互** | 仅消费静态快照，禁用导入、禁用手动选区 `analyze_routed` | 运行 `readux-wasm` 多 Worker 运行时，支持手动选区还原、本地全文检索、OPFS 词典解析与桌面级 L4–L7 交互 |

### 1.2 总体四方协作架构

正式 Web 系统由 **EdgeOne 静态分发层**、**浏览器多 Worker WASM 本地运行时**、**极简后端控制面** 与 **外部 OAuth/邮件网关** 四部分组成：

```mermaid
flowchart TB
    subgraph EdgeOne["EdgeOne Pages 静态构建与边缘 CDN"]
        AppShell["Vue 3 前端 + readux-wasm (wasm-release + SIMD128)"]
        PublicPacks["签名 .rkpack 规则包 + 开源基础词典回退包 + 示范书/语法指南"]
        FrozenStatic["静态冻结产物分片: frozen-v1/sha256/*.pack + frozen-v1/simhash/*.idx"]
    end

    subgraph Browser["浏览器本地运行时（双类多 Worker + OPFS + IndexedDB）"]
        Driver["webWasmDriver.ts + webWasm/* (推流调度 / rangeEpoch 抢占 / 批量压缩缓存)"]
        DictW["dict.worker.ts (Dict/Interactive Worker · 单份 .kmeta)"]
        PoolW["analysis.worker.ts (Analysis Worker Pool · 100% 脱离词典)"]
        OPFS["OPFS: /dicts/*.kdict + .kidx.bin + .kmeta.bin + /unidic/*.dic"]
        IDB["IndexedDB: books / unit_cache (wasm-unit-slim.v4 Gzip · document + skeleton)"]
        Driver -->|"Stage 2 resolve_skeletons_batch / Stage 3 query_target_spec"| DictW
        Driver -->|"open_plan / 单阶段闭包分析 analyze_plan_unit_skeleton / 导入 / 选区"| PoolW
        DictW <-->|"FileSystemSyncAccessHandle (排他句柄)"| OPFS
        PoolW -.->|"仅实例 0 后台按需加载 UniDic"| OPFS
        Driver <-->|"单事务批量读写（不含词典签名）"| IDB
    end

    subgraph ExtGW["外部 OAuth 与邮件网关（接口边界预留）"]
        OAuthGW["外部 OAuth 登录与身份认证网关"]
        MailGW["外部邮件投递网关"]
    end

    subgraph Backend["极简后端控制面"]
        SessionAuth["网关令牌校验 & 用户权益"]
        SyncAPI["跨端增量状态同步 API"]
        TicketQueue["推理工单队列管理 (按 para_sha256 去重)"]
        ColabSched["批处理调度 -> Colab GPU 推理"]
        IngestRebuild["冻结产物入库校验 -> 触发 EdgeOne 重建 -> 通知网关"]
    end

    EdgeOne -->|"静态资源 & 冻结分片 CDN 直连"| Driver
    Browser <-->|"登录跳转 / Token 获取"| OAuthGW
    Driver --> SessionAuth
    Driver --> SyncAPI
    Driver --> TicketQueue
    TicketQueue --> ColabSched
    ColabSched --> IngestRebuild
    IngestRebuild --> EdgeOne
    IngestRebuild --> MailGW
```

---

## 2. `readux-wasm` 架构拆分、编译优化与多 Worker 运行时设计

### 2.1 Cargo Workspace 分层与编译配置

`crates/readux-wasm` 通过 `readux-core` 的 `--no-default-features`（剥离 `rusqlite`、`zstd`、`chrono`、`windows-sys` 等桌面独占依赖）与 `readux-nlp` 纯 Rust 管线构建 `cdylib`：

| 模块 | 在 WASM 中的处置方式 | 技术边界说明 |
| :--- | :--- | :--- |
| `readux-nlp` 全量模块 | 直接整库复用 | 包含 `prepare`、`routing`、`kyujitai`、`ruby`、`morphology`、`morphology_machine`、`adverb`、`phrase`、`unify`、`projection` |
| [import/epub.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/import/epub.rs) | 内存流复用 | 通过 `Cursor<&[u8]>` 在 Analysis Worker 内存直接解析 EPUB 与资源图片，二进制资源以 Transferable 返回 |
| [reader_markdown.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/reader_markdown.rs) & [document_plan.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/document_plan.rs) | 直接复用 | 维持 `UNIT_CHARACTERS = 768`、`CONTEXT_CHARACTERS = 192` 的与桌面端一致的单元切分边界 |
| [dictionary/adapters/*](file:///d:/PROJ/GIT/kotoclip/crates/readux-core/src/dictionary/adapters/mod.rs) | 全量复用 + 轻量元数据模式 | 保留 `daijirin`、`shogakukan`、`crown`、`common` 全部适配器；新增 `with_meta_extract_mode`（`present_for_meta`）在目标元数据判定阶段跳过 `ammonia` HTML 清洗与展示块渲染，同时以 `LazyLock<ammonia::Builder>` 复用清洗器实例 |
| [dictionary/meta_index.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-dictionary/src/dictionary/meta_index.rs) | 单本词典只读索引 | `DictMetaIndex`（`RDXKMT01`）与 `DictRouteFlags` 仅在 Dict Worker 持单份，支持从 `.kdict` v2 内嵌段直接提取或 v1 流式构建，已移除联合 8 库 `exact_index.rs`、`TargetMetaCache` 与 `LightweightTargetSource` |
| [dictionary/kdict/](file:///d:/PROJ/GIT/kotoclip/crates/readux-dictionary/src/dictionary/kdict/mod.rs) | OPFS 词典后端 | `KdictEngine` 按单本管理 `Option<Arc<DictMetaIndex>>`，仅保留正文块与展示项有界缓存 |
| [dictionary/targets/](file:///d:/PROJ/GIT/kotoclip/crates/readux-dictionary/src/dictionary/targets/mod.rs) | 三阶段正交解耦 | `skeleton::build_lookup_skeleton` 在 Analysis Worker 单阶段纯闭包生成 `UnitLookupSkeleton`；`resolve_skeletons_batch` 在 Dict Worker 纯内存合并；`query_target_spec` 无状态点词 |

**WASM 专用发布配置**（[Cargo.toml](file:///d:/PROJ/GIT/kotoclip/Cargo.toml) + [scripts/build_wasm.mjs](file:///d:/PROJ/GIT/kotoclip/scripts/build_wasm.mjs)）：
- 独立 `[profile.wasm-release]`：`opt-level = 3`、`lto = "thin"`、`codegen-units = 1`、`panic = "abort"`、`strip = true`，不影响桌面端增量开发编译速度。
- 编译注入 `RUSTFLAGS="-C target-feature=+simd128"`；若运行环境安装有 `wasm-opt`，自动追加 `wasm-opt -O3 --enable-simd` 后处理。
- 实测产物 `readux_wasm_bg.wasm` 由 `14.34 MiB` 收缩至 `13.55 MiB`。

### 2.2 核心管线与双后端解耦（消除重复校验、主线程拆字与巨型 JSON）

1. **消除冻结结构产物重复校验**：
   - [crates/readux-wasm/src/engine.rs](file:///d:/PROJ/GIT/kotoclip/crates/readux-wasm/src/engine.rs) 在 `decode_external_artifact` 已执行 `artifact.validate(&prepared.text)` 后，直接调用 `unify::unify_with_verified_sources`，与桌面端 `analysis_engine.rs` 一致，消除每单元重复执行 `validate_lightweight`。
2. **原生 Rust 轻量切分回退（`analyze_source_lightweight`）**：
   - 将原前端 `webWasmDriver.ts` 中每单元执行的 JS `Array.from(session.text)` 与逐词 `TextEncoder` 拆字逻辑迁入 Rust `engine.rs`，单遍 O(N) 计算精确字符与 UTF-8 字节边界，耗时 < 0.5 ms，同时移除了主线程拆字与 JSON 序列化开销。
3. **`open_plan` 传输瘦身**：
   - Worker 内存保留完整 `DocumentPlan`；导出给主线程的 `OpenPlanBundle` 清空 `prepared.mapping.source_text`、`prepared.mapping.origins` 与 `prepared.mapping.removed`，并附带 `total_prepared_chars`，消除长篇打开时数十万长度 `origins` 数组的 JSON 往返与结构化克隆。
4. **单遍两阶段分析与 `LightweightTargetSource`**：
   - `targets::build_profiled` 在常规路径仅依赖 `DictionaryTargetSource::lookup_target_metadata_batch(&words)`。
   - Analysis Worker 不挂载任何 `.kdict` 索引，仅持有 `LightweightTargetSource`（`ExactExistenceIndex` + `TargetMetaCache`，约 18–25 MB RAM）。
   - 调用 `begin_plan_unit_analysis` 时执行单遍 `unify` + `targets::prepare_candidates`：
     - 若候选词在本地 `ExactExistenceIndex` + `TargetMetaCache` 中全部命中：单次 WASM 调用直接返回 `{"status":"ready","bundle":...}`，**零跨 Worker 往返**；
     - 若存在未缓存的词典新词：暂存 `PendingUnitAnalysis`，仅返回 `{"status":"need_meta","token":...,"missing_words":[...]}`（数 KB），由 Analysis Worker 通过直连 `MessagePort` 向 Dict Worker 批量请求紧凑 MessagePack 二进制元数据，取回后调用 `finish_plan_unit_analysis(token, meta_batch_bytes)` 完成投影。

### 2.3 双类多 Worker 拓扑与内存生命周期控制

为解决浏览器 OPFS `FileSystemSyncAccessHandle` 排他锁、`wasm32` 4 GiB 线性内存上限以及单线程并发瓶颈，原单一 `readuxWasm.worker.ts` 拆分为职责正交的两类 Worker：

1. **专用词典与交互 Worker（[dict.worker.ts](file:///d:/PROJ/GIT/kotoclip/src/wasm/dict.worker.ts)，单实例）**：
   - 独占持有全部 OPFS `/dicts/*.kdict` 的同步访问句柄与 `KdictEngine`。
   - 承担全部前台交互查词（`query_target_lookup`、`search`、`load_dict_entry`）、词典挂载/卸载与三层侧车持久化。
   - 通过 `attach_meta_port` 为每个 Analysis Worker 绑定独立 `MessageChannel` 端口，直接响应冷态缺失词批量元数据请求（结果 `Uint8Array` 以 Transferable 零拷贝返回，不经过主线程）。
   - 不加载 377 MB UniDic，不运行整书 `unify`，保证交互查词始终维持毫秒级延迟。
   - 空闲 8 秒后自动调用 `trim_dict_caches(48)` 释放解压块缓冲，并在脏条目累积达阈值（`>= 96`）或页面隐藏时防抖落盘 `target-meta-warm.v1.gz`。
2. **并行分析 Worker 池（[analysis.worker.ts](file:///d:/PROJ/GIT/kotoclip/src/wasm/analysis.worker.ts)，`1..3` 实例）**：
   - 池规模按 `clamp(floor(hardwareConcurrency / 2), 1, 3)` 动态决定。
   - 不挂载 `.kdict`，每个实例仅占约 20–30 MB 词典侧只读内存（`ExactExistenceIndex` + `TargetMetaCache`）。
   - `open_plan` 在主实例（index 0）携带瘦身 `plan` 返回给主线程，其余工作实例在首次领受该会话单元时按需以 `includePlan: false` 延迟建立本地 `DocumentPlan`。
   - **单实例非阻塞 UniDic 策略**：仅主实例（index 0）探测并后台异步加载 OPFS `/unidic/{cwj,csj}.dic`，绝不在多实例间重复加载 377 MB 词法词典；遇到未命中冻结 UniDic 的单元时，先以 Rust 原生 `analyze_source_lightweight` 立即渲染首屏，待后台 UniDic 加载完毕后仅对活跃视口邻域内采用 `light` 层的单元触发 `artifact_revision` 增量升级。

### 2.4 事件驱动推流、抢占调度与 Worker 命令集

1. **事件驱动微批推流（对齐桌面 Tauri Channel）**：
   - 移除 `FOREGROUND_COOLDOWN_MS = 1200` 全局冷却互锁与 `useDocumentSession.ts` 的 40ms/200ms 轮询定时器。
   - [webWasmDriver.ts](file:///d:/PROJ/GIT/kotoclip/src/services/webWasmDriver.ts) 导出 `subscribeWebSessionUpdates(sessionId, listener)`，[useDocumentSession.ts](file:///d:/PROJ/GIT/kotoclip/src/composables/useDocumentSession.ts) 在 `isWebWasmMode` 下直接接入既有的 `enqueueChannelUpdate` + `mergeSessionBatch` 帧级合并通道。
   - 每次 `request_range`（翻页/跳章）递增 `session.rangeEpoch`，立即淘汰旧视口排队并并发调度当前可见单元；后台推进循环按视口向前顺序（`orderedPendingUnits`）向全部空闲 Analysis Worker 并行派发任务（`Promise.race` 即时补位），同时提前流水线预取后续 24 个单元的冻结来源，并以每 4 单元或 80 ms 微批推送 `DocumentUpdate`。
2. **IndexedDB 紧凑 Gzip 压缩缓存（`wasm-unit-slim.v3`）**：
   - 使用浏览器原生 `CompressionStream('gzip')` / `DecompressionStream('gzip')` 将裁剪后的 `UnitUpdate` 压缩为 `ArrayBuffer` 存入 `unit_cache`（实测单单元由 ~1,386 KiB 降至 ~127 KiB，压缩比约 10.9×，低于桌面端 `cache-v2.sqlite` 的 ~197 KB/单元），同时兼容读取旧版明文缓存记录。
   - 将每单元独立写事务改为微批聚合提交（每 12 条或 400 ms 单事务 `put`，在 `pagehide` / `visibilitychange(hidden)` 时立即刷盘）。
3. **Worker 分工命令集**：

| Worker | 命令名称 | 职责与数据流 |
| :--- | :--- | :--- |
| **Dict Worker** | `init` / `get_analysis_bootstrap` | 按 `.kidx.bin` → `exact-index.v1.bin` → `target-meta-warm.v1.gz` 优先恢复词典运行时，并导出只读引导快照 |
| **Dict Worker** | `attach_meta_port` | 绑定来自 Analysis Worker 的 `MessagePort`，直连响应 `{ reqId, words }` → MessagePack `TargetMetaEntry` 字节流 |
| **Dict Worker** | `query_target_lookup` / `search` / `load_dict_entry` | 前台单目标查词、直接搜词与词条展开（与后台分析完全隔离） |
| **Dict Worker** | `upload_kdict` / `fetch_and_mount_kdict` / `unmount_kdict` / `flush_warm_cache` | OPFS 词典管理、侧车缓存重建与高频热身快照落盘 |
| **Analysis Worker** | `init` / `configure_dict_snapshot` / `attach_dict_port` | 初始化 WASM 实例、载入 `LightweightTargetSource` 与 `MessagePort` |
| **Analysis Worker** | `import_epub` / `prepare_text_plan` | 电子书解析、编译 `analysisText` 与段落 `SHA-256`/`SimHash` 指纹 |
| **Analysis Worker** | `open_plan` / `close_plan` | 在 Worker 内缓存完整 `DocumentPlan` 并向主线程导出瘦身计划 |
| **Analysis Worker** | `analyze_plan_unit` / `analyze_selection` | 两阶段单元分析（冻结/UniDic/轻量切分 + L4/L7 + 目标构建与投影）与手动选区实时还原 |
| **Analysis Worker (仅实例 0)** | `ensure_cached_unidic` / `load_unidic` / `fetch_and_load_unidic` | 后台单实例按需加载与持久化离线 UniDic `.dic` |

---

## 3. 段落级纯文本指纹与预推理资源匹配协议

### 3.1 标准化口径：段落级 · 纯文本 · 忽略排版差异

不同来源的同一日语作品存在 HTML 标签、`<ruby>` 注音、全/半角空白、换行缩进与装饰符号差异。为使 `SHA-256` 与 `SimHash` 免疫排版变化：

1. **提取粒度**：在 `compile_analysis_text` 产出的自然段边界上逐段提取；极短行（`< 8` 个有效非标点字符）不单独触发 SimHash 召回。
2. **去排版规范化函数 `normalize_paragraph_for_fingerprint(raw_para: &str) -> String`**：
   - 剥离全部内联 HTML 标签及 `漢字《かな》` / `<ruby><rt>` 中的注音文本，仅保留正文基底字符；
   - 执行 Unicode NFC 规范化；
   - 剔除所有 Unicode `White_Space` 字符与纯排版装饰符，保留实际汉字、假名、数字、字母与核心标点。

### 3.2 `SHA-256` 精确匹配与 `SimHash` 相似版本提示

- 仅当 `para_sha256` 完全一致时，才加载冻结 `SourceArtifact` 与 `FrozenUniDicSource` 并在 `unify_with_verified_sources` 中组装 L4–L7 结构。
- `para_simhash` 不用于跨版本坐标迁移，仅作为版本查重信号向用户提示云端可能存在近似排版版本。
- 静态冻结分片布局遵循 `frozen-v1/manifest.json`、`frozen-v1/sha256/<2-hex>.idx.json`、`frozen-v1/simhash/` 结构，与测试用 `public/library/` 物理隔离。

---

## 4. 手动选区恢复与阅读器主线程协同优化

### 4.1 手动选区与查词统一

在 `WebWasmMode` 下，手动拖选合并胶囊或 `Shift` 自由选区通过 `analyze_routed` 走 `analysis.worker.ts` 的 `analyze_selection`：
- 若主分析实例已载入离线 UniDic，直接执行 Vibrato 分词 + L4 活用状态机；
- 若尚未载入离线 UniDic，立即以 Rust 原生 `analyze_source_lightweight` 返回选区结构（同时后台非阻塞触发 OPFS UniDic 加载），并直连 Dict Worker 查词。

### 4.2 阅读器主线程协同优化

为匹配多 Worker 推流吞吐并消除翻页与跳章卡顿，阅读器主线程同步实施了三项优化：

1. **形态详情与接续图全字段惰性化**（[lookupPresentation.ts](file:///d:/PROJ/GIT/kotoclip/src/reader/lookupPresentation.ts)）：
   - `readerMorphologyHits` 对 `connection`、`highlight`、`title`、`surface`、`description`、`entry`、`connectionTree` 统一使用可枚举惰性 getter，正文投影阶段仅计算轻量 `range`/`role`/`targetId` 边界，将 `resolveOperatorStep`、`morphologyConnectionDiagram` 与 `morphologyStemDiagram` 推迟到实际悬浮或点击时执行。
2. **分页模式章节局部订阅**（[PagedReaderView.vue](file:///d:/PROJ/GIT/kotoclip/src/components/reader/paged/PagedReaderView.vue)）：
   - 将全书 `Object.values(props.session.units)` 监听收窄为仅追踪与 `currentSection.charRange` 重叠的单元集合，后台远端章节单元完成时不触发当前章 L7 索引重同步与宽度重测。
3. **块级粗筛 + 跨页细测分页测量**（[PagedReaderView.vue](file:///d:/PROJ/GIT/kotoclip/src/components/reader/paged/PagedReaderView.vue)）：
   - `measureCurrentSection` 在横排（`horizontal-tb`）与竖排（`vertical-rl`）下均先对块级容器调用一次 `getBoundingClientRect()`；整块完全落入单页时直接使用块级 `data-char-start` / `data-char-end` 区间，仅对跨越页界的少数段落向下展开叶子 `[data-part-key]` 的 `getClientRects()`。

---

## 5. 浏览器端 OPFS 词典引擎与三层侧车缓存

### 5.1 `.kdict` 零膨胀按块读取与三层二进制侧车

Dict Worker 在 OPFS `/dicts/` 目录下维护原始词典与三层紧凑二进制侧车：

```text
OPFS /readux/dicts/
  <name>.kdict               # 原始 Schema v4 词典源包（按 FileSystemSyncAccessHandle 随机切片读取）
  <name>.kdict.kidx.bin      # 单本词典已压缩 CSR 索引快照（魔数 RDXKIDX1，签名=文件名:大小:mtime）
  exact-index.v1.bin         # 联合 Layer 1 精确路由位图索引（魔数 RDXEX001，128-bit 双指纹 + 24-bit 掩码）
  target-meta-warm.v1.gz     # 高频 16,384 词 TargetMeta 热身快照（魔数 RDXTMW01 + Gzip MessagePack）
```

1. **冷启动恢复路径**：
   - `MountedKdict::from_index_cache_bytes` 直接通过小端批量内存拷贝恢复 `StringArena`、`entries`、`blocks` 及 6 张已压缩 `ArenaMultiMap`，跳过 `.kdict` metadata Zlib 解压、哈希计算与重排；
   - `ExactExistenceIndex::from_bytes` 直接载入 `exact-index.v1.bin`；构建或载入完成后立即调用 `clear_exact_fingerprints()` 释放临时指纹缓冲，回收约 40–60 MB `wasm32` 线性内存；
   - 挂载阶段 `HostSliceReader` 移除 `BufReader` 包装（按精确长度直接切片读取，单次上限 4 MiB），消除扫描块表时因 `seek` 导致的 64 KiB 预读丢弃。
2. **冷态词典目标构建（`KdictEngine::lookup_target_metadata_batch`）优化**：
   - **按 `dict_idx` 严格位图剪枝**：依据 `ExactRouteMask` 的 `has_direct_key`、`has_direct_headword`、`has_alias` 跳过未收录当前词的词典与无别名表；
   - **两阶段按块聚合读取**：阶段 1 在纯内存键表中收集全部命中的 `(dict_idx, entry_idx, indexed_headword)` 并查询词条级 `entry_meta_cache`（32,768 容量）；阶段 2 对未命中词条按 `(dict_idx, block_id, offset)` 排序顺序提取，配合 `BLOCK_CACHE_CAP = 256`（覆盖 4 本词典全部 251 块）与均摊 O(1) `BoundedCache`，使单次会话内每个压缩块至多读取并解压 1 次；
   - **元数据专用快速解析（`presentation::present_for_meta`）**：在 `META_EXTRACT_MODE` 下跳过 `ammonia` HTML 清洗、`render_structured_html` 与 `content_blocks` 拼接，同时保持 `entry_kind`、`header`、`pos_tags`、`scoped_forms` 与 `lexical` 判定与完整渲染路径语义一致。

### 5.2 特定词典适配器保留与开源基础词典回退

- 完整保留 `大辞林`（`daijirin.rs`，已将 `INLINE_BRACKET_NOTE_RE` 静态缓存为 `LazyLock`）、`小学館/小学馆`（`shogakukan.rs`）、`CROWN/Crown`（`crown.rs`）与通用清洗回退（`common.rs`，`SANITIZE_BUILDER` 静态缓存为 `LazyLock`）。
- 未上传用户自定义词典时，按配置自动挂载开源基础回退词典（`fallback-starter.kdict`）。

---

## 6. 极简后端、外部 OAuth/邮件网关边界与 Colab 工单调度

系统不在 ReadUX 后端内自建重型身份提供商或 SMTP 发信集群，OAuth 登录认证与邮件提醒统一通过抽象边界对接外部网关：

| 外部网关接口边界 | 调用方向 | 交互职责与最小数据契约 |
| :--- | :--- | :--- |
| **`ExternalOAuthGateway`** | 前端/桌面端 ↔ 外部网关；前端 → ReadUX 后端 | 完成第三方或统一 OAuth 认证；ReadUX 后端仅校验网关签发令牌并映射 `external_uid` 与权益档位（`free`/`plus`/`pro`） |
| **`ExternalMailGateway`** | ReadUX 后端 → 外部网关 | 推理工单经 Colab 入库并触发 EdgeOne 静态重建就绪后，向网关投递通知载荷由其发送提醒邮件 |

极简后端（`server/`）仅承担权益映射、跨端增量状态同步（Outbox）、按 `para_sha256` 去重的推理工单队列管理，以及入库校验后物理清理临时原文并触发 EdgeOne 重建。

---

## 7. 实测基准与桌面原生对比（2026-12-03）

测试语料与配置同源：`data/frozen-sources.sqlite` 100% 命中冻结 GiNZA + 冻结 UniDic，4 本 Schema v4 词典（`starter`、`shogakukan`、`crown`、`daijirin`，共 61.1 MB `.kdict` / 251 压缩块）：

| 指标 / 场景 | 重构前 WASM | 重构后 WASM | 桌面端参考 (`readux-nlp.exe`) | 变化幅度 / 说明 |
| :--- | :--- | :--- | :--- | :--- |
| **WASM 体积 (`readux_wasm_bg.wasm`)** | 14.34 MiB | **13.55 MiB** | — | `wasm-release` + thin LTO + SIMD128 |
| **4 本词典冷启动（首次建侧车）** | 7,348.11 ms | **1,878–2,182 ms** | 603.49 ms | 提速 **3.4×–3.9×**（去除 `BufReader` 寻址抖动 + LTO） |
| **4 本词典冷启动（侧车 `.kidx.bin` + `exact-index.v1.bin`）** | 7,348.11 ms | **175–303 ms** | 603.49 ms | 提速 **24×–42×**（快于桌面冷初始化 2×–3.5×） |
| **《悪霊物語》12u · 真实冷态 OPFS 读块量** | 1,914 次 / 308.07 MB | **246 次 / 38.26 MB** | — | 读取量下降 **8.05×**（每块至多读 1 次） |
| **《悪霊物語》12u · 真实冷态耗时** | 31,201.88 ms (289 字/s) | 单线程冷启动 **11,049 ms** / Post-JIT **6,555 ms**<br/>1D+3A 池冷启动 **7,301 ms** (1,132 字/s) | 1,092.88 ms (4 线程)<br/>2,181.95 ms (stdio) | 提速 **4.3×–4.8×**；语义一致（词素 5,659 / 外层 3,007 / 内层 752） |
| **《吾輩は猫である》30u · 真实冷态 OPFS 读块量** | 3,047 次 / 495.57 MB | **239 次 / 37.25 MB** | — | 读取量下降 **13.3×** |
| **《吾輩は猫である》30u · 真实冷态耗时** | 22,089.61 ms (1,056 字/s) | 1D+3A 池 **10,048 ms** (2,040 字/s) | 2,592.20 ms (4 线程) | 提速 **2.2×**；词素 15,257 一致 |
| **《吾輩は猫である》30u · 含热身快照 (`target-meta-warm.v1.gz`, 136 KiB)** | 22,089.61 ms (冷态)<br/>4,163.80 ms (内存热态) | **1D+3A 池 1,839.97 ms (11,140 字/s)**<br/>0 OPFS 读块 | 2,265.92 ms (10,296 字/s，4 线程含热身快照) | 相对原冷态提速 **12.0×**，相对原内存热态提速 **2.26×**，吞吐超过桌面 4 线程常规冷态 |
| **交互单目标查词 (`query_target_lookup`)** | 冷查 P50 4.4–11.8 ms<br/>热查 P50 0.21–0.42 ms | 冷查 **14.43 ms**<br/>热查 **0.29 ms** | 冷查 P50 6.54 ms<br/>热查 P50 0.24–0.28 ms | 独立 Dict Worker 隔离，不受后台整书分析阻塞 |
| **单单元本地持久化体积** | ~1,386–1,580 KiB (未压缩 JSON) | **126.8 KiB** (`wasm-unit-slim.v3` Gzip) | ~197 KB (`cache-v2.sqlite` Zstd) | 体积压缩 **10.9×**，小于桌面端缓存体积 |
