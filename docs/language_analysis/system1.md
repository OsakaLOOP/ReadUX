# L10 · 联合消歧与局部挂靠修复（本地 ONNX 运行时与裁决协议）

更新日期：2026-12-23。本文规范公开引擎仓 `ReadUX` 中 `L10`（System 1）的本地推理运行时接口、多级模型发现与 `.rmpack` 加载协议、两阶段裁决与可逆拆分回流语义、ONNX 模型张量契约及冻结缓存边界。推理实现位于 [`crates/readux-system1/`](../../crates/readux-system1/src/lib.rs)，裁决流水线与池路由位于 [`crates/readux-nlp/src/disambiguation/`](../../crates/readux-nlp/src/disambiguation/mod.rs) 与 [`crates/readux-construction/src/disambiguation.rs`](../../crates/readux-construction/src/disambiguation.rs)。模型训练、蒸馏与消歧标注工作台维护于私有研发仓 `ReadUX-Studio`。

---

## 1. 运行时加载、发现链与降级策略

### 1.1 多级发现链与载荷形式

桌面端与 CLI 在构建 `AnalysisEngine` 时调用 [`System1::load_with_paths`](../../crates/readux-system1/src/lib.rs)，按以下优先级定位模型目标（`discover_system1_target`）：

1. 环境变量 `READUX_SYSTEM1_DIR`（支持散装目录路径或 `.rmpack` 归档文件路径；非空但无效时记录错误在 `status().error` 中，不中断主应用）；
2. 用户激活模型包：`$APP_DATA/models/system1/active.rmpack`；
3. 用户激活模型目录：`$APP_DATA/models/system1/active/`（需存在 `manifest.json`）；
4. 发行随附官方包：`<resource_dir>/models/system1/official.rmpack`；
5. 发行随附默认包：`<resource_dir>/models/system1/default.rmpack`；
6. 发行随附目录：`<resource_dir>/models/system1/`（需存在 `manifest.json`）。

运行时同时支持两种等价载荷形式（[`load_model_payloads`](../../crates/readux-system1/src/model.rs)）：

| 载荷形式 | 解析与校验方式 | 包含文件 / 逻辑段名 |
| --- | --- | --- |
| **`.rmpack` 归档** | 通过 `readux-pack`（`PackKind::Model`、`VerifyPolicy::AllowUnsignedCustom`）验证容器清单、ABI 与段 SHA-256 | 模型清单段按序查找 `model_manifest` / `system1_manifest` / `manifest`，缺失时回退读取 `PackManifest.metadata["system1"]`；必需资产段：`tokenizer`、`encoder`、`sense`、`attachment` |
| **散装模型目录** | 直接读取目录下 5 份原始文件 | `manifest.json`、`tokenizer.json`、`encoder.onnx`、`sense.onnx`、`attachment.onnx` |

两种形式均对 5 份核心载荷字节流统一计算 SHA-256，保证同一模型的目录态与 `.rmpack` 归档态产出一致的 `model_sha256`。

### 1.2 热替换、动态库解析与降级边界

- **热替换与状态查询**：`System1::reload_from_path` 支持运行期切换本地模型目录或 `.rmpack`（配合设置页资产包管理实时刷新）；`System1::reset` 恢复默认发现链。`System1::status()` 返回 `{ active, resolver, model_sha256, repair, source_path, pack_summary, error }`。
- **ONNX Runtime 动态库解析**：`resolve_onnxruntime_dylib` 依次检查显式参数路径 → `ORT_DYLIB_PATH` → 模型所在目录及其父目录 → 额外资源目录 → 可执行文件目录与 `resources/` → `PATH`（在 Windows 显式跳过 `\\windows\\system32` 与 `\\windows\\syswow64` 下不兼容的系统 `onnxruntime.dll`）。通过 `std::panic::catch_unwind` 捕获动态库 ABI 版本不匹配异常，提示使用 ONNX Runtime 1.22.x 兼容库。
- **安全降级与离线批量接口**：未配置模型或加载失败时，桌面端与 Web/WASM 端均安全降级：L9 保留规则默认主选与候选列表，L7 保留原始依存边。局部挂靠写回默认关闭，评估时设置 `READUX_SYSTEM1_REPAIR=1` 开启（默认启用前须在独立盲测中确认负向改错率低于 1%、净收益为正、环路与引号越界均为 0）。另提供无状态 [`BatchScorer`](../../crates/readux-system1/src/lib.rs) 供离线批量打分，不占用阅读器主链路锁且不写入冻结缓存。

---

## 2. 数据流与两阶段裁决协议

[统一装配](../../crates/readux-construction/src/unify.rs)按分析单元建立一次 `disambiguation::Pipeline` 裁决上下文。句子按 L7 `LogicalSentence` 编号，每句最多执行一次编码，两轮分类共享同一句的词素隐状态向量。

### 2.1 句级输入准备与局部上下文窗口

`Pipeline::prepare` 为每个逻辑句构建 `SentenceInput`：
- 记录 `logical_sentence_idx`、`sentence_text`、`sentence_char_start`、`morpheme_start`、`pred_absent`（句内无谓语标识）及 `nested_coordination`（`advcl`/`conj`/`ccomp` 或「て」「たり」「し」出现至少 2 次）；
- 若本句 `pred_absent` 或字符长度 `< 15`，预填上句末尾至多 32 个词素至 `previous_tokens`；
- 在 `decide_with_revisions` 中，若句内存在强语篇依赖条目（[`needs_bidirectional_context`](../../crates/readux-nlp/src/disambiguation/mod.rs)：`relation.case.ha`、`relation.case.mo`、`passive_potential`、`mgroup.*`），自动补齐 `previous_tokens`（上句末至多 32 词素）与 `next_tokens`（下句首至多 32 词素）。

### 2.2 L7 挂靠候选与安全写回

L7 完成逻辑句、引号域与小句分析后，对跨分句论元、连体修饰、引号内外谓语、并列中顿生成 2 至 3 个文节候选（原边参与竞争）。当 `READUX_SYSTEM1_REPAIR=1` 且新边校准概率达到阈值 `0.90` 时，再次核对逻辑句、引号域与祖先链无环路后写回并重算小句与词组，再构建修饰与基础格关系（[case_relations.rs](../../crates/readux-nlp/src/phrase/structure/case_relations.rs) 同步排除 L4 `insertion` 内部标记、接续 `て`/`で` 后附着 `は` 及已建 `ClausalAdverbial` 的准体 `の`/`ん` 重复标记）。

### 2.3 L9 两阶段裁决与可逆拆分回流

L9 根据规则与 `.rkpack` 中的 `disambiguation_pool` 区分确定项与候选分支，并通过 `DecisionRouting` 划分裁决点路由：`RuntimeDisambiguate`（送入模型推理）、`RuleObserved`（规则已确定项，仅作审计占位不入推理）、`ConstructionInternal`（构式内部保留项）。核心流程采用**「整体优先、单点消歧、内部决定性生成；可拆分构式保留 `literal_split` 回退分支」**两阶段裁决（[`construction/mod.rs`](../../crates/readux-construction/src/construction/mod.rs)、[`disambiguation.rs`](../../crates/readux-construction/src/disambiguation.rs)）：

1. **第一阶段（构式裁决 `select_construction_senses`）**：
   - [`construction_relations/mod.rs`](../../crates/readux-construction/src/construction_relations/mod.rs) 通过 `build_relation_explanations_with_dormant` 对构式覆盖/接管的底层关系建立休眠缓冲（不入结果、不入句法图、不进 `decisions`），将多义或含 `literal_split` 分支（归入 `FastLocal`）的构式送入裁决。
   - **可逆拆分回流**：若某构式裁决概率达到阈值 `0.85` 且选出 `literal_split`（`applied == true`），则标记该实例 `superseded_by_occurrence_id = "split:literal"`（从 `morpheme_index`、`category_index`、`grammar_index` 与 `clause_relations` 移除），释放其 `shadowed_l4_operator_ids`，移除其治理关系（跨关联关系仅清除 `related_occurrence_id`），并将休眠缓冲中的底层 `RelationExplanation` 恢复回流。
   - 若构式裁决选出其他具体义项且命中阈值，则更新构式 `refined_role`/`clause_relation_kind`，并将关联从属 `RelationExplanation` 同步收敛。
2. **第二阶段（关系 / 连续活用 / 语态裁决 `select_remaining_senses` 与 `apply_voice`）**：
   - 对其余独立 `L9Relation`（含回流恢复项）、`L9MorphologyGroup` 与 L4 `passive_potential`（`passive` / `potential` / `honorific` / `spontaneous`）共同裁决。义项概率达到 `0.85` 时更新主选、显示字段、`short_label` / `row_label` 与状态；`apply_voice` 同步更新 `MorphologyArtifact` 中对应算子及 `MorphologyOccurrence` 的 `candidates` 与 `status`。
3. **动态熔断与前端隔离**：
   - 当裁决结果置信度 `< 0.85` 且满足 `quote_depth >= 2`、`input.pred_absent` 或 `input.tokens.len() > 64 && input.nested_coordination` 时，将 `tier` 升格为 `DecisionTier::DeepReasoning`（`applied = false`），保留规则默认主选等待深度推理通道。
   - 候选池与硬判分支独立：例如有谓语时的「で」由模型在候选池中裁决，无谓语等确定性分支直接由规则命中 `RuleObserved`。阅读器投影层（[`constructions.ts`](../../src/reader/construction/constructions.ts)、[`unifiedGrammar.ts`](../../src/reader/construction/unifiedGrammar.ts)）向普通读者隐藏 `literal_split` 候选与已拆分实例。

---

## 3. 样本协议、稳定主键与 ONNX 接口契约

### 3.1 统一裁决协议（`readux.disambiguation.v1`）

协议定义位于 [`crates/readux-nlp/src/disambiguation/schema.rs`](../../crates/readux-nlp/src/disambiguation/schema.rs)（槽位上限 `SLOT_COUNT = 256`）：

- **坐标语义**：字符、词素范围均为分析单元内左闭右开区间 `[start, end)`，字符按 Unicode scalar 计数；句内词素下标等于全局下标减去 `sentence.morpheme_start`。
- **词素特征编码（`InputToken`）**：`surface`、`char_range`、`upos`（`UdPos` 枚举）、`deprel`（23 项 UD 粗标签编码，见 `Pipeline::prepare`）、`quote_depth`（`0..=4`），以及可选 `lemma` 与 `reading`。
- **三重业务标识（[`disambiguation/mod.rs`](../../crates/readux-nlp/src/disambiguation/mod.rs)）**：
  - `anchor_id`：基于 `("anchor.v1", 规范化句文本, 句内相对字符区间, layer, category)` 计算，脱离全局规则修订号、候选项集合与依存头坐标（同句同区间碰撞时追加 `#n` 后缀）；
  - `analysis_sig`：基于 `("sig.v1", entry_revision, rule_id, branch_id, head_char_range, candidate_heads, 排序后的 option_id 列表)` 计算，感知单条目规则或选项结构变更；
  - `decision_id`：基于 `("decision.v2", anchor_id, entry_revision, 排序后的 option_id 列表)` 计算，使单条目修订不引发全库其余词条 ID 连锁失效。
- **CLI 诊断入口**：`cargo run -p readux-cli --bin readux-nlp -- decisions [--ginza]` 从标准输入按行读取日文并输出 UTF-8 JSON `DisambiguationArtifact`（带 `--ginza` 时启用完整句法服务与冻结策略；采集原始训练语料时可清除模型设置以保留原挂靠与规则主选）。

### 3.2 双模型协议与 ONNX 张量契约

`crates/readux-system1` 兼容两代学生编码器清单协议：

| 清单协议（`manifest.schema`） | 词表上限 | 最大序列长度与上下文窗口 | 起始 / 分隔符校验 |
| --- | :---: | --- | --- |
| **`readux.system1.rope8.v1`**（v1 8 层 RoPE） | `24,000` | `max_seq_len <= 128`（默认 `128`）；单向窗口：`[CLS]` + 上句末尾至多 `32` 子词 + 本句截断至剩余上限 | `cls_id == 1` 且词表 `"[CLS]"` 为 `1`，无 `sep_id` |
| **`readux.system1.modernbert.v2`**（v2 ModernBERT） | `32,000` | `max_seq_len` 夹紧于 `[64, 512]`（默认 `256`）；含 `sep_id` 时启用双向窗口：`[CLS] prev <sep> curr <sep> next`（存在上下文时本句优先至多 `160` 子词，前后句各至多 `48` 子词） | `cls_id` 与 `sep_id` 须存在于词表，`resolver_id` 以 `sys1:` 开头 |

三张 ONNX 计算图的输入输出张量契约如下：

| ONNX 图 | 输入张量（`input`） | 输出张量（`output`） |
| --- | --- | --- |
| `encoder.onnx` | `int64 [1, L, 4]`，每位置依次为 `[subword_id, upos, deprel, quote_depth]` | `float32 [1, L, 256]`；按词素对应的子词区间做平均池化 |
| `sense.onnx` | `float32 [N, 1024]`，依次拼接 `dep(256) \|\| head(256) \|\| (dep * head)(256) \|\| cls(256)`（无 `head_morpheme_range` 时取 `cls`） | `float32 [N, cols]`（`slots.len() <= cols <= 256`） |
| `attachment.onnx` | `float32 [M, 512]`，依次拼接 `dep(256) \|\| candidate_head(256)` | `float32 [M, 1]` |

- **槽位动态对齐与温度校准**：`slots` 通过字符串键（如 `relation.case.ni::location`、`construction.tame::literal_split`、`L4.passive_potential::potential`）与当前装载的 `.rkpack` 候选选项动态对齐，支持模型包与知识包独立迭代。推理按合法候选提取对应 logits，若存在 `slot_biases` 则先加偏置；随后优先按 `entry_temperatures[entry_id]`（缺失时回退全局 `sense_temperature` / `attachment_temperature`）执行局部最大值平移与 softmax 归一化。

---

## 4. 冻结与缓存键边界

桌面执行器通过 [`FrozenDisambiguationStore`](../../crates/readux-system1/src/lib.rs) 抽象访问 `frozen_disambiguation_sources`（SQLite WAL）：
- 仅在非实时分析（`!live`）时按文本、`resolver_id` 与 `model_sha256` 查询既有冻结裁决；开启 `freeze && !live` 时将新推理解果批量写回。
- `System1::update_key` 将 `disambiguation::SCHEMA`、`model_sha256`、`repair` 开关与已冻结 `decision_id` 列表纳入缓存键，仅驱动 **L10 冻结表与 Layer B2 缓存**失效，不使 Layer A（UniDic/GiNZA）与 Layer B1（L4/L7）缓存失效。
