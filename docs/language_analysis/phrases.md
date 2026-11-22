# L7 · 来源对齐重建、基础语法身份、文节、小句与词组（设计草案 v0.4）

> 状态：设计草案（2026-11-22 修订，结合 GiNZA 消费复盘与架构边界确认）。本文依据已有 L2–L4 实现、实测审计记录（见 [GiNZA 依存审计记录](ginza_dependency_audit_2026-11-21.md)）及现状问题基线（见 [L7 问题清单、GiNZA 消费复盘与处理目标](l7_issues_and_goals.md)），明确 L7 的子阶段划分：先补全 GiNZA 适配器采集并替代重建面向分析消费的来源对齐层（L7.0），再顺序执行词元级基础语法身份确定与接辞构词推导（L7.1）、语法文节从零构建（L7.2，重构替代旧 `bunsetsu.rs`）、句法小句从零构建（L7.3，重构替代旧 `clause.rs`）、以及词组范围与整体身份推导（L7.4，含修饰与并列），为 [L8 格关系](case_dependencies.md) 与 [L9 登记语法模式](grammar_patterns.md) 提供一致的结构输入。

## 1. 范围调整与子阶段划分

在现有实现中，存在三项必须先予明确的前提事实：

1. **旧 GiNZA 来源对齐层未发挥应有作用，需替代和重建**：现有 `alignment.rs`、`alignment_group.rs` 与 `structure_graph.rs` 仅在装配时产出几何交集对象，主分析链路中无实际下游消费者；各模块各自零散扫描 `external_sources` 或完全忽略 GiNZA 信息。L7 前置需以新的统一来源对齐索引替代上述模块的分析位置。
2. **此前无语法意义的文节与小句实现，旧 `bunsetsu.rs`/`clause.rs` 需重构替代**：旧 `bunsetsu.rs`、`clause.rs` 与 `structure.rs` 当初服务于特定前端胶囊展示方式与表面字符断句，并不具备语法分析功能。L7 须将语法文节与正文胶囊显示范围分离，将句法小句分析与简单标点断句分离，在 L7.2–L7.3 从零构建语法文节与句法小句。
3. **词元身份、接辞构词与词组整体识别空缺**：L2 仅保存 UniDic 静态四级词性，L4 仅为参与活用组合的成分建立状态机实体类别；接头辞与接尾辞构词缺少整体词类推导流程，且当多词组合未命中词典整体词条时，系统缺少对该组合整体语法身份的判定。

此外，23 句样本（660 个 token、245 个文节、56 个小句）的实测统计表明：

1. **GiNZA 的 UD 词类与文节内功能边准确度高，但存在少量需与 UniDic/L4 仲裁的分歧**：Token UPOS 准确率为 98.5%–99.4%，文节内功能边（`case`/`mark`/`aux`/`fixed` 共 321 条）100.0% 位于文节内部，`fixed` 成团准确率 100.0%（54/54）。但在形容动词连用词尾（`s03`「大げさに」、`s05`「とろとろで」）、个别实词词性（`c15`「移り変わる」、`s03`「路次」）及同形助词／形式名词上，需要结合 UniDic 与 L4 状态联合确定本句身份。
2. **GiNZA 原始文节跨度受单条错误依存边影响**：GiNZA 原始文节准确率 98.4%（241/245），错误集中在句中标点后并入下句连词（`s03`「ふけっていようと、また」）、含动词 `compound` 合并至形式名词主辞（`c08`「投げ出すわけにはいかないが、」）及复合助词跨文节断开（`c15`「移り変わるに | つれて」）。
3. **GiNZA 原始小句跨度不满足句法分析要求**：GiNZA 原始小句准确率为 75.0%–78.6%（42–44/56），存在逗号切出的无谓语名词短语（5 处）、引号内按顿号切分导致引号断裂（`s05`）、错边导致的非连续切片（`c06`/`c14`）及 `syntax_artifact` 丢失多段小句（`s04`）四类问题。

据此，L7 划分为前置来源对齐重建与四个顺序执行的分析子阶段：

```mermaid
flowchart TD
    In[输入: UniDic Morphemes / L4 MorphologyChain / GiNZA SourceArtifact] --> L70
    L70[L7.0 来源对齐层重建<br/>替代旧 alignment 与 structure_graph / 建立双向形态素与依存索引 / 保留多段区间] --> L71
    L71[L7.1 基础语法身份确定与接辞构词<br/>以 UD 主类为基准 / UniDic 与 L4 仲裁 / 接头辞与接尾辞整体词类推导] --> L72
    L72[L7.2 语法文节构建（重构替代旧 bunsetsu.rs）<br/>边界修正规则 / 主辞与附属成分分离 / 与胶囊显示范围解耦] --> L73
    L73[L7.3 句法小句构建（重构替代旧 clause.rs）<br/>引号与插入域范围树 / 逻辑句重整 / 以谓语为中心 / 保留多段区间] --> L74
    L74[L7.4 词组范围、整体身份推导与修饰并列<br/>组合推导整体 UD 身份 / 修饰方法分类 / 并列结构归组] --> Out[输出 PhraseArtifact 至 L8 / L9]
```

---

## 2. L7.0 GiNZA 适配器补采与来源对齐层重建

L7.0 替代现有无分析消费者的 `alignment.rs`、`alignment_group.rs`、`structure_graph.rs` 及零散的 `linguistic_context` 扫描，直接消费完整 `SourceArtifact`（绕开会丢弃多段区间的 `SourceArtifact::syntax()` 扁平化路径）：

1. **`scripts/nlp_adapters.py` 补采字段**：
   - `token` 补充采集 `bunsetu_bi_label`（`B`/`I`）与 `reading_form`；
   - `sub_tokens`（Sudachi A/B 级 `DetailedToken`）补充采集 `tag`、`inf`（活用）与 `norm`，完整保留 C→B→A 三级构词构成；
   - 新增采集 `ginza.bunsetu_phrase_spans(doc)`（剥离末尾助词/助动词/标点后的文节自立语主辞短语范围、成员与主辞引用）以及 `clause_heads`；
   - 保持 `Entity`（ENE 细粒度实体标签）、`norm`、完整有向 `dependency` 与多段 `text_ranges` 原样输出。
2. **统一双向对齐索引（`SourceAlignmentIndex`）**：
   - 建立 `MorphemeToken` ↔ `GiNZA Token` 的 `1:1`/`1:n`/`n:1`/`n:m` 双向映射，直接挂载每个词元的 `pos_`、`tag_`、`norm_`、`lemma_`、`morph`、`bunsetu_position`（`ROOT`/`SEM_HEAD`/`CONT`/`SYN_HEAD`/`FUNC`/`NO_HEAD`）、`bunsetu_bi_label`、`bunsetu_phrase_span`、`sub_tokens`（A/B 级）、ENE `Entity` 标签、`fixed` 群组、`compound` 边及全部依存入出边；
   - 供 L7.1–L7.4、L8、L9 以及后续 L4 协同修订统一查询，消除各模块各自直接扫描 `external_sources` 的现状。

---

## 3. L7.1 基础语法身份确定与接辞构词推导（词元与词级）

本阶段基于 L7.0 统一对齐索引，为每个词法单元确定**本句基础语法身份（`GrammaticalIdentity`）**，并在词级完成接头辞、接尾辞与复合名词的整体词类推导，同时完整保留 UniDic 原始四级词性、GiNZA `pos_`/`tag_` 与 ENE 实体字段。

### 3.1 分类体系：以 UD 主类为基准，叠加日语功能子类

主类（`UdPos`）直接对齐 GiNZA 的 Universal Dependencies（UPOS）体系，仅在日语语法分析必需的分歧点上补充有限子类（`IdentitySubkind`）：

| UD 主类（`UdPos`） | 功能子类（`IdentitySubkind`） | 涵盖对象与判定说明 |
| --- | --- | --- |
| `NOUN` | `Common` / `Formal` / `Adverbial` | 普通名词（含未接「する」作体言使用的サ变/形状词可能名词）；形式名词（前接 `acl` 且位于形式名词表的 `こと`/`もの`/`ため`/`以上`/`結果`/`矢先`/`わけ` 等）；时间或程度副词性名词（`昨日`/`最初`） |
| `PROPN` | `None` | 专有名词（综合 UniDic 固有名词与 GiNZA `PROPN`） |
| `PRON` | `None` | 代名词 |
| `NUM` | `None` | 数词（须 UniDic 与 GiNZA 共同确认为数词，排除 `s03`「路次」） |
| `VERB` | `Main` / `Sahen` / `AuxiliaryVerb` | 独立动词；已确认接「する」的サ变动词；已由 L4 确认为 `Functional` 的补助动词 |
| `ADJ` | `IAdjective` / `NaAdjective` / `Adnominal` | イ形容词；形容动词（含句中作形容动词使用的形状词可能名词，如 `c09`「必要」）；连体修饰用形容词性词（`大きな`/`小さな`） |
| `ADV` | `General` | 副词（关联 L2 `adverb_capabilities` 静态资格标志） |
| `DET` | `None` | 指示限定连体词（`この`/`その`/`どんな`/`そんな`） |
| `ADP` | `Case` / `TopicFocus` / `Parallel` / `CompoundCaseHead` | 格助词（`が`/`を`/`に`/`で`/`から`/`まで`/`へ`/`より`/`と`/`の`）；系助词与副助词（`は`/`も`/`しか`/`だけ`/`ほど`）；体言并列助词（`と`/`や`/`か`）；复合助词首词（`にとって`/`について`/`を通じて` 等的首助词） |
| `SCONJ` | `Connective` / `Nominalizer` / `CompoundConnectiveHead` | 接续助词（`て`/`が`/`ば`/`から`/`ので`/`のに`/`ながら`/`つつ`）；准体助词（前接连体形谓语的 `の`）；复合接续首词（`にかかわらず`/`ものの`/`わりに`/`上で`/`にせよ`/`どころか`） |
| `CCONJ` | `Coordinating` / `Discourse` | 句内并列连词（`および`/`または`/`あるいは`/`かつ`/`しかも`）与句首／分句首逻辑接续词（`しかし`/`しかしながら`/`したがって`/`もっとも`/`なぜなら`/`そのうえ`） |
| `AUX` | `TenseModal` / `Copula` / `NaInflection` / `CompoundEndingHead` | 常规助动词（`た`/`ない`/`れる`/`ます`）；判断系词（`だ`/`です`/`である`）；形容动词／断定连用词尾（`な`/`に`/`で`）；句末固定表达首词（如 `c09`「にほかならない」的 `に`） |
| `PART` | `Final` / `SuffixNominalizer` / `SuffixOther` | 终助词（`よ`/`ね`/`か`）；名词化接尾辞（`さ`）；其他功能性接尾辞（`かね` 等） |
| `PUNCT` | `Period` / `Comma` / `QuoteOpen` / `QuoteClose` / `ParenOpen` / `ParenClose` / `Other` | 句读点及成对引号／括号标记 |
| `INTJ` / `SYM` | `None` | 感叹词与符号 |

此外，所有在 GiNZA 中具有 `dep == "fixed"`（或命中复合功能表达补充表非首词位置）的词元，统一附带结构标记 `fixed_group: Option<FixedGroupRef>`（记录所属复合表达的首词 ID 与功能类别），使其在下游不再被当作独立动词或独立名词处理（例如 `にとって` 的 `とっ`、`について` 的 `つい`、`にほかならない` 的 `なら`、`しかしながら` 的 `ながら`）。

### 3.2 多源信号仲裁顺序（UniDic + L4 + GiNZA 双层字段与实体）

0. **符号与空白前置固定**：
   - 凡 UniDic 词性属于 `補助記号`、`空白`，或字符序列为省略号（`…`/`...`）、破折号（`―`/`─`）、全角空格及标点符号时，直接固定为 `PUNCT` 或 `SYM`，不采信 GiNZA 输出的 `AUX`/`NOUN` 或 `SEM_HEAD`（处理 `novel-18` 省略号标 `AUX`、`novel-24` 破折号标 `NOUN`、`novel-26` 全角空格作 `SEM_HEAD` 等问题）。
1. **L4 活用状态机已确认项优先**：
   - L4 已归入形容动词／判断连用词尾的 `な`/`に`/`で` → 固定为 `AUX(NaInflection)`，覆盖 GiNZA 偶发的 `ADP+case`（修正 `s03`「大げさに」、`s05`「とろとろで」）；
   - L4 已确认的サ变动词、补助动词、名词化 `さ`/`の` → 直接采用对应 `VERB(Sahen)`、`VERB(AuxiliaryVerb)`、`PART(SuffixNominalizer)`、`SCONJ(Nominalizer)`；
   - UniDic `tag` 为动词一般且 L4 确认具有动词活用形时，覆盖 GiNZA 误标的 `ADJ`（修正 `c15`「移り変わる」）。
   - 同步收紧 L4 边界：名词/代词后常规提示助词 `は`/`も` 不再归入 `insertion`，回归 `ADP(TopicFocus)`；句首无宿主 `だから` 不再进入孤立 `functional` 活用链。
2. **GiNZA `fixed` 与 `cc` 提升复合功能身份**：
   - `fixed` 成员保留原词法字段，但标记 `fixed_group`，归属到首词（`ADP(CompoundCaseHead)`、`SCONJ(CompoundConnectiveHead)`、`AUX(CompoundEndingHead)` 或 `CCONJ(Discourse)`，如 `だから`、`について`、`に対して`、`を通じて`、`しかしながら`）；
   - 补充表覆盖 GiNZA 未生成 `CCONJ` 的逻辑接续词（如 `それでも`、`それでは`、`なぜなら`、`そのうえ`、`ならびに`）。
3. **双层 `pos_`/`tag_` 交叉校验、ENE 实体与同形助词判定**：
   - **同 token `pos_`/`tag_` 交叉纠偏**：当 GiNZA `pos_` 跳变为 `ADJ`/`VERB`/`ADP`，但同 token `tag_` 与 UniDic 共同指向 `名詞-普通名詞`（如 `対戦中`、`線状降水帯`、`参加者数`）或 `助動詞`（如 `とろとろで` 的 `で`）时，按 `tag_` 与 UniDic/L4 仲裁纠偏；
   - **ENE 实体支撑**：结合 `Entity` 标签（`Person`/`Province`/`City`/`Island`/`Organization` 等）确证 `PROPN`；结合 `Date`/`Time`/`Period_Time` 与副词可能标记确证 `NOUN(Adverbial)`；
   - `と`：前接体言且宿主 `nmod` → `ADP(Parallel)`；前接小句或引号 → `ADP(Case)`；前接副词 → `ADP(Case)`（副词修饰标记）；前接谓语且 `mark` → `SCONJ(Connective)`；
   - `に`：未命中 `AUX(NaInflection)` 且 UniDic 为 `名詞＋格助詞「に」` 时，即使 GiNZA 标为 `AUX` 也恢复为 `ADP(Case)`（修正 `s01`「比べ物に」）；
   - `NUM` 校验：仅当 UniDic 词性为数词时才采用 `NUM`，否则回退 `NOUN`（修正 `s03`「路次」）。
4. **局部无法唯一判定时**：记录主选身份与 `candidate_identities`，状态置为 `Candidate`，交由 L10 处理。

### 3.3 接头辞、接尾辞与复合名词构词整体词类推导（`WordFormationUnit`）

消费 L7.0 提供的 `bunsetu_phrase_span`、`bunsetu_position_type`（`CONT`/`SEM_HEAD`）、A/B/C 三级 `sub_tokens`、`compound` 依存边与 `Entity`，独立于本地词典整词收录情况生成词级构词对象与整体词类：

- **接头辞构词（`PrefixedWord`）**：`接頭辞`（`お`/`ご`/`不`/`無`/`非`/`未`/`再`/`超`/`最` 等，含 `CONT + compound → SEM_HEAD` 或同 `bunsetu_phrase_span` 相邻）＋右侧主干实词 → 整体词类继承右侧主干实词（如 `お墨付き`/`お手紙`/`ご連絡` → `NOUN`），禁止输出 `接頭辞`；
- **接尾辞派生构词（`SuffixedWord`）**：实词＋右侧 `接尾辞`（含 GiNZA 长单位 + A 级 `sub_tokens` 或 `Person + Title_Other` 组合）→ 按接尾辞功能细类映射产出词类（`名詞的` → `NOUN` / `NOUN(Adverbial)`，`形状詞的` → `ADJ(NaAdjective)`，`動詞的` → `VERB`，`形容詞的` → `ADJ(IAdjective)`），禁止输出 `接尾辞`（如 `対戦中` → `NOUN(Adverbial)`、`可能性` → `NOUN`、`基本的` → `ADJ(NaAdjective)`、`田中さん` → `NOUN`）；
- **复合名词链（`CompoundNominal`）**：连续体言/派生名词经 `bunsetu_phrase_span`、`compound`、`1:n` 正式词元或 ENE 实体边界组成 → 继承末位主辞 `NOUN`/`PROPN`（如 `参加者数`、`線状降水帯`、`自動翻訳システム`），同时保留 C→B→A 三级内部构成供词典查词。

---

## 4. L7.2 语法文节构建（重构替代旧 `bunsetsu.rs`）

此前仓库并无承担语法功能的文节实现，旧 `bunsetsu.rs` 仅服务于旧版前端胶囊展示，本阶段将从零构建语法文节并重构替代旧实现；正文胶囊显示范围由 L11 按交互需求另行投影，与语法文节保持分离。

在 L7.0 来源对齐索引（含 `bunsetu_spans`、`bunsetu_phrase_spans`、`bunsetu_position_type`）与 L7.1 词元及构词身份确定后，以 GiNZA 初始文节跨度与主辞短语为参考输入，执行三项确定性边界修正规则：

1. **标点切分规则**：若文节内存在非配对句中标点（`Period` / `Comma`）且标点右侧包含非标点词元，在该标点后将文节拆分为两个文节；右侧词元回指左侧文节的 `dep` 边标记为无效（修正 `s03`「ふけっていようと、また」）。
2. **含动词 `compound` 审查规则**：若文节内存在 `compound` 边且端点包含 `VERB`：
   - 属于 L4 活用链或已登记句末功能表达（如 `s09`「上げることができた」）时，保留动词为文节主辞，将其余成员归入附属成分；
   - 导致文节主辞落入形式名词（如 `c08`「投げ出すわけにはいかないが、」中 `投げ出す --[compound]--> わけ`）时，沿 L4 谓语边界拆分为「投げ出す」与「わけにはいかないが、」，恢复谓语主辞。
3. **跨文节复合助词合并规则**：若前文节末尾助词与后文节首部成分共同命中登记的复合助词或复合接续表（如 `c15`「移り変わるに | つれて、」），将其合并为连续附属成分。

每个 `NormalizedBunsetsu` 直接结合 `bunsetu_phrase_span` 与 `CONT`/`SEM_HEAD`/`SYN_HEAD` 明确区分为 **主辞短语（`head`）** 与 **附属成分（`attachments`）**，其文节级默认语法身份由主辞的 L7.1 身份与附属成分共同决定（例如主辞为 `NOUN` 且附属成分为 `AUX(Copula)` 时，文节作为谓语单元具有判断谓语性质）。

---

## 5. L7.3 句法小句构建（重构替代旧 `clause.rs`）

此前仓库并无句法小句分析实现，旧 `clause.rs` 与 `structure.rs` 仅做表面标点断句与跨度转发。本阶段不复用旧 `clause.rs`，也不直接使用 GiNZA 原始 `clauses` 与 `doc.sents` 断句结果，而是基于“引号／括号／破折号范围树 + 逻辑句重整 + L7.1/L4 谓语中心 + 重建对齐后的依存关系”自底向上构建 `SyntacticClause`：

1. **构建嵌套范围树与逻辑句重整（`QuoteScope` / `LogicalSentence`）**：
   - 按成对引号（`「」`、`『』`）、括号（`（）`）及成对破折号插入段（`――…――`）建立嵌套范围树；
   - **相邻对话拆分**：对于连续闭合与开启的引号对（`」「`，如 `novel-12`），强制切断跨对话的依存连接；
   - **碎片句合并**：当 GiNZA 因引号内句号（`p06`）、括号内句号（`p04`）或成对破折号（`p08`）将同一外层句切分为多个独立 `sentence` 时，在逻辑句层将外层片段重新关联至同一句法上下文，使外层悬空主语（如 `p06`「女性は」、`p08`「大多数は」）可向右关联至外层谓语（`頬張っていた`、`乗っている`）。
2. **选取小句中心谓语**：仅接受包含谓语身份（`VERB(Main/Sahen)`、`ADJ(IAdjective/NaAdjective)` 或带 `AUX(Copula)` 的名词判断谓语）的规范化文节作为小句中心，避免逗号体言短语生成无谓语小句（如 `s03`「超絶哲学者の猫が、」、`s06`「私の友人である田中さんは、」）。
3. **确定小句类型（`ClauseKind`）**：
   - `Main`（主句）：包含句根 `ROOT` 的小句；
   - `Adnominal`（连体修饰小句）：中心谓语为连体形且出边为 `acl`；
   - `ComplementQuote`（引用／补语小句）：引号子范围整体，或以 `と`/`とは`/`ように` 结句并指向言说、思考、认知类谓语的小句；
   - `SubjectClause`（主语小句）：含 `SCONJ(Nominalizer)` 或 `NOUN(Formal)` 且出边为 `csubj` / 主语 `nsubj` 的小句；
   - `Adverbial`（状语／接续小句）：出边为 `advcl` 或带有 `SCONJ` 接续附属成分的小句。
4. **多段区间原生保留**：`SyntacticClause.text_ranges` 采用 `Vec<[usize; 2]>`，直接保留嵌套从句造成的合法非连续小句（如 `s04` 主句）。

---

## 6. L7.4 词组范围、整体身份推导与修饰并列

当连续或嵌套的多词结构在词典中**没有整体词条匹配**时，L7.4 通过组合规则确定词组范围并**推导出词组的整体语法身份（沿用 L7.1 的 UD 主类与子类空间）**，使词汇查词与句法整体身份分离。

### 6.1 词组类型与整体身份推导规则（Compositional Identity）

| 词组构成模式 | `PhraseKind` | 推导出的整体语法身份 | 典型样例（无整体词典词条） |
| --- | --- | --- | --- |
| 复合名词链（`compound` 或 `1:n` 正式词元） | `CompoundNominal` | 继承末位主辞身份 `NOUN`（时间后缀则 `NOUN(Adverbial)`） | `自動翻訳システム` → `NOUN`；`20日午後4時過ぎ` → `NOUN(Adverbial)` |
| 修饰语＋体言主辞（`det`/`amod`/`nmod`/`acl` 递归闭合） | `NominalPhrase` | 继承中心体言身份 `NOUN` / `PROPN` / `PRON` | `専有してしまっているという後ろめたさ` → `NOUN`；`PythonやRustといった言語` → `NOUN` |
| 谓语／小句＋名词化成分（`の`/`こと`/`さ`） | `NominalizedPhrase` | 身份由 `VERB`/`ADJ` 转换为 **`NOUN(Formal)`** | `本を読んだりメモを取ったりするの` → `NOUN`；`新しい計画を推進すること` → `NOUN` |
| 体言并列（`と`/`や`/`および`/`または` 等连接） | `CoordinationPhrase` | 继承并列成员的共同主类 **`NOUN`**（整体作为单一格论元） | `伊豆諸島と静岡県` → `NOUN`；`予算や人員` → `NOUN` |
| 拟态语／副词＋`と`，或形容词／形容动词连用修饰体 | `AdverbialPhrase` | 整体推导为 **`ADV`**（连用修饰单位） | `きょろきょろと` → `ADV`；`ゾワゾワゾワと` → `ADV`；`明確に` → `ADV` |
| 谓语＋补助／句末固定表达／复合连用 | `PredicatePhrase` | 继承核心谓语身份 `VERB` / `ADJ`，保留最终活用状态 | `延期せざるを得なくなった` → `VERB`；`必要にほかならない` → `ADJ` |
| 状语／接续小句（含 `SCONJ` 复合接续尾） | `ClausalModifier` | 整体句法功能归类为从句修饰成分（`Adverbial`） | `資料を十分に検討した上で`、`予算不足のため` |

### 6.2 修饰关系分类（`ModificationRelation`）

| 修饰大类 | `ModificationMethod` | 判定条件（消费 L7.1 身份与 GiNZA 边） | 样例 |
| --- | --- | --- | --- |
| 连体修饰 | `NoAttributive` | `nmod` 且附属标记为 `ADP(Case:"の")` | `鏡の裏`、`彼女の時間` |
| 连体修饰 | `AdnominalClause` | `acl` 且修饰项为 `VERB` 或 `ADJ(IAdjective)` 连体形 | `路次裏で見た出来事`、`発生する恐れ` |
| 连体修饰 | `CopulaAttributive` | `acl` 且附属标记为 `AUX(NaInflection:"な")` 或 `AUX(Copula:"である")` | `貴重な時間`、`友人である田中さん` |
| 连体修饰 | `AppositiveToiu` | `nmod` 且附属标记为复合辞「という」／「といった」 | `開発という試み`、`Rustといった言語` |
| 连体修饰 | `Determiner` | `det`（`DET`）或 `amod`（`ADJ(Adnominal)`） | `この試み`、`小さな出来事` |
| 连用修饰 | `AdverbialDirect` | `advmod` 或 `AdverbialPhrase` 修饰谓语 | `きょろきょろと → 見渡す`、`ついに → 上げる` |
| 连用修饰 | `AdjectivalContinuative` | `advcl` 且修饰项为形容词く形或形容动词に形 | `厳しく → なる`、`明確に → する` |
| 连用修饰 | `ClausalAdverbial` | 状语小句 `advcl` 指向宿主谓语 | `検討した上で → 再確認した` |

### 6.3 并列结构归组与口语倒装阻断规则

- **体言并列**：`A --[nmod]--> B` 且 A 带 `ADP(Parallel)`（`と`/`や`/`か`/`やら`/`なり`/`だの`），或 A、B 间存在 `CCONJ(Coordinating)`（`および`/`または`/`あるいは`/`ならびに`），合并为整体身份为 `NOUN` 的 `CoordinationPhrase`。
- **谓词与小句并列**：呼应并列结构（`たり〜たりする`、`にせよ〜にせよ`、`だけでなく〜も`、`し〜し`）与 `CCONJ(Coordinating)` 连接的并列谓语（`かつ`/`しかも`）。
- **口语倒装与呼语阻断**：当 `acl`/`advcl` 的源谓语带有终助词（`ね`/`ねえ`/`よ`/`か`/`な`/`わ`/`ぞ`）、命令形或独立请求て形，且其后紧接顿号与体言（如 `novel-23`「いいねえ、凍らせる系」、`novel-29`「待って、ハナタレさんっ」、`novel-07`「地軸か、お前は」）时，禁止按常规连体／连用修饰并入右侧体言构成 `NominalPhrase`，保留前项为独立谓语并将右侧体言标记为倒装或呼语候选（`Candidate`）。

---

## 7. 数据结构草案（拟置于 `crates/readux-nlp/src/phrase.rs`）

```rust
pub const SCHEMA: &str = "readux.phrase-artifact.v1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisStatus {
    Observed,
    Candidate,
    Pending,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UdPos {
    Noun, Propn, Pron, Num, Verb, Adj, Adv, Det,
    Adp, Sconj, Cconj, Aux, Part, Punct, Intj, Sym,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrammaticalIdentity {
    pub ud_pos: UdPos,
    pub subkind: Option<String>,             // 例如 "formal"、"sahen"、"case"、"na_inflection"
    pub fixed_group: Option<FixedGroupRef>,  // 非空表示属于多词固定功能表达内部成分
    pub entity_label: Option<String>,        // 来自 GiNZA ENE 细粒度命名实体标签，如 "Person"、"Province"、"Date"
    pub evidence: Vec<String>,               // 仲裁来源，如 "l4_override"、"ginza_tag_crosscheck"、"ginza_fixed"
    pub candidate_identities: Vec<(UdPos, Option<String>)>,
    pub status: AnalysisStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenIdentity {
    pub morpheme_index: usize,
    pub ginza_token_id: Option<String>,
    pub char_range: [usize; 2],
    pub bunsetu_position: Option<String>,    // ROOT | SEM_HEAD | CONT | SYN_HEAD | FUNC | NO_HEAD
    pub norm_form: Option<String>,           // GiNZA 规范表记，如 御 / 墨付 / 美味しい
    pub identity: GrammaticalIdentity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordFormationUnit {
    pub id: String,
    pub kind: WordFormationKind,             // PrefixedWord | SuffixedWord | CompoundNominal
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub head_morpheme_index: usize,
    pub sub_token_levels: Vec<Vec<[usize; 2]>>, // 保留 Sudachi B/A 级子词边界供多粒度内部查词
    pub overall_identity: GrammaticalIdentity,
    pub status: AnalysisStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedBunsetsu {
    pub id: String,
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub ginza_token_ids: Vec<String>,
    pub head_morpheme_range: [usize; 2],     // 对齐自 bunsetu_phrase_span 与 CONT/SEM_HEAD 修正结果
    pub head_chain_id: Option<String>,
    pub head_identity: GrammaticalIdentity,  // 主辞的 L7.1 确定身份
    pub attachments: BunsetsuAttachments,    // 格标记 / 接续标记 / 助动词与句末表达 / 独立接续词
    pub adjustments: Vec<String>,
    pub status: AnalysisStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyntacticClause {
    pub id: String,
    pub kind: ClauseKind,                    // Main | Adnominal | Adverbial | ComplementQuote | SubjectClause
    pub quote_scope_id: Option<String>,
    pub parent_clause_id: Option<String>,
    pub head_bunsetsu_id: String,
    pub member_bunsetsu_ids: Vec<String>,
    pub text_ranges: Vec<[usize; 2]>,
    pub connective_surface: Option<String>,
    pub status: AnalysisStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhraseUnit {
    pub id: String,
    pub kind: PhraseKind,                    // CompoundNominal | NominalPhrase | NominalizedPhrase | CoordinationPhrase | AdverbialPhrase | PredicatePhrase
    pub overall_identity: GrammaticalIdentity, // 组合推导出的词组整体语法身份
    pub head_bunsetsu_id: String,
    pub member_bunsetsu_ids: Vec<String>,
    pub child_phrase_ids: Vec<String>,
    pub char_range: [usize; 2],
    pub status: AnalysisStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModificationRelation {
    pub id: String,
    pub modifier_id: String,
    pub head_id: String,
    pub method: ModificationMethod,
    pub marker_surface: Option<String>,
    pub evidence: Vec<String>,
    pub status: AnalysisStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhraseArtifact {
    pub schema: String,
    pub token_identities: Vec<TokenIdentity>,
    pub word_formations: Vec<WordFormationUnit>,
    pub quote_scopes: Vec<QuoteScope>,
    pub bunsetsu: Vec<NormalizedBunsetsu>,
    pub clauses: Vec<SyntacticClause>,
    pub phrases: Vec<PhraseUnit>,
    pub modifications: Vec<ModificationRelation>,
}
```

---

## 8. 解说生成与回归样例

- **范围与整体身份投影（对接 L11）**：当多词组合在词典中无整体词条时，阅读器与说明面板直接读取 `WordFormationUnit.overall_identity` 或 `PhraseUnit.overall_identity`，同时展示“整体构词／词组范围及其组合身份”与“内部各词元（含 B/A 级子词）的词汇查询”。
- **结构化中文解说模板**：
  - 词组整体身份：`「{phrase_surface}」由{composition_zh}组成，整体作为{overall_ud_zh}（{phrase_kind_zh}）参与句法关系。`
  - 连体修饰：`「{modifier}」以{method_zh}（{marker}）修饰体言「{head}」，组成名词词组。`
  - 并列结构：`「{item_1}」与「{item_2}」由「{connector}」连接为并列{kind_zh}，整体作为{overall_ud_zh}使用。`
- **代表回归样例**：
  - 词元身份与双层校验：`s03`（`大げさに` `ADP→AUX(NaInflection)`、`路次` `NUM→NOUN`）、`s05`（`とろとろで` `ADP→AUX(NaInflection)`）、`s01`（`比べ物に` `AUX→ADP(Case)`）、`c15`（`移り変わる` `ADJ→VERB`）、`対戦中`/`線状降水帯`/`参加者数`（`pos_` 误跳经 `tag_` 纠偏为 `NOUN`）；
  - 接辞构词与功能词：`お墨付き`/`お手紙`/`ご連絡`（`PrefixedWord / NOUN`）、`基本的`/`世界的`（`SuffixedWord / ADJ(NaAdjective)`）、`可能性`/`田中さん`（`SuffixedWord / NOUN`）、`だから`/`それでも`（`CCONJ(Discourse)`）、`試合は`（`ADP(TopicFocus)`）；
  - 词组整体身份推导：`s08`（`自動翻訳システム` → `CompoundNominal / NOUN`）、`s06`（`本を読んだり…取ったりするの` → `NominalizedPhrase / NOUN(Formal)`）、`s04`（`伊豆諸島と静岡県` → `CoordinationPhrase / NOUN`）、`s01`（`ゾワゾワゾワと` → `AdverbialPhrase / ADV`）；
  - 语法文节与句法小句重构：`s03`（标点切分 `また`）、`c08`（含动词 `compound` 拆分）、`s05`（引号范围嵌套）、`s04`（非连续主句保留）、`p06`/`p08`/`novel-12`（引号/破折号逻辑句重整与相邻对话切断）。
