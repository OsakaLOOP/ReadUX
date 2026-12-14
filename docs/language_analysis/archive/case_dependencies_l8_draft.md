# L8 · 格关系、句中成分与基本依存（设计草案 v0.4 · 已并入 L9）

> **2026-12-06 归属变更说明**：本文规划的格助词细化、助词叠加栈与 UD 关系解说职责不再作为独立 L8 层落地，已统一并入 [L9 定位调整与统一句级语法解释设计（v2.0）](l9_unified_grammar_design_and_plan.md)（子域 B）。本文保留作为格细类与规则设计参考。

更新日期：2026-11-23。状态：设计草案。本文承接已实施的 [L7 词元身份、构词、文节、小句与词组](phrases.md) 与 [GiNZA 观测记录](ginza_dependency_audit_2026-11-21.md)，定义格标记归类、句中成分与谓语依存关系的优先级判定逻辑、格用法初判规则，以及向 [L9 登记语法模式](grammar_patterns.md) 和 [L10 上下文消歧](matching_usage.md) 输出的数据契约。

## 1. 模块职责与输入依赖

L8 直接消费 L7 `PhraseArtifact` 输出的 `token_identities`、`bunsetsu`（`NormalizedBunsetsu`）、`quote_scopes`、`logical_sentences`、`clauses`（`SyntacticClause`）、带整体语法身份的闭合词组 `phrases`（`PhraseUnit`）以及基础格关系 `case_relations`（`BasicCaseRelation`）：

- **词性前置条件**：形容动词连用词尾 `に`/`で` 与格助词 `に`/`で` 的区分已由 L7.1 完成，L8 直接读取对应的 `GrammaticalIdentity` 子类。
- **论元范围绑定**：论元范围绑定 L7.4 闭合后的整体体言词组（`overall_identity.ud_pos` 为 `NOUN`/`PROPN`/`PRON`）或小句范围；即使词组无对应整词词典条目，仍作为整体名词性论元参与格关系。
- **与 L7.4 基础格关系的衔接**：L7.4 已落地复合助词角色覆写、引用「と」归并与引号范围约束（`repaired_by:quote_scope_check`）；L8 在此基础上补充同格重复检查、跨强接续边界候选降级、`configs/grammar/particles.json` 格义项映射以及中文解说生成。

```mermaid
flowchart TD
    L7[输入: L7 PhraseArtifact + GiNZA Relations + particles.json] --> L81
    L81[L8.1 格标记归类与角色映射<br/>消费 L7.1 ADP 子类 / 复合助词角色覆写 / 引用と归并] --> L82
    L82[L8.2 格成分挂接与优先级判定<br/>绑定 L7.4 整体词组 / 引号范围约束 / 同格重复检查 / 跨从句降级] --> L83
    L83[L8.3 格用法初判与解说映射<br/>按词性与句法条件缩窄 sense 候选 / 输出主选与候选列表] --> Out[输出 CaseArtifact 至 L9 / L10 / L11]
```

---

## 2. L8.1 格标记归类与角色映射

依据 L7.1 的 `ADP` 子类与 L7.2 的 `BunsetsuAttachments`，格标记分为四类（对应 `BasicCaseMarkerKind` / `CaseMarkerKind`）：

| 类别 | `CaseMarkerKind` | 识别依据 | 样例 |
| --- | --- | --- | --- |
| 单格助词 | `SimpleCase` | `ADP(case)` 且无后续 `fixed` 复合词 | `が`、`を`、`に`、`で`、`から`、`まで`、`へ`、`より`、`と` |
| 提示与焦点叠合 | `TopicFocus` | 单独 `ADP(topic_focus)`，或 `ADP(case) + ADP(topic_focus)` 叠合 | `は`、`も`、`には`、`とは`、`までには`、`なんかとは` |
| 复合助词 | `CompoundCase` | `ADP(compound_case_head) + fixed*` 或命中复合助词登记表 | `にとって`、`について`、`に対して`、`を通じて`、`にあたって`、`をもとに`、`をめぐって` |
| 无显式格助词 | `ZeroMarked` | 无 `ADP` 附属但充当时间、数量或状语成分（`NOUN(adverbial)` 或 `obl`/`advmod`） | `20日午後4時過ぎ`、`そのまま`、`今日` |

### 角色覆写与归并规则

1. **复合助词角色覆写**：当 `kind == CompoundCase`（如「を通じて」「をはじめ」「をめぐって」）时，即使首词为「を」且 GiNZA 原始边为 `obj`，映射为 `ArgumentRole::CompoundOblique`，并关联对应复合助词概念（手段／媒介、对象、范围等）。
2. **引用标记「と」归并**：当修饰对象为小句或引号范围、附属标记为「と」「とは」或口语「って」、且目标谓语属于言说／思考／认知词表（`言う`/`話す`/`考える`/`思う`/`発表する`/`気づく`/`限る` 等）时，统一归类为 `ArgumentRole::QuoteComplement`。

---

## 3. L8.2 格成分挂接与优先级判定

每个 `CaseArgument` 同时保存核心文节 ID（`argument_bunsetsu_id`）与 L7.4 闭合词组 ID（`argument_phrase_id`）。以 L7.4 基础挂接及 GiNZA 依存目标为初始输入，按顺序应用三项结构规则与优先级策略：

1. **引号与插入域范围约束（`QuoteScopeCheck`）**
   - 处于 `QuoteScope` 外部的成分不向该 `QuoteScope` 内部谓语建立论元挂接；当 L7.3 因引号内句号、括号内句号或成对破折号插入重整逻辑句后，外层悬空体言跳过插入域，向右检索外层逻辑句中的最近合法谓语，并在 `diagnostics` 中记录 `repaired_by:quote_scope_check`。
2. **同格重复检查（`DuplicateRoleCheck`）**
   - 非并列结构下，同一谓语不同时承接两个独立的 `Subject` 或两个独立的 `DirectObject`。
   - 若小句内纯格助词论元（如 `s05`「食べたのは」）与远端话题「は」（「女性は」）发生角色重叠，优先保留近端小句论元，将远端话题沿小句父链上移至外层谓语重新匹配。
   - 若位于同一小句且符合“主题「は」＋属性主语「が」＋状态／形容词谓语”结构（如「象は鼻が長い」），将前者归为 `Topic`、后者归为 `Subject`。
3. **跨强接续边界降级（`CrossClauseDowngrade`）**
   - 当成分位于前分句句首且其 GiNZA 依存目标跨越显式逆接、转折或因果接续边界（`が、`、`ものの、`、`わりに`、`ので、`）时（如 `c06`「昨日は…頭が重いが、…発表はうまくいった。」）：
     - 依据局部优先级（近端前分句谓语优先于远端目标，或保留更高权重候选）填入主选 `predicate_bunsetsu_id`；
     - 在 `target_candidates` 中同时保存前分句谓语与远端目标，并将 `status` 标为 `Candidate`，供 L10 上下文消歧按语义进一步调整。

---

## 4. L8.3 句中成分角色与格用法初判

### 4.1 句中成分角色（`ArgumentRole`）

| 角色枚举 | 中文名称 | 常见格标记 | 对应来源 |
| --- | --- | --- | --- |
| `Subject` | 主语 | `が`；无另主语时的 `は` | `nsubj` / `csubj` |
| `Topic` | 主题／对比 | `は`、`も` | 与句内 `が` 共存或带对比提示的 `は`/`も` |
| `DirectObject` | 直接宾语 | `を`（不含复合助词） | `obj` |
| `IndirectTarget` | 对象／着点 | `に`、`へ` | `obl` + `に`/`へ` |
| `Oblique` | 场所／手段／起点／终点／比较 | `で`、`から`、`まで`、`より`、`と`（共同） | `obl` + 对应格助词 |
| `QuoteComplement` | 引用／内容补语 | `と`、`とは`、`って` | 归并后的 `ccomp` / `advcl` |
| `CompoundOblique` | 复合助词成分 | `にとって`/`について`/`に対して`/`を通じて` 等 | `CompoundCase` 覆写结果 |

### 4.2 用法初判逻辑（对接 `configs/grammar/particles.json`）

L8 依据词性、ENE 实体标签与谓语条件缩窄单条格助词的合法 `sense_id` 集合，并始终按优先级给出默认 `resolved_sense_id`：

1. **单义确定（`status = Observed`）**：
   - 复合助词按登记概念直接映射；
   - `が`：搭配好恶、能力、感知类谓语或 L4 可能态（`passive_potential`）时映射至状态对象义项（`particle:ga:object`），常规动作谓语映射至主体义项（`particle:ga:subject`）；
   - `を`：搭配常规他动词时映射至动作对象义项（`particle:wo:object`），搭配移动类自动词小表（`歩く`/`渡る`/`出る`/`離れる` 等）时缩小至路径或起点义项；
   - `と`：命中 `QuoteComplement` 时映射至引用内容用法。
2. **多义缩窄与优先级输出（`status = Candidate`）**：
   - `で`（场所／手段／原因／范围）、`に`（着点／存在场所／时间／对象／被动施事／方式样态）等多义格助词，优先结合 L4 受身态、L7.1 ENE 实体标签与词法资格表缩窄合法集合（如 `Date`/`Time` + `に` 优先指向时间，`Province`/`City` + `で`/`に` 优先指向场所，受身谓语 + `Person` 优先指向施事）；
   - **待实现拓展（副词性「名詞＋に」方式／样态区分）**：针对 `後ろ手に（閉める）`、`一足飛びに（昇る）` 等在 UniDic 中标为 `名詞-普通名詞-一般` + `格助詞「に」`（`obl`）的方式修饰语，后续计划参考 [adverb.rs](../../crates/readux-nlp/src/adverb.rs) 与 [build_adverb_lexicon.py](../../scripts/build_adverb_lexicon.py) 的 `lemma_id` 审定架构拓展副词/样态资格词表，在 `configs/grammar/particles.json` 的 `particle:ni` 补齐 `manner`（方式／样态）义项，并结合 ENE 实体（如 `Animal_Part`）与谓语格框（已有 `を` 宾语且非着点/存在/授受动词）从 `IndirectTarget` 拆分为 `Oblique`（方式斜格）或 `manner` 义项；
   - 若仍存在多个合法义项，按优先级写入首个默认 `resolved_sense_id` 供下游即时消费，同时在 `candidate_sense_ids` 中保留全部缩窄后候选交 L10 处理。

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
    pub argument_phrase_id: Option<String>,   // 引用 L7.4 PhraseUnit
    pub argument_char_range: [usize; 2],
    pub marker: CaseMarker,
    pub role: ArgumentRole,
    pub predicate_bunsetsu_id: String,        // 始终保留按优先级选定的主选谓语
    pub target_candidates: Vec<PredicateTargetCandidate>,
    pub particle_entry_id: Option<String>,
    pub resolved_sense_id: Option<String>,    // 优先填充默认主选义项
    pub candidate_sense_ids: Vec<String>,
    pub status: AnalysisStatus,               // Observed | Candidate
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseArtifact {
    pub schema: String,
    pub arguments: Vec<CaseArgument>,
}
```

---

## 6. 解说生成规范与代表样例

### 6.1 句中成分解说模板

- **常规模板**：`「{argument_surface}」通过{marker_kind_zh}「{marker_surface}」充当谓语「{predicate_surface}」的{role_zh}（{sense_title}）。`
  - 示例（`c01`）：`「その経験」通过复合助词「を通じて」充当谓语「広がった」的复合助词成分（手段／媒介）。`
  - 示例（`s05`）：`「神戸市から訪れた会社員の女性」通过提示助词「は」充当谓语「話していた」的主题／主语。`
- **`status == Candidate`**：按 `resolved_sense_id` 与 `predicate_bunsetsu_id` 展示默认主选解说，同时在备选区域列出缩窄后的候选义项（如「で：场所／手段」）或候选依存谓语。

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

### 6.3 关键处理样例

- `c01`（`経験を通じて`）：归类为 `CompoundCase` 并覆写为 `CompoundOblique`；
- `s05`（`女性は`）：通过引号范围约束与同格重复检查关联至外层谓语 `話していた`；
- `c06`（`昨日は`）：跨越逆接边界，保留主选谓语与 `target_candidates` 并置为 `Candidate`；
- `s01`（`後ろめたさ`）：绑定 L7.4 闭合后的完整名词词组范围。
