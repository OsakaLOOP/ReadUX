# L10 · 匹配仲裁与多义用法消歧（接口草案 v0.2）

> 状态：接口草案（2026-11-21）。L10 的具体推理实现（本地轻量化自训分类模型或 LLM 上下文调用）暂未定型。本文明确 L7–L9 规则阶段与 L10 消歧阶段的职责边界、统一任务输入格式、结果回填协议及评测集沉淀方式，确保 L7–L9 阶段的数据结构无需在接入 L10 时返工。

## 1. 职责边界：规则确定 vs L10 消歧

为避免规则膨胀维护困难，同时控制推理成本与延迟，L7–L9 与 L10 按“信息类型”明确分工：

| 问题类别 | 归属阶段 | 判据说明 | 典型例子 |
| --- | --- | --- | --- |
| 词法、活用、基础语法身份确定、词组整体身份推导、引号内边界、单义复合助词与固定构式 | **L4 / L7 / L8 / L9（确定性规则）** | 仅凭 UniDic、L4 状态、引号范围与 GiNZA 文节内／小句内局部边即可唯一确定 | `にとって`、`ものの`、`にほかならない`、`s05` 引号范围约束修正、`自動翻訳システム` 推导为 `NOUN` |
| 局部无法唯一判定的同形基础语法身份 | **L10（候选仲裁）** | L7.1 仲裁后仍保留多个合法 `candidate_identities` | 兼类形式名词（实词名词 vs 形式名词）或语境兼类助词 |
| 跨分句左分歧挂接歧义（无硬语法冲突） | **L10（候选仲裁）** | 源成分跨强接续界限，语法上挂前分句或后分句均成立，需依赖语义连贯性判断 | `c06`「昨日は…眠れなかったせいで頭が重いが、…発表はうまくいった。」中「昨日は」的归属 |
| 多义格助词的语义细类选择 | **L10（候选仲裁）** | 格助词本身合法对应多个义项，且名词与谓语词性无法唯一区分 | 「で」（动作场所／手段／原因／范围）、「に」（着点／存在场所／时间／对象） |
| 同形多义语法模式的义项区分 | **L10（候选仲裁）** | L9 已确认形式与句法结构，但用法区分依赖前后文语义关系 | 「〜ように」（目的／比况／内容）、「〜だけに」（原因／相应评价）、「〜ばかりに」与「〜ばかり」 |
| L4 活用中遗留的多义候选 | **L10（可选扩展）** | 状态机已保留 `candidates` 字段但形态无法区分 | `passive_potential` 的被动／可能／尊敬／自发细项 |

---

## 2. 统一交接契约（L7–L9 → L10 → L11）

L7、L8、L9 任何产生不确定结果的条目，均将自身 `status` 置为 `Candidate`，并生成标准化的 `DisambiguationTask`。L10 接收任务批次并返回 `DisambiguationResult`，回填对应对象的 `resolved_sense_id` 或 `predicate_bunsetsu_id`；当 L10 未启用或置信度低于阈值时，前端仍可按 L7–L9 的候选列表降级展示。

```mermaid
flowchart LR
    L79[L7 / L8 / L9 确定性输出<br/>Observed 直接入 L11; Candidate 生成任务] --> Tasks[DisambiguationTask 列表<br/>含目标坐标 / 候选集合 / L7-L8 结构特征]
    Tasks --> Resolver{L10 Resolver 接口}
    Resolver --> Model[路径 A: 本地轻量分类模型<br/>BERT / 特征模型, 离线零延迟]
    Resolver --> LLM[路径 B: 上下文 LLM 批量仲裁<br/>高准确率 / 支持长距离语境]
    Model --> Res[DisambiguationResult<br/>selected_id / confidence / rationale]
    LLM --> Res
    Res --> Merge[回填 UnifiedDocument<br/>更新状态与解说映射 -> L11]
```

### 2.1 输入任务结构草案（`DisambiguationTask`）

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisambiguationKind {
    TokenIdentity,       // L7.1 局部无法唯一的词元基础语法身份选择
    CasePredicateTarget, // L8 跨分句格成分依存谓语选择
    ParticleSense,       // L8 多义格助词义项选择
    PatternSense,        // L9 同形多义语法模式义项选择
    MorphologySense,     // L4 活用多义候选（如被动/可能/尊敬）
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisambiguationOption {
    pub option_id: String,            // 目标 bunsetsu_id 或 sense_id
    pub label: String,                // 简短中文标签
    pub hint: Option<String>,         // 对应义项摘要或目标谓语词面
    pub rule_score: Option<f32>,      // L7-L9 给出的先验分或来源标记
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisambiguationTask {
    pub task_id: String,
    pub kind: DisambiguationKind,
    pub target_ref: String,           // 指向 CaseArgument.id / PatternOccurrence.id 等
    pub char_range: [usize; 2],
    pub sentence_text: String,        // 所在完整句正文（含必要相邻句上下文）
    pub structural_context: serde_json::Value, // 压缩后的 L7 文节/小句与 L8 格框架摘要
    pub options: Vec<DisambiguationOption>,
}
```

### 2.2 输出结果结构草案（`DisambiguationResult`）

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisambiguationResult {
    pub task_id: String,
    pub selected_option_id: Option<String>, // 低于阈值时允许返回 None，保持 Candidate
    pub confidence: f32,
    pub provider: String,                   // 如 "local_classifier:v1" 或 "llm:<model>"
    pub rationale: Option<String>,          // 可选简短依据（用于审计或调试）
}
```

---

## 3. 两种候选实现路线的技术对比

| 维度 | 路径 A：本地轻量自训分类模型 | 路径 B：LLM 批量上下文仲裁 | 混合路线（推荐演进方向） |
| --- | --- | --- | --- |
| **适用任务** | 高频多义助词（`で`/`に`/`から`）与高频同形句型义项分类 | 跨分句长距离挂接、低频复杂语境与隐含逻辑判断 | 常规导入期跑路径 A；用户点击未决 `Candidate` 或批量精校时按需走路径 B |
| **推理成本与离线能力** | 全离线、可复用既有 BERT/ONNX 管线，适合整书预分析 | 需要 API 或本地大模型，整书全量调用成本较高 | 平衡离线 0 ms 阅读体验与高难度语境上限 |
| **冷启动与数据需求** | 需要针对每类任务构建标注训练集（可先由 LLM 辅助预标＋人工复核生成） | 零训练冷启动，直接通过结构化 prompt 消费 `DisambiguationTask` | 初期用路径 B 验证任务定义并自动沉淀标注数据，成熟后蒸馏至路径 A |

---

## 4. 数据集沉淀与验证策略

在 L7–L9 开发阶段即可同步开启数据积累，无需等待 L10 选型落地：
1. 在现有回归集（`refractor_source.txt`、`morphology_static_cases.json` 及新增惯用/逻辑样例）上运行 L7–L9，导出全部 `status == Candidate` 的 `DisambiguationTask` 列表；
2. 对高频任务类型（例如「で」与「に」的义项占比、跨分句「は」的占比）进行频次统计，按真实阅读语料中的出现频率排定 L10 优先解决的任务清单；
3. 人工审定首批 200–500 条典型 `Candidate` 样本作为黄金测试集（保存至 `data/validation/`），为后续评估自训模型或 LLM 提示词提供统一量化基准。
