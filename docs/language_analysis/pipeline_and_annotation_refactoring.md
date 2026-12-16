# 前置分析管线解耦与消歧标注系统重构方案

更新日期：2026-12-16。本文定义 ReadUX 前置语言分析管线（L4 / L6.5 / L7 / L9 / L10）声明化与解耦、消歧标注系统分层缓存与状态机重构，以及 `crates/readux-core/src/annotation.rs` 模块拆分的完整技术架构与分阶段实施基线。

相关文档：[L9 统一句级语法解释架构设计与实施记录](l9_unified_grammar_design_and_plan.md)、[单条目消歧整治标准流程](disambiguation_entry_workflow.md)、[规则源文件手册](../../configs/unidic-nlp/constructions/source/README.md)。

---

## 1. 背景与核心问题

前期推进高频助词（`は`、`と`）消歧闭环时，每次调整单个词条的义项、词表或分流逻辑都会引发跨层修改 Rust 代码、重编多份 JSON、递增全局缓存修订号、处理数据库主键冲突以及全书重析的连锁开销。代码级归因集中在五点：

1. **样本主键绑定易变快照**：`crates/readux-nlp/src/disambiguation/mod.rs` 生成 `decision_id` 时将全局 `catalog_revision`、全部候选 `option_id`、`head_char_range` 与 `candidate_heads` 纳入哈希输入。任意不相关词条变更都会改变全库 `decision_id`，导致标注库被迫使用 `stale = stale + 10` 叠加 `(offset, layer, category, surface)` 模糊重匹配。
2. **Layer B 缓存耦合 L4/L7 与 L9**：`crates/readux-core/src/analysis_engine.rs` 将 `phrase::ALGORITHM_REVISION`、`construction::ALGORITHM_REVISION`、`construction::catalog_revision()` 与 `morphology_config_digest` 合并计算单一 `layer_b_digest`。标注刷新绕过 Layer B 缓存时会重跑整条管线（含 UniDic/GiNZA 反序列化、对齐索引、L4 状态机、L7 句法以及标注不消费的 `formation`/`dictionary_candidates`）。
3. **L7 与 L9 职责倒挂及词表复制**：L7（`crates/readux-nlp/src/phrase/structure/mod.rs`、`case_relations.rs`）内联引述/比较/结果语义谓词与文学表层特例；正字法异体（如 `という / と云う / と言う / と謂う`）与语义谓词表在 L7 与 L9 多点独立维护。
4. **伪声明式规则与跨文件字符串绑定**：`construction_relations/rule_eval.rs` 为运行期字符串切分加硬编码 `match` 派发；`disambiguation.json` 的 `hard_branches` 复制原始 `when` 布尔表达式字符串进行匹配，规则表达式微调即导致硬判失效。
5. **标注模块单体膨胀与多工作树写冲突**：`crates/readux-core/src/annotation.rs` 达 5,005 行，职责混杂；开发态多 worktree 共享 `%APPDATA%\com.readux.app\annotations.sqlite` 但读取各自工作树规则，缺少旧规则写保护机制。

---

## 2. 总体架构

```mermaid
flowchart TB
    subgraph Config["配置与编译层 (configs/unidic-nlp/)"]
        Lex["lexicons/*.json\n共享词表与正字法异体"]
        Shield["lexicons/morpheme_shields.json\nL6.5 词法掩码规则"]
        Bundle["constructions/source/\nEntry Bundle (JSON) / 兼容旧源"]
        Build["scripts/build_construction_catalog.py\n强校验 + entry_revisions + lexicon_digests"]
        Lex --> Build
        Shield --> Build
        Bundle --> Build
    end

    subgraph NLP["纯 Rust 分析管线 (readux-nlp)"]
        SharedLex["SharedLexicon\n(可热重载只读索引)"]
        L4L7["L4 活用 + L6.5 Shield + L7 纯句法通道"]
        B1Snap["LayerB1Base\n(morphemes + morphology + phrase + L9AlignmentView)"]
        L9["L9 两段式引擎\nStage 1: Suppressions -> Stage 2: CompiledExpr Branches"]
        L10["L10 消歧裁决\n稳定 anchor_id + 易变 analysis_sig"]
        Build --> SharedLex
        SharedLex --> L4L7
        SharedLex --> L9
        L4L7 --> B1Snap
        B1Snap --> L9
        L9 --> L10
    end

    subgraph Core["缓存与标注持久化 (readux-core)"]
        CacheB1["cache-v2: layer_b1_units\n键脱离 L9 catalog_revision"]
        CacheB2["cache-v2: linguistic_units (B2)\n与 lookup_groups (C)"]
        Audit["readux-nlp audit-entry\n只读内存影响面对比"]
        AnnotDB["annotations.sqlite (v6)\nUNIQUE(book, version, anchor_id)\n+ workspace_meta 写保护"]
        B1Snap <--> CacheB1
        L10 --> CacheB2
        CacheB1 -.->|"仅重跑 L9"| L9
        L10 --> Audit
        L10 -->|"按 RefreshScope 确定性对账"| AnnotDB
    end
```

---

## 3. 前置处理管线声明化与解耦

### 3.1 共享词表与正字法注册表（`SharedLexicon`）
- 在 `configs/unidic-nlp/lexicons/` 下维护统一数据源：
  - `orthography_groups.json`：正字法异体组（如 `toiu_variants`、`neg_aux_lemmas` 等）；
  - `semantic_sets.json`：语义谓词集与名词提示词集（如 `quote_speech`、`comparison_base_to`、`result_identity_to`、`existential_static`、`motion_goal`、`change_result`、`time_noun_hints` 等）；
  - `morpheme_shields.json`：L6.5 声明式词法掩码规则。
- 编译产物写入 `configs/unidic-nlp/lexicons/compiled/shared_lexicon.json`，由 `crates/readux-nlp/src/lexicon.rs` 启动加载并支持热重载，同时维护 `l7_lexicon_digest` 与 `l9_lexicon_digest` 两个正交摘要：扩充 L9 语义谓词不会使 Layer B1（L4+L7）缓存失效。

### 3.2 L6.5 声明式词法掩码层（Morpheme Shield）
- 在 `phrase/identity.rs` 之后、`word_formation.rs` 与 `bunsetsu.rs` 之前执行统一线性规则匹配（`crates/readux-nlp/src/phrase/shield.rs`）。
- 支持两类动作：
  - `merge_word_formation`：声明式处理训读送假名等构词粘连（如 `一と月`、`後と足`）；
  - `mark_lexicalized_adverb`：标记词汇化副词中的虚词槽位（如 `何となく`、`頓と`、`堂と`、`歴乎と`）为 `TokenShieldRole::LexicalizedParticle`，下游 `case_relations.rs` 统一跳过。

### 3.3 L7 / L9 边界与两段式 L9 执行
- **L7 纯结构通道**：移出 `phrase/structure/mod.rs`（`is_adverbial_to_bunsetsu`）中的语义谓词表内联判定；L7 仅依据词性、构词掩码、L4 活用链内部标记与依存弧输出候选结构。
- **L9 Stage 1（`suppressions`）**：词条声明式拦截/分流规则（支持 `divert_to: "modification.adverbial_direct"`），拦截结果记录于 `ConstructionArtifact.suppressed_relations` 与诊断信息，同时供阅读器句法投影过滤和 `scripts/inspect_l9_sentence.py` 展示拦截归因。
- **L9 Stage 2（`branches`）**：每个分支直接声明 `id`（`branch_id`）与 `resolution: "hard" | "candidate"`，废除 `disambiguation.json` 复制原始 `when` 条件字符串构成 `hard_branches` 的脆弱绑定。

### 3.4 加载期编译表达式（`CompiledExpr`）与正交原语
- 在 `crates/readux-nlp/src/construction/expr.rs` 实现加载期递归下降编译，将 `when` / `exclude` / `suppressions[].when` 编译为 `CompiledExpr` AST，支持括号、`!`、`&`、`|` 与正交结构原语（`arg.pos in [...]`、`arg.pos_sub2 == ...`、`pred.lemma in @lexicon:...`、`arg.is_quantifier`、`arg.l4_has_insertion(...)`、`pred.is_negative`、`next_bunsetsu.head_lemma in @lexicon:...`、`clause.has_particle(...)` 等）。
- 保留既有原子谓词名（如 `arg_animate`、`pred_quote_to`、`arg_pred_insertion`）作为兼容别名，保证历史规则无缝运行。

### 3.5 单条目自治包（Entry Bundle，JSON）
- 在 `configs/unidic-nlp/constructions/source/bundles/<entry_id>.json` 支持将单个词条的 `match`、`senses`（含学习者词条与人工 `rubric`）、`suppressions`、`branches` 与消歧配置聚合在同一 JSON 文件中。
- `scripts/build_construction_catalog.py` 兼容双源（`bundles/` 优先，其余沿用原有目录结构，禁止同 `entry_id` 重复定义），并在编译产物中输出每个 `entry_id` 独立的 `entry_revisions` 与 `catalog_epoch` / `generated_at`。

---

## 4. 消歧标注系统的主键解耦、分层缓存与存储优化

### 4.1 稳定业务主键 `anchor_id` 与易变指纹 `analysis_sig`
- 由于 System 1 尚未进入训练与推理缓存阶段，直接完成 `DecisionPoint` 标识体系清理：
  - **`anchor_id`（稳定主键）**：仅哈希 `("anchor.v1", normalized_sentence_text, target_range_in_sentence, layer, category)`，彻底剔除 `catalog_revision`、`entry_revision`、`options`、`rule_id`、`branch_id`、`head_char_range` 与 `candidate_heads`。
  - **`analysis_sig`（分析快照指纹）**：哈希 `(entry_revision, rule_id, branch_id, head_char_range, candidate_heads, sorted_option_ids)`。
  - **`decision_id`**：改用 `(anchor_id, entry_revision, sorted_option_ids)` 计算，彻底脱离全局 `catalog_revision`，单条目修改不再引起其他词条标识变化。

### 4.2 Layer B1 / B2 分层缓存与 L9 专用轻量入口
- 在 `crates/readux-nlp/src/unify.rs` 抽出：
  - `L9AlignmentView`：仅保留 L9 实际读取的对齐子集（`has_ginza`、`morpheme_to_tokens`、最小 `AlignedGinzaToken` 视图）；
  - `LayerB1Base`：包含精简 `source_tokens`、`morphemes`、`base_morphology`、`phrase`、`l9_alignment`、`l7_sentences`、`l7_decisions`；
  - `build_layer_b1(...)` 与 `run_l9_disambiguation_only(b1, engine)`：标注提取、刷新与审计直接命中 B1 仅运行 L9+L10，跳过 `formation`、`dictionary_candidates`、`grammar`、`projection` 与 Layer C。
- 在 `crates/readux-core/src/cache_v2.rs` 新增 `layer_b1_units` 表；`b1_key` 仅依赖文本/路由/UniDic/GiNZA、`morphology_config_digest`、`phrase::ALGORITHM_REVISION`、`lexicon::l7_digest()` 与 `repair_enabled`，彻底脱离 L9 规则与词表版本。

### 4.3 确定性对账、单条目刷新与 SQLite v6 写保护
- `persist_unit_decisions` 支持 `RefreshScope::All` 与 `RefreshScope::Categories(HashSet<String>)`：单条目刷新时仅对账目标 `category`，不触碰同段其余词条的 `samples` 与 `sample_payloads`。
- 取消 `stale = stale + 10` 模糊匹配，改为按 `anchor_id` 四路确定性对账：
  1. 命中且 `analysis_sig` 未变且 `stale == 0`：跳过写入（零写盘）；
  2. 命中且 `analysis_sig` 变化或曾 `stale == 2`：保留全部人工字段，更新分析元数据并将 `stale` 归零；
  3. 未命中且未人工触碰：物理清理 `pending` 槽位；
  4. 未命中且已人工触碰：标记 `stale = 2` 并写入 `suppressed_by`（若有 L9 拦截归因），保留人工标注。
- SQLite `v5 -> v6` 无损迁移（自动备份 `.v5.bak`）：
  - `samples` 新增 `anchor_id`、`analysis_sig`、`branch_id`、`suppressed_by`、`archive_reason`、`updated_at`；
  - 唯一索引切换为 `UNIQUE(book, version, anchor_id) WHERE archived=0`；
  - 新增 `workspace_meta` 表记录 `catalog_generated_at` / `catalog_revision` / `entry_revisions_json` / `last_writer_repo`；当旧规则进程打开已由更新规则写入的库时，自动进入只读保护模式阻断回写污染。

### 4.4 只读沙盒影响面审计（`readux-nlp audit-entry`）
- 新增只读 CLI 命令，命中 Layer B1 在内存中对比新规则与当前 `annotations.sqlite`，输出：目标词条入队/硬判/抑制变化明细、已确认人工标注冲突清单、以及指定基准词条（`--guard`）的零漂移回归检测报告。

---

## 5. `crates/readux-core/src/annotation.rs` 模块拆分

将 5,005 行的单体文件拆分为 `crates/readux-core/src/annotation/` 目录模块，所有子文件严格控制在 1,000 行以内（远低于单文件 2,000 行上限），对外 `readux_core::annotation::*` 公共接口保持兼容：

| 文件 | 职责 |
| --- | --- |
| `annotation/mod.rs` | 模块入口、`Workspace` 门面、计划缓存与打开/关闭生命周期 |
| `annotation/types.rs` | `PageQuery`、`RefreshScope`、`WriteProtectionStatus`、`AuditReport` 等数据结构 |
| `annotation/storage.rs` | 连接池、自定义 SQLite 函数、DDL v6、历史迁移（`v1..v6`）与 `workspace_meta` 写保护 |
| `annotation/overlay.rs` | 读时目录叠加、`option_missing` 计算与规则热重载转发 |
| `annotation/query.rs` | 分页筛选、facets 聚合、`queue_rows`、`detail` / `details` |
| `annotation/review.rs` | 审核提交、模型预测写入、状态清理与数据集基础导出 |
| `annotation/refresh.rs` | 并行单元调度、Layer B1 复用、单条目/全书刷新与确定性对账 |
| `annotation/reanchor.rs` | 正文变更重锚与 `ReanchorLocator` |
| `annotation/audit.rs` | 只读沙盒影响面审计实现 |
| `annotation/dataset.rs` | 既有语料登记、切分与 `blind_test` 隔离导出 |
| `annotation/tests/` | 拆分为存储/迁移、刷新/重锚、数据集三个独立测试文件 |

---

## 6. 实施阶段追踪

- [x] **文档基线**：落盘架构设计文档并登记索引
- [x] **阶段 0**：机械拆分 `annotation.rs` 为职责子模块目录（全部单文件 < 1,150 行，远低于 2,000 行上限）
- [x] **阶段 1**：`anchor_id` / `analysis_sig` 解耦、SQLite v6 无损迁移、单条目 `RefreshScope` 与 `workspace_meta` 写保护
- [x] **阶段 2**：Layer B1 / B2 缓存拆分、L9 轻量入口与 `readux-nlp audit-entry` 只读审计工具
- [x] **阶段 3**：共享词表 `SharedLexicon`、单条目 `entry_revision`、分支内聚 `resolution`（迁入 `は` / `と`）与 JSON Entry Bundle
- [x] **阶段 4**：`CompiledExpr` 原语引擎、L6.5 Morpheme Shield 与 L9 `suppressions` 分流层及全量验证
