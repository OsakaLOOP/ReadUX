# L10 联合消歧与局部挂靠修复（本地 ONNX 运行时协议）

更新日期：2026-12-21。本文说明公开引擎仓中 `L10`（System 1）本地消歧推理的运行时接口、两阶段裁决协议、可逆拆分回流语义、ONNX 模型契约与缓存失效边界。推理实现全部位于 [`crates/readux-system1`](../../crates/readux-system1/src/lib.rs)，客户端完全离线执行，不向外部网络发送原文。

---

## 1. 运行时加载入口与降级策略

桌面端在创建 `AnalysisEngine` 时读取环境变量 `READUX_SYSTEM1_DIR`（支持目录或 `.rmpack` 归档，后续支持 `$APP_DATA/models/system1/active/` 与随附目录）。有效模型目录包含：
- `manifest.json`（含 `slots` 有序义项键列表、`temperatures` 校准温度与 `resolver_id`）；
- `tokenizer.json`；
- `encoder.onnx`、`sense.onnx`、`attachment.onnx`。

ONNX Runtime 动态库可置于同目录或通过 `ORT_DYLIB_PATH` 指定绝对路径；Windows 端自动跳过 `System32` 下不兼容的系统 `onnxruntime.dll`，并对版本不匹配执行安全异常捕获。

未配置模型或加载失败时，桌面端与 WASM 均安全降级：L9 保留规则默认主选与候选列表，L7 保留原始依存边。局部挂靠写回默认关闭，可通过环境变量 `READUX_SYSTEM1_REPAIR=1` 开启。

---

## 2. 数据流与两阶段裁决协议

[统一装配](../../crates/readux-construction/src/unify.rs)按分析单元建立一次裁决上下文。句子按 L7 逻辑句编号，每句最多执行一次编码（支持双向 256-token 上下文窗口与 segment embeddings），两轮分类共享同一句词素向量：

1. **L7 挂靠候选与安全写回**：L7 完成逻辑句、引号域与小句分析后，对跨分句论元、连体修饰、引号内外谓语、并列中顿生成 2 至 3 个文节候选（原边参与竞争）。当改挂开关开启且新边校准概率达到阈值（`0.90`）时，复核逻辑句、引号域与祖先链无环路后写回并重算小句与词组。
2. **L9 两阶段义项裁决**（[`construction/mod.rs`](../../crates/readux-construction/src/construction/mod.rs)、[`disambiguation.rs`](../../crates/readux-construction/src/disambiguation.rs)）：
   - **第一阶段（构式裁决 `select_construction_senses`）**：[`construction_relations/mod.rs`](../../crates/readux-construction/src/construction_relations/mod.rs) 通过 `build_relation_explanations_with_dormant` 对构式接管的底层关系建立休眠缓冲（不入句法图、不进 `decisions`），将多义或含 `literal_split` 分支的构式送入裁决；
   - **可逆拆分回流**：若某构式裁决达到阈值（`0.85`）且选中 `literal_split`（`applied == true`），则标记该实例 `superseded_by_occurrence_id = "split:literal"`，释放其 `shadowed_l4_operator_ids`，清除其治理关系，并将休眠缓冲中的底层 `RelationExplanation` 恢复回流；
   - **第二阶段（关系 / 连续活用 / 语态裁决 `select_remaining_senses`）**：对其余 `L9Relation`（含回流恢复的关系）、`L9MorphologyGroup` 与 L4 被动/可能/尊敬/自发执行裁决，概率达到 `0.85` 时更新主选与状态。
3. **动态熔断与深层推理标记**：单句低置信（`< 0.85`）且命中双层引号、无谓语或超过 64 词素且存在并列嵌套的裁决点标记为 `DeepReasoning`，保留规则默认主选。阅读器前端向用户隐藏 `literal_split` 候选与已拆分实例。

---

## 3. 样本协议与 ONNX 接口契约

- 协议定义位于 [`crates/readux-nlp/src/disambiguation/schema.rs`](../../crates/readux-nlp/src/disambiguation/schema.rs)：`sentences` 按逻辑句存储原文、相邻句上下文、词素序列与读音；`decisions[].point` 记录裁决目标、候选列表、默认项与池化区间；`outcome` 保存校准概率、选定项与 `applied` 状态。
- 命令行诊断入口：`readux-nlp decisions [--ginza]` 从标准输入按行读取日文并输出 UTF-8 JSON 裁决结构。
- `slots` 通过字符串键（如 `relation.case.ni::location`、`construction.tame::literal_split`、`L4.passive_potential::potential`）与当前装载的 `.rkpack` 动态对齐，支持模型包与知识包独立版本迭代。

| ONNX 图 | 输入张量 | 输出张量 |
| --- | --- | --- |
| `encoder.onnx` | 词元子词 ID、UPOS、粗依存标签、引号深度与句段标记 | 词素级隐状态向量（`float32`） |
| `sense.onnx` | 依存项、中心项、逐元素乘积与起始符向量拼接 | 各义项槽位 logits（按候选查表并经温度校准归一化） |
| `attachment.onnx` | 依存项与候选中心项向量拼接 | 候选头标量得分（经温度校准归一化） |

---

## 4. 冻结与缓存键边界

桌面执行器按正文指纹、模型摘要与裁决 ID 查询 `frozen_disambiguation_sources`（SQLite WAL），命中后直接复用分数。模型 SHA-256 摘要、`repair` 开关与冻结记录仅纳入 L10 冻结表与 Layer B2 分析缓存键，不影响 Layer A（GiNZA/UniDic）与 Layer B1（L4/L7）缓存复用。
