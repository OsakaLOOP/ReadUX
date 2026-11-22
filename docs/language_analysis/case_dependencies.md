# L8 · 格关系、句中成分与基本依存（设计草案 v0.3）

> 状态：设计草案（2026-11-21）。本文承接 [L7 基础语法身份、文节、小句与词组](phrases.md) 与 [GiNZA 依存审计记录](ginza_dependency_audit_2026-11-21.md)，定义格标记归类、句中成分与谓语依存关系的校验逻辑、格用法初判规则，以及向 [L9 登记语法模式](grammar_patterns.md) 和 [L10 匹配与消歧](matching_usage.md) 输出的数据契约。

## 1. 模块职责与输入依赖

L8 直接消费 L7 输出的词元身份（`TokenIdentity`）、规范化文节（`NormalizedBunsetsu`）、句法小句（`SyntacticClause`）及带整体语法身份的词组（`PhraseUnit`）：
- 词性分歧（如形容动词连用 `に`/`で` 与格助词 `に`/`で` 的区分、`比べ物に` 格助词身份恢复）已由 **L7.1** 统一完成，L8 不再重复进行词性仲裁；
- 论元范围直接绑定 **L7.4** 推导出的整体体言词组（`overall_identity.ud_pos == NOUN / PROPN / PRON`）或小句范围（即使词组未命中词典整体词条，也具备明确的整体名词性身份）。

基于 23 句样本统计（142 条 `case` 边、131 个独立带格宿主），L8 重点解决四类问题：
1. 复合助词受首词格助词影响导致角色误标（如 `c01`「経験を通じて」被标为 `obj`，实际为斜格）；
2. 引用标记「と」在 `ccomp`（`s07`）与 `advcl`（`s02`/`s04`/`s05`）之间标签不一致；
3. 跨引号与跨分句挂接错误（如 `s05` 引号外「女性は」挂入引号内「初めて」；`c06` 前分句「昨日は」越过逆接从句挂至句尾「いった」）；
4. 单助词多义场景（如「で」的场所／手段／原因、「に」的着点／对象／时间／施事）需区分规则可确定项与移交 L10 的多义候选。

```mermaid
flowchart TD
    L7[输入: L7 PhraseArtifact + GiNZA Relations + particles.json] --> L81
    L81[L8.1 格标记归类与角色覆写<br/>消费 L7.1 ADP 子类 / 复合助词角色覆写 / 引用と归并] --> L82
    L82[L8.2 格成分挂接与校验逻辑<br/>绑定 L7.4 整体词组 / 引号范围约束 / 同格重复检查 / 跨从句降级] --> L83
    L83[L8.3 格用法初判与解说映射<br/>基于词性与句法缩小 sense 候选 / 单义置 Observed / 多义置 Candidate] --> Out[输出 CaseArtifact 至 L9 / L10 / L11]
```

---

## 2. L8.1 格标记归类与角色覆写

依据 L7.1 确定的 `ADP` 子类与 L7.2 的 `BunsetsuAttachments`，将每个句中成分的格标记归入四类：

| 类别 | `CaseMarkerKind` | L7.1 识别依据 | 样例 |
| --- | --- | --- | --- |
| 单格助词 | `SimpleCase` | `ADP(Case)` 且无后续 `fixed` 复合词 | `が`、`を`、`に`、`で`、`から`、`まで`、`へ`、`より`、`と` |
| 提示与焦点叠合 | `TopicFocus` | 单独 `ADP(TopicFocus)`，或 `ADP(Case) + ADP(TopicFocus)` 叠合 | `は`、`も`、`には`、`とは`、`までには`、`なんかとは` |
| 复合助词（复合辞） | `CompoundCase` | `ADP(CompoundCaseHead) + fixed*` 或命中复合助词登记表 | `にとって`、`について`、`に対して`、`を通じて`、`にあたって`、`をもとに`、`をめぐって` |
| 无显式格助词 | `ZeroMarked` | 无 `ADP` 附属但充当时间、数量或状语成分（`NOUN(Adverbial)` 或 `obl`/`advmod`） | `20日午後4時過ぎ`、`そのまま`、`今日` |

### 角色覆写规则

1. **复合助词角色覆写**：当 `kind == CompoundCase`（例如「を通じて」「をはじめ」「をめぐって」）时，即使首词为「を」且 GiNZA 原始边为 `obj`，统一覆写为 `ArgumentRole::CompoundOblique`，并关联对应复合助词概念（手段／媒介、对象、范围等）。
2. **引用标记「と」归并**：当修饰对象为小句或引号范围、附属标记为「と」或「とは」、且目标谓语属于言说／思考／认知词表（`言う`/`話す`/`考える`/`思う`/`発表する`/`気づく`/`限る` 等）时，统一归类为 `ArgumentRole::QuoteComplement`，消除 GiNZA 在 `ccomp` 与 `advcl` 之间的标注不一致。

---

## 3. L8.2 格成分挂接与三项校验逻辑

每个 `CaseArgument` 同时保存核心文节 ID（`argument_bunsetsu_id`）与 L7.4 闭合后的完整词组／小句 ID（`argument_phrase_id`），从而在词典无整体匹配时仍能以完整体言词组参与格关系（如 `s01`「わたしなんかとは…後ろめたさ」整体、`s04`「伊豆諸島と静岡県」整体、`s06`「本を読んだり…取ったりするの」整体）。

以 GiNZA 原始依存目标为初始候选谓语，依次执行三项确定性校验：

1. **引号与插入域范围约束（`QuoteScopeCheck`）**
   - 规则：处于某 `QuoteScope` 外部的成分，不允许挂接至该 `QuoteScope` 内部的谓语；当 L7.3 因引号内句号（`p06`）、括号内句号（`p04`）或成对破折号插入（`p08`）合并逻辑句后，原碎片句中悬空的外层体言成分（如 `p06`「女性は」、`p08`「大多数は」）跳过插入域，向右检索外层逻辑句中的合法谓语。
   - 处理：违反范围约束时（如 `s05` 引号外「女性は」挂至引号内「初めて」），沿外层文节序列向右检索最近合法外层谓语（`話していた`）作为修正目标，并在 `diagnostics` 中记录 `repaired_by:quote_scope_check`。
2. **同格重复检查（`DuplicateRoleCheck`）**
   - 规则：同一谓语在非并列结构下，不同时承接两个独立的 `Subject` 或两个独立的 `DirectObject`。
   - 处理：
     - 若存在小句内纯格助词论元（如 `s05`「食べたのは」）与远端话题「は」（「女性は」）冲突，保留近端论元，将远端话题沿小句父链上移至上级谓语并重新检验；
     - 若处于同一小句且符合“主题「は」＋属性主语「が」＋状态／形容词谓语”结构（如「象は鼻が長い」），将前者归为 `Topic`、后者归为 `Subject`，按合法双主语结构保留。
3. **跨强接续边界降级（`CrossClauseDowngrade`）**
   - 规则：当成分位于前分句句首且其 GiNZA 目标谓语跨越了显式逆接、转折或因果接续边界（`が、`、`ものの、`、`わりに`、`ので、`）时（如 `c06`「昨日は…頭が重いが、…発表はうまくいった。」）：
     - 不将远端目标置为 `Observed`；
     - 在 `target_candidates` 中同时记录前分句谓语候选与 GiNZA 远端目标，并将该条目状态设为 `Candidate`，交由 L10 上下文消歧模块或人工审阅处理。

---

## 4. L8.3 句中成分角色与格用法初判

### 4.1 句中成分角色表（`ArgumentRole`）

| 角色枚举 | 中文名称 | 常见格标记 | 对应关系来源 |
| --- | --- | --- | --- |
| `Subject` | 主语 | `が`；无另主语时的 `は` | `nsubj` / `csubj` |
| `Topic` | 主题／对比 | `は`、`も` | 与句内 `が` 共存或带对比提示的 `は`/`も` |
| `DirectObject` | 直接宾语 | `を`（排除复合助词） | `obj` |
| `IndirectTarget` | 对象／着点 | `に`、`へ` | `obl` + `に`/`へ` |
| `Oblique` | 场所／手段／起点／终点／比较 | `で`、`から`、`まで`、`より`、`と`（共同） | `obl` + 对应格助词 |
| `QuoteComplement` | 引用／内容补语 | `と`、`とは` | 归并后的 `ccomp` / `advcl` |
| `CompoundOblique` | 复合助词成分 | `にとって`/`について`/`に対して`/`を通じて` 等 | `CompoundCase` 覆写结果 |

### 4.2 用法初判逻辑（对接 `configs/grammar/particles.json`）

L8 按确定性条件缩小单条格助词的合法 `sense_id` 集合，不进行无依据猜测：

1. **直接确定唯一用法（`status = Observed`）**：
   - 复合助词（`にとって`、`について`、`に対して`、`を通じて`、`にあたって` 等）按登记概念直接映射；
   - `が`：搭配好恶、能力、感知类谓语表或 L4 可能态（`passive_potential`）时映射至 `particle:ga:object`（状态对象）；其余常规动作谓语映射至 `particle:ga:subject`（主体）；
   - `を`：搭配常规他动词时映射至 `particle:wo:object`（动作对象）；搭配移动类自动词小表（`歩く`/`渡る`/`出る`/`離れる` 等）时缩小至 `path` / `departure`；
   - `と`：命中 `QuoteComplement` 时映射至引用内容用法。
2. **保留多义候选交 L10（`status = Candidate`）**：
   - `で`（场所／手段／原因／范围）、`に`（着点／存在场所／时间／对象／被动施事）等依赖名词语义类别与谓语格框架的多义情况：若可结合 L4 受身态与人物实体缩小候选（如受身谓语＋人物实体优先保留 `agent` 候选），则输出缩窄后的 `candidate_sense_ids`，供 L10 仲裁。

---

## 5. 数据结构草案（拟置于 `crates/readux-nlp/src/case_dep.rs`）

```rust
pub const SCHEMA: &str = "readux.case-artifact.v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseMarker {
    pub kind: CaseMarkerKind,                 // SimpleCase | TopicFocus | CompoundCase | ZeroMarked
    pub primary_particle: Option<String>,
    pub overlay_particles: Vec<String>,
    pub compound_form: Option<String>,
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub source_relation_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PredicateTargetCandidate {
    pub predicate_bunsetsu_id: String,
    pub clause_id: String,
    pub source: String,                       // "ginza" | "quote_scope_check" | "duplicate_role_check" | "local_clause"
    pub score: f32,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseArgument {
    pub id: String,
    pub argument_bunsetsu_id: String,
    pub argument_phrase_id: Option<String>,   // 引用 L7.4 PhraseUnit（含 overall_identity）
    pub argument_char_range: [usize; 2],
    pub marker: CaseMarker,
    pub role: ArgumentRole,
    pub predicate_bunsetsu_id: String,
    pub target_candidates: Vec<PredicateTargetCandidate>,
    pub particle_entry_id: Option<String>,
    pub resolved_sense_id: Option<String>,
    pub candidate_sense_ids: Vec<String>,
    pub status: AnalysisStatus,
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseArtifact {
    pub schema: String,
    pub arguments: Vec<CaseArgument>,
}
```

---

## 6. 解说生成规范与样例

### 6.1 句中成分解说模板
- `status == Observed`：`「{argument_surface}」通过{marker_kind_zh}「{marker_surface}」充当谓语「{predicate_surface}」的{role_zh}（{sense_title}）。`
  - 示例（`c01`）：`「その経験」通过复合助词「を通じて」充当谓语「広がった」的复合助词成分（手段／媒介）。`
  - 示例（`s05`）：`「神戸市から訪れた会社員の女性」通过提示助词「は」充当谓语「話していた」的主题／主语。`
- `status == Candidate`：列出已筛除后的候选义项（例如「で：场所／手段」）或候选依存谓语，标明待确认。

### 6.2 复合助词解说源样例（遵循 `GrammarExplanationDocument`）

```json
{
  "explanation_id": "explanation.grammar.compound_case.wo_tsujite",
  "concept_id": "grammar.compound_case.wo_tsujite",
  "sense_id": "grammar.compound_case.wo_tsujite.means",
  "language": "zh-CN",
  "title": "手段／媒介（を通じて）",
  "compact_summary": "表示以某事物、经历或人物为途径或媒介，促成后项结果。",
  "function_summary": "复合助词，标记前置体言为手段或媒介斜格，修饰后项谓语。",
  "connection": "名词＋を通じて／を通して",
  "formation": "格助词「を」＋动词「通じる／通す」て形固定化",
  "usage_notes": [
    "整体作为复合助词使用，不表示直接宾语。",
    "前接时间区间名词时表示贯穿该期间（如「一年を通じて」）。"
  ],
  "examples": [
    { "ja": "その経験を通じて視野が広がった。", "zh": "通过那次经历，视野开阔了。" }
  ],
  "counter_examples": [
    "電話を通じる（非固定复合助词用法）"
  ]
}
```

## 7. 可行性评估与回归样例

- **实现可行性**：在 23 句基准样本中，L7.1 身份仲裁与 L8.1 复合助词覆写、引用归并配合，可修正已观测 5 处格身份偏差中的 4 处（使格身份准确率由 96.2% 提升至 99.2%）；引号范围约束与同格重复检查可修正 `s05` 的跨引号错挂；跨从句降级可将 `c06` 类长距离歧义明确标记为 `Candidate` 而不输出错误断言。
- **代表验证样例**：`c01`（`経験を通じて` 覆写为 `CompoundOblique`）、`s05`（引号范围约束将 `女性は` 重挂至 `話していた`）、`c06`（`昨日は` 降级为 `Candidate`）、`s07`/`s02`/`s04`（引用「と」统一归类为 `QuoteComplement`）、`s01`（`後ろめたさ` 完整名词词组绑定）。
