# ReadUX 后处理管线与前端交互全面性能优化架构方案

## 1. 背景、性能基线与总体目标

随着 Colab L4 平台 `ja_ginza_bert_large` 推理吞吐达到热态 **25,000 tok/s**（单个 ~300 token 分析单元仅需 ~12 ms），叠加后续热门书籍在线缓存分发，系统瓶颈已彻底从神经网络推理转移至**本地后处理管线、磁盘存取、IPC 传输与前端渲染交互**。

### 1.1 实测基线与根因总览（静态冻结 `ja_ginza_bert_large` 输入）

基于用户提供的 Colab L4 冻结包 `d:\Downloads\ginza_bert_frozen.jsonl.gz`（`ja_ginza_bert_large`, `fp16`），在隔离数据目录中提取《涼宮ハルヒの憂鬱》（`50e15d24f7d8066013aefddcdf29751c`）前 **10 个分析单元（共 8,306 字符，全部 10 单元命中冻结 GiNZA）**，于 `target/release/readux-nlp.exe` 测得改动前基线如下：

| 测量项 | 改动前实测基线（10 单元冻结 GiNZA） | 主要结构性根因（锚定源码） | 优化后目标指标 | 预期提升倍率 |
| :--- | :--- | :--- | :--- | :--- |
| **冷态 10 单元全管线 (`analyze-book`)** | 总耗时 **31,172.60 ms**（**266 字/s**, 0.32 单元/s）；单单元 P50 **2,913.56 ms**、P95 **4,875.09 ms** | 单线程串行 + `lookup` 占 80.0% + `unidic` 双读冷加载占 14.3% + `unify` 占 3.0% + 缓存双序列化写盘 677.6 ms | 10 单元热态/并发总耗时 **< 1,500–3,000 ms**（不含首进程冷加载词典则 **< 400–800 ms**，吞吐 ≥ **10,000–25,000+ 字/s**） | **> 10×–40×**（远超 500% / 6× 目标） |
| ├─ `lookup`（10 单元合计） | **24,951.53 ms**（均值 **2,495.15 ms/单元**） | 无跨单元缓存且键混入 `PosTag`/`reading`；`!candidate.minimal` 绕过批量过滤；未用 `prepare_cached`；空结果仍查 `EXISTS`；91%–98% 别名跳转首查 `entry_keys` 必空；逐条反序列化完整 `entry_previews` JSON；后台池上限为 1 | 10 单元合计 **< 500–900 ms**（热单元 **< 15–30 ms/单元**） | **25×–80×** |
| ├─ `unify`（10 单元合计） | **920.88 ms**（均值 **92.09 ms/单元**） | `SourceArtifact::validate` 重复 3 次、SHA-256 重复 5 次、`cover_range` 1000+ 次 `chars().collect()`、`structure_graph` 1800+ 次 JSON+SHA-256、`SourceAlignmentIndex` 建 2 遍 | 单核均值 **< 15–25 ms/单元**；多核并行等效 **< 5 ms/单元** | **4×–18×** |
| ├─ `unidic`（10 单元合计） | **4,469.84 ms**（含 CWJ/CSJ 词典双遍读盘冷加载 ~4.3 s） | `UniDicProvider::open` 读盘两遍（算 SHA-256 + 加载）；`providers` 全局单锁串行化 | 单遍读盘冷加载减半；热态多核无锁 **< 2 ms/单元** | 冷加载 **~2×**；热态多核 **4×–8×** |
| ├─ `ginza.frozen`（10 单元合计） | **76.43 ms**（均值 **7.64 ms/单元**） | `FrozenSourceStore` 单锁内解压 + 反序列化 + 校验 | 多只读连接锁外解压，**1–3 ms/单元** | **2.5×–5×** |
| └─ 缓存双序列化与落盘（10 单元差值） | **677.62 ms**（均值 **67.76 ms/单元**） | `AnalysisCache::insert` 持锁空跑全量 `serde_json::to_vec`（~5 MB/单元）+ 同步 `rmp_serde::to_vec_named` 写盘 | 移除 `serde_json::to_vec` + 瘦身结构 + 异步批写，主线程 **< 2 ms/单元** | **> 30×** |
| **磁盘缓存体积与重启恢复（10 单元）** | **44.50 MB**（10 文件，**4.45 MB/单元**）；重启恢复 10 单元 **997.86 ms**（**99.8 ms/单元**） | `ProviderToken.fields` 展开 29 列中文标签占 1.02 MB/单元；GiNZA 句法三重存储；`LookupTarget` 重复内嵌 `metadata_hints` 与双份 `matrix_request`；无压缩 `to_vec_named` | 10 单元磁盘 **< 1.5–3 MB**（**~150–300 KB/单元**）；重启恢复 10 单元 **< 100–200 ms**（**< 15–20 ms/单元**） | 体积缩减 **15×–30×**；恢复提速 **5×–10×** |
| **单单元 IPC 载荷（unit 0）** | `poll_document` 总计 **5.41 MB**（5,670,208 B），其中 `lookup` 占 **1.04 MB**（1,093,038 B） | 传整份未裁剪 `UnifiedDocument` 与未裁剪 `LookupTargetGroup`（含 `metadata_hints`/`candidate_targets`） | 裁剪后单单元 IPC **< 150–350 KB** | 缩减 **15×–35×** |
| **交互查词 `query_lookup_document`（10 词）** | 冷查均值 **73.59 ms**（峰值 **176.19 ms**）；**热缓存重查均值仍高达 24.50 ms** | 每次查词在查 `query_cache` **之前**先锁内深拷贝 1.04 MB `Value` 再全量反序列化 `LookupTargetGroup`（白耗 ~24 ms！）；前端无缓存且 `reader_word` 串行阻塞 `queryBusy` | 后端热查 **< 1–2 ms**、冷查 **< 15–25 ms**；前端缓存命中 **< 1 ms** | 热查 **> 15×**；冷查 **3×–7×** |
| **单文档 `query_target`（5 词均值）** | **2,052.24 ms/次**（`single_lookup_targets = 2,065.32 ms`） | 每次点击重跑整段 `targets::build_profiled` | 复用按 `(analysis_id, range)` 缓存的 `Arc<IndexedLookupTargetGroup>`，**< 15 ms/次** | **> 130×** |
| **前端滚动与增量渲染开销** | 后台每 200ms 到达任意单元触发全视口数百组件重渲染 + 同步 L7 全语料重排 | `activeRangesForCapsule` 每次返回新 `[]` 破坏浅比较；`partsFor` 每段排序整书注音；`createUnitLookup` 急切构建全单元活用/接续图；`L7SessionIndex` `flush: "sync"` 全量重排；整书 `ref` 深层 Proxy + 4 份 `Array.from(text)` | 视口渲染与更新主线程耗时降低 **75%–90%**，滚动稳定 60fps | **4×–10×**（满足 200%–300% 目标） |

> **实施范围说明**：本轮落地聚焦**前后端核心性能优化**（子项 A、B、C、D 及子项 E 的 IPC/渲染/交互/缓存优化）。**首屏渐进式渲染方案**（解除 `App.vue` 首屏 `readerReady` 阻塞改为 Tier 0→1→2 渲染）已完整保留记录于第 6 节备选方案中，供后续产品决策评估，本轮不改变现有首屏显隐策略（通过核心加速本身使首单元完成时间从 ~2.9s 降至 < 150ms）。

---

## 2. 总体协同架构设计

本方案不采用局部打补丁方式，而是通过 **5 条正交支柱**重构整条数据与控制流，使本地离线分析、静态冻结缓存、热门书在线分发与云端 GPU 流式推理运行在同一套现代分层架构上。

```mermaid
flowchart TD
    subgraph Sources ["Stage 1: 多源流式输入层 (ExternalSourceProvider)"]
        S1["本地冻结库<br/>FrozenSourceStore (多读连接)"]
        S2["在线热门书缓存<br/>CDN/对象存储分片 (zstd)"]
        S3["云端 GPU 流式推理<br/>HTTP SSE / WebSocket (25k tok/s)"]
        S4["本地 Python GiNZA<br/>回退进程 (不因切书杀进程)"]
    end

    subgraph Scheduler ["Stage 0: 抢占式视口调度中枢"]
        Q["距离加权优先级队列<br/>(可见页 > 预取 > 距视口距离升序)"]
        CT["细粒度 CancellationToken<br/>(session_id, generation, unit_id)"]
    end

    subgraph LocalPipeline ["Stage 2 & 3: 无锁多核本地后处理流水线"]
        U1["Vibrato UniDic 分词<br/>(Arc 无锁并发)"]
        U2["CPU Unify Pool<br/>(O(N log N) 零冗余校验)"]
        D1["常驻微索引<br/>ExactExistenceIndex (10MB)<br/>+ CompactMetaCache (15MB)"]
        L1["Lookup Builder Pool<br/>(批量 SQL + 内存判别)"]
    end

    subgraph Storage ["分层异步存储层 (独立写线程)"]
        LA["Layer A: Frozen Source<br/>(无 fields 展开 + zstd)"]
        LB["Layer B: LinguisticUnit<br/>(脱离 App 版本与词典 mtime)"]
        LC["Layer C: LookupTargetGroup<br/>(剥离 metadata_hints + zstd)"]
    end

    subgraph IPC ["Stage 4: Tauri v2 推送与瘦身投影"]
        CH["tauri::ipc::Channel 增量事件<br/>(替代 200ms/1000ms 轮询)"]
        DTO["ReaderUnitViewDTO<br/>(40-100 KB 原始字节响应)"]
        FG["前台独立词典连接池<br/>(O(1) Arc 索引直查, <15ms)"]
    end

    subgraph Frontend ["Stage 5: 前端渐进式渲染与交互"]
        T0["Tier 0 (<100ms): 原文 + 作者注音"]
        T1["Tier 1: 分词/注音校验 + 单元分片 L7"]
        T2["Tier 2: 词典胶囊 + 懒计算活用图"]
        FC["前端有界 LRU (单元投影/词典矩阵/正文) + 并行 reader_word"]
    end

    Q --> Sources
    Q --> U1
    CT -.抢占/取消.-> Sources
    CT -.取消检查点.-> U2
    CT -.取消检查点.-> L1

    Sources --> U2
    U1 --> U2
    U2 -->|产出 Layer B| L1
    U2 -.异步批量落盘.-> LB
    Sources -.异步批量落盘.-> LA

    D1 --> L1
    L1 -->|产出 Layer C| CH
    L1 -.异步批量落盘.-> LC
    U2 -->|Tier 1 就绪事件| CH

    CH --> Frontend
    DTO --> Frontend
    Frontend -->|点击查词| FC
    FC -->|未命中直查| FG
```

### 架构协同原则
1. **计算与状态解耦**：调度器、分析缓存、词典索引、语言产物、UI 投影严格分离，禁止在持有会话/调度锁期间执行磁盘 I/O、SQLite 查询、解压或序列化。
2. **数据分层与版本隔离**：神经网络输出（Layer A）、本地语言分析（Layer B）、本地词典目标（Layer C）各自拥有独立缓存键与生命周期。词典变更仅失效 Layer C，应用小版本升级不失效 Layer A/B，云端预分析与本地计算天然对齐在 Layer A 边界。
3. **读写与前后台物理隔离**：后台批量分析绝不阻塞前台点击查词与翻页响应；前台渲染绝不阻塞等待全单元或全书完成。
4. **零拷贝与按需投影**：内存持有强类型 `Arc<T>`，避免 `serde_json::Value` 中转 DOM；仅在跨 Tauri IPC 边界按前端实际消费字段生成最小 DTO，并仅在调试/诊断接口输出完整中间图谱。

---

## 3. 核心子系统详细实施方案

---

### 子项 A：词典引擎重构与双通道 Lookup 管线（消除最大 97.8% 耗时瓶颈）

> **目标**：`lookup_targets` 冷态由 1,431 ms → **< 80–110 ms**，热态由 1,131 ms → **< 6–15 ms**；`query_target` / `query_lookup_document` 由 1,036 ms → **< 15 ms**。

#### A.1 立即生效的查询路径与 SQLite 引擎改造
1. **移除 `!candidate.minimal` 过滤绕过**（`crates/readux-core/src/dictionary/targets.rs:1459`）：
   - 经全分支语义核对，`lookup_exact_form_profiled_with_pos` 的 SQL 匹配范围是 `contains_exact_batch` 的严格子集（零假阴性）。改为 `if !exact.contains(&query.form) { continue; }`，直接过滤全部词典未收录的单语素、专名、变形残片。
2. **缓存键降维与跨单元共享**（`targets.rs:1454-1475`, `lookup.rs:766-815`）：
   - `PosTag` 仅影响 `rank_entries`，`targets::metadata()` 完全不读取其排序分值；`query.reading` 也不参与 SQL 条件，仅在内存中校验读音冲突。
   - 将查库结果缓存键由 `(form, reading, pos)` 彻底降维为 **`(raw_form, normalized_form)`**，消除同一候选成对 `(form, Some(r))` 与 `(form, None)` 造成的 2× 穿透；将 `reading` 过滤与冲突判定移至内存中纳秒级完成。
3. **修复 4 处已审计的语义一致性裂口**（确保与重构后完全等价）：
   - `lookup::normalize_form` 与 `lookup_state::normalize_form_identity` 统一中点/连字符规范化规则，修复如 `"オープンカー"` 命中 `"オープン・カー"` 后被 `entry_matches_form` 误杀的问题；
   - `lookup_exact_form_profiled_with_pos` 内 `alias_reading` 与 `rank_entries` 统一采用 `effective_reading = reading.or_else(|| is_kana_query(form).then_some(form))`；
   - `exists_cache`（若保留）键改为 `(raw_word, normalized_word)`；
   - 清理 `contains_exact_batch` 与 `redirect_targets_in_database` 在 `alias_keys(kind=0)` 上的 9 行微小差异。
4. **SQLite 只读连接与 SQL 执行计划优化**（`crates/readux-core/src/dictionary/lookup.rs:165-214, 897-1073`）：
   - **连接打开参数**：采用 URI 只读不可变模式 `file:<path>?mode=ro&immutable=1`（`SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_URI | SQLITE_OPEN_NO_MUTEX`），消除 Windows 每次只读事务的 `LockFileEx`/`UnlockFileEx` 与文件头变更检测；初始化执行：
     ```sql
     PRAGMA query_only = ON;
     PRAGMA temp_store = MEMORY;
     PRAGMA mmap_size = 268435456; -- 256 MiB，多连接共享 OS 页缓存
     PRAGMA cache_size = -16000;   -- 16 MiB
     ```
   - **全面启用 `prepare_cached`**：覆盖 `contains_exact_batch`、`resolve_exact_forms_batch`、`redirect_targets_in_database`、`query_key_in_database`、`query_exact_headword_in_database`。
   - **一次性探测 `has_previews` 与空结果短路**：在 `DictionaryDatabase` 打开时执行一次 `SELECT EXISTS(SELECT 1 FROM entry_previews)` 缓存为 `bool`；`materialize_index` 入口检测 `rows.is_empty()` 立即返回。
   - **消除 91%–98% 别名首查空跑与 3 次 `TEMP B-TREE`**：
     - 实测 `daijirin.db` 99.6%、`crown.db` 97.7% 的 `aliases.target` 均直接命中 `entries.headword` 而非 `entry_keys(k=0)`。
     - 对后台构建路径，将直查与别名跳转合并为**每库单次批量 `JOIN` SQL**（基于 `json_each(?1)` 传入去重后的未命中热词列表）：
       - 分支 1（直查）：`json_each` → `JOIN entry_keys k` / `entries e` → `LEFT JOIN entry_previews p ON p.entry_id = e.id`（当 `has_previews == true` 时完全省去 2 个相关标量子查询与 2 次 `TEMP B-TREE`）；
       - 分支 2（别名）：`json_each` → `JOIN aliases a` → `JOIN entries e ON e.headword = a.target` → `LEFT JOIN entry_previews p ON p.entry_id = e.id`（一步消除 N 次往返、首查空跑与 N+1 预览查询）。
   - **轻量化预览反序列化**：为 `build_profiled` 定义仅含 8 个必要字段的 `CompactPreviewEntry`（`occurrence_id`, `display_form`, `canonical_form`, `scoped_forms`, `reading`, `pos_tags`, `entry_kind`, `usage_tags`, `has_definition`），通过 `serde::Deserialize` 忽略 `pronunciations`/`short_note`/`links`/`adapter_diagnostics`/`style_profile`，减少 30%+ JSON 分配与拷贝。

#### A.2 进程级共享双层常驻内存索引（总内存预算 ~20–28 MB）
1. **Layer 1：`ExactExistenceIndex`（~10–12 MB，进程级 `Arc` 只读共享）**
   - 覆盖 4 本词典全部精确键并集（实测 786,960 个 distinct 键，15.79 MB 原始 UTF-8）。
   - 采用紧凑哈希指纹表（96-bit 或 64-bit 双哈希 / `fst::Map`）映射到 **`u16` 路由位图**（低 8 位 `exact_dict_mask` 表示命中的词典集合，高 8 位 `alias_dict_mask` 表示存在别名的词典集合）。
   - 随 `.db` 缓存为同目录紧凑二进制侧车索引文件（如 `exact-index.v1.bin`，按各 `.db` 文件摘要校验），冷启动 `mmap` 加载 **< 5 ms**。
   - **收益**：100% 替代 `contains_exact_batch`（0 SQL）；精准跳过未收录词典（减少 50%–75% 查库）与无别名词典（减少 ~80% 别名查库）。
2. **Layer 2：`CompactMetaCache`（~10–18 MB，进程级跨单元共享并发 LRU）**
   - 键：`(raw_form, normalized_form)`；值：`Arc<[CompactEntryMeta]>`（每条 ~64–96 B，含 `dict_idx`, `entry_id`, `flags`, `normalized_reading`, `normalized_forms`）。
   - 采用分片并发 LRU（如 16 分片 `RwLock` + 有界 LRU，总容量 **16,384–32,768** 词形）。依托日语 Zipf 分布，覆盖 **92%–96%** 的日常阅读 token 出现频次，使整本书除首章冷查外接近零 SQL。

#### A.3 `targets.rs` 候选生成算法与 `LookupTargetGroup` 瘦身
1. **`targets.rs` 算法降阶**：
   - `valid` / `display_valid` 用 `chars.len() + 1` 布尔前缀和数组替换线性扫描（$O(N \cdot E) \to O(1)$）；
   - `chains` 构建 `HashMap<&str, usize>` 消除多处 $O(C^2)$ 线性查找；
   - `ruby_validations.is_empty()` 时跳过 `targets.rs:1110-1128` 全量遍历；
   - `atoms` 连续序列循环（`916-994`）先检查 `candidates.contains_key(&range)` 与预索引 `bunsetsu_id[atom_idx]` 再分配字符串；
   - 贪心外层/内层选择（`1529-1671`）按 `range[0]` 分桶将 $O(L \cdot C^2)$ 降至 $O(C)$；
   - 清理不可达的 `"incompatible"` 死代码分支；`source_revision` 改用轻量增量哈希字段而非整棵树 `serde_json::to_string`。
2. **`LookupTargetGroup` 瘦身（752 KB → ~60–110 KB，压缩 85%+）**：
   - `metadata_hints` 仅在 `build_profiled` 构建期作为临时内部结构使用，生产输出与持久化中置空（仅在显式诊断模式 `lookup_report` 填充）；
   - `candidate_targets` 在阅读器会话载荷中剥离；
   - `MatrixRequest` 剥离与 `LookupTarget` 重复的 `target_id`/`observed_form`/`lookup_forms`/`reading_constraints` 以及未消费的 `metadata_entry_ids`/`source_evidence`；`targets::query` 直接从强类型 `LookupTarget` 构造查询参数（对 `p5_lookup.rs` 与 `test_reader_pipeline.py` 的断言通过兼容字段或仅在诊断/完整接口保留）；
   - `CompleteUnit` 与 `Session` 中将 `lookup` 由 `serde_json::Value` 改为强类型 **`Arc<IndexedLookupTargetGroup>`**（内嵌 `target_index: HashMap<String, TargetRef>` 实现 $O(1)$ 按 `target_id` 查找）。
3. **彻底分离后台 `build_profiled` 与前台 `query_target` / `query_lookup_document`**：
   - `query_lookup_document` 直接从 `Session` 的 `Arc<IndexedLookupTargetGroup>` $O(1)$ 读取目标（**0 clone、0 JSON 反序列化**），查词走独立前台 `DictionaryPool`；
   - `query_target`（单文档 API，供 `inspect_lookup_cases.py` 与调试使用）在 `AnalysisEngine` 内以 `(analysis_id, range)` 缓存 `Arc<IndexedLookupTargetGroup>`，消除单文档遍历 20 个词条时重跑 20 次全段 `build_profiled`。

---

### 子项 B：NLP & Unify 后处理 CPU 管线重构（提速 500%+ 并释放多核并发）

> **目标**：单核 `UniDic + Unify` 由 123 ms → **15–22 ms/单元**（6×–8×），8 核等效 **3–5 ms/单元**；解除全链路锁阻塞。

#### B.1 消除重复校验、重复拷贝与隐性序列化
1. **单次校验与可信冻结通道**：
   - 在 `SourceArtifact` 上记录内部校验状态（或拆分为 `VerifiedSourceArtifact` 新类型）。`FrozenSourceStore::get_external` 校验一次（或对来自受控缓存/云端带签名校验和的记录仅做轻量 `text_sha256` + `text_characters` 核验），彻底移除 `unify.rs:51` 与 `structure_graph.rs:118` 的第 2、3 次重复 `validate` 及第 4、5 次 `SHA-256`。
2. **删除白算投影与重复构建**：
   - 移除 `alignment::align_artifact` 中紧接着被 `unify.rs:148-155` 覆盖的 `alignment_group::from_syntax`，以及 `structure_graph::build` 中的第 3 次 `alignment_group::from_source`（统一计算 1 次向下透传）；
   - 将 `unify.rs:163` 构建的 `SourceAlignmentIndex` 以 `&SourceAlignmentIndex` 传入 `morphology::collect_with_external` -> `morphology_machine::compose`，彻底消除 `linguistic_context.rs:28-33` 的第 2 次完整构建；
   - 在 `unify_with_sources` 入口仅执行一次 `let chars: Vec<char> = text.chars().collect()`，向下以 `&[char]` 共享给全部子阶段（消除 15+ 处顶层及 1000+ 处 `cover_range` 重复分配）。
3. **移除 `AnalysisCache::insert` 隐性全量 JSON 序列化**（`crates/readux-core/src/analysis_cache.rs:32-35`）：
   - 引入 `trait CacheSizable { fn estimated_bytes(&self) -> usize; }`，按内部 `Vec` 长度 O(1) 估算内存字节数（或在写盘后复用真实压缩/编码字节数），彻底消灭每次入缓存时构造并丢弃 2–6 MB JSON 字节数组的热点。
4. **缓存配置与词典目录签名**：
   - `ProviderManager::settings()` 改为内存 `Arc<RwLock<ProviderSettings>>` + 文件 mtime/写入口同步更新，避免每单元读磁盘 JSON 3 次；
   - `dictionary_sources` 摘要在引擎启动与词典变更事件时计算缓存，避免每单元 `read_dir` + 全目录 `stat`。

#### B.2 核心算法降阶与零拷贝优化
1. **`alignment::cover_range`（`crates/readux-nlp/src/alignment.rs:27-82`）**：
   - 接收预构建 `&[char]`，对已按 `char_range[0]` 排序的 `morphemes` 使用 `partition_point` 二分定位（$O(N \cdot (|text|+M)) \to O(N \log M)$）。
2. **`structure_graph::build`（`crates/readux-nlp/src/structure_graph.rs:78-365`）**：
   - `stable_id` 放弃 1,800+ 次 `serde_json::to_string` + `Sha256`，改用轻量流式确定性哈希（直接哈希关键字段字节流，如 FNV-1a / xxHash64 / 增量 Sha256 无需 JSON 序列化）；
   - 预提取 `sentences` 有序列表与 `alignment_group` 按 `morpheme_id` 映射表，将 `Sentence` 查找与 `alignment_group` 关联由 $O(N^2)$ 降至 $O(N \log S)$ / $O(N)$；
   - 候选重叠竞争改用扫描线（Sweep-line，按 `range[0]` 排序后仅比较活跃区间），降至 $O(C \log C)$。
3. **`alignment_group::collect`（`alignment_group.rs:134-180`）**：
   - 先用并查集归类节点，再单趟遍历 `edges` 按 `root()` 分桶写入对应分量（$O(M^2) \to O(M \alpha(M))$）。
4. **`formation::add_ginza_candidates`（`formation.rs:117-555`）**：
   - 直接复用 `SourceAlignmentIndex::incoming_deps`（$O(T \cdot R) \to O(T)$）；预传 `chars.len()` 与 `&[char]` 切片；用 `HashSet` 去重与扫描线冲突检测替代 $O(K^2)$ 循环。
5. **`SourceAlignmentIndex` 与 `morphology_machine::compose`**：
   - `tokens_overlapping_range` / `overlapping_morphemes`（`source_alignment.rs:304, 437`）改用二分查找返回 `&[AlignedGinzaToken]` 切片或迭代器（0 堆分配）；
   - `morphology_machine.rs:1495` 消除 `source.to_vec()` 全量深拷贝（改为只读借用 + 稀疏覆写表）；缓存 `(prev_idx, curr_idx) -> Transition` 消除 `suffix_sequence` 与主循环重复查 54 条规则；`chains` 用 `Vec` 下标引用避免 `previous.clone()` 与线性查父链。
6. **`sources::parse_fields` 与规则静态缓存**：
   - `sources.rs:10-46` 用轻量 CSV 切片解析器替代每 token 重建 `csv::ReaderBuilder`；`ProviderToken` 持久化与内存表示剥离 29 个重复中文 `label` 的 `FeatureField`（改为按索引访问 `raw_feature` 或静态表投影）；
   - 为 `grammar_catalog`（900 KB JSON）、`language_rules::expressions()`、`language_rules::word_formations()`、`expression_catalog::load()` 补齐 `OnceLock` + `HashMap` 索引；为 `rules::matches` 预建首词/词性倒排索引与每 token `morphology::features` 缓存，防止后续启用应用规则层时发生性能回退。

#### B.3 解除多核并发单锁
1. **`AnalysisEngine::providers` 无锁化**：`vibrato::Tokenizer` 原生 `Send + Sync`（`new_worker(&self)` 接受不可变引用）。将 `Mutex<HashMap<Register, UniDicProvider>>` 替换为 `OnceLock<Arc<UniDicProvider>>`（双槽 CWJ/CSJ），冷启动仅单次读盘同时算 SHA-256 与构建词典，多线程完全无锁并发分词。
2. **`FrozenSourceStore` 读写分离**：只读路径采用每线程独立只读 SQLite 连接（WAL 并发读），并将 **gzip/zstd 解压 + msgpack 反序列化 + 校验完全移出连接持有期**；写路径通过单一异步批写通道合并事务提交。

---

### 子项 C：三层正交缓存存储与 3.15 GB 膨胀消除

> **目标**：`analysis-cache` 磁盘体积由 **3.15 GB（~3.6 MB/单元）→ ~40–80 MB（~45–90 KB/单元）**；`frozen-sources.sqlite` 由 **4.20 GiB → ~400–700 MB**；磁盘恢复延迟由 ~25–40 ms → **< 3 ms/单元**。

#### C.1 三层正交存储模型与缓存键设计

| 层级 | 存储介质与格式 | 精确缓存键（最小失效边界） | 精简内容 | 预期单单元体积 |
| :--- | :--- | :--- | :--- | :--- |
| **Layer A：Source 层** | `frozen-sources.sqlite`（WAL，无键名 `rmp_serde::to_vec` + **Zstd** level 3） | GiNZA: `(text_sha256, provider_id, model_digest)`<br/>UniDic: `(text_sha256, routing_digest, dict_sha256)` | ① GiNZA：移除 `compound.features.parts` 重复与恒等 `normalization_map`；v2 将 `features: Value` 强类型化。<br/>② UniDic：彻底移除 29 列 `FeatureField` 与中文 `label`，仅存紧凑 `[(char_range, raw_feature)]`（压缩前 1.02 MB → ~45 KB）。 | GiNZA: **~15–30 KB**<br/>UniDic: **~8–15 KB** |
| **Layer B：Linguistic 层** | `cache-v2.sqlite`（单库分表 + LRU 淘汰）或 `zstd` 分片；无键名 msgpack + Zstd | `(layer_a_digest, unify_algo_rev, phrase_algo_rev, morphology_config_sha256)`<br/>**彻底脱离 `CARGO_PKG_VERSION` 与本地词典 mtime** | 仅存阅读器与查词依赖的核心语言层：`morphemes`, `ruby_validations`, `morphology`, `phrase`, `formation`, `grammar`, `expression`。<br/>**剔除**：`source.tokens[*].fields`、`external_sources`、`structure_graph`、`structure`、`provider_token_alignments`、`bunsetsu`/`clause` 冗余副本（调试面板需看时由 Layer A 毫秒级现场重算）。 | **~15–35 KB**（原 ~2.8 MB，缩减 80×–180×） |
| **Layer C：Lookup 层** | 同 `cache-v2.sqlite` 独立表；无键名 msgpack + Zstd | `(layer_b_digest, anchor_range, dict_content_digest)`（词典摘要基于内容指纹而非路径/mtime） | 仅存精简 `outer_targets`, `inner_targets`, `grammar_targets`, `excluded_ranges`（剥离 `metadata_hints`、`candidate_targets`、`matrix_request` 冗余副本）。 | **~8–20 KB**（原 ~0.75 MB，缩减 40×–90×） |

#### C.2 异步落盘与容量管理机制
- **异步批量写盘线程**：Layer A / B / C 写入均经有界通道投递至独立低优先级写盘线程，每 50–100 ms 或每 16 个单元合批 `BEGIN IMMEDIATE ... COMMIT`，消除原 `analysis_engine.rs:674-679` 的同步写盘延迟及同 PID 临时文件竞态冲突。
- **有界容量 LRU 回收**：为 `cache-v2.sqlite` 记录 `last_accessed_at` 与 `byte_size`，设置可配置磁盘上限（如默认 512 MiB），空闲时自动按 LRU 淘汰过期/超限记录，防止缓存无限膨胀。
- **兼容性与平滑迁移**：启动时自动检测旧 `analysis-cache/*.msgpack` 目录并可选择性后台清理或标记只读降级；所有读取路径严格校验 schema version，不兼容版本直接走快速重算。

---

### 子项 D：抢占式调度中枢、锁解耦与云端流式推理兼容层

> **目标**：彻底消除锁互锁与假死；支持翻页即时抢占与切书无缝切换；原生对接 Colab L4 / 4060 Ti 流式推理与在线热门书缓存。

#### D.1 消除 4 处高危并发缺陷
1. **修复 `DictionaryPool` 丢失唤醒与槽位隔离**（`analysis_engine.rs:46-109`）：
   - 拆分为独立 `foreground_pool`（容量 3–4）与 `background_pool`（容量 `min(cpu_cores / 2, 4)`），各配独立 `Condvar`（或改用 `tokio::sync::Semaphore`）；
   - 将 `"diagnostic"` 归入独立低优先级或与前台隔离，绝不与后台单槽互锁。
2. **打破 `DocumentSessions.state` → `external.lock()` 链式假死**：
   - 将 `ProviderManager` 拆分为 `Arc<RwLock<ProviderSettings>>`（纯配置只读）与独立异步调度执行器；
   - `DocumentSessions::{open, control("range"), invalidate_sources}` 绝不在持 `state` 锁期间调用 `cached_units()` 扫描全书磁盘与 SQLite。改为：持锁仅更新内存状态与优先级队列（微秒级），缓存探测与任务派发完全在锁外异步执行。
3. **非破坏性取消（停止杀本地 Python GiNZA 进程）**：
   - 引入按 `(session_id, generation, unit_id)` 粒度的 `CancellationToken`：
     - 翻页/切书仅撤销尚未开始或可中断的远端请求，并丢弃旧代次任务提交，**不再执行 `workers.remove(id)` -> `child.kill()`**；
     - 在本地 `unify` 与 `lookup` 阶段入口设置取消检查点，陈旧单元快速退出。
4. **修复 `ReaderEngine` 会话生命周期脱节与 SQLite 同步阻塞**：
   - 统一 `reader_open_book` 与文档会话归属，确保切书与 `reader_close` 正确关闭旧 `DocumentSession`；
   - 将 `src-tauri/src/lib.rs` 中其余 15 个同步文件/SQLite 命令改为 `async` + `spawn_blocking`；为 `library.sqlite` 与 `reader-state.sqlite` 开启 `PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;`。

#### D.2 距离加权动态优先级调度器（跟随用户翻页）
替换当前 `document_session.rs:214-246` 中“先首屏、其余从第 0 页顺序扫”的静态数组策略，改用基于 `(tier, distance_to_viewport, direction_bias)` 的动态优先级调度器：
- **P0（Immediate）**：当前可见视口内单元（按屏幕上到下顺序）；
- **P1（Prefetch-Forward）**：视口下方紧邻 2 个单元（贴合顺序阅读趋势）；
- **P2（Prefetch-Backward）**：视口上方紧邻 1 个单元；
- **P3（Background-Fill）**：全书剩余单元按 **距当前视口偏移量由近及远** 排序（而非从第 0 页重头开始）。
- 翻页指令到达时立即更新 `viewport_range` 与 `viewport_epoch`，O(1) 重算队列权重并唤醒 worker；若某单元已命中 Layer B/C 磁盘缓存，则走独立 **Fast-Restore 通道**（< 3 ms/单元）优先直达前端，不与冷计算单元排队。

#### D.3 面向云端 L4（25,000 tok/s）与在线热门书缓存的统一流式接入架构
定义统一的 `ExternalSourceProvider` 异步流式 Trait，将「本地冻结库」「在线热门书缓存」「云端 GPU 流式服务」「本地 Python 回退」纳入同一套多级回退链：

```rust
/// 外部句法来源统一契约（稳定边界：readux.source-analysis.v1 / v2）
pub enum SourceResolution {
    /// 命中本地冻结库或在线热门书缓存
    Cached(Arc<VerifiedSourceArtifact>),
    /// 由流式推理通道异步到达
    Streaming,
}

pub struct BatchInferenceRequest {
    pub book_id: String,
    pub session_id: String,
    pub priority_epoch: u64,
    /// 按距离视口优先级排序的 (unit_id, text_sha256, prepared_text)
    pub units: Vec<UnitSourcePayload>,
}
```

**多级路由与流式协同机制**：
1. **Level 0（本地 `FrozenSourceStore` 批量探测）**：单次 `SELECT text_sha256 FROM frozen_external_sources WHERE text_sha256 IN (...)`（毫秒级批量筛出本地已冻结单元，直接喂给 Stage 2 CPU Unify Pool）。
2. **Level 1（在线热门书缓存拉取）**：对未命中单元，携带 `book_fingerprint` / `unit_hashes` 查询热门书静态/对象存储清单（Manifest）；命中后按视口所在分片（每片 4,000–8,000 字，约 5–10 单元，Zstd/Brotli 压缩约 150–300 KB）并发 HTTP Range / 分片拉取，解压即逐单元投递至 Stage 2 CPU Pool。
3. **Level 2（云端 GPU 流式推理，HTTP/2 SSE 或 WebSocket）**：
   - 将缺失单元按视口优先级组织为动态微批（首屏优先发送 2–4 单元低延迟微批，随后后台发送 16–32 单元高吞吐大批，贴合 L4 / 4060 Ti 长度分桶批处理特性）；
   - 云端每完成一个批次即通过 SSE/WS 流式推送 `SourceArtifact`（建议采用 `msgpack + zstd` 二进制帧，单 10 万 token 书仅 ~2.5–3 MB）；
   - **翻页重排控制帧**：当用户大跨度跳转章节时，客户端发送 `reprioritize(viewport_unit_ids)` 或 `cancel_batch(old_epoch)`，云端调度器优先插入新视口单元，本地 Stage 2/3 同步切换焦点；
   - **有界背压（Backpressure）**：Stage 1 → Stage 2 与 Stage 2 → Stage 3 之间采用有界通道（容量如 32–64 单元），保证即使云端以 25,000 tok/s 突发下发整本书，本地内存峰值也稳定可控。
4. **Level 3（本地 Python GiNZA 回退）**：离线或云服务不可用时自动降级，保持本地子进程常驻复用。

---

### 子项 E：Tauri IPC 协议升级与前端渲染/交互全面优化

> **目标**：交互查词与翻页渲染效率提升 **200%–300%+（3×–4× 以上）**；消除开书黑屏等待、200ms/1000ms 空轮询与翻页请求堆积；原生支持渐进式分层渲染。

#### E.1 Tauri IPC 通信与载荷重构
1. **消除开书全文 3 次 IPC 往返**：
   - `reader_open_book` 返回书籍元数据与正文后，Rust 后端在同一步或基于 `book_id` 直接在 Rust 侧完成 `DocumentPlan`（`prepare_text` + 切片）并将 `origins: Vec<usize>` 留在 Rust 内存，仅向前端返回轻量化 `BookSessionHeader`（`session_id`, `units` 的 `id` 与 `anchor.char_range` 列表，仅数 KB），**彻底消除前端回传整书 `analysisText` 与后端回传 30 万元素 `origins` 数组**。
2. **Tauri v2 `Channel` / Event 推送取代 200ms/1000ms 轮询**：
   - `open_document` 接收前端传入的 `tauri::ipc::Channel<SessionEvent>`，后端在单元状态跃迁时主动推送轻量事件（不含数 MB 大对象）：
     - `ProgressUpdated { progress }`（节流 100ms 合并推送，全书完成后 0 流量）；
     - `UnitTierReady { unit_id, generation, artifact_revision, tier: 1 | 2 }`；
     - `UnitFailed { unit_id, error }`。
   - **收益**：彻底消除 `useDocumentSession.ts` 的 200ms/1000ms 无限轮询，也消除云端高吞吐下发时 `history`（上限 32）溢出引发的 80–140 MB `snapshot: true` 雪崩。
3. **按需拉取瘦身 `ReaderUnitViewDTO`（4–6 MB → 40–100 KB）**：
   - 前端仅在单元落入 `visibleRange ± prefetch` 且收到 `UnitTierReady` 时，批量拉取 `fetch_unit_views(session_id, unit_ids, tier)`；
   - 后端使用 **`tauri::ipc::Response`** 直接返回紧凑 JSON/二进制字节流（跳过 `serde_json::Value` 构造与二次序列化）；
   - `ReaderUnitViewDTO` 严格裁剪为前端实际消费字段：
     - Tier 1：`morphemes`（紧凑字段）、`ruby_validations`、`morphology`（原始链与算子，不含预生成图示）、`phrase`（L7 必需子集）、`routing.selected`；
     - Tier 2：精简版 `outer_targets` / `inner_targets` / `grammar_targets`（无 `metadata_hints`、`candidate_targets`、`matrix_request`、`pos_evidence`）；
     - 调试面板（`ProviderPanel.vue`）打开时再按需请求 `fetch_unit_diagnostics(unit_id)`。

#### E.2 前端渐进式分层渲染状态机（Progressive Tiers）
打破当前 5 处强耦合 `CompleteUnit` 的硬门控：

| 渲染层级 | 触发条件 | 延迟目标 | 前端呈现与交互能力 |
| :--- | :--- | :--- | :--- |
| **Tier 0（即时可读）** | `currentDocument` 编译完成（解除 `App.vue:57-63` `readerReady` 阻塞） | **< 100–250 ms** | 立即挂载 `<ReaderDocumentView>`，渲染清洁正文、图片、章节目录与作者原始注音，允许用户零等待滚动、翻页与跳转章节 |
| **Tier 1（语言结构就绪）** | 对应单元 Layer B（Unify）完成 | **< 30–80 ms**（冻结/云端就绪后） | 激活 UniDic 词边界、校验后注音、活用链摘要、L7 句法叠加层与内置功能词/语法即点即查 |
| **Tier 2（词典目标就绪）** | 对应单元 Layer C（Lookup）完成 | **< 15–50 ms**（紧随 Tier 1） | 激活完整复合词外层/内层胶囊、多表记切换与 0 延迟点击/悬停查词 |
| **Tier 3（云端增强/热替换）** | 云端 BERT-large 或 LLM 释义流到达 | 异步无感更新 | 按 `(unit_id, artifact_revision)` 原地替换本地回退分析结果，保持滚动位置与当前阅读焦点不跳动；词典弹窗支持 `ReadableStream`/Channel 流式追加 LLM 语境义项高亮 |

#### E.3 前端渲染、响应式与内存存取重构
1. **清除深层 Vue 响应式 Proxy 包装**：
   - `src/App.vue:35-36`：`currentBook`、`currentDocument` 改为 `shallowRef` + `markRaw`；
   - `src/components/reader/ReaderDocumentView.vue:293-296, 325-327`：`activeDetail`、`lookupHistory`、`componentHistory` 改为 `shallowRef`；
   - `src/components/reader/syntax/ParagraphSyntaxOverlay.vue:155-161`：6 个几何/SVG 数组全部改为 `shallowRef`；
   - `paragraphSyntaxMetrics` / `diagramHeights` 改为有界 LRU 或随滚出视口清理。
2. **消除整视口级联重渲染与 DOM 热点**：
   - `ReaderDocumentView.vue:1768-1799`：`activeRangesForCapsule()` 在无命中时返回模块级共享冻结常量 `EMPTY_ACTIVE_RANGES = Object.freeze([])`，避免每次父组件渲染破坏全部数百个 `<ReaderCapsule>` 的 props 浅比较；
   - `ReaderCapsule.vue:11-13`：将 `renderBlocks()` 改为 `computed`，同时将模板中的 `findMatchClass` / `builtinParticle` 预计算在 `TextPart` 投影中，禁止模板渲染期线性扫描 `morphemes` 或构造对象；
   - `v-for` 内联 `:ref` 函数改为固定引用或指令，避免每次更新解绑重绑；
   - `handleScroll()` 内通过 `requestAnimationFrame` 合批更新 `currentOffset`，避免每帧驱动整个阅读视图重渲染。
3. **消除主线程长任务与重复整书分配**：
   - **合并 4 份整书 `Array.from(text)`**：由 `ReaderDocument` 统一提供不可变只读字符索引或 UTF-16→Unicode scalar 偏移表；修复 `App.vue:368` 每 700ms 滚动保存进度时 `Array.from(analysisText).length` 的整书拷贝；`find.ts` 改用原生 `indexOf` + 预建偏移映射。
   - **段落级注音预索引**：在文档编译阶段将 `prepared.value.annotations` 按段落 `blockIndex` 分桶预建 `Map<number, Annotation[]>`，彻底消除 `partsFor()` 中每段遍历并排序整书数千条注音（60,000 次检查 → 仅查本段 0–5 条）。
   - **懒计算活用词条与接续图**：`createUnitLookup()`（`ReaderDocumentView.vue:692-728`）仅计算轻量胶囊范围与命中坐标（移除 `readerCapsuleRanges` 的 $O(T \cdot C^2)$ 扫描），将昂贵的 `morphologyEntry`、`morphologyConnectionDiagram`、`morphologyStemDiagram` 彻底改为**点击或悬停命中该词时按需计算并缓存**（单单元投影耗时可降 80%+）。
   - **单元分片增量 L7 索引**：重构 `src/reader/syntax/store.ts`：
     - 取消 `flush: "sync"` watcher，改为按需/空闲帧增量更新单单元分片，**不再在任意远端单元完成时清空全部 `paragraphCache` 并重排拼接 24 个单元的全量语料数组**；
     - `sliceParagraphL7()` 与 `resolveL7Focus()` 改为先按 `unitId` 定位 1–2 个相关分片，再在分片内做二分查找（$O(N) \to O(\log U)$）。
   - **消除布局抖动**：
     - `ParagraphSyntaxOverlay.recompute()` 合批至单一 `requestAnimationFrame`，第一趟统一采集所有 `[data-char-start]` 的 `getClientRects()` 缓存到局部 `Map`，消除 3 轮重复 DOM 布局读取；
     - `monitorLookupPointer`（`ReaderDocumentView.vue:2303`）通过 `rAF` 节流，避免每次 `pointermove` 强制触发 `elementFromPoint` 同步重排。
4. **交互查词加速与翻页防堆积**：
   - **前端查词三层加速**：
     1. 建立前端共享有界 `lookupResultCache`（容量 512，按规范化 `lookup_forms` + `selected_form` 为键）与 `inflightLookupMap`（并发去重）；
     2. 建立主/组分 `TooltipPanel` 共享的有界 `loadedEntries` LRU（容量 256），消除组分面板销毁重建导致的缓存丢失与内存泄漏；
     3. 将 `refreshWord()`（`reader_word` IPC）**彻底移出 `queryBusy` 阻塞路径**，词典结果返回后立即解除骨架屏展示释义，词汇熟悉度标签并行异步刷新；同时将悬浮触发防抖由 60ms 调优至 100–120ms 并配合取消令牌抑制扫词请求风暴。
   - **翻页 `request_range` 最新值合并（Latest-only Coalescing）**：
     - 替换 `useDocumentSession.ts:95-121` 的 FIFO `controls.then(...)` 积压链，快速跨章滚动时仅保留最新视口范围，覆盖未发出的过期请求，且不再阻塞事件接收；修复 `startText()` 缺失 `openGeneration` 竞态保护与 `rowProjectionCache` 漏检 `findMatches` 的缺陷。
   - **前端独立有界单元投影 LRU**：
     - 前端维护独立的轻量投影 LRU（保留最近 64–96 个已裁剪 `ReaderUnitViewDTO`，内存占用仅 ~4–8 MB），不再因后端 24 单元淘汰通知直接销毁前端已投影结构，使长距离回翻瞬时命中。

---

## 4. 分阶段可执行实施路线图与验收体系

为保证每个阶段可独立交付、可量化验证、且零语义回归，建议按以下 **5 个协同阶段（Phase 1 – Phase 5）**推进：

### Phase 1：止血与 P0 零风险高收益重构（预计即可实现纯后处理 5×–10×、点击查词 30×+ 提速）
- **后端核心**：
  1. `targets.rs` 移除 `!candidate.minimal` 绕过；将 `lookup_cache` 降维为 `(raw_form, normalized_form)` 并提升为进程级共享 `CompactMetaCache`（初步容量 16,384）。
  2. `lookup.rs` 启用 `immutable=1` + `PRAGMA mmap_size/temp_store/cache_size`；全热路径换用 `prepare_cached`；`has_previews` 移至打开期一次探测；空结果短路；别名跳转优先直查 `entries.headword`。
  3. `analysis_engine.rs` 修复 `DictionaryPool` 双 `Condvar` 丢失唤醒与 `"diagnostic"` 槽位错配；`query_target` 按 `(analysis_id, range)` 缓存 `Arc<IndexedLookupTargetGroup>`；`query_lookup_document` 直接 $O(1)$ 访问强类型 `Arc<IndexedLookupTargetGroup>`（消除每次点击 clone + 反序列化 752 KB）。
  4. `analysis_cache.rs` 移除 `insert()` 中 `serde_json::to_vec` 测字节大小。
- **前端核心**：
  1. `ReaderDocumentView.vue` 将 `refreshWord()` 移出 `queryBusy` 阻塞链；增加 `lookupResultCache`、`inflightLookupMap` 与共享有界 `loadedEntries` LRU。
  2. 共享 `EMPTY_ACTIVE_RANGES`、`ReaderCapsule` `renderBlocks` 改 `computed`、`App.vue` `currentBook`/`currentDocument` 改 `shallowRef`、修复 `App.vue:368` `Array.from(analysisText).length` 与 `useDocumentSession` `pending === 0` 停止空轮询 + `request_range` coalescing。
- **Phase 1 验收标准**：
  - `cargo test -p readux-core` 全通过；`npm run test:ui` 全通过；
  - `scripts/inspect_lookup_cases.py` 全字段输出与基线严格核对（仅允许已记录的 4 处显式缺陷修复差异，单独复核）；
  - `scripts/test_reader_pipeline.py` 通过，且 `lookup_targets` 热态耗时 < 150 ms，`query_target` / `query_lookup_document` < 30 ms。

### Phase 2：词典微索引、批量 SQL 与 NLP/Unify 算法重构（达成纯后处理单核 15×–30×、多核 50×+）
- **词典层**：
  1. 构建 Layer 1 常驻 `ExactExistenceIndex`（带 `exact_dict_mask` + `alias_dict_mask` 路由位图及侧车缓存文件）。
  2. 为 `build_profiled` 新增每库单次批量 `JOIN entry_previews` SQL 接口与轻量化 `CompactPreviewEntry` 反序列化；修补 4 处语义一致性裂口。
  3. 完成 `targets.rs` 前缀和 `valid`、分桶贪心选择、`atoms` 延迟分配、`ruby_validations` 空短路。
- **NLP & Unify 层**：
  1. 消除 3× `SourceArtifact::validate`、5× SHA-256、3× `alignment_group`、2× `SourceAlignmentIndex::build`、15+× `chars().collect()`。
  2. 完成 `cover_range` 二分、`structure_graph` 流式快速哈希与扫描线、`alignment_group` 分桶、`formation` 复用 `incoming_deps`、`morphology_machine` 去深拷贝与转移缓存、`parse_fields` 切片解析、`grammar_catalog` / `language_rules` `OnceLock` 缓存。
  3. `AnalysisEngine::providers` 无锁 `Arc` 化、`FrozenSourceStore` 读写分离 + 锁外解压、后台词典池扩容 + 多核 worker 池并行化。
- **Phase 2 验收标准**：
  - 10 单元《涼宮ハルヒの憂鬱》静态冻结 GiNZA 基准复测：单核 `UniDic + Unify` ≤ 22 ms/单元，热态 `build_profiled` ≤ 15 ms/单元；8 核并行端到端吞吐 ≥ 40,000 字符/s（覆盖 L4 25,000 tok/s）。

### Phase 3：三层正交存储与缓存重构（磁盘体积缩减 40×–80×）
1. 拆分 `CompleteUnit` 为 Layer A（精简 `ProviderToken` 去 `fields` 展开）/ Layer B（去重复图谱与版本号解耦）/ Layer C（去 `metadata_hints` 与冗余 `MatrixRequest`）。
2. 统一改用无键名 MessagePack + Zstd（引入 `zstd` crate 或高吞吐压缩层）存入 `cache-v2.sqlite`，配合独立异步批量写盘线程与 512 MiB LRU 自动回收。
3. 修复 `ReaderEngine` 会话关闭脱节与剩余同步 Tauri 命令异步化 + WAL 模式。
- **Phase 3 验收标准**：
  - 相同 10 单元缓存磁盘占用下降 ≥ 95%，冷启动缓存恢复速度 < 3 ms/单元；
  - 变更词典时验证 Layer A/B 100% 命中仅重算 Layer C；升级 `CARGO_PKG_VERSION` 补丁号时验证 Layer A/B/C 100% 命中；
  - `scripts/test_reader_recovery.py` 崩溃/损坏缓存恢复测试全通过。

### Phase 4：Tauri 推送协议、抢占调度与前端渐进式渲染（前端交互与存取综合优化 3×–10×）
1. 实现基于距离视口加权的动态优先级调度器与非破坏性 `CancellationToken`（翻页即时抢占、切书不杀本地 GiNZA 进程）；将 `DocumentSessions.state` 与 `external.lock()` 彻底解耦。
2. 落地 Tauri v2 `Channel<SessionEvent>` 推送 + 按需拉取 `ReaderUnitViewDTO`（`tauri::ipc::Response` 原始字节，40–100 KB/单元）；`DocumentPlan` 与 `origins` 留驻后端。
3. 前端解除首屏 `readerReady` 门控，实现 Tier 0 → Tier 1 → Tier 2 渐进渲染状态机。
4. 前端落地：段落级注音预索引、`createUnitLookup` 懒计算活用/接续图、`L7SessionIndex` 按单元分片 + 二分查询、`ParagraphSyntaxOverlay` rAF 合批与首轮矩形缓存、`pointermove` 节流、前端独立 64 单元投影 LRU。
- **Phase 4 验收标准**：
  - 开书首屏可见延迟 < 250 ms；快速跨章滚动无主线程 > 50 ms 长任务、无 IPC 积压；
  - 后台全书高速分析期间（模拟 25,000 tok/s 推送速率）滚动保持 60fps、悬停/点击查词延迟稳定 < 30 ms。

### Phase 5：云端流式推理与在线热门书缓存适配层（面向生产上线）
1. 抽象 `ExternalSourceProvider` 多级路由链（本地冻结 → 在线热门书分片缓存 → 云端 SSE/WebSocket 批推理 → 本地回退）。
2. 实现视口首屏微批 + 后台高吞吐大批 + 翻页 `reprioritize` 控制帧 + 有界通道背压。
3. 前端接入 Tier 3 单元热替换与流式 LLM 义项释义通道。
- **Phase 5 验收标准**：
  - 使用本地 mock SSE 流式服务器以 25,000–35,000 tok/s 速率回放冻结《涼宮ハルヒの憂鬱》全书 `SourceArtifact`，验证：本地后处理不积压、内存峰值可控、翻页 200 ms 内优先切至目标章、无卡顿与竞态错误。

---

## 5. 依赖变更与风险控制清单

### 5.1 建议新增/调整的最小依赖
- `crates/readux-core/Cargo.toml`：
  - `zstd`（替代无压缩与较慢的 `flate2` gzip，解压吞吐 >1 GB/s，压缩率与速度均大幅优于 gzip，且支持可选共享词典压缩）；
  - `rayon`（用于 Stage 2 CPU Unify 多核并行，也可复用自建有界工作线程池与取消令牌以更好配合抢占调度，**推荐自建带优先级队列的固定 OS 线程池**而非无优先级 `rayon` 全局池）；
  - 可选 `fst` 或自建 96-bit 开放寻址指纹表实现 Layer 1 `ExactExistenceIndex`（零外部重依赖即可实现，~10 MB）。
- 前端：无需新增任何第三方 npm 依赖。

### 5.2 关键风险与防护策略

| 风险项 | 潜在影响 | 防护措施 |
| :--- | :--- | :--- |
| 精简 `LookupTarget` / `UnifiedDocument` 破坏测试或调试面板 | `p5_lookup.rs`、`l7_foundation.rs`、`test_reader_pipeline.py`、`ProviderPanel.vue` 断言缺字段 | 采用“核心强类型结构 + 视图投影层”分离：阅读器 IPC 走 `ReaderUnitViewDTO`，诊断/测试命令行保留按需完整投影选项；每阶段运行完整回归测试矩阵。 |
| 语义一致性微调引起词界判定漂移 | 少数含中点外来语或纯假名无读音词条的默认选中结果变化 | 在 Phase 1 与 Phase 2 分别导出 `inspect_lookup_cases.py` 与《涼宮ハルヒの憂鬱》10 单元全量 JSON Diff，逐条人工复核差异项后方可合入。 |
| 多核并行 + SQLite 连接数增加导致 RSS 内存上升 | 桌面端内存占用超预算 | SQLite 开启 `mmap_size` 由 OS 共享页缓存；`ExactExistenceIndex`（~10 MB）与 `CompactMetaCache`（~15 MB）全进程 `Arc` 唯一一份；同时因 `LookupTargetGroup` 瘦身 85% 与 `ProviderToken.fields` 清除，**总峰值 RSS 反而预计净下降 30%–50%**。 |
| Tier 0 → Tier 1 → Tier 2 渐进渲染引起行高跳动（备选方案） | 注音或句法留白加载后正文轻微上下位移 | Tier 0 阶段即渲染作者原始注音保留基础行高；L7 句法叠加层默认仅对当前聚焦段落或预留固定最小行距展开，并在虚拟滚动器中锚定视口顶部可见块的字符偏移补偿滚动位置。 |

---

## 6. 备选记录：首屏渐进式分层渲染方案（待产品评估）

> 本节记录供后续产品体验评审决定是否启用；本轮核心性能优化默认保持现有 `App.vue` 首屏 `readerReady` 行为不变。

### 6.1 现状限制
`src/App.vue:57-63` 的 `readerReady` 要求当前阅读偏移所在单元达到 `stage === "complete" && state.units[unit.id]?.document` 才挂载 `<ReaderDocumentView>`。在云端网络波动或未缓存长书冷启动时，即便 `currentDocument` 已在 ~100 ms 内编译出清洁原文、目录、图片与作者原始注音，用户仍须停留在全屏等待面板。

### 6.2 备选渐进渲染分级设计
- **Tier 0（< 100–250 ms，立即阅读）**：`currentDocument` 编译完成即挂载 `<ReaderDocumentView>`，渲染清洁正文、目录、图片与作者原始注音；支持立即翻页、跳转章节与搜索。
- **Tier 1（Unify 到达）**：按单元无感注入 UniDic 词边界、注音校验与 L7 句法分片，解锁内置助词/助动词与形态说明。
- **Tier 2（Lookup 到达）**：按单元激活完整外层/内层词典胶囊与悬浮/点击查词。
- **Tier 3（云端/LLM 异步增强）**：当云端 `ja_ginza_bert_large` 结果或 LLM 语境义项流到达时，按 `(unit_id, artifact_revision)` 原地热替换本地回退结果，同时锁定视口顶部段落字符锚点防止滚屏跳动。

### 6.3 权衡要点
- **收益**：在弱网、云端冷启动（30 s 级）或离线无缓存场景下，彻底消除白屏/加载遮罩，打开即读。
- **代价**：需要处理 Tier 0 → Tier 1 切换时的轻微注音/胶囊样式过渡以及行高锚定补偿，且需同步调整现有 `readerReady` 相关端到端测试断言。

---

## 7. 实施进展、实测对照与回归验收交接清单（Phase 1 – Phase 5 + 冷/热缓解完成）

### 7.1 10 单元《涼宮ハルヒの憂鬱》静态冻结 `ja_ginza_bert_large` 实测对照

测试脚本：[run_postproc_benchmark.py](file:///C:/Users/WRH/.gemini/antigravity/brain/b687b4f5-1734-4d61-98fd-3a52e6db732d/scratch/run_postproc_benchmark.py) 与 [bench_stream_25k.py](file:///d:/PROJ/GIT/kotoclip/scripts/bench_stream_25k.py)，样本为《涼宮ハルヒの憂鬱》（`50e15d24f7d8066013aefddcdf29751c`）前 10 单元（8,306 字符，全部命中 `d:\Downloads\ginza_bert_frozen.jsonl.gz` 冻结输入，`target/release/readux-nlp.exe`）：

| 测量项 | Baseline（改动前） | Phase 1（词典重构） | Phase 2（Unify+并发） | Phase 3a（gzip+IPC初裁剪） | Phase 3b + 冷/热缓解（当前） | 相对 Baseline 提升 |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| **完全冷态 10 单元（清库重算 SHA-256 + 双 UniDic 冷加载）** | 31,172.60 ms | 7,379.72 ms | 5,468.17 ms | 5,609.18 ms | **2,162.85 ms** | **14.4×**（吞吐 **3,840 字/s**） |
| **新书冷态 10 单元（含校验印记 + 微索引 + 热身快照）** | 31,172.60 ms | — | — | — | **1,529.07 ms**（墙钟 1,862.7 ms） | **20.4×**（吞吐 **5,432 字/s**；单单元 P50 **106.6 ms**，提速 **27.3×**） |
| ├─ `lookup`（10 单元合计） | 24,951.53 ms | 1,599.35 ms | 1,672.03 ms | 1,768.65 ms | **224.49 ms** | **111.1×**（冷态单单元仅 ~22 ms，接近热态） |
| ├─ 单单元热态 `lookup_targets` | 2,065.32 ms | 6.63 ms | 7.17 ms | 13.77 ms | **6.94–7.60 ms** | **272×–298×** |
| ├─ `unify`（10 单元 CPU 累计） | 920.88 ms | 900.87 ms | 670.29 ms | 836.15 ms | **623–705 ms**（4 核墙钟 ~170 ms） | 单核 **1.3×–1.5×**；4 核并发 **~5.4×** |
| **Layer B 命中 / 仅重算 Layer C（模拟词典变更）** | — | — | — | — | **252.51 ms**（墙钟 446.7 ms） | **32,894 字/s**（UniDic/GiNZA/Unify 0 ms，Layer B 100% 命中） |
| **磁盘缓存体积（10 单元）** | 44.50 MB | 39.03 MB | 39.03 MB | 6.34 MB | **1.922 MB**（`cache-v2.sqlite`） | 缩减 **23.2×（-95.7%）**；消除退出 5.5 s 排空尾巴 |
| **热缓存重启恢复（10 单元）** | 997.86 ms | 468.86 ms | 320.70 ms | 381.52 ms | **184.12 ms**（墙钟 369.9 ms） | **5.4×**（吞吐 **45,111 字/s**） |
| **单单元 IPC 载荷（unit 0）** | 5.41 MB | 4.60 MB | 4.60 MB | 2.00 MB | **1.49 MB**（其中 `lookup` **297 KB**） | 缩减 **3.6×（-72.4%）**；`lookup` 缩减 **3.5×** |
| **`query_lookup_document` 冷 / 热均值（10 词）** | 73.59 / 24.50 ms | 11.35 / 0.35 ms | 12.80 / 0.39 ms | 13.88 / 0.56 ms | **8.09 / 0.33 ms** | 冷查 **9.1×**；热查 **74.2×** |
| **单文档 `query_target` 均值（5 词）** | 2,052.24 ms | 0.21 ms | 0.22 ms | 0.35 ms | **0.21 ms** | **9,770×** |
| **Phase 5 云端流式压测（25k tok/s / 突发 SSE，10 单元）** | — | — | — | — | **1,310 ms / 1,080 ms**（含 CSJ 首次加载） | 预热 CWJ 仅 **719 ms**；`reprioritize` 控制帧通过；有界背压 `cap=16` 零丢失 |

### 7.2 已完成项总览

- [x] **Phase 1（词典引擎与并发池重构）**
  - [x] `analysis_cache.rs`：新增 `insert_sized` 与 `contains`，彻底移除写入内存缓存的隐性全量 `serde_json::to_vec`。
  - [x] `dictionary/lookup.rs`：启用 `immutable=1` URI + 只读 PRAGMA；全热路径换用 `prepare_cached`；`has_previews` 移至打开期一次探测；`materialize_index` 空结果短路；别名跳转优先直查 `entries.headword`；进程共享 24K `TargetMetaCache` + 批量 `JOIN entry_previews` 轻元数据通道；统一 `alias_reading` 与排序读音语义。
  - [x] `dictionary/targets.rs`：移除 `!candidate.minimal` 绕过；生产路径剥离 `metadata_hints` 与 `candidate_targets`；`valid`/`display_valid` 前缀和 $O(1)$；`ruby_validations` 空短路；外层/内层按起点分桶；新增 $O(1)$ `IndexedLookupTargetGroup`。
  - [x] `analysis_engine.rs` & `document_session.rs` & `analysis.rs`：修复 `DictionaryPool` 双 `Condvar` 丢失唤醒并扩容后台池至 4 槽；强类型化 `CompleteUnit` 与 `UnitUpdate.lookup` 为 `Arc<IndexedLookupTargetGroup>`；`query_target` 按 `(document.id, range)` 缓存。
- [x] **Phase 2（NLP/Unify 算法重构与多核调度）**
  - [x] `readux-nlp/src/sources.rs`：流式 `HashingReader` 单遍读盘 + 高速 CSV 切片解析器 `parse_fields`。
  - [x] `readux-nlp/src/{alignment,alignment_group,structure_graph,source_alignment,linguistic_context,morphology,morphology_machine,formation,external,unify}.rs`：二分 `cover_range_chars`、`alignment_group` 分桶去重、`structure_graph` 流式哈希与预提取句子、`source_alignment` 二分、`morphology` 复用 `SourceAlignmentIndex`、`morphology_machine` 惰性写时拷贝 `Cow<[ProviderToken]>`、`formation` 依存倒排表、`unify_with_verified_sources`。
  - [x] `analysis_engine.rs` & `frozen_sources.rs` & `providers.rs` & `grammar_catalog.rs`：`OnceLock<Arc<UniDicProvider>>` 无锁并发、`FrozenSourceStore` 锁外解压、`ProviderManager` 共享只读配置快照与非破坏性取消（切书/翻页复用常驻 Python GiNZA 子进程，记录 `pending_stale` 跳过过期响应）、`grammar_catalog` 静态缓存。
  - [x] `document_session.rs` & `bin/readux-nlp.rs`：3 线程后台 worker 池 + 首屏主单元护栏 + 距视口扩散排序 + 锁外批量缓存探测；`analyze-book` 4 核并行。
- [x] **冷/热差异缓解专项**
  - [x] `vendor/vibrato/src/dictionary/{lexicon/feature.rs, connector/matrix_connector.rs, dictionary.rs}`：将 `WordFeatures` 由 `Vec<String>`（~87 万次堆分配/词典）重构为单块连续 `String` + `Vec<u32>` 偏移表（保持 100% bincode 线格式兼容）；`MatrixConnector` 小端批量读入 `Vec<i16>`；新增 `Dictionary::read_from_slice`。
  - [x] `readux-nlp/src/sources.rs` & `readux-core/src/cache_v2.rs` & `analysis_engine.rs`：新增 `resource_digests` 校验印记表，按 `(path, file_size, mtime_nanos)` 复用已验证 SHA-256 跳过 757 MB 重复软件哈希；`analyze_source` 双语域并发加载 CWJ/CSJ；应用与 `stdio` 启动后异步 `warmup_background()` 预热 CWJ 与词典池。
  - [x] `readux-core/src/dictionary/exact_index.rs` & `lookup.rs`：落地常驻 Layer 1 `ExactExistenceIndex`（128-bit 双指纹 + 24-bit 词典/别名路由位图 + `exact-index.v1.bin` 二进制侧车缓存，0 SQL 判别精确存在并按库裁剪直查/别名查询）与持久化高频词热身快照 `target-meta-warm.v1.zst`（退出/达阈值自动落盘 Top 16K 高频词，冷启动 ~10 ms 恢复）。
- [x] **Phase 3a & 3b（正交分层 Zstd 存储、IPC 精进与会话修复）**
  - [x] `readux-core/src/cache_v2.rs` & `analysis_engine.rs`：替换单线程 `flate2` gzip 为工作线程并行 Zstd (level 3) + 独立后台事务批写线程的 `cache-v2.sqlite`（WAL + 512 MiB 有界 LRU），正交拆分 Layer B（`linguistic_units`，剥离 `fields`/`structure_graph`/`provider_token_alignments`/`structure`/`external_sources` 全量节点，脱离 `CARGO_PKG_VERSION` 与词典 mtime）与 Layer C（`lookup_groups`，按词典文件名与大小构造稳定指纹），支持 Layer B 命中仅重算 Layer C。
  - [x] `document_session.rs` & `analysis.rs` & `src-tauri/src/{lib.rs, reader_engine.rs}`：深度裁剪会话 IPC 载荷（剥离未消费的 `dictionary_candidates`/`projection`/`bunsetsu`/`clause`/`preparation` 原文副本/`grammar`/`matrix_request` 冗余数组等）；新增 Tauri v2 `Channel` 增量推送命令 `subscribe_document_session` / `unsubscribe_document_session`；统一 `ReaderEngine::track_session` / `untrack_session` 修复切书与关闭会话脱节；将全部文件/SQLite Tauri 命令改为 `async fn` + `spawn_blocking` 并开启 `WAL`。
- [x] **Phase 4（前端核心渲染、交互与存取性能优化）**
  - [x] **查词交互提速**：`ReaderDocumentView.vue` 将 `refreshWord()` 移出 `queryBusy` 阻塞路径并行刷新；建立模块级共享有界 `lookupResultCache`（512 条 LRU）与 `inflightLookupMap` 去重；`TooltipPanel.vue` 建立跨主/组分弹窗共享的有界 `loadedEntries` LRU（256 条）与 `sharedInflightEntries` 去重；悬停防抖调优至 100 ms。
  - [x] **响应式与渲染减负**：`App.vue` `currentBook`/`currentDocument` 改 `shallowRef` + `markRaw`、消除滚动保存时整书 `Array.from(analysisText).length` 拷贝、补齐 `startText()` 竞态保护；`ReaderDocumentView.vue` 共享冻结 `EMPTY_ACTIVE_RANGES`、`activeDetail`/`lookupHistory`/`componentHistory` 改 `shallowRef`、`monitorLookupPointer` 与 `handleScroll` 接入 rAF 节流、修复 `rowProjectionCache` 漏检 `findMatches`、实现前端独立 64 单元投影 LRU、取消 `L7SessionIndex` watcher `flush: "sync"`；`ReaderCapsule.vue` `renderBlocks` 改 `computed`；`ParagraphSyntaxOverlay.vue` 6 个几何数组改 `shallowRef` 并在 `recompute()` 首轮统一缓存 `getClientRects()`。
  - [x] **长任务降阶与分片**：`ReaderDocumentView.vue` 预建段落级作者注音分桶 `paragraphAnnotationsMap`；`lookupPresentation.ts` 将 `readerCapsuleRanges` 由 $O(T \cdot C^2)$ 降至 $O(T + C)$，将 `readerMorphologyHits` 查表改为 `Map` 并对 `morphologyEntry`/`connectionTree` 实施惰性 Getter 缓存；`L7SessionIndex`（`src/reader/syntax/store.ts`）改为按变更单元区间增量失效段落缓存并设 256 上限 LRU；`useDocumentSession.ts` 接入 Tauri v2 `Channel` 实时推送、`pending === 0` 停空轮询以及 `request_range` latest-only coalescing。
- [x] **Phase 5（多源流式 Provider 与 25,000 tok/s 压测）**
  - [x] `readux-core/src/external_provider.rs` & `bin/readux-nlp.rs`：抽象统一 `ExternalSourceProvider` / `CloudSseInferenceClient` / `route_multi_tier_stream`，支持 Level 0 本地冻结库 → Level 2 云端 HTTP SSE/NDJSON 首屏微批 + 后台大批 + `/reprioritize` 翻页重排控制帧 + 有界背压通道（`sync_channel`）；新增 `readux-nlp bench-stream` 压测子命令与 `scripts/bench_stream_25k.py` 完成 25,000 tok/s 及突发速率回归验证。

### 7.3 回归验收与收尾修复记录

- [x] 已完成全部收尾修复与验证：
  - **并发与缓存稳定性修复**：
    - `analysis_engine.rs`：修复 `AnalysisEngine::analyze` 命中 `documents` 缓存持有 `MutexGuard` 调用 `self.remember` 导致的单线程自死锁；修复 `auto_freeze_sources` 入库后未刷新 `cache-v2.sqlite` 键导致新书二次打开 100% 穿透缓存的问题；
    - `document_session.rs`：修复 `State::next` 在首位优先单元 `Processing` 期间仍向其他 worker 派发次级优先单元的问题；将 `Session::update` 增量变更收集由按 `unit_id` 字典序的 `BTreeMap` 改为保序去重，避免多核极速缓存恢复时打乱完成顺序；
    - `providers.rs` & `analysis_engine.rs`：`settings_cache` 增加 `(len, mtime_nanos)` 文件元数据校验以感知外部改写 `providers.local.json`；`ProviderManager::analyze` 为被外部终止的复用子进程增加透明重建重试一次；
    - `cache_v2.rs`：初始化 `cache-v2.sqlite` 失败时自动清理损坏文件（含 `-wal`/`-shm`）并重试重建；
    - `dictionary/lookup.rs`：修复 `rank_entries` 覆写 `explicit_alias` 词条的 `evidence.kind` / `query_form` 导致 `entry_matches_form` 语义破坏的问题；
    - 同步更新过期测试/脚本断言：`p4_language.rs`（`tara_condition` 规范显示形 `"たら"`）、`p5_lookup.rs`（`"たら"` 与 `"て形接续"`）、`morphology_machine.rs`（`"はっきりしている。"` 词表接续与显式 `Capabilities::NONE` 边界对照）及 `scripts/test_reader_recovery.py`（适配 `cache-v2.sqlite`）。
  - **全量回归实测结果**：
    - `cargo test --release -p readux-core -- --test-threads=2`：单元测试 `58 / 58`、`frozen_inheritance` `1 / 1`、`l7_foundation` `5 / 5`、`p4_language` `14 / 14`、`p4_samples` `5 / 5`、`p5_lookup` `12 / 12`、`unidic_flow` `5 / 5` 全部通过；
    - `cargo test --release -p readux-nlp`：单元测试 `71 / 71`、`morphology_reconstruction` `15 / 15`、`morphology_stages_5_6` `7 / 7`、`probe_probe` `1 / 1` 全部通过；
    - `npm run test:ui`（`144 / 144` 通过）、`npm run morphology:check`（157 operator / 95 规则 / 474 路径）及 `npm run build`（`vue-tsc --noEmit` + `vite build` 0 错误）全部通过；
    - Python E2E 回归（`--binary target/release/readux-nlp.exe`）：`inspect_lookup_cases.py`、`test_reader_pipeline.py`（冷启动 `18,313.91 ms` / 缓存重启 `495.08 ms`）、`test_reader_recovery.py`（3 单元全部场景）全部通过；
    - 10 本书 × 10 单元跨体裁抽样压测（`ReadUX Library`，合计 `100` 单元 / `76,921` 字符）：新书冷态均耗时 `871.84 ms`（`797.61–938.12 ms`，吞吐 `8,470–9,272 字/s`，单单元 P50 `137.45–173.87 ms`），热缓存重开 `10/10` 全部命中、均耗时 `196.93 ms`（`177.12–229.49 ms`），`cache-v2.sqlite` 总占用 `25.24 MB`，L7 与查词投影完整输出。
- [ ] 待产品评审决策（备选）：第 6 节「首屏渐进式分层渲染（Tier 0→1→2）」方案评审与排期。


