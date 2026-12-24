# L7 · 词元身份、构词、文节、小句与词组

更新日期：2026-11-25。状态：已完成实施。本文说明语言分析 L7（L7.0–L7.4）的流水线架构、数据结构、判定规则与上下游联动。实测语料观测见 [GiNZA 观测记录](ginza_dependency_audit_2026-11-21.md)，历史问题映射见 [L7 问题与目标基线（已归档）](archive/l7_issues_and_goals.md)，交付接口与验证命令见 [L7 阶段交接（已归档）](archive/l7_handoff.md)。

## 1. 流水线定位与模块映射

L7 承接 L2（UniDic 形态素）、L3（`SourceAlignmentIndex`）与 L4（活用状态机），为全句构建统一的句法基础结构，输出 `PhraseArtifact`（协议 `readux.phrase-artifact.v1`）并挂载于 `UnifiedDocument.phrase`：

```mermaid
flowchart TD
    In[输入: UniDic Morphemes / L4 MorphologyChain / L7.0 SourceAlignmentIndex] --> L71
    L71[L7.1 词元基础语法身份与接辞构词<br/>多源优先级判定 / 接头辞、接尾辞与复合名词整体词类推导] --> L72
    L72[L7.2 规范化语法文节<br/>边界修正 / 主辞短语与附属成分分离] --> L73
    L73[L7.3 嵌套范围树与句法小句<br/>引号、括号与破折号范围树 / 逻辑句重整 / 多段小句] --> L74
    L74[L7.4 词组闭合、修饰并列与基础格关系<br/>七类词组 / 八类修饰 / 并列归组 / 基础格关系] --> Out[输出 PhraseArtifact 至 L9 / L10 / targets / L11]
```

| 子阶段 | 核心职责 | 实现文件 |
| --- | --- | --- |
| L7.0 | GiNZA 适配器补充字段（`BasicPhrase`、`sub_tokens` `tag`/`inf`/`norm`、`bunsetu_bi_label`、`reading_form`、`clause_head`）、窗口外层句界对齐与双向来源索引 `SourceAlignmentIndex` | [nlp_adapters.py](../../scripts/nlp_adapters.py)、[document_plan.rs](../../crates/readux-import/src/document_plan.rs)、[source_alignment.rs](../../crates/readux-nlp/src/source_alignment.rs)、[linguistic_context.rs](../../crates/readux-nlp/src/linguistic_context.rs) |
| L6.5 / L7.1 | 声明式词法掩码（`MorphemeShield`）、词元基础语法身份五步优先级判定、`fixed`/`cc` 复合功能聚合（消费 `.rkpack` `l7_lexicon` 结构词表）、接辞与复合名词整体词类推导（含 B/A 级子词保留） | [shield.rs](../../crates/readux-nlp/src/phrase/shield.rs)、[lexicon.rs](../../crates/readux-nlp/src/lexicon.rs)、[identity.rs](../../crates/readux-nlp/src/phrase/identity.rs)、[word_formation.rs](../../crates/readux-nlp/src/phrase/word_formation.rs)、[formation.rs](../../crates/readux-nlp/src/formation.rs) |
| L7.1（L4 协同） | `接尾辞-形状詞的` 类别映射、`InsertionExecutor` 提示助词范围收紧、独立话语接续词分离与口语「って」还原 | [morphology_machine/](../../crates/readux-nlp/src/morphology_machine/mod.rs) |
| L7.2 | 规范化语法文节构建（含闭引号回附、孤立开引号并入、闭引号后孤立助词/复合引述合并、谓语规则修正与主辞/附属分离）及 `bunsetsu.rs` 协议输出 | [phrase/bunsetsu.rs](../../crates/readux-nlp/src/phrase/bunsetsu.rs)、[bunsetsu.rs](../../crates/readux-nlp/src/bunsetsu.rs) |
| L7.3 | 嵌套范围树、逻辑句重整、跨引号非法依存边修正、仅含连体修饰的标题引号放行、外层系词域区分及 `clause.rs` 协议输出 | [phrase/clause.rs](../../crates/readux-nlp/src/phrase/clause.rs)、[clause.rs](../../crates/readux-nlp/src/clause.rs) |
| L7.4 | 八类修饰关系（含 `QuoteScope` 跨界修饰阻断）、七类词组闭合、口语倒装例外处理与基础格依存关系 | [phrase/structure/](../../crates/readux-nlp/src/phrase/structure/mod.rs) |
| 装配与联动 | 统一文档装配、完整单元缓存、查询目标构建与前端活用卡片过滤 | [phrase/mod.rs](../../crates/readux-nlp/src/phrase/mod.rs)、[unify.rs](../../crates/readux-construction/src/unify.rs)、[targets/](../../crates/readux-dictionary/src/dictionary/targets/mod.rs)、[lookupPresentation.ts](../../src/reader/lookupPresentation.ts) |

---

## 2. L7.1 词元基础语法身份与接辞构词

### 2.1 词类空间与功能子类

词元本句身份 `GrammaticalIdentity` 以 Universal Dependencies（`UdPos`）为主类，在日语分析所需区分点上叠加有限子类（`subkind`），同时保留原始 UniDic POS、GiNZA `pos_`/`tag_` 与 ENE 实体标签：

| `UdPos` | `subkind` | 涵盖对象与判定条件 |
| --- | --- | --- |
| `NOUN` | `common` / `formal` / `adverbial` | 普通名词（含未接「する」作体言的サ变/形状词可能名词）；前接 `acl` 且位于形式名词表的词元（`こと`/`もの`/`ため`/`以上`/`結果`/`矢先`/`わけ` 等）；时间或程度副词性名词（`昨日`/`最初`） |
| `PROPN` | — | 专有名词（综合 UniDic 固有名词、GiNZA `PROPN` 及 ENE 实体） |
| `PRON` | — | 代名词 |
| `NUM` | — | 数词（须 UniDic 与 GiNZA 同时为数词，否则回退 `NOUN`） |
| `VERB` | `main` / `sahen` / `auxiliary_verb` | 独立动词；接「する」的サ变动词；由 L4 确认为 `Functional` 的补助动词 |
| `ADJ` | `i_adjective` / `na_adjective` / `adnominal` | イ形容词；形容动词（含句中作形容动词使用的形状词可能名词）；连体修饰词（`大きな`/`小さな`） |
| `ADV` | `general` | 副词（关联 L2 `adverb_capabilities` 静态资格） |
| `DET` | — | 指示限定连体词（`この`/`その`/`どんな`/`そんな`） |
| `ADP` | `case` / `topic_focus` / `parallel` / `appositive_tte` / `compound_case_head` | 格助词（`が`/`を`/`に`/`で`/`から`/`まで`/`へ`/`より`/`と`/`の`）；系助词与副助词（`は`/`も`/`しか`/`だけ`/`ほど`）；体言并列助词（`と`/`や`/`か`）；口语同位/引用「って」；复合助词首词（`にとって`/`について`/`を通じて` 等） |
| `SCONJ` | `connective` / `nominalizer` / `compound_connective_head` | 接续助词（`て`/`が`/`ば`/`から`/`ので`/`のに`/`ながら`/`つつ`）；准体助词（前接连体形谓语的 `の`）；复合接续首词（`にかかわらず`/`ものの`/`わりに`/`上で`/`にせよ`/`どころか`） |
| `CCONJ` | `coordinating` / `discourse` | 句内并列连词（`および`/`または`/`あるいは`/`かつ`/`しかも`）与话语接续词（`しかし`/`だから`/`それでも`/`しかしながら`/`したがって`/`もっとも`） |
| `AUX` | `tense_modal` / `copula` / `na_inflection` / `compound_ending_head` | 助动词（`た`/`ない`/`れる`/`ます`）；判断系词（`だ`/`です`/`である`）；形容动词／断定连用词尾（`な`/`に`/`で`）；句末固定表达首词（如「にほかならない」的 `に`） |
| `PART` | `final` / `suffix_nominalizer` / `suffix_other` | 终助词（`よ`/`ね`/`か`）；名词化接尾辞（`さ`）；其他功能性接尾辞（`かね` 等） |
| `PUNCT` / `INTJ` / `SYM` | 标点细分 / `filler` / — | 句读点、引号、括号、感叹词（区分 `感動詞-フィラー` 填充词子类）与符号 |

在 GiNZA 中具 `dep == "fixed"` 或命中复合功能补充表的非首词成员，附加 `fixed_group: Option<FixedGroupRef>`（记录首词索引与群组类别），下游不再将其按独立动词或独立名词处理（如「について」的 `つい`、「にほかならない」的 `なら`、「しかしながら」的 `ながら`）。

### 2.2 多源信号优先级判定流程

L7.1 按以下优先级顺序整合 UniDic、L4 状态机与 GiNZA（`pos_`、`tag_`、依存关系与 ENE 实体）：

1. **符号与空白规则**：UniDic 词性属于 `補助記号`、`空白`，或表面串为省略号、破折号、全角空格及标点符号时，优先归类为 `PUNCT` 或 `SYM`，覆盖 GiNZA 偶发的 `AUX`/`NOUN` 标注。
2. **L4 已确认活用规则**：L4 归入形容动词／判断连用词尾的 `な`/`に`/`で` 设为 `AUX(na_inflection)`；已确认的サ变动词、补助动词、名词化 `さ`/`の` 及具备 L4 动词活用形的动词（如「移り変わる」）优先采用对应类别；常规名词/代词后的 `は`/`も` 归类为 `ADP(topic_focus)`，句首无宿主话语接续词不进入孤立功能活用链。
3. **复合功能群组与接续词聚合**：`collect_fixed_groups` 优先于句末组合识别句首话语接续词（如 `だから`、`だけど`、`だが`、`なのに`、`なので`）；具 `fixed` 边或命中补充表的成员关联 `fixed_group` 并归入对应首词身份。
4. **双层 `pos_`/`tag_`、ENE 实体与同形助词交叉判定**：
   - 当 GiNZA `pos_` 与同 token `tag_` 不一致（如 `対戦中`/`線状降水帯`/`参加者数` `pos_` 为 `ADJ`/`VERB` 而 `tag_` 与 UniDic 指向 `名詞-普通名詞`），以 `tag_` 与 UniDic 为准；
   - 结合 ENE 实体标签辅助确认 `PROPN`（人名、地名、组织等）与 `NOUN(adverbial)`（时间实体）；
   - 依据前接词性与局部依存区分同形「と」「に」「の」及口语「って」（前接/修饰体言为 `appositive_tte`，闭引号后引用为 `case`，接续谓语为 `connective`）；`NUM` 仅在 UniDic 与 GiNZA 均指向数词时采用，否则回退 `NOUN`。
5. **歧义候选保留**：上述规则仍存在多义或边界分歧时，按优先级写入主选身份，同时在 `candidate_identities` 中记录备选身份并将 `status` 置为 `Candidate`，保证下游始终具备可用默认结果。

### 2.3 接辞与复合名词构词推导（`WordFormationUnit`）

`word_formation.rs` 消费 L7.0 的 `BasicPhrase`、`bunsetu_position`（`CONT`/`SEM_HEAD`）、A/B 级 `sub_tokens`、`compound` 边与 `Entity`，独立于本地词典是否收录整词，生成词级构词对象与整体词类，并保留 `sub_token_levels` 供内部查词：

- **接头辞构词（`PrefixedWord`）**：`接頭辞`（`お`/`ご`/`不`/`無`/`非`/`未`/`再`/`超`/`最` 等）与右侧主干实词组合，整体身份继承右侧主干实词（如 `お墨付き`/`お手紙`/`ご連絡` → `NOUN`），不输出 `接頭辞`。
- **接尾辞派生构词（`SuffixedWord`）**：实词与右侧 `接尾辞`（含长单位 A 级子词及 `Person + Title_Other` 组合）按接尾辞功能细类推导整体词类：`名詞的` → `NOUN` / `NOUN(adverbial)`，`形状詞的` → `ADJ(na_adjective)`，`動詞的` → `VERB`，`形容詞的` → `ADJ(i_adjective)`，不输出 `接尾辞`（如 `対戦中` → `NOUN(adverbial)`、`可能性` → `NOUN`、`基本的` → `ADJ(na_adjective)`、`田中さん` → `NOUN`）。
- **复合名词链（`CompoundNominal`）**：连续体言或派生名词沿 `BasicPhrase`、`compound` 或实体边界组合，继承末位主辞 `NOUN`/`PROPN`（如 `参加者数`、`線状降水帯`、`自動翻訳システム`），同时保留 B/A 级内部构成。

---

## 3. L7.2 规范化语法文节（`NormalizedBunsetsu`）

L7.2 将语法文节与前端正文胶囊展示范围分离，基于 GiNZA 初始文节与 `BasicPhrase` 执行三项边界调整，并显式拆分**主辞短语（`head_morpheme_indices` / `head_identity`）**与**附属成分（`BunsetsuAttachments`）**：

1. **句中标点切分**：文节内部出现非配对句中标点（`Period`/`Comma`）且右侧存在非标点词元时，在标点后拆分为两个文节，并移除右侧词元回指左侧的跨标点依存边（如修正「ふけっていようと、また」）。
2. **含动词 `compound` 拆分**：当文节内存在以动词为端点的 `compound` 边且导致主辞落入形式名词（如「投げ出すわけにはいかないが、」中 `投げ出す --[compound]--> わけ`）时，沿 L4 谓语边界拆分为「投げ出す」与「わけにはいかないが、」；属于 L4 活用链或已登记句末结构（如「上げることができた」）时保留单一文节。
3. **跨文节复合助词合并**：前文节末尾助词与后文节首部成分共同命中复合助词或复合接续表（如「移り変わるに | つれて、」）时合并为连续附属成分。
4. **独立补助型谓语识别与纯标点目标过滤**：独立成文节主辞（非固定复合助词/接续片段）的补助型动词（如「なってる」「なる」）保留谓语身份，并禁止非标点文节将 `dep_target_bunsetsu_id` 指向纯标点或空白符号文节。

在无 GiNZA 来源（基础 `Analyze`）时，按本地词法边界与 `MorphologyChain` 构建等价的 `NormalizedBunsetsu`。

---

## 4. L7.3 嵌套范围树、逻辑句重整与句法小句

L7.3 将句法小句分析与表面标点断句分离，不直接沿用易受标点截断的 GiNZA 原始 `clauses` 与 `doc.sents`，而是按四步构建 `SyntacticClause`：

1. **嵌套范围树（`QuoteScope`）**：按成对引号（`「」`/`『』`）、括号（`（）`）及成对破折号插入段（`――…――`）构建嵌套树结构。
2. **逻辑句重整与独立对话断句（`LogicalSentence`）**：对连续闭合与开启的相邻对话引号（`」「`）断开跨界依存；对引号外无外层实词的独立对话引号，按内部终结标点（`。`/`！`/`？`）进一步切分为独立话语逻辑句（`split_dialogue_utterance`）；当外层长句因引号内句号、括号内句号或破折号插入段被切碎时，在逻辑句层重新关联外层前后片段，恢复外层主语到外层谓语的检索通道。同时清理跨逻辑句残留依存，将因省略号/停顿退化为 `dep` 的带接续助词谓语恢复为 `advcl`（`repaired_broken_connective_predicate`），并将句末悬垂谓语升格为 `ROOT`（`promote_trailing_predicate_root`）。
3. **谓语中心小句选取**：仅以包含谓语身份（`VERB`、`ADJ` 或带 `AUX(copula)` 的名词谓语）的规范化文节作为小句中心，避免纯逗号体言短语生成无谓语小句；右侧无谓语时仅回退至同范围层级内左侧非 `acl` 谓语，避免体言止句主体被左侧连体修饰小句吸收。
4. **小句分类与多段区间**：按 `Main`（含句根）、`Adnominal`（连体修饰 `acl`）、`ComplementQuote`（引用/补语）、`SubjectClause`（主语小句 `csubj`）与 `Adverbial`（状语/接续 `advcl` 或带 `SCONJ`）划分 `ClauseKind`，使用 `text_ranges: Vec<[usize; 2]>` 原生保留嵌套从句造成的非连续小句区间。

---

## 5. L7.4 词组闭合、修饰并列与基础格关系

### 5.1 词组整体身份推导（`PhraseUnit`）

当多词组合在词典中无整体词条时，L7.4 自底向上闭合词组并推导 `overall_identity`：

| `PhraseKind` | 构成模式 | 推导整体身份 | 样例 |
| --- | --- | --- | --- |
| `CompoundNominal` | 复合名词链 | 末位主辞 `NOUN`/`PROPN`（时间后缀为 `NOUN(adverbial)`） | `自動翻訳システム` → `NOUN` |
| `NominalPhrase` | 修饰语＋体言主辞（`det`/`amod`/`nmod`/`acl`） | 继承中心体言 `NOUN`/`PROPN`/`PRON` | `貴重な時間` → `NOUN` |
| `NominalizedPhrase` | 谓语／小句＋名词化（`の`/`こと`/`さ`） | 转换为 `NOUN(formal)` | `メモを取ったりするの` → `NOUN` |
| `CoordinationPhrase` | 体言并列（`と`/`や`/`および`/`または` 等） | 继承并列成员共同主类 `NOUN` | `伊豆諸島と静岡県` → `NOUN` |
| `AdverbialPhrase` | 拟态语／副词＋`と`，或连用修饰体 | 推导为 `ADV` | `きょろきょろと`、`明確に` → `ADV` |
| `PredicatePhrase` | 谓语＋补助／句末固定表达 | 继承核心谓语 `VERB`/`ADJ` | `延期せざるを得なくなった` → `VERB` |
| `ClausalModifier` | 状语／接续小句（含 `SCONJ` 复合尾） | 归类为从句修饰成分 | `十分に検討した上で` |

### 5.2 八类修饰关系、并列与例外条件

- **八类 `ModificationMethod`**：连体修饰包括 `NoAttributive`（`の`）、`AdnominalClause`（用言连体形 `acl`）、`CopulaAttributive`（`な`/`である`）、`AppositiveToiu`（「という」「といった」及修饰体言的口语「って」）与 `Determiner`（`det`/`amod`）；连用修饰包括 `AdverbialDirect`（`advmod` / `AdverbialPhrase`）、`AdjectivalContinuative`（形容词く形或形容动词に形 `advcl`）与 `ClausalAdverbial`（状语小句 `advcl`）。每条 `ModificationRelation` 除记录中心修饰文节区间 `modifier_range` 外，另提供沿同逻辑句文节依存子树展开的前项完整句法成分区间 `modifier_constituent_ranges`（体言节点仅吸收连体/构词/并列且不跨句末标点或省略号断隔，非连续成分保留分段）。
- **名词词组闭合边界约束**：`collect_nominal_closure` 闭合 `NominalPhrase`、`NominalizedPhrase` 与 `CoordinationPhrase` 时，限定吸收成员位于中心体言左侧，过滤感叹词（`INTJ`）及 `discourse`/`dep`/`punct`/`dislocated` 成分，并阻断跨越句末标点与省略号的误闭合。
- **口语倒装与呼语例外条件**：当 `acl`/`advcl` 的源谓语带有终助词、命令形或独立请求て形且后紧接顿号与体言（如「いいねえ、凍らせる系」「待って、ハナタレさんっ」）时，不闭合为 `NominalPhrase`，保留前项为独立谓语并将右侧体言标记为 `Candidate` 倒装/呼语候选。
- **基础格关系（`BasicCaseRelation`）与裸体言支持**：绑定 L7.4 闭合的论元词组范围，完成复合助词 `obj` → `CompoundOblique` 角色覆写、引用「と」/「とは」/「って」→ `QuoteComplement` 归并并将紧接或内嵌于 `Quote`/`BookQuote` 的引用论元范围扩展为完整引号域（`qs.char_range`），同时将口语无助词裸体言纳入 `ZeroMarked` 格关系（确定性采信 `nsubj`/`obj`/`dislocated` 及时间/量词斜格，对其余裸体言结合谓语格框空槽、词性与实体标签推导主语/宾语/主题/斜格候选并置为 `Candidate`），依据 `QuoteScope` 约束防止跨引号误挂接（在 `evidence` 中记录 `repaired_by:quote_scope_check`），并在文节阶段将前置闭引号（`」`/`』`/`）`）回附至前文节、将孤立开引号并入后文节，小句阶段隔离含谓语引号域与独立引号句。
- **独立语与兜底展示分离（前端协同）**：前端统一关系层将非格/非修饰的 `INTJ` 感叹词与填充词（`filler`）、脱离体言的填充化连体词（`あの、`/`その、`）、括号/破折号内独立插入语及无谓语独立呼语归入独立标注（仅绘制上方标签胶囊与指向自身的向下插入箭头，不向其他语素连线）；剩余未覆盖且非跨句的合法依存关系统一以「未知关联」展示。

---

## 6. 核心数据结构与下游联动

`UnifiedDocument.phrase`（[phrase/mod.rs](../../crates/readux-nlp/src/phrase/mod.rs)，前端对应 [nlp.ts](../../src/types/nlp.ts)）包含 `token_identities`、`word_formations`、`quote_scopes`、`logical_sentences`、`bunsetsu`、`clauses`、`phrases`、`modifications` 与 `case_relations`，状态枚举 `AnalysisStatus` 为 `Observed | Candidate | Pending`（默认输出主选结果，局部多义时保留候选并置为 `Candidate`）。

- **词汇查词与胶囊范围分离**（[targets/](../../crates/readux-dictionary/src/dictionary/targets/mod.rs)）：词典收录状态不再决定构词整体词类；连续候选枚举受语法文节与构词边界约束，移除无边界「と」通用拼接；未收录整词的构词保留整体范围与推导词类，同时提供 B/A 级子词与单语素查词；独立话语接续词、口语 `appositive_tte` 与无词汇父链的孤立功能链保留为可交互外层目标。
- **前端投影联动**（[lookupPresentation.ts](../../src/reader/lookupPresentation.ts)）：优先读取 `document.phrase` 中 `word_formations` 与 `token_identities` 的整体词类过滤非活用构词的活用卡片，同时维持正文胶囊范围与语法文节的独立性。
