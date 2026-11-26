# 冻结来源产物架构与 Colab / 书库批量处理管线

更新日期：2026-11-26。本文定义 ReadUX 两层分离的分析架构，使高成本的外部模型产物（`SourceArtifact`，如 `ja_ginza_bert_large`）与词法产物（`SourceAnalysis`，UniDic CWJ/CSJ）能够被冻结、管理与跨环境继承，后续本地或静态构建仅执行应用内分析（`unify_with_sources` 与词典目标构建）。

## 一、架构动机与两层分离模型

旧流程中，`AnalysisEngine::analyze_complete` 在命中 `complete-unit` 缓存之前同时耦合了基础词法（UniDic/Vibrato）、外部结构模型（Python GiNZA 进程）与应用内规则分析（活用状态机、构词、短语、句法图、词典目标）。且存在以下耦合问题：

1. `ProviderManager::cache` 仅存在于进程内存中，未落盘持久化。
2. `complete_cache_digest` 绑定了本机 `python.exe` 路径、脚本修改时间及词典路径，导致跨机器（如 Colab A100 -> Windows 桌面端）无法继承，且 `morphology.json`、`phrase` 或词典配置更新后缓存全部失效并重新触发 UniDic 与 GiNZA。
3. 缺少标准化的冻结包格式与批量语料管线，无法将 Colab 批处理生成的 `ja_ginza_bert_large` 结果直接用于桌面阅读或静态书库发布。

改进后分析链路拆分为两层：

```mermaid
flowchart TD
    Books["青空文库 / Bangumi->Z-Lib / 本地 EPUB"] --> Prep["readux-nlp prepare-units"]
    Prep --> Plan["DocumentPlan 单元切分 (PreparedText + Routing)"]
    Plan --> UniDic["本地 UniDic 词法冻结 (可选一次性)"]
    Plan --> ColabUnits["去重单元包 (.jsonl.gz)"]
    ColabUnits --> Colab["Google Colab A100: ja_ginza_bert_large"]
    Colab --> FrozenBundle["SourceArtifact 冻结包 (.jsonl.gz)"]
    UniDic --> Store["FrozenSourceStore (frozen-sources.sqlite)"]
    FrozenBundle --> Import["readux-nlp import-frozen"]
    Import --> Store

    Open["桌面打开书籍 / static library / analyze-book"] --> Engine["AnalysisEngine::analyze_complete"]
    Engine --> CompleteCache{"CompleteUnit 缓存命中?"}
    CompleteCache -- "是" --> Done["直接返回"]
    CompleteCache -- "否" --> CheckFrozen{"FrozenSourceStore 命中?"}
    CheckFrozen -- "是 (SourceAnalysis + SourceArtifact)" --> InApp["仅运行应用内分析 (unify_with_sources + lookup)"]
    CheckFrozen -- "部分缺失且允许回退" --> Live["仅补跑缺失的本地来源并自动冻结"]
    Live --> InApp
    InApp --> CompleteCacheWrite["写入 CompleteUnit 缓存 (按语义来源摘要键)"]
    CompleteCacheWrite --> Done
```

## 二、核心对象与存储设计

### 1. 冻结存储：`FrozenSourceStore`

位于数据目录下的 `frozen-sources.sqlite`（可通过环境变量 `READUX_FROZEN_STORE` 覆盖），在 `crates/readux-core/src/frozen_sources.rs` 中实现：

- **`frozen_packs`**：批次/冻结包元信息（`pack_id`、`name`、`source_origin`、`model`、`resource_digest`、`unit_count`、`book_count`、`created_at`）。支持按批次列出、检查与删除。
- **`frozen_external_sources`**：以 `(text_sha256, provider_id, resource_digest)` 为主键存储 `SourceArtifact`（`rmp-serde` 序列化后 `gzip` 压缩为 `msgpack.gz`）。索引 `(text_sha256, provider_id)`，读取时执行 `SourceArtifact::validate(&prepared.text)`。
- **`frozen_unidic_sources`**：以 `(text_sha256, routing_digest, cwj_sha256, csj_sha256)` 为主键存储 `FrozenUniDicSource`（schema 为 `readux.unidic-source.v1`，内含 `SourceAnalysis` 与 `RegisterRouting`），读取时严格核对 `text_sha256`、`text_characters`、routing 与字符表面串。
- **`frozen_book_units`**：记录 `(text_version, unit_id)` 到 `(book_id, unit_index, text_sha256, routing_digest, pack_id)` 的映射，用于统计单本书籍的冻结覆盖率与按书导出。

### 2. 来源继承策略与模型优先级

在 `ProviderSettings`（`providers.local.json`）中新增配置字段（均带向后兼容默认值）：

- `source_policy`：
  - `prefer_frozen`（默认）：优先读取 `FrozenSourceStore`；命中则跳过对应基础引擎（UniDic 与/或 GiNZA），缺失时按需回退本机运行。
  - `frozen_only`：仅继承冻结产物，禁止启动 Python GiNZA 或运行实时 UniDic；若缺失直接返回明确错误，适用于纯应用内分析模式与无 GPU 轻量环境。
  - `live_only`：忽略冻结读取，强制实时运行本机引擎。
- `auto_freeze_sources`（默认 `true`）：实时运行产生的 `SourceAnalysis` 与 `SourceArtifact` 自动写入 `FrozenSourceStore`，避免同一单元重复计算。
- `preferred_models`：可选模型偏好列表；默认排序优先继承高精度模型：`ja_ginza_bert_large` > `ja_ginza_electra` > `ja_ginza` > `syntax_import`，同级别按最新 `created_at` 选取。

### 3. 语义缓存键（与本机路径解耦）

`AnalysisEngine::complete_cache_digest` 升级至 `readux.complete-unit.v10`。缓存键不再绑定 `python.exe` 绝对路径或文件 `mtime`，而是绑定**实际参与计算的语义来源标识**：
- 词法来源：UniDic CWJ/CSJ 词典 SHA-256（来自冻结产物或本机词典元数据）。
- 结构来源：`provider.id`、`provider.model`、`provider.model_version`、`provider.resource_digest`。
- 应用层参数：`morphology_config::SOURCE`、`phrase::ALGORITHM_REVISION`、`model::SCHEMA`、词典源包文件摘要。

因此，一旦 `morphology.json`、`phrase` 或词典更新，系统仅重新执行 `unify_with_sources` 与 `lookup_targets_for`，不再重新执行 GiNZA 或 UniDic。

## 三、批量语料获取与 Colab 推理管线

### 1. 青空文库管线（`scripts/corpus/aozora_pipeline.py`）

- 拉取官方全量目录 `list_person_all_extended_utf8.zip` 与官方访问量排行页 `https://www.aozora.gr.jp/access_ranking/`。
- 过滤公有领域作品（`作品著作権フラグ == "なし"`），默认优先 `新字新仮名`。
- 下载文本 ZIP 并从 CP932/Shift_JIS 转码为 UTF-8，清理页眉与 `底本` 页脚，解析 `［＃...］` 见出し与 Unicode 外字注记，将 `｜漢字《かな》` 规范化为 ReadUX 可识别的 `漢字《かな》`（无汉字基座的ルビ则剥离方括号以免污染分词），输出带 YAML frontmatter 的标准 Markdown。

### 2. Bangumi 榜单与 Z-Library 管线（`scripts/corpus/bangumi_zlib_pipeline.py`）

支持双向工作流与分卷解析：

- **方向 A（Bangumi 榜单 -> Z-Lib / 本地收件箱）**：
  - 通过 Bangumi API v0（`POST /v0/search/subjects`）按综合排名或指定 Tag（如 `--tag 百合`、`tags` 子命令列举常用 Tag）拉取日文原著条目；对系列条目向下展开 `单行本`/`番外篇` 子分卷（`/v0/subjects/{id}/subjects`）并解析卷号。
  - 使用用户登录会话（`zlib-login` 保存至 `data/corpus/.zlib_session.json`）通过 Z-Library EAPI 检索/下载；遇 DiamWall（`HTTP 307 / __diamwall`）或人机验证拦截时立即中止自动请求并保留 Z-Lib 检索链接供浏览器下载后由 `match-inbox` 匹配。
- **方向 B（本地 EPUB / Z-Lib 候选 -> 反向匹配 Bangumi）**：
  - `scan-epubs`：先扫描本地 EPUB 目录，解析 OPF 元数据（`dc:title`、`dc:creator`、`dc:identifier` ISBN）与卷号，再无限额批量匹配 Bangumi 系列与分卷的排名、评分与 Tag，并按 `--tag` / `--min-score` 筛选输出。
  - `zlib-discover`：仅消耗单次 Z-Lib 搜索获取一批候选后，批量查询 Bangumi 评分与 Tag 进行排序筛选，再将有限的 Z-Lib 下载额度集中用于高分目标。

### 3. 统一批处理编排与 Colab 执行

1. **本地准备阶段**（`scripts/corpus/batch_pipeline.py prepare-colab`）：
   - 调用 `readux-nlp import-book` 将 Markdown 与 EPUB 写入书库（确保 `compile_analysis_text` 与 `DocumentPlan::new` 坐标与正式应用完全一致）。
   - 调用 `readux-nlp prepare-units --freeze-unidic` 一次性在本地完成全部单元的 UniDic 分词冻结，并导出按 `text_sha256` 去重的 `colab_units.jsonl.gz`。
2. **Colab A100 推理阶段**（`scripts/colab/run_ginza_bert_colab.py`、`notebooks/colab_ginza_bert_batch.ipynb`）：
   - 使用 `ja_ginza_bert_large` + FP16 Transformer（输出 Hook 还原 FP32，与 FP32 精度一致）。
   - 支持长度排序分批、多 CPU 解码并行（自动检测 `/dev/shm` 容量，不足时安全回退）以及按批增量写入与断点续跑（`--resume`），最大化利用 Colab 200 计算单元。
   - 输出标准 `readux.source-analysis.v1` JSONL.GZ 冻结包。
3. **本地导入与纯应用内分析阶段**（`scripts/corpus/batch_pipeline.py ingest-colab`）：
   - 调用 `readux-nlp import-frozen` 将 Colab 产物导入 `frozen-sources.sqlite`（`open_jsonl_reader` 按真实 gzip 魔数 `0x1f 0x8b` 判定解压，兼容明文 `.jsonl.gz`）。
   - 调用 `readux-nlp analyze-book --frozen-only` 验证纯应用内分析（输出分阶段耗时 `stage_totals_ms`、`unit_p50_ms`、`unit_p95_ms` 与速率）并预热桌面 `analysis-cache`，或直接由 `generate_static_library.py` 生成静态书库。

## 四、Colab 部署与 GPU/CPU 协同优化

### 1. 部署方式与文件清单

Colab 端支持「Drive + Notebook」与「本机 `google-colab-cli`（0.8.0）远程操作」两种等价方式：

- **脚本与输入清单**：
  - [nlp_resources.py](file:///d:/PROJ/GIT/kotoclip/scripts/nlp_resources.py)（资源身份摘要）
  - [nlp_adapters.py](file:///d:/PROJ/GIT/kotoclip/scripts/nlp_adapters.py)（`build_ginza_manifest`、`doc_to_source_artifact`）
  - [run_ginza_bert_colab.py](file:///d:/PROJ/GIT/kotoclip/scripts/colab/run_ginza_bert_colab.py)（核心批处理与观测脚本）
  - 输入语料包：`data/corpus/colab_units.jsonl.gz`
  - 笔记本模板（Drive 方式用）：[colab_ginza_bert_batch.ipynb](file:///d:/PROJ/GIT/kotoclip/notebooks/colab_ginza_bert_batch.ipynb)
- **Drive 方式**：将前三个 `.py` 文件平铺放到 `MyDrive/readux-colab/scripts/`，Cell 3 安装 `spacy`、`sudachipy`、`sudachidict-core`、`orjson`、`ginza`、`ja-ginza-bert-large`，Cell 4 拷贝到 `/content/readux-scripts/` 后运行 Cell 5（180 单元四档扫测）或 Cell 6（全量生成）。
- **`colab` CLI 远程调试方式**（Windows 本机已配置 `google-colab-cli 0.8.0`）：
  - 先确保浏览器的同类 GPU 运行时已断开，避免并发配额拒绝（`412`）；如本机走代理，执行前设置 `HTTP_PROXY` / `HTTPS_PROXY`（本机为 `http://127.0.0.1:7897`）。
  - 典型周期：`colab new --gpu L4 -s readux` $\rightarrow$ `colab upload` 上传脚本与语料 $\rightarrow$ `colab install -s readux ...` $\rightarrow$ `colab exec -s readux` 执行脚本 $\rightarrow$ `colab download` 拉回冻结包 $\rightarrow$ 结束后立即 `colab stop -s readux` 释放计算单元。
- **输出压缩与续跑**：临时文件 `*.jsonl.gz.tmp` 按 `.gz` 后缀与显式 `compress` 标志写入 gzip 压缩流；读取时仅依据文件头魔数 `0x1f 0x8b` 判断是否解压；断点落盘由独立 `ckpt-io` 写线程异步执行。

### 2. GPU/CPU 协同优化架构

针对 Colab L4（`22.5 GiB` VRAM，Xeon 6 物理核 / 12 超线程，`25.5 GiB /dev/shm`）实测瓶颈设计的五层优化：

1. **CUDA 前 `fork` 派生 CPU 池与物理核配比**：在父进程触发任何 `torch.cuda` 调用前（通过 `nvidia-smi` 探测型号与显存），先加载 CPU 侧 `nlp_cpu` 并以 `ProcessPoolExecutor(..., mp_context=get_context("fork"))` 派生 `workers=7` 解码池与 `prep_pool`（2 进程），借 Linux CoW 共享词表/权重内存页，冷启动从约 `10 s` 降到不足 `1 s`，同时避免 10+ 进程超线程争抢 6 物理核。
2. **独立预处理进程消除 GIL 争用**：由 `prep_pool` 异步提前完成 Sudachi 分词、`batch_by_length`、`get_strided_spans(window=128, stride=96)`、HF WordPiece 分词与字符对齐，以及 `Doc.to_bytes` 序列化，使主进程与 GPU 调度线程不再因 Python GIL 阻塞（`doc_serialize_seconds` 降至 `0.00006 s`）。
3. **长度微桶（Micro-Bucketing）削减 ~43% 无效 Padding**：原始混批 `WordpieceBatch` 在 112 单元样本上存在 `pad_ratio=0.434`。`_build_compact_buckets` 按 span 有效长度排序并打入紧凑微桶（每桶上限 128 span / 24576 词片），同步重映射 `align.data` 至非零连续位置；主循环以 `hf_model.eval()` 直接执行分桶前向并写回 `flat_hidden`，在本地与 L4 上均验证数值与对齐等价。
4. **零切片单次融合前向**：绕过 `FullTransformerBatch.split_by_doc()` 对每个 Doc 的切分及三路重复池化，对 `flat_hidden` 仅执行一次 `apply_alignment` + `reduce_mean`，直接送入 `parser`/`ner` 的 `linear >> precomputable_affine` 与 `morphologizer` 单矩阵 `softmax.argmax(axis=-1)`（1D `int64`）。
5. **四槽 `SharedMemory` 异步 DMA 与 `orjson`**：在 `/dev/shm` 分配 4 组 `parser/ner` 共享内存槽位并以 `cupy.cuda.runtime.hostRegister` 锁定，GPU 推理后在非阻塞 `copy_stream` 异步 DMA 写入共享内存，CPU worker 通过 `_open_worker_shm` 直接零拷贝读取自身切片并结合 `orjson` 快速序列化 JSON，省去每千单元约 `10.88 GB` 的 `pickle` 拷贝与同步 `d2h` 等待。

### 3. L4 实测性能演进与问题修复记录

| 阶段 / 样本 | 总耗时 | 吞吐 (`tok/s`) | GPU 利用率均/峰 | 关键分解指标与变化 |
| --- | ---: | ---: | ---: | --- |
| 初始单进程回退（旧版） | ~400+ s（全量） | ~4,500 | — | 因 `manifest["tasks"]` 为 `SimpleFrozenList`，`spawn` 反序列化崩溃静默回退 `pipe` |
| `v1` 1000 单元（修复并行后） | 74.80 s | 6,431.5 | 24.3% / 100% | `gpu_bert=45.10 s`，`d2h=3.88 s`，`ipc_submit=7.22 s`，`doc_ser=2.26 s` |
| `v4` 1000 单元（零切片融合 + 预对齐线程） | 59.31 s | 8,111.2 | 39.4% / 100% | `gpu_bert=33.68 s`，`gpu_heads=1.00 s`，`d2h=6.60 s`，`ipc_submit=9.01 s` |
| `v5` 1000 单元（+ `SharedMemory` 异步 D2H） | 50.36 s | 9,553.1 | 47.1% / 100% | `ipc_submit=0.022 s`，`d2h=1.32 s`，`ckpt_io=0.126 s`，末端实时 `10,094 tok/s` |
| `v6` 3000 单元（+ `fork` + `prep_pool` + 微桶 + `orjson`） | **63.36 s** | **23,125.6** | **64.3% / 100%** | `1,465,295 tokens`，`gpu_bert=47.28 s`（纯 BERT 约 `31k tok/s`），`heads=0.30 s`，`doc_ser=0.00006 s`，`ipc_submit=0.20 s`，`cpu_wait=1.24 s`，`VRAM 12.4/22.5 GB`，7/7 抽样与 `pipe` 完全一致 |

已定位并消除的工程缺陷：
- **`SimpleFrozenList` 跨进程崩溃**：`build_ginza_manifest` 中 `"tasks"` 改为 `list(nlp.pipe_names)`，并在传递子进程前做纯 JSON 类型规范化。
- **`.gz.tmp` 未压缩问题**：临时路径名 `*.jsonl.gz.tmp` 后缀为 `.tmp`，改为显式识别 `.gz`/`.gz.tmp` 及真实魔数读取。
- **`Morphologizer` 接口类型差异**：`model.predict` 输出二维 `cupy` 概率矩阵而 `set_annotations` 需要 1D `numpy` `argmax` 索引。
- **`HFShim.predict` 状态切换**：每次前向结束会把 `hf_model` 切回 `.train()`，直接调用 `hf_model(**kw)` 前必须显式 `hf_model.eval()`。
- **`ForkContext` 调用修正**：`ProcessPoolExecutor` 应通过 `mp_context=get_context("fork")` 传入，而非 `ctx.ProcessPoolExecutor`。
