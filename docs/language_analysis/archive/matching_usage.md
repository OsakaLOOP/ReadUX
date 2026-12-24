# L10 · 上下文消歧与多义用法选择（历史草案 v0.3）

现行协议与实现见[联合消歧与局部挂靠修复](system1.md)。

更新日期：2026-11-23。状态：接口草案。L10 的具体推理后端（本地轻量化分类模型或上下文 LLM 批量推理）尚未定型。本文定义 L4/L7–L9 规则阶段与 L10 上下文消歧阶段的职责划分、统一任务输入输出结构及数据沉淀方式。

## 1. 职责边界：规则优先级判定 vs L10 上下文消歧

为控制规则集复杂度并合理分配推理计算资源，流水线按判定依据划分职责：

| 问题类别 | 归属阶段 | 判定依据与默认行为 | 典型例子 |
| --- | --- | --- | --- |
| 词法、活用、基础语法身份、词组整体身份、引号边界、单义复合助词与固定构式 | **L4 / L7 / L8 / L9** | 依据 UniDic、L4 状态、`QuoteScope` 与 GiNZA 局部依存关系直接确定并输出 `Observed` | `にとって`、`ものの`、`にほかならない`、`s05` 引号范围修正、`自動翻訳システム` 推导为 `NOUN` |
| 局部无法唯一收敛的词元语法身份 | **L10** | L7.1 按优先级输出主选身份，同时保留 `candidate_identities` 并标为 `Candidate` | 兼类形式名词（实词名词 vs 形式名词）或语境兼类助词 |
| 跨分句左分歧挂接歧义 | **L10** | 成分跨越显式接续边界，L8 按局部优先级填入默认谓语并保存 `target_candidates` | `c06`「昨日は…頭が重いが、…発表はうまくいった。」中「昨日は」的谓语归属 |
| 多义格助词的语义细类选择 | **L10** | 格助词对应多个合法义项且词性与实体标签无法唯一区分时，L8 填入默认义项并保存 `candidate_sense_ids` | 「で」（场所／手段／原因／范围）、「に」（着点／存在场所／时间／对象） |
| 同形多义语法模式的义项区分 | **L10** | L9 确认构式与结构条件，填入默认义项并保存 `candidate_sense_ids` | 「〜ように」（目的／比况／内容）、「〜だけに」（原因／相应评价） |
| L4 活用多义候选 | **L10（可选扩展）** | 状态机保留概括名称与 `candidates` 列表，L10 可按语境细化具体语义 | `passive_potential` 的被动／可能／尊敬／自发区分 |

---

## 2. 统一交接契约（L7–L9 → L10 → L11）

L7–L9 中所有标注为 `status == Candidate` 的对象，均已在规则阶段依据局部优先级填入默认主选结果（`identity`、`predicate_bunsetsu_id` 或 `resolved_sense_id`），不作为悬空空值暴露给用户界面。在此基础上，同时生成标准化的 `DisambiguationTask` 批次交由 L10 评估：

- 当 L10 启用且输出结果置信度达到阈值时，覆盖更新对应对象的 `resolved_sense_id`、`predicate_bunsetsu_id` 或主选 `identity`；
- 当 L10 未启用或输出置信度低于阈值时，流水线继续沿用 L7–L9 给出的默认主选结果，并在 L11 中附加展示候选列表。

```mermaid
flowchart LR
    L79[L7 / L8 / L9 规则流水线<br/>Observed 直接入 L11; Candidate 带默认主选并生成任务] --> Tasks[DisambiguationTask 列表<br/>含目标坐标 / 主选与候选集合 / 结构摘要]
    Tasks --> Resolver{L10 Resolver 接口}
    Resolver --> Model[路径 A: 本地轻量化分类模型<br/>BERT / 特征模型, 离线批处理]
    Resolver --> LLM[路径 B: 上下文 LLM 批量推理<br/>支持长距离与复杂语境]
    Model --> Res[DisambiguationResult<br/>selected_option_id / confidence / rationale]
    LLM --> Res
    Res --> Merge[按置信度阈值更新 UnifiedDocument<br/>达标覆盖主选; 未达标沿用上游默认主选 -> L11]
```

### 2.1 输入任务结构草案（`DisambiguationTask`）

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisambiguationKind {
    TokenIdentity,       // L7.1 词元基础语法身份候选选择
    CasePredicateTarget, // L8 跨分句格成分依存谓语选择
    ParticleSense,       // L8 多义格助词义项选择
    PatternSense,        // L9 同形多义语法模式义项选择
    MorphologySense,     // L4 活用多义候选选择（如被动/可能/尊敬/自发）
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisambiguationOption {
    pub option_id: String,            // 目标 bunsetsu_id 或 sense_id
    pub label: String,                // 简短中文标签
    pub hint: Option<String>,         // 对应义项摘要或目标谓语词面
    pub rule_score: Option<f32>,      // L7-L9 给出的局部优先级评分
    pub is_default: bool,             // 是否为上游规则选定的默认主选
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
    pub selected_option_id: Option<String>, // 低于阈值时可返回 None，流水线保留上游默认主选
    pub confidence: f32,
    pub provider: String,                   // 如 "local_classifier:v1" 或 "llm:<model>"
    pub rationale: Option<String>,          // 可选简短依据（用于诊断与评测）
}
```

---

## 3. 两种候选推理路线对比

| 维度 | 路径 A：本地轻量化分类模型 | 路径 B：上下文 LLM 批量推理 | 混合路线（可选演进方向） |
| --- | --- | --- | --- |
| **适用任务** | 高频多义助词（`で`/`に`/`から`）与高频同形句型义项分类 | 跨分句长距离挂接、低频复杂语境与隐含逻辑判断 | 整书预分析阶段使用路径 A；针对复杂候选项按需调用路径 B |
| **推理成本与运行模式** | 本地离线推理，可复用既有 BERT/ONNX 服务，适合整书批量处理 | 需调用远程 API 或本地大模型，全量整书调用开销较高 | 兼顾本地离线批处理成本与长距离语境精度 |
| **数据准备需求** | 需针对各类任务构建标注训练集（可由人工复核结合模型预标生成） | 无需训练，直接以结构化提示词消费 `DisambiguationTask` | 初期通过路径 B 验证任务定义并积累标注数据，再蒸馏至路径 A |

---

## 4. 评测数据集沉淀

在 L7–L9 实施过程中可同步沉淀 L10 评测样本：

1. 在现有测试语料（`refractor_source.txt`、`morphology_static_cases.json` 及长句样例）上运行 L7–L9，导出 `status == Candidate` 的 `DisambiguationTask` 列表；
2. 统计高频任务分布（如「で」「に」义项分布及跨分句「は」比例），确定 L10 优先覆盖的任务类型；
3. 人工标注典型 `Candidate` 样本并保存至 `data/validation/` 作为人工标注评测集，用于评估分类模型与 LLM 提示词的消歧准确率。
