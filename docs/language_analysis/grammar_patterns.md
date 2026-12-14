# L9 · 登记语法模式的识别与提取（设计草案 v0.3）

更新日期：2026-11-23。状态：设计草案（已由 [L9 统一句级语法解释架构（v2.0）](l9_unified_grammar_design_and_plan.md) 承接落地）。本文承接已实施的 [L7 词元身份、构词、文节、小句与词组](phrases.md) 与 [L8 历史草案](archive/case_dependencies_l8_draft.md)，定义面向 L4 活用状态机未覆盖语法的多维条件匹配流水线，说明如何消费 UniDic、L4、L7、GiNZA 依存与格关系，并与 `crates/readux-core/resources/grammar/` 解说资源对接。

## 1. 模块职责与对 `rules.rs` 的演进

现有 [rules.rs](../../crates/readux-nlp/src/rules.rs) 基于 UniDic 词元序列执行线性 `Atom` 匹配，并仅通过文节间距 `gap_bunsetsu` 约束非连续跨度。L9 在保留 `Atom`、`captures`、`hit_ranges` 等抽象的基础上引入三项能力扩展：

1. **消费词法、活用与句法多层特征**：读取 GiNZA `fixed`/`case`/`mark`/`cc` 标签、L4 活用状态机最终状态、L7 词元身份与闭合词组整体词类、以及 L8 格关系（如区分「耳を傾ける」中的格搭配与自由组合）。
2. **结构边界约束替代纯文节距离**：使用 L7 `QuoteScope`（引号/括号范围树）与 `SyntacticClause`（小句父子关系）限制非连续呼应规则的配对范围，避免跨分句或跨引号错配。
3. **优先级排序与默认结果输出**：当同区间命中多条规则或模式存在多义时，按结构与跨度优先级输出默认主选结果，同时保留备选信息交 [L10](matching_usage.md) 进一步消歧。

```mermaid
flowchart TD
    In[输入: UniDic / L4 Morphology / L7.0 SourceAlignmentIndex / L7 PhraseArtifact / L8 CaseArtifact] --> Index[倒排索引构建<br/>按 fixed 群组 / 格标记 / 接续词 / 词元索引]
    Rules[登记规则目录<br/>configs + resources/grammar/source/] --> Index
    Index --> Match[多维条件匹配<br/>词法 / 活用状态 / 依存标签 / 小句与引号范围 / 格关系]
    Match --> Resolve[优先级排序与重叠处理<br/>结构约束优先 / 最长覆盖 / priority]
    Resolve --> Out[输出 PatternArtifact<br/>Observed 直接关联解说; Candidate 提供主选并保留备选至 L10]
```

---

## 2. 四类登记模式与结构化匹配策略

| 模式类别 | `PatternKind` | 典型目标对象 | 核心匹配条件 |
| --- | --- | --- | --- |
| **P1 连续多词功能构式** | `CompoundFunctional` | 复合助词（`にとって`/`について`/`を通じて`/`をもとに`/`を問わず`）；复合接续（`にかかわらず`/`ものの`/`わりに`/`上で`/`どころか`/`うえに`）；句末固定表达（`にほかならない`/`わけにはいかない`/`とは限らない`/`かねない`） | 优先匹配 L7.1 的 `fixed_group` 聚合结构；对未生成 `fixed` 的同类形式（如 `をもとに`/`を問わず`/`せいで`），采用“词元序列＋相邻依存（`obj`/`acl`/`advcl`）＋排除条件”补充路径 |
| **P2 非连续呼应构式** | `Correlative` | `必ずしも〜とは限らない`、`だけでなく〜も`、`にせよ〜にせよ`、`まるで〜ようだ`、`たとえ〜ても`、`決して〜ない` | 要求首项与尾项处于同一 `QuoteScope` 内，且满足指定 `SyntacticClause` 层级关系（同小句或父子小句链） |
| **P3 逻辑接续与话语连接** | `DiscourseConnective` | `しかしながら`、`したがって`、`もっとも`、`しかし`、`そして`、`ところが`、`なぜなら`、`そのうえ`、`かつ`、`しかも` | 优先匹配 L7.1 的 `CCONJ(discourse)`；对未入 `CCONJ` 的表达（如 `なぜなら`/`そのうえ`）结合句首／分句首位置及 `advmod`/`obl` 条件匹配 |
| **P4 固定惯用句与格搭配** | `IdiomaticCollocation` | `耳を傾ける`、`手を引く`、`口を開く`、`気を遣う`、`目もくれず`、`有無を言わさず` | 结合 L8 `CaseArgument` 验证固定体言与中心谓语之间存在指定格关系（如 `耳 --[DirectObject]--> 傾ける`），允许中间插入修饰成分 |

---

## 3. 规则数据结构草案（`PatternRule`）

规则配置采用 JSON 声明，在编译期由 `build_grammar_catalog.py` 检查字段完整性与概念引用：

```json
{
  "rule_id": "pattern.correlative.kanarazushimo_towa_kagiranai",
  "concept_id": "grammar.correlative.kanarazushimo_towa_kagiranai",
  "kind": "correlative",
  "priority": 120,
  "slots": [
    {
      "name": "head_adv",
      "lemmas": ["必ずしも", "必ず"],
      "optional_trailing_surfaces": ["しも"],
      "ginza_dep": ["advmod"],
      "display": true
    },
    {
      "name": "tail_pred",
      "sequence": [
        { "surfaces": ["と"], "ginza_dep": ["case"] },
        { "surfaces": ["は"], "ginza_dep": ["case"] },
        { "lemmas": ["限る"], "l4_has_operator": ["negative"] }
      ],
      "display": true
    }
  ],
  "structural_constraints": [
    { "type": "same_quote_scope", "slots": ["head_adv", "tail_pred"] },
    { "type": "clause_ancestor_or_same", "from": "head_adv", "to": "tail_pred", "max_clause_hops": 1 }
  ],
  "sense_resolution": {
    "mode": "unique",
    "default_sense_id": "grammar.correlative.kanarazushimo_towa_kagiranai.partial_negation"
  }
}
```

### 支持的条件原语

| 原语类别 | 字段示例 | 数据来源 |
| --- | --- | --- |
| 词法条件 | `surfaces`、`lemmas`、`pos_major`、`pos_sub1` | L2 UniDic 规范字段 |
| L4 活用条件 | `l4_category`、`l4_form`、`l4_has_operator` | L4 `MorphologyChain` 状态与已命中 operator |
| L7 身份条件 | `token_ud_pos`、`token_subkind`、`phrase_overall_ud_pos`、`phrase_kind` | L7.1 词元身份与 L7.4 词组整体身份 |
| GiNZA 依存条件 | `ginza_dep`、`ginza_fixed_group` | L7.0 `SourceAlignmentIndex` 中的依存与 `fixed` 群组 |
| L7 结构条件 | `same_bunsetsu`、`same_quote_scope`、`clause_ancestor_or_same` | L7.2 规范化文节、L7.3 `QuoteScope` 与 `SyntacticClause` |
| L8 格关系条件 | `case_role`、`argument_to_predicate`、`marker_kind` | L8 `CaseArtifact`（用于 P4 惯用句与含格限制句型，如「〜にすぎない」要求前项为 `に` 标记体言而非动词「通りすぎない」） |
| 排除条件 | `exclude_if_l4_operator`、`exclude_fixed_anchor` | 显式边界条件，避免与 L4 已覆盖项或自由搭配重叠 |

---

## 4. Rust 输出结构草案（拟置于 `crates/readux-nlp/src/pattern.rs`）

```rust
pub const SCHEMA: &str = "readux.pattern-artifact.v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternCapture {
    pub slot_name: String,
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub bunsetsu_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternOccurrence {
    pub id: String,
    pub rule_id: String,
    pub kind: PatternKind,                   // CompoundFunctional | Correlative | DiscourseConnective | IdiomaticCollocation
    pub concept_id: String,
    pub resolved_sense_id: Option<String>,   // 单义直接填充；多义时按优先级填入默认主选义项
    pub candidate_sense_ids: Vec<String>,    // 多义时保留全部合法候选项供 L10 消歧
    pub hit_ranges: Vec<[usize; 2]>,         // 支持非连续多段高亮（如 必ずしも ... とは限らない）
    pub context_range: [usize; 2],           // 所属小句或呼应整体范围
    pub captures: Vec<PatternCapture>,
    pub evidence: Vec<String>,
    pub status: AnalysisStatus,              // Observed | Candidate
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternArtifact {
    pub schema: String,
    pub occurrences: Vec<PatternOccurrence>,
}
```

---

## 5. 与 L4 活用状态机的范围划分及优先级规则

1. **模式覆盖范围划分**：已由 L4 活用状态机完整建模并输出 `MorphologyOccurrence` 的构式（如 `ている`、`てしまう`、`なければならない`、`かもしれない`、`はずだ`、`ようだ`）归属 L4，L9 不重复登记，防止界面重复高亮。
2. **末尾活用协同**：当 L9 模式内部包含由 L4 处理的末尾活用时（如 `c08`「投げ出すわけにはいかない」中的「ない」、`c09`「必要にほかならない」中的否定形式、`s09`「上げることができた」中的「た」），L9 消费 L4 的最终活用状态，展示层保留“整体语法模式＋末尾活用变化”的层级对应。
3. **重叠命中优先级顺序**：同一字符区间命中多条 L9 规则时，按以下顺序选择主选模式：① 满足 L7/L8 结构约束的规则优先于纯表层序列规则；② 覆盖范围更长的规则优先（如 `必ずしも〜とは限らない` 优先于单独 `とは限らない`）；③ 规则声明的 `priority` 数值高者优先。若同一规则存在多个语义义项，则按 `sense_resolution` 优先级写入默认 `resolved_sense_id`，同时保留 `candidate_sense_ids` 并标记为 `Candidate` 交由 L10 进一步筛选。

---

## 6. 解说源样例（兼容 `resources/grammar/source/`）

以下样例遵循 [L6 词条与解说资源](entries.md) 的 `GrammarExplanationDocument` 与 [显示规范](morphology_display_conventions.md) 术语约定：

```json
[
  {
    "explanation_id": "explanation.grammar.connective.monono",
    "concept_id": "grammar.connective.monono",
    "sense_id": "grammar.connective.monono.concessive",
    "language": "zh-CN",
    "title": "逆接／让步（ものの）",
    "compact_summary": "承认前项事实成立，但后项引出与预期不符的结果或转折情况。",
    "function_summary": "复合接续表达，连接前项已成立事实与后项转折内容，常用于书面语。",
    "connection": "动词／イ形容词连体形＋ものの；ナ形容词な＋ものの",
    "formation": "形式名词「もの」＋助词「の」固定化（GiNZA 标注为 mark＋fixed）",
    "usage_notes": [
      "后项多为客观事实、现状或消极结果，一般不接命令、劝诱或意志表达。"
    ],
    "examples": [
      { "ja": "中止に追い込まれたものの、チームは諦めなかった。", "zh": "虽然被迫中止，但团队没有放弃。" }
    ]
  },
  {
    "explanation_id": "explanation.grammar.ending.ni_hoka_naranai",
    "concept_id": "grammar.ending.ni_hoka_naranai",
    "sense_id": "grammar.ending.ni_hoka_naranai.emphasis",
    "language": "zh-CN",
    "title": "强调断定（にほかならない）",
    "compact_summary": "强调事物的原因、本质或结论别无其他，正是前项所述内容。",
    "function_summary": "句末固定断定表达，对前置体言或判断对象作排他性强调。",
    "connection": "名词＋にほかならない；小句＋からにほかならない",
    "formation": "に＋ほか＋なら＋ない 固定化（GiNZA 标注为 aux＋fixed）",
    "usage_notes": [
      "多用于论说、评价等书面语境，表示“无非是……”“正是……”。"
    ],
    "examples": [
      { "ja": "早急な対策が必要にほかならない。", "zh": "正需要尽快采取对策。" }
    ]
  },
  {
    "explanation_id": "explanation.grammar.discourse.shikashinagara",
    "concept_id": "grammar.discourse.shikashinagara",
    "sense_id": "grammar.discourse.shikashinagara.adversative",
    "language": "zh-CN",
    "title": "逆接接续（しかしながら）",
    "compact_summary": "用于句首或分句首，承接前文并引出相反或限制性的后文内容。",
    "function_summary": "书面逆接接续词，在话语层面建立前后句的转折关系。",
    "connection": "前句。＋しかしながら、＋后句",
    "formation": "接续词「しかし」＋「ながら」固定化（GiNZA 标注为 cc＋fixed）",
    "usage_notes": [
      "语气较「しかし」「だが」更为郑重，常见于报道、论文与正式陈述。"
    ],
    "examples": [
      { "ja": "実験は失敗に終わった。しかしながら、貴重なデータが得られた。", "zh": "实验以失败告终。然而，从中获得了宝贵数据。" }
    ]
  },
  {
    "explanation_id": "explanation.grammar.correlative.kanarazushimo_towa_kagiranai",
    "concept_id": "grammar.correlative.kanarazushimo_towa_kagiranai",
    "sense_id": "grammar.correlative.kanarazushimo_towa_kagiranai.partial_negation",
    "language": "zh-CN",
    "title": "部分否定（必ずしも〜とは限らない）",
    "compact_summary": "否定绝对性判断，表示存在例外，并非所有情况都如此。",
    "function_summary": "非连续呼应构式，副词「必ずしも」与句末「とは限らない」配合表达部分否定。",
    "connection": "必ずしも＋小句普通形＋とは限らない",
    "formation": "副词「必ずしも」＋引用助词「とは」＋动词「限る」否定形",
    "usage_notes": [
      "「必ずしも」通常须与否定句末呼应，单独使用肯定句末不成立。"
    ],
    "examples": [
      { "ja": "高価な道具を使えば、必ずしも良い結果が出るとは限らない。", "zh": "使用昂贵的工具，未必就能得到好结果。" }
    ]
  }
]
```

## 7. 实施分期规划

1. **第一阶段（基础规则接入）**：实施 P1 复合助词、复合接续与句末固定表达，以及 P3 逻辑接续词，直接消费 L7 `fixed_group` 与 `CCONJ(discourse)` 结构特征。
2. **第二阶段（呼应与格搭配）**：实施 P2 非连续呼应构式与 P4 惯用句搭配（迁移并重构现有 `expression_patterns.json` 中 27 条规则，接入 L8 格关系约束）。
3. **第三阶段（多义模式联动）**：接入同形多义句型（如「〜ように」目的／比况／内容、「〜ところに」时间／场景／逆接、「〜だけに」因果／相应评价），由 L9 完成结构筛选并按优先级填入默认义项，剩余候选交由 L10 上下文消歧更新。
