# 查词模块闭包解耦与索引架构重构方案

更新日期：2026-12-30。本文定义 ReadUX 查词目标生成、词典元数据索引、缓存边界与双端查词链路的完整重构设计、接口契约与分阶段实施清单。

相关文档：[词典与查询目标](dictionary.md)、[前置分析管线解耦与标注系统重构方案](language_analysis/pipeline_and_annotation_refactoring.md)、[正式静态 Web 与 WASM 架构](web_wasm_architecture.md)、[会话与调度](reader_engine.md)。

---

## 1. 背景、问题归因与重构约束

### 1.1 现状问题归因
现行查词管线在热态下依托多层局部优化维持了可用延迟，但底层结构存在四项根因缺陷：

1. **非闭包依赖穿透分析管线与持久化缓存**
   - [candidates.rs](../crates/readux-dictionary/src/dictionary/targets/candidates.rs) 的 `prepare_candidates` 仅消费 `PreL9DocumentView` 与 `anchor_range`，为纯语言闭包计算；非闭包依赖仅存在于 [grouping.rs](../crates/readux-dictionary/src/dictionary/targets/grouping.rs) 的 `finish_prepared_candidates`，其生产路径仅向词典查询二元判定：
     $$\text{Check}(\text{form}, \text{reading}) \to (\text{has\_any\_hint}: \text{bool},\ \text{has\_lexical}: \text{bool})$$
   - 桌面端（[analysis_engine.rs](../crates/readux-core/src/analysis_engine.rs)、[cache_v2.rs](../crates/readux-core/src/cache_v2.rs)）将 `cached_units_for_indices` 绑定到 `contains_complete_pairs`（要求 Layer B 与 Layer C 同时命中），并以含词典签名的 `complete:{c_key}` 作为内存缓存键。更换词典会导致全书探测未命中并触发整书重排队。
   - Web / WASM 端（[vaultStorage.ts](../src/services/webWasm/vaultStorage.ts)、[sessionManager.ts](../src/services/webWasm/sessionManager.ts)、[workerPool.ts](../src/services/webWasm/workerPool.ts)）将 `currentDictSignature()` 拼入 `buildUnitCacheKey`，并把 `document` 与 `lookup` 打包存入同一条 IndexedDB 记录。增删词典会导致全库缓存穿透失效，并调用 `resetActiveSessions()` 清空活跃会话。
   - 前端首屏准入（[App.vue](../src/App.vue)）与滚动/分页双端胶囊投影（[useScrollTargetSync.ts](../src/composables/reader/scroll/useScrollTargetSync.ts)、[sectionProjection.ts](../src/reader/paged/sectionProjection.ts)）强串联在词典目标构建之后，Web 冷态缺失热身快照时会被 `.kdict` 块解压直接阻塞首屏进入。

2. **缺少单本词典独立的只读元数据索引，导致 6 层局部优化设施叠加**
   - 联合路由索引 [exact_index.rs](../crates/readux-dictionary/src/dictionary/exact_index.rs) 仅存存在性位图，存在 `MAX_INDEXED_DATABASES = 8` 上限，且单本词典变更需全库重建；
   - 桌面端 [lookup/meta_cache.rs](../crates/readux-dictionary/src/dictionary/lookup/meta_cache.rs) 与 Web 端 [kdict/meta_cache.rs](../crates/readux-dictionary/src/dictionary/kdict/meta_cache.rs) 各自维护一套 `TargetMetaCache` 与 `TargetMetaWarmSnapshot`；
   - Web 端额外引入 [kdict/lightweight.rs](../crates/readux-dictionary/src/dictionary/kdict/lightweight.rs)、[crates/readux-wasm/src/engine.rs](../crates/readux-wasm/src/engine.rs) 两阶段挂起状态机（`NeedMeta` / `PendingPlanUnitAnalysis`）以及 `analysis.worker.ts` 与 `dict.worker.ts` 间的 `MessageChannel` 元数据直连通道，冷态仍须解压 1 MiB `.kdict` 定义块执行 `present_for_meta`。

3. **目标结构混装三阶段职责，查词链路依赖会话状态**
   - [targets/query.rs](../crates/readux-dictionary/src/dictionary/targets/query.rs) 实际查词仅读取 `MatrixRequest` 的 `observed_form`（即 `target.surface`）、`lookup_forms`（即 `target.lookup_forms`）、`pos_constraints` 与 `dictionary_order`。
   - 现行 `LookupTarget` 重复嵌套了 `matrix_request`，桌面端 [session_projection.rs](../crates/readux-core/src/session_projection.rs) 裁剪 `pos_constraints` 后，前台点词被迫回查 `DocumentSession` 或 `cache-v2`，进而引入滑窗释放后的 `"正文范围已释放"` 异常及降级搜词路径。

4. **`.kdict` v1 未预置解析后元数据**
   - [bundle.rs](../crates/readux-dictionary/src/dictionary/bundle.rs) 与 [dictionary_bundle.py](../scripts/dictionary_bundle.py) 生成的 `.kdict` format v1 仅包含原始 `headword / block_id / offset / length / entry_keys / aliases`，不含 adapter 提取后的 `lexical`、表记集合与读音元数据。

### 1.2 工程约束与前提
- **无线上历史用户迁移负担**：可直接递增缓存/源包版本并重建本地 `.kdict`、`.db`、`.kmeta.bin`、`cache-v2.sqlite` 与浏览器 IndexedDB/OPFS 产物，不背负旧版增量迁移包袱。
- **性能约束**：热态与冷态全链路耗时不劣化；Stage 2 词典合并单单元控制在 `< 0.5 ms`（目标 `< 0.3 ms`）；Stage 3 前台点词延迟维持桌面热查 `<= 0.5 ms` / 冷查 `<= 10 ms`、Web 热查 `<= 0.5 ms` / 冷查 `<= 15 ms`；词典冷启加载 `< 20 ms`。
- **内存与存储约束**：4 本大型词典常驻元数据索引控制在 `~25–35 MB`（与现行 `ExactExistenceIndex + TargetMetaCache` 持平）；Web 端因改为单份驻留 Dict Worker，整体内存应低于原实现；磁盘端移除 `lookup_groups` 表、`exact-index.v1.bin` 与两套热身快照后总占用应低于原实现。
- **接口与依赖约束**：保持 crate 依赖单向无环；不破坏 CLI/stdio、Tauri 命令、WASM 导出契约、滚动/分页双端阅读器、静态图书馆与语法指南快照以及现有测试与校验脚本。

---

## 2. 总体架构：三阶段正交解耦

将查词链路拆分为三个独立阶段，使语言分析缓存、词典元数据索引与运行时交互视图完全正交：

```mermaid
flowchart TB
    subgraph S1["Stage 1 · 闭包骨架生成（脱离词典，进入 Layer B 持久化）"]
        NLP["PreL9DocumentView<br/>(L1–L7 词法、活用、注音与构词)"] --> SKEL["build_lookup_skeleton<br/>产出 UnitLookupSkeleton"]
    end

    subgraph META["词典只读元数据索引（单本独立，不进单元缓存）"]
        M1["dict_1.kmeta.bin"]
        M2["dict_2.kmeta.bin"]
        MN["专名表 / 自定义词表 (内存态 DictMetaIndex)"]
    end

    subgraph S2["Stage 2 · 词典合并投影（纯内存，无 I/O，单单元 < 0.3 ms）"]
        SKEL --> RES["resolve_skeleton(skeleton, anchor_range, active_metas)<br/>产出 LookupTargetGroup"]
        META --> RES
        RES --> READER["滚动 / 分页双端胶囊投影<br/>(空词典集合即同构产出闭包基础视图)"]
    end

    subgraph S3["Stage 3 · 无状态按需查词（点击 / 悬停异步触发）"]
        READER -->|"LookupQuerySpec<br/>(observed_form, lookup_forms, pos)"| Q["targets::query_spec<br/>(独立前景连接池 / Dict Worker)"]
        META -->|"按库路由位图跳库"| Q
        BODY["SQLite .db / OPFS .kdict 正文块"] --> Q
    end
```

### Crate 依赖边界
- **`readux-dictionary` 内部子模块拆分**：
  - `skeleton`（零词典后端依赖，仅依赖 `readux-nlp` 与 `PosTag` / `normalize_reading_identity`）：定义 `UnitLookupSkeleton`、`SkeletonCandidate`、`build_lookup_skeleton`；
  - `meta_index`：定义单本词典 `DictMetaIndex`（`RDXKMT01` 二进制格式编解码、从 SQLite / `.kdict` 构建、路由查询与 `Check(form, reading)`）；
  - `targets`：`resolve_skeleton`（生产路径，消费 `UnitLookupSkeleton` + `&[Arc<DictMetaIndex>]`）、`resolve_skeleton_with_diagnostics`（单测与 `lookup_report` 诊断路径）、`query_spec`（无状态矩阵查词）。
- **`readux-core` 与 `readux-wasm`**：
  - Layer B 缓存与 Analysis Worker 仅依赖 `skeleton`，彻底解除对词典元数据后端的依赖；
  - 现有 `Cargo.toml` crate 依赖图（`readux-core -> readux-dictionary -> readux-nlp`）保持不变，无新增循环依赖。

---

## 3. 核心数据结构设计

### 3.1 Stage 1 闭包产物：`UnitLookupSkeleton`

`UnitLookupSkeleton` 聚合全部词典无关的确定性交互元素与待合并候选，同时将原先在 `grouping.rs` 中回读 `UnifiedDocument` 的字段（`morpheme_ids`、`sahen_chain_ids`、`source_revision`）前移至骨架，使 Stage 2 完全脱离 `UnifiedDocument`。

```rust
pub const LOOKUP_SKELETON_SCHEMA: &str = "readux.lookup-skeleton.v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitLookupSkeleton {
    pub schema: String,
    pub source_revision: String,
    /// 单元内语素 ID 表，候选通过 u16 下标引用，避免重复序列化字符串
    pub morpheme_ids: Vec<String>,
    /// 标点、空白及已归属词汇链的功能语素范围
    pub excluded_ranges: Vec<[u32; 2]>,
    /// 助动词、活用算子、固定功能表达的语法目标（完全闭包）
    pub grammar_targets: Vec<GrammarTarget>,
    /// 名词性サ变链 ID（用于跳过生成多余内层目标）
    pub sahen_chain_ids: Vec<String>,
    /// 按 (range[0], range[1]) 升序排列的候选集
    pub candidates: Vec<SkeletonCandidate>,
}

pub mod candidate_flags {
    pub const MINIMAL: u8 = 1 << 0;         // 可作最小回退目标
    pub const STRUCTURAL_UNIT: u8 = 1 << 1; // L7 构词整体或固定功能组
    pub const AUTHOR_RUBY: u8 = 1 << 2;     // 首查询形为 author_ruby
    pub const L7_SUB_TOKEN: u8 = 1 << 3;    // Sudachi B/A 级子词（内层免 has_lexical 过滤）
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkeletonCandidate {
    pub range: [u32; 2],
    pub surface: String,
    pub member_indices: Vec<u16>,
    pub lexical_core_ids: Vec<String>,
    pub source_formation_ids: Vec<String>,
    pub pos: Option<PosTag>,
    pub forms: Vec<QueryForm>,
    pub flags: u8,
}
```

设计要点：
- **全文本构建、合并期按 `anchor_range` 过滤**：`build_lookup_skeleton` 针对单元完整上下文生成骨架，`resolve_skeleton(skeleton, anchor_range, active_metas)` 仅采纳落入 `anchor_range` 的候选、排除区与语法目标。骨架成为纯文本函数，不绑定 `anchor_range`。
- **不持久化哈希指纹**：单单元约 150–250 条 `QueryForm` 在 Stage 2 实时计算指纹仅需数微秒，不入库可缩减存储体积，并避免哈希实现迭代引起 Layer B 缓存失效。
- **空词典同构降级**：当 `active_metas` 为空时，`resolve_skeleton(skeleton, anchor_range, &[])` 直接产出合法且结构完全同构的 `LookupTargetGroup`（包含单语素、活用链核心、L7 `word_formations`、固定功能组、作者 `<ruby>`、B/A 子词与 `grammar_targets`），前端无需编写两套胶囊渲染逻辑。

### 3.2 单本词典只读元数据索引：`DictMetaIndex`（`<name>.kmeta.bin`）

每本词典独立一份只读二进制侧车，同时承担 **Stage 2 合并判定** 与 **Stage 3 前台跳库路由**，彻底取消 8 库上限。

#### 槽位互斥复用分析
核对 [grouping.rs](../crates/readux-dictionary/src/dictionary/targets/grouping.rs#L65-L86) 的判定逻辑：
- 直查条目（`is_explicit_alias == false`）仅比对 `match_identity_fp` 与 `reading_lookup_fp`，不访问 `reading_identity_fp`；
- 别名条目（`is_explicit_alias == true`）仅比对 `reading_identity_fp` 与 `reading_lookup_fp`，不访问 `match_identity_fp`。

因此两个 64-bit 指纹严格互斥，可复用单一 `aux_fp: u64` 槽位。结合 SoA 数组布局，每条槽位仅占 **17 字节**（无结构体对齐填充，零 `String` 堆分配）。

#### 二进制与内存布局（魔数 `RDXKMT01`）

```rust
// 文件头:
//   magic: [u8; 8] = b"RDXKMT01"
//   format_version: u32 = 1
//   meta_schema_version: u32 = 1
//   bundle_id_len: u32 + bundle_id: [u8]
//   key_count: u32
//   slot_count: u32

pub struct DictMetaIndex {
    pub bundle_id: String,
    // 区域 1：排序键桶表（按 (h1, h2) 升序，每键 23 字节）
    h1: Vec<u64>,           // hash_key128(key).0
    h2: Vec<u64>,           // hash_key128(key).1
    key_route: Vec<u8>,     // bit 0: direct_key, bit 1: direct_headword, bit 2: alias
    slot_start: Vec<u32>,   // 指向区域 2 起始位置
    slot_count: Vec<u16>,   // 槽位数；0 表示仅有导航/重定向条目（参与 Stage 3 路由，不参与 Stage 2）

    // 区域 2：定长槽位表（SoA，每槽 17 字节）
    slot_flags: Vec<u8>,              // bit 0: lexical
                                      // bit 1: is_explicit_alias
                                      // bit 2: via_raw_query  (headword / aliases.alias)
                                      // bit 3: via_norm_query (entry_keys kind=0 / normalized_alias / alias_keys kind=0)
    slot_aux_fp: Vec<u64>,            // direct: fp64_nz(normalize_form_identity(match_form))
                                      // alias:  fp64_nz(normalize_reading_identity(reading)) 或 0
    slot_reading_lookup_fp: Vec<u64>, // fp64_nz(normalize_reading(reading))，无读音时为 0（通配）
}
```

#### 构建期无损化简规则
1. **多表记展开**：直查条目若含多个 `normalized_match_forms`（如可选送假名或中点拆分），按每个表记展开独立定长槽位，避免变长指针间接访问。
2. **通道归并**：若某条记录的相同槽位同时经 `raw` 与 `norm` 索引到同一键，合并 `via_raw_query | via_norm_query` 位。
3. **同键去重与支配裁剪**：同一键下完全相同的槽位去重；若槽位 A 为 `lexical = true` 且其余维度覆盖槽位 B（同读音，或 A 为通配读音 `0`），直接移除 B，保持 `(has_any_hint, has_lexical)` 语义完全一致。

#### 路由与合并判定接口
- **Stage 3 路由**：`DictMetaIndex::route(raw_form, norm_form) -> DictRouteFlags`（单次或至多两次二分，返回 `has_direct_key / has_direct_headword / has_alias`）。
- **Stage 2 合并**：`check_form_across_metas(metas: &[Arc<DictMetaIndex>], form: &str, reading: Option<&str>) -> (bool, bool)`，任意词典命中 `lexical == true` 立即短路返回 `(true, true)`。

### 3.3 Stage 2 输出与 Stage 3 无状态请求：`LookupTarget` 精简与 `LookupQuerySpec`

消除 `LookupTarget` 中重复嵌套的 `matrix_request` 冗余字段：

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookupQuerySpec {
    pub observed_form: String,
    pub lookup_forms: Vec<QueryForm>,
    pub pos: Option<PosTag>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookupTarget {
    pub id: String,
    pub parent_outer_id: Option<String>,
    pub char_range: [usize; 2],
    pub surface: String,
    pub morpheme_ids: Vec<String>,
    pub lexical_core_ids: Vec<String>,
    pub source_formation_ids: Vec<String>,
    pub lookup_forms: Vec<QueryForm>,
    pub reading_evidence: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<PosTag>,
    pub queryable: bool,
    pub decision: String,
    pub reason: String,
}
```

- 生产路径 `LookupTarget` 不再携带 `pos_evidence`、`metadata_hints`、`matrix_request` 与 `candidate_targets`；桌面与 WASM 共用同一输出模型，移除 `session_projection.rs` 中分叉的 `project_lookup_group` / `project_wasm_lookup_group`。
- 诊断路径（`lookup_report` 与 `supplied_metadata` 单测）由独立结构 `LookupDiagnosticGroup` / `resolve_skeleton_with_diagnostics` 承接，保持现有语义与测试覆盖。
- 新增无状态查词接口 **`query_target_spec`**：接收 `{ observed_form, lookup_forms, pos, selected_form, dictionary_order }`，直接调度词典前缀池或 Dict Worker 执行 `targets::query_spec`，彻底解除前台查词对 `DocumentSession` 锁与滑窗存活状态的依赖。

---

## 4. 存储矩阵、缓存生命周期与本地重建方案

### 4.1 分层存储与失效边界

| 对象 | 桌面端存储 | Web 端存储 | 缓存键 | 换词典影响 |
| --- | --- | --- | --- | --- |
| **Layer B1（L1–L7 基座）** | `cache-v2.sqlite` (`layer_b1_units`) | — | 正文摘要 + 语域 + UniDic/GiNZA/L4/L7 版本 | 不失效 |
| **Layer B（语言产物 + `UnitLookupSkeleton`）** | `cache-v2.sqlite` (`linguistic_units`，schema 升至 `v3`) | IndexedDB (`unit_cache`，Gzip 存 `document_slim + skeleton`) | `(text_sha256, routing_digest, 规则与骨架版本)` **不含词典签名** | **不失效** |
| **Layer C（`lookup_groups`）** | **删除表** | **删除** | — | — |
| **词典元数据索引（`.kmeta.bin`）** | `<dicts_dir>/<name>.kmeta.bin` | OPFS `/dicts/<name>.kmeta.bin` | 单本词典 `bundle_id + meta_schema_version` | 仅增删该单本文件 |
| **合并结果视图（`LookupTargetGroup`）** | 会话内存瞬态派生（不落盘） | 主线程会话状态 `session.units[id].lookup` | `dict_overlay_epoch` | 视口单元 `< 1 ms` 原地重算 |

### 4.2 `.kdict` Format v2 与本地重建策略
1. **升级 `.kdict` 至 Format v2（尾部附加压缩 `.kmeta` 段）**：
   - 在 `KdictHeader` 中新增可选字段 `kmeta_compressed_size: Option<u32>` 与 `kmeta_uncompressed_size: Option<u32>`，格式版本升为 `format_version = 2`（仍兼容读取 `format_version = 1`）；
   - 在 `crates/readux-cli` 新增子命令 `readux-nlp pack-kmeta <input.kdict> [--in-place | --out <output.kdict>]`，直接调用 Rust `present_for_meta` 生成 `RDXKMT01` 并经 zlib 压缩追加至 `.kdict` 尾部；
   - 本地重建开发与资源包内的 `starter.kdict`、`daijirin.kdict`、`shogakukan.kdict`、`crown.kdict` 后，桌面端与 Web 端挂载词典时可在 `< 30 ms` 内直接提取 `.kmeta.bin` 落盘，零全库块解压。
2. **无内嵌 `.kmeta` 的 `.kdict` v1 自动补建兜底**：
   - 桌面端：`bundle::build_database` 构建 `.db` 与 `entry_previews` 后同步生成 `<name>.kmeta.bin`；若已有 `.db` 缺侧车，则顺序扫表补建。
   - Web 端：若用户手动上传第三方旧版 `.kdict` v1，挂载 `.kidx` 后即刻开放前台点词与闭包骨架阅读，同时在后台分片流式构建 `.kmeta.bin` 写入 OPFS，完成后刷新活跃视口 Overlay。
3. **本地旧缓存清理**：
   - 桌面端 `cache-v2.sqlite` 初始化时执行 `DROP TABLE IF EXISTS lookup_groups`，并将 `LAYER_B_SCHEMA_VERSION` 递增为 `readux.layer-b.v3`（内含 `UnitLookupSkeleton`）；启动时清理残留的 `exact-index.v1.bin` 与 `target-meta-warm*.zst`。
   - Web 端递增 `UNIT_CACHE_SCHEMA`，在启动初始化时清理 OPFS 残留的 `exact-index.v1.bin` 与 `target-meta-warm.v1.gz`。

---

## 5. 双端运行时拓扑与渲染解耦

### 5.1 桌面端（Tauri 2 + `readux-core`）
- `DictionaryEngine` 持有每本词典对应的 `Arc<DictMetaIndex>`，并向 `AnalysisEngine` 暴露共享只读快照 `Arc<RwLock<DictMetaSnapshot>>`（含 `metas: Vec<Arc<DictMetaIndex>>` 与 `overlay_epoch: u64`）；
- `AnalysisEngine::cached_units_for_indices` 改为只探测 `linguistic_units`（`contains_layer_b_keys`）；内存缓存 `linguistic_units_mem` 以 `b_key` 为键存 `(Arc<UnifiedDocument>, Arc<UnitLookupSkeleton>)`；
- 单元完成 Layer B 即刻置 `stage = "complete"`；在生成推送增量时无锁读取 `DictMetaSnapshot` 执行 `resolve_skeleton`，完全不占用词典 SQLite 连接池；
- 增删或开关词典时：替换 `DictMetaSnapshot` 并递增 `overlay_epoch`，保留全部 Layer B 内存与磁盘缓存，仅对当前视口与保留窗内单元重算 `resolve_skeleton` 并推送轻量增量。

### 5.2 Web / WASM 端（Analysis Worker 纯化 + Dict Worker 单份 `.kmeta`）
- **Analysis Worker 池彻底零词典化**：
  - 删除 `LightweightTargetSource`、`ExactExistenceIndex`、`TargetMetaCache`、`MessageChannel` `MetaPort` 与 `begin/finish` 两阶段挂起逻辑；
  - `analyze_plan_unit` 单阶段直接返回 `{ document, skeleton, ... }`；
  - 后台整书推进泵（`runSessionPump`）仅将 `(document_slim, skeleton)` 写入 IndexedDB，**不调用 Dict Worker**，使整书分析期间 Dict Worker 100% 空闲于前台交互。
- **Dict Worker 集中持有单份 `.kmeta`**：
  - 内存仅保留 1 份 `Vec<Arc<DictMetaIndex>>`，并暴露 `resolve_skeletons_batch(items) -> LookupTargetGroup[]`；
  - 单元进入视口或分页分节邻域时：
    - 若 Dict Worker `.kmeta` 已就绪，单次批量 RPC（单单元 `< 0.3 ms`）直接产出合并后的 `LookupTargetGroup`；
    - 若 Dict Worker 仍在冷启或补建旧 `.kdict` 的 `.kmeta`，直接基于 `skeleton` 同步产出闭包基础 `LookupTargetGroup` 立即渲染正文与交互胶囊，待 `.kmeta` 就绪后仅对活跃视口做一次批量叠加更新；
  - 增删词典时删除 `workerPool.ts` 的 `resetActiveSessions()`，仅对活跃会话的视口单元重调 `resolve_skeletons_batch` 并增量推送。

### 5.3 滚动与分页双端增量热更新（`lookup_revision` 拆分）
为避免更换词典或异步 Overlay 就绪导致全单元句法图与注音重算，对双端同步协议做最小改动：
- `UnitUpdate` 增加 `lookup_revision: number` 字段（独立于 `artifact_revision`）；
- [session.ts](../src/reader/session.ts) 的 `mergeStep`：当 `artifact_revision` 相同而 `lookup_revision` 递增时，复用 `prev.document`，仅替换 `lookup` 与 `lookup_revision`；
- 滚动端 [useScrollTargetSync.ts](../src/composables/reader/scroll/useScrollTargetSync.ts) 与分页端 [sectionProjection.ts](../src/reader/paged/sectionProjection.ts)：胶囊/目标投影缓存键纳入 `lookup_revision`，句法叠加与注音缓存继续仅依赖 `artifact_revision`；
- [useReaderLookup.ts](../src/composables/reader/useReaderLookup.ts)：
  - 改用无状态 `query_target_spec`（保留 `unit_id / target_id` 透传供静态图书馆驱动按需路由）；
  - 词典集合变更时清空 512 条 `DictionaryLookup` 前端 LRU，若侧栏处于打开态则按当前 `activeState.target` 重查刷新。

---

## 6. 拟整体退役的旧设施清单

| 目标路径 | 拟删除内容 | 替代实现 |
| --- | --- | --- |
| [exact_index.rs](../crates/readux-dictionary/src/dictionary/exact_index.rs) | `ExactExistenceIndex`、`MAX_INDEXED_DATABASES = 8`、`exact-index.v1.bin` | 单本词典 `DictMetaIndex`（`meta_index.rs`） |
| [lookup/meta_cache.rs](../crates/readux-dictionary/src/dictionary/lookup/meta_cache.rs) | `TargetMetaCache`、`TargetMetaWarmSnapshot`、`SQL_DIRECT_KEY/HEADWORD/ALIAS` | `DictMetaIndex` |
| [kdict/meta_cache.rs](../crates/readux-dictionary/src/dictionary/kdict/meta_cache.rs) | `TargetMetaCache`、`TargetMetaWarmSnapshot`、`CachedEntryOccurrenceMeta`、`target-meta-warm.v1.gz` | `DictMetaIndex`（保留 `BoundedCache` 供正文块缓存使用） |
| [kdict/lightweight.rs](../crates/readux-dictionary/src/dictionary/kdict/lightweight.rs) | 整个文件（`LightweightTargetSource`） | Analysis Worker 彻底脱离词典 |
| [crates/readux-wasm/src/engine.rs](../crates/readux-wasm/src/engine.rs) | `NeedMeta`、`PendingPlanUnitAnalysis`、`unit_lookups` 缓存与两阶段接口 | 单阶段闭包分析 + Dict Worker `resolve_skeletons_batch` + `query_target_spec` |
| [analysis.worker.ts](../src/wasm/analysis.worker.ts) & [dict.worker.ts](../src/wasm/dict.worker.ts) | `MessageChannel` `MetaPort` 协议、`configure_dict_snapshot`、`flush_warm_cache` | 单份 `.kmeta` 驻留 Dict Worker |
| [cache_v2.rs](../crates/readux-core/src/cache_v2.rs) | `lookup_groups` 表、`contains_complete_pairs`、`PutPair` / `PutLookup` | `linguistic_units`（存 `UnifiedDocument + UnitLookupSkeleton`） |
| [session_projection.rs](../crates/readux-core/src/session_projection.rs) | `project_lookup_group` / `project_wasm_lookup_group` 双轨裁剪 | 生产 `LookupTarget` 原生精简 |

---

## 7. 接口兼容矩阵与资源/性能预算

### 7.1 接口与外部调用方兼容核对

| 调用方 / 接口 | 重构后策略 | 核对要点 |
| --- | --- | --- |
| Tauri / `analysis.rs` `query_target_spec`（新增） | 主阅读器桌面端与 Web 端统一入口 | 不触碰 `DocumentSession` 锁与 `cache-v2` |
| `analysis.rs` `query_lookup_document` / `query_target` / `lookup_targets` / `lookup_report` | 保留协议与返回结构兼容 | 内部转为 `build_lookup_skeleton` + `resolve_skeleton(_with_diagnostics)` + `query_spec` |
| [staticAnalysis.ts](../src/services/staticAnalysis.ts) 与语法指南快照 | 保留 `query_lookup_document` 驱动层分支 | `useReaderLookup.ts` 仅在本地运行时（Desktop/WASM）走 `query_target_spec`，静态书继续走预烘焙查表 |
| [L7InspectorApp.vue](../src/l7-inspector/L7InspectorApp.vue) | 复用统一 `LookupTarget` 与 `query_target_spec` | 确认 `outer_targets` / `inner_targets` / `grammar_targets` 字段名不变 |
| [verify_wasm_parity.mjs](../scripts/verify_wasm_parity.mjs) | 同步更新为校验 `.kmeta` 加载、`build_lookup_skeleton`、`resolve_skeleton` 与 `query_target_spec` | 纳入 `npm run wasm:verify` |
| `scripts/{inspect_lookup_cases,test_reader_morphology,test_reader_pipeline,generate_grammar_guide_analysis}.py` | 无需改动或零破坏通过 | 保持 `lookup_targets` / `lookup_report` JSON 契约一致 |
| `UnifiedDocument.dictionary_candidates` | 暂保留空壳或原有生成逻辑，不在本次重构中破坏 `validate_p4_language.py` / `review_p4_samples.py` | 后续独立清理旧 P4 脚本时再移除 |

### 7.2 性能、内存与存储预算对照

| 指标维度 | 现行实现 | 重构目标 | 变化归因 |
| --- | --- | --- | --- |
| **Stage 2 单单元合并（桌面）** | 冷态 ~22 ms / 热态 ~7 ms | **< 0.3 ms（冷热一致）** | 消灭 SQLite `json_each` 与 JSON preview 反序列化 |
| **Stage 2 单单元合并（Web）** | 冷态 335–608 ms / 热态 ~5 ms | **< 0.3 ms（冷热一致）** | 消灭跨 Worker `NeedMeta` 与 1 MiB zlib 块解压 |
| **Stage 3 前台点词延迟** | 桌面 0.33 / 8.1 ms；Web 0.29 / 14.4 ms | **持平或更低** | `.kmeta` 路由位图维持同等跳库效率且后台零争抢 Dict Worker |
| **桌面端常驻元数据内存（4 本大词典）** | ~25–30 MB（`ExactExistenceIndex` + `TargetMetaCache`） | **~28–34 MB（4 份 `DictMetaIndex`）** | 17 B 定长槽位 + 支配裁剪，基本持平且无 8 库上限 |
| **Web 端总元数据内存（3 Analysis + 1 Dict）** | ~60–80 MB（多 Worker 重复持索引与缓存） | **~28–34 MB（仅 Dict Worker 1 份）** | **净降 ~35–45 MB** |
| **本地磁盘占用（桌面 `cache-v2` + `dicts`）** | `lookup_groups` + `exact-index.v1.bin` + `target-meta-warm` | 移除三者，新增单本 `.kmeta.bin`（~8–10 MB/大词典） | 缓存库随阅读量增长少 20–30% 占用，换词典零冗余副本 |
| **Web IndexedDB 占用** | 每换一次词典组合新增一整套重复单元缓存 | 单份闭包 `document_slim + skeleton` | **换词典 0 膨胀、0 失效** |

---

## 8. 分阶段实施计划与 TODO 清单

按 `AGENTS.md` 原子提交规范划分为 5 个独立可编译、可验证的阶段，每阶段闭环后再推进下一阶段。

### Phase 1 · 单本词典只读元数据索引（`DictMetaIndex` / `.kmeta.bin`）与 `.kdict` v2
> 目标：实现 `.kmeta.bin` 编解码、构建器与对拍验证，尚未删除旧路径，保证与现行 `lookup_target_metadata_batch` 判定结果 100% 一致。

- [x] 新增 `crates/readux-dictionary/src/dictionary/meta_index.rs`：
  - [x] 实现 `RDXKMT01` 二进制序列化/反序列化（小端零拷贝读取）、`DictMetaIndex::route` 与 `check_form_across_metas`；
  - [x] 实现同键去重、通道归并与 `lexical` / 通配读音支配裁剪；
  - [x] 实现从桌面 SQLite（`entries / entry_keys / aliases / alias_keys / entry_previews`）构建 `DictMetaIndex`；
  - [x] 实现从 `.kdict`（`KdictFile` 流式按块跑 `present_for_meta`）构建 `DictMetaIndex`。
- [x] 升级 `.kdict` 格式支持 Format v2 可选内嵌 `.kmeta` 段（[kdict/format.rs](../crates/readux-dictionary/src/dictionary/kdict/format.rs)、[bundle.rs](../crates/readux-dictionary/src/dictionary/bundle.rs)），保持读取 v1 兼容。
- [x] 在 `crates/readux-cli` 新增 `pack-kmeta` 子命令：已完成 4 本词典 `.kdict` v2 打包并生成本地 `data/dicts/starter.kmeta.bin`；已发布 Release 资产 `dict-sources-thirdparty-v2.zip`（`resources-v1`，`97,057,004 B`，保留 v1 兼容旧分支）并更新 `configs/dev-resources-manifest.json` 与 `data/dict-sources/*.kdict`（与旧 worktree 解除硬链接，避免污染旧分支）。
- [x] **对拍验收**：在 `readux-dictionary` 编写回归与随机抽样对拍测试（`tests/kmeta_parity.rs`），完成 4 本真实词典的 `route` 与 `Check(form, reading)` 对拍及加载耗时/内存占用实测。
- [x] 校验与提交：`cargo test -p readux-dictionary --lib -q` → 提交 `1be5759` `feat(readux-core): 实现单本词典只读元数据索引与 kdict v2 打包支持`。

### Phase 2 · 三阶段解耦（`UnitLookupSkeleton`、`resolve_skeleton`、`query_target_spec`）
> 目标：把 `targets/` 拆分为纯闭包骨架、纯内存合并与无状态查词三层，保持原有对外 API 过渡兼容。

- [x] 新增 `crates/readux-dictionary/src/dictionary/targets/skeleton.rs`：
  - [x] 定义 `UnitLookupSkeleton`、`SkeletonCandidate`、`candidate_flags`；
  - [x] 将 `candidates.rs` 改造为全文本构建 `build_lookup_skeleton(document: &PreL9DocumentView) -> UnitLookupSkeleton`（含 `morpheme_ids` 索引表与 `sahen_chain_ids` 预计算）。
- [x] 改造 `crates/readux-dictionary/src/dictionary/targets/grouping.rs`：
  - [x] 实现生产路径 `resolve_skeleton(skeleton, anchor_range, active_metas: &[Arc<DictMetaIndex>]) -> LookupTargetGroup`（支持空 `active_metas` 同构输出闭包基础视图）；
  - [x] 保留诊断路径 `resolve_skeleton_with_diagnostics` 供 `lookup_report` 与 `supplied_metadata` 单测使用。
- [x] 精简 `LookupTarget` 与新增 `LookupQuerySpec`：
  - [x] 在 `targets/mod.rs` 为 `LookupTarget` 增加 `pos: Option<PosTag>` 与 `queryable: bool`，移除生产路径中重复的 `matrix_request` 嵌套；
  - [x] 在 `targets/query.rs` 新增 `query_spec(dictionary, spec: &LookupQuerySpec, selected_form, dictionary_order)`；
  - [x] 统一接入 `DictMetaIndex::route` 替换 `DictionaryLookupBackend::route_mask` 中的 `ExactExistenceIndex` 依赖。
- [x] 校验与提交：`cargo test -p readux-dictionary --lib -q` → 提交 `1f78b88` `refactor(readux-core): 拆解查词目标为闭包骨架、元数据合并与无状态查词三层`。

### Phase 3 · 桌面端缓存脱钩与旧设施退役（`readux-core` + `src-tauri`）
> 目标：桌面端彻底移除 Layer C、联合路由索引与 `TargetMetaCache`，换词典 0 失效，查词无状态化。

- [x] 改造 `crates/readux-dictionary/src/dictionary/lookup/`：
  - [x] `DictionaryEngine` 改为加载单本 `<name>.kmeta.bin`（缺则从 `.db` 补建），暴露 `meta_snapshot() -> Vec<Arc<DictMetaIndex>>`；
  - [x] 移除 `exact_index.rs` 调用与 `lookup/meta_cache.rs` 中的 `TargetMetaCache` / `TargetMetaWarmSnapshot` / 元数据批量 SQL；清理残留旧侧车文件。
- [x] 改造 `crates/readux-core/src/cache_v2.rs` 与 `analysis_engine.rs`：
  - [x] `cache-v2.sqlite` 删除 `lookup_groups` 表，递增 `LAYER_B_SCHEMA_VERSION = "readux.layer-b.v3"`，在 `linguistic_units` 同步存取 `(UnifiedDocument, UnitLookupSkeleton)`；
  - [x] `contains_complete_pairs` 替换为 `contains_layer_b_keys`；内存缓存改以 `b_key` 为键存 `(Arc<UnifiedDocument>, Arc<UnitLookupSkeleton>)`；
  - [x] 移除 `AnalysisEngine` 对词典签名的缓存键拼接；新增 `DictMetaSnapshot` 与 `overlay_epoch`。
- [x] 改造 `crates/readux-core/src/document_session.rs`、`analysis.rs` 与 `session_projection.rs`：
  - [x] 单元完成 Layer B 即刻置 `stage = "complete"`，推送时按当前 `DictMetaSnapshot` 即时 `resolve_skeleton` 并附带 `lookup_revision`；
  - [x] 新增 `Request::QueryTargetSpec`，直接调 `DictionaryEngine` 前台池执行 `targets::query_spec`，不触碰会话锁与滑窗；
  - [x] 词典变更接口改为热更新 `DictMetaSnapshot` 并仅刷新视口与保留窗单元的 `lookup`，不触发重析；
  - [x] 精简 `session_projection.rs`（移除双轨 `project_lookup_group`）。
- [x] 校验与提交：`cargo test -p readux-core --lib -q && npm run check:tauri` → 提交 `df5ded1` `refactor(readux-core): 解除桌面端分析缓存词典绑定并移除 Layer C 与旧索引`。

### Phase 4 · Web / WASM 端重构与 Worker 纯化（`readux-wasm` + `webWasm/`）
> 目标：Analysis Worker 100% 脱离词典，IndexedDB 移除 `dictSignature`，Dict Worker 独占单份 `.kmeta.bin`。

- [x] 改造 `crates/readux-dictionary/src/dictionary/kdict/`：
  - [x] 删除 `kdict/lightweight.rs` 与 `kdict/meta_cache.rs` 中的 `TargetMetaCache` / `TargetMetaWarmSnapshot` / `CachedEntryOccurrenceMeta`；
  - [x] `KdictEngine` 改为每本词典独立持有 `Arc<DictMetaIndex>`（优先从 `.kdict` v2 提取，旧 v1 支持分片构建导出）；删除 `exact_index.rs` 文件。
- [x] 改造 `crates/readux-wasm/src/{engine,lib}.rs`：
  - [x] 移除 `NeedMeta`、`PendingPlanUnitAnalysis`、`light_target_source` 与 `unit_lookups`；
  - [x] `analyze_plan_unit` 单阶段直接返回 `{ document, skeleton, ... }`；
  - [x] 新增 WASM 导出：`mount_kdict_meta` / `extract_or_build_kdict_meta`、`resolve_skeletons_batch`、`query_target_spec`。
- [x] 改造 `src/wasm/{analysis.worker.ts, dict.worker.ts}` 与 `src/services/webWasm/{vaultStorage,sessionManager,workerPool,router}.ts`：
  - [x] 移除 `MessageChannel` `MetaPort` 与 `configure_dict_snapshot`；
  - [x] `vaultStorage.ts` 递增 `UNIT_CACHE_SCHEMA`，彻底从 `buildUnitCacheKey` 移除 `currentDictSignature()`，改为存 `{ document, skeleton }`；
  - [x] `sessionManager.ts` 后台泵只写 IndexedDB，视口与邻域单元调用 Dict Worker `resolve_skeletons_batch`（冷启未就绪时先以空词典闭包视图 0 阻塞渲染，就绪后增量刷新）；
  - [x] `workerPool.ts` 删除 `resetActiveSessions()`，换词典改为热更新 Dict Worker 并刷新活跃会话视口 `lookup`；
  - [x] `router.ts` 新增 `query_target_spec` 直连 Dict Worker。
- [x] 校验与提交：`npm run wasm:build && npm run wasm:verify` → 提交 `556f458` `refactor(wasm): 纯化分析 Worker 并发与 IndexedDB 闭包缓存并切换单本 kmeta 索引`。

### Phase 5 · 前端双端热更新同步、基准复测与文档收口
> 目标：完成滚动/分页双端 `lookup_revision` 同步、端到端性能与内存对拍验收，更新现行文档。

- [x] 同步更新前端协议与双端阅读器：
  - [x] [src/reader/session.ts](../src/reader/session.ts)：`UnitUpdate` 增加 `lookup_revision`，`mergeStep` 支持同 `artifact_revision` 原地替换 `lookup`；
  - [x] [src/composables/reader/useReaderLookup.ts](../src/composables/reader/useReaderLookup.ts)：本地运行时切换为无状态 `query_target_spec`，静态书保留预烘焙路由；监听词典变更清空前端结果 LRU 并按需重查当前面板；
  - [x] 滚动端 [useScrollTargetSync.ts](../src/composables/reader/scroll/useScrollTargetSync.ts) 与分页端 [sectionProjection.ts](../src/reader/paged/sectionProjection.ts)：胶囊缓存键纳入 `lookup_revision`，句法与注音缓存与 `lookup_revision` 解耦；
  - [x] 同步更新遗留测试断言（`p5_lookup.rs`、`l7_foundation.rs`）与管道/静态书脚本（`test_reader_pipeline.py`、`generate_static_library.py`）。
- [x] 端到端验证与基准复测：
  - [x] 前端与规则快检：`npm run build`、`npx vue-tsc --noEmit`、`npm run test:ui:quiet`（231/231）、`npm run test:backend:quiet`（1/1）；
  - [x] Rust 与 WASM 全检：`npm run check:rust`、`p5_lookup`（12/12）、`wasm_parity`（2/2）、`l7_foundation`（5/5）、`npm run wasm:verify`；
  - [x] 实测基准（记录于 §9，新增可复现忽略测试 `crates/readux-core/tests/lookup_bench.rs`）。
- [x] 更新现行模块文档：[docs/dictionary.md](dictionary.md)、[docs/web_wasm_architecture.md](web_wasm_architecture.md)、[docs/reader_engine.md](reader_engine.md) 与 [docs/TODO.md](TODO.md)。
- [x] 校验与提交：提交 `9ee1a32`、`df0cfc9`、`49db626`、`2edb9e5` 并快进合入 `feat/system1-distill`。

---

## 9. 实测验收记录（2026-12-30）

### 9.1 `DictMetaIndex`（`.kmeta.bin`）与 `.kdict` v2 打包实测

> 数据来源：`readux-nlp pack-kmeta --release`；已将 `dict-sources-thirdparty-v2.zip`（`97,057,004 B`，SHA-256 `d64f0ab8184c633532bccec2c977817cdb7e3559ce2178c647cca01285d06d43`）上传至 Release `resources-v1` 并更新 `configs/dev-resources-manifest.json`（保留原 `v1` 资产兼容旧分支）。

| 词典 | 原 v1 `.kdict` | `key_count` | `slot_count` | `.kmeta.bin`（原始） | v2 压缩增量 | v2 `.kdict` 总体积 | 打包耗时 | v2 内嵌提取（WASM） | 桌面端冷/热加载 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `starter` | `884 B` | `7` | `7` | `372 B` | `+328 B` | `1,212 B` | `3.2 ms` | `2.78 ms` | `0.35 / 0.36 ms` |
| `crown` | `9.14 MB` | `106,042` | `151,155` | `4.78 MiB` (`5,008,693 B`) | `+4.05 MB` | `13.19 MB` | `8.65 s` | `49.45 ms` | `13.75 / 4.15 ms` |
| `shogakukan` | `10.93 MB` | `154,400` | `159,497`（v2 源包 `159,485`） | `5.97 MiB` (`6,262,741 B`) | `+5.16 MB` | `16.08 MB` | `10.88 s` | `62.38 ms` | `14.41 / 5.46 ms` |
| `daijirin` | `41.02 MB` | `728,909` | `938,112`（v2 源包 `937,550`） | `31.20 MiB` (`32,712,903 B`) | `+26.77 MB` | `67.78 MB` | `59.77 s` | `310.54 ms` | `41.09 / 30.97 ms` |
| **合计** | **`61.09 MB`** | **`989,358`** | **`1,248,771`** | **`41.95 MiB`（`43.98 MB`）** | **`+35.97 MB`** | **`97.06 MB`** | **`79.30 s`** | **`425.15 ms`（`wasm:verify` `290.46 ms`）** | **`69.60 / 40.93 ms`** |

说明：`daijirin.kmeta.bin` 占 `31.20 MiB`（`728,909 × 23 B` 键表 + `938,112 × 17 B` 槽位表），使 4 本词典总元数据索引体积高于方案 §7.2 初估的 `~28–34 MB`；升级至 `.kdict` v2 后，WASM 端直接从尾部内嵌段提取全部 4 本 `RDXKMT01` 索引仅需 `290–425 ms`。

### 9.2 Stage 2 合并与 Stage 3 查词延迟实测

| 指标 | 实测结果 | 测试条件与对比说明 |
| --- | --- | --- |
| **桌面端 `DictionaryEngine::new`** | 冷盘 `62.50 ms` / 热页缓存 `47.29 ms` | 4 本词典含 `.kmeta.bin` 加载 |
| **桌面端 Stage 2 `resolve_skeleton`** | `cold_avg = 0.473 ms`、`warm_p50 = 0.416 ms`、`warm_p95 = 0.485 ms`、`empty_metas_p50 = 0.108 ms` | `p01/p02/p03/p10` 真实样本 × 4 本词典，纯 Rust 无 I/O（对比重构前冷 `~22 ms` / 热 `~7 ms`） |
| **桌面端 Stage 3 `query_spec`** | 冷盘 `p50 = 7.46 ms / p95 = 11.49 ms`；热页缓存 `cold p50 = 2.35 ms / p95 = 3.28 ms`；热查 `p50 = 0.03–0.04 ms / p95 = 0.06–0.07 ms` | 20 个高频词 × 4 本词典（`lookup_bench.rs`） |
| **桌面端词典热重载（`reload_dictionaries`）** | `epoch = 1 -> 2`，`dicts_after = 2` | 动态新增 `crown` 后无重析刷新快照 |
| **Web / WASM Stage 2 `resolve_skeletons_batch`** | 单单元冷 `11.59 ms`、热 `p50 = 2.62 ms / p95 = 5.70 ms`；10 单元批均 `p50 = 2.20 ms / p95 = 2.31 ms` | 700 字符 / 300 候选 × 4 本词典（含 JS ↔ WASM JSON 往返；纯 Rust 核心为 `0.416 ms`） |
| **Web / WASM Stage 3 `query_target_spec`** | 冷 `p50 = 16.26 ms / p95 = 849.37 ms`；热 `p50 = 0.75 ms / p95 = 1.73 ms` | 20 个词 × 4 本词典；冷态长尾受 `daijirin.kdict` 1 MiB zlib 块解压影响 |

### 9.3 后续可选优化项
1. Web 端 `resolve_skeletons_batch` 的 `2.20 ms/unit` 耗时主要来自 JS ↔ WASM JSON 序列化往返，后续如需压低至 `< 0.5 ms` 可考虑二进制编码传递或分批按视口裁剪候选。
2. 若需压低 `daijirin.kmeta.bin`（`31.20 MiB`）常驻内存，可评估键哈希截断或分块压缩槽位表。
