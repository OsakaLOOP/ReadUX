# L9 · 基于 UD 的固定语法构式、引述表达与复句关系识别、正式呈现与存储管理设计（v1.2）

> **2026-12-06 定位调整说明**：本文记录已落地的 L9 v1.2（229 条 G1–G7 构式、3-Pass 管线与复句标签基线）。L9 合并原 L8 职责升级为“统一句级语法解释层”（全量 UD 关系与格助词/叠加栈、连续活用整行分组、多形态 UI 融合与替代旧 `ReaderSyntaxPanel`）的总体设计与 M0–M6 实施计划，已转至 [l9_unified_grammar_design_and_plan.md](l9_unified_grammar_design_and_plan.md)。

更新日期：2026-12-05。本文承接已完成的 [L4 活用状态机](morphology.md)、[L5 活用规则配置](morphology_configuration.md)、[L6 词条与解说资源](entries.md)、[L7 词元身份、构词、文节、小句与词组](phrases.md) 及 [L7 主阅读器界面重构设计](../l7_ui_integration_design.md)，定义面向 UD（GiNZA）与 UniDic 多层结构的固定语法构式及搭配识别体系，覆盖**语法范畴、匹配器与 3-Pass 管线、正式阅读器呈现规范、预制 JSON 存储与编译管理格式、内部规则维护工作台**及**迁移实施路径**。

---

## 1. 设计目标与核心原则

### 1.1 问题背景
L7 已建立规范语法文节、引号域、逻辑句、句法小句、闭合词组、基础修饰与基础格关系，但直接用于阅读辅助时仍存在四类缺口：
1. **UD 对同类语法构式标注不一致（同构异标）**：同为复合格助词，`について`/`にとって`/`を通じて` 标为 `case+fixed`，而 `をもとに`、`を問わず` 被拆为 `obj→NOUN/VERB`；同为形式名词从句接续，`ものの`/`わりに`/`上で` 标为 `mark+fixed`，而 `せいで`/`矢先に`/`ため`/`以上`/`結果` 保持 `acl→NOUN→obl`。
2. **UD 边标签属于句法槽位而非教育语法功能**：`obl`/`advcl`/`acl`/`case`/`mark` 无法区分语法化构式与自由修饰（例如 `眠れなかったせいで` 与 `昨日買った本で` 共享相同 UD 拓扑），也不能直接映射为学习者可消费的句型词条。
3. **骨架内部 UD 依存方向不稳定**：同一类句末功能谓语在不同句子与模型中呈现星形倒挂、前项挂接或首助词挂接等混杂形态（例如 `投げ出すわけにはいかない` 全部指向 `わけ`，而 `上げることができた` 的 `こと` 指向 `上げる`、`が/でき` 指向 `こと`）。
4. **L4 局部词法链的误拆与边界重叠**：部分语法化构式在 L4 纯词法扫描中产生伪活用（如 `彼にとっては` 误判为 `取る` 的 `ては` 条件形）；同时许多功能谓语尾部具备开放活用能力（如 `わけではない → わけではなかった`、`ざるを得ない → ざるを得なくなった`），需要与 L4 协同复用而非在规则中穷举变形。

### 1.2 四项架构原则
本模块延续 L4 活用状态机的核心思想——**消费底层 UniDic 与 UD 关系信号，按学校语法条件提取结构，输出动态结合本句语境的教育语法词条**——但在计算范式上与 L4 明确区分：

| 维度 | L4 活用状态机 | 本模块（基于 UD 的构式提取） |
| :--- | :--- | :--- |
| **计算范式** | 单链逐步状态转移 | **有限局部片段提取**（满足条件即命中） |
| **依赖特性** | 近似马尔科夫性（当前状态 + 相邻连接器） | **非马尔科夫性**（联合考察前接形态、槽位组合、远距呼应与句位） |
| **层级结构** | 递归父子链（每层补助各自独立成词条） | **非递归、内部扁平**（构式为单一原子词条，内部仅记组成元素） |
| **异常与边界** | 断链或冲突记为 `candidate / pending` | **容忍 UD 粗标签与内部方向波动；满足即提取，不满足即忽略，不设 `pending`** |

### 1.3 上下文能力边界
- **纳入的四类有限上下文**：
  1. 锚点前后有限窗口的 UniDic 形态素与 L4 状态（含尾部 1 层 L4 外延活用读取）；
  2. 容错的 1 跳 UD 关系大类（不绑定单一精确标签）；
  3. L7 轻量边界（所在文节、前接闭合词组/小句范围、同 `QuoteScope` 引号域、1–2 跳小句邻域）；
  4. 前序分层已产出的构式浅层标签（仅限单向无环依赖）。
- **明确排除的三类能力**：
  1. 不要求全句完整语法接续闭合，不生成「待审阅 / Pending」条目；
  2. 不做跨句/段落语义推理、零指代消解与隐含主语猜测（留待 L10）；
  3. 不在构式内部构建递归子构式树（如 `わけではない` 内部的 `わけ/で/は/ない` 仅为组成元素）。

---

## 2. 构式类别体系与日语语法覆盖边界

### 2.1 七类教育语法构式范畴
内部枚举标识与工程代号（`G1–G7`）仅用于规则组织与维护工具；**面向用户的正式阅读界面仅显示下表「用户侧分类名」一列**。

| 内部代号 | 枚举标识 | 用户侧分类名 | 句法投射身份 | 典型例项 |
| :--- | :--- | :--- | :--- | :--- |
| `G1` | `compound_postposition` | 复合格助词 | 体言后置格/连体标记（`obl`/`nmod`） | `について(の)`、`にとって(は)`、`を通じて`、`に対して`、`をもとに`、`にあたって`、`として`、`を問わず`、`にかかわらず`、`を除いて` |
| `G2` | `clausal_connective` | 从句接续 | 从属小句逻辑连接器（`advcl`） | `せいで`、`おかげで`、`わりに`、`ものの`、`どころか`、`だけでなく`、`うえに`、`た上で`、`につれて`、`矢先に`、`ため(に)`、`以上(は)`、`た結果`、`ほど`、`ない限り`、`にせよ` |
| `G3` | `functional_predicate` | 复合谓语（敬语类标 `敬语框架`） | 复合谓语外层（尾部可继续 L4 活用；含框式敬语） | `わけではない`、`わけにはいかない`、`わけがない`、`とは限らない`、`にほかならない`、`ざるを得ない`、`ことができる`、`かねない`、`恐れがある`、`〜(よ)うとする`、`〜ようにする`、`〜ことになる`、`お〜になる`、`お/ご〜ください`、`お/ご〜する/いたす` |
| `G4` | `correlative_frame` | 呼应框架 | 跨文节/跨小句非连续语义框架 | `必ず(しも)〜とは限らない`、`決して〜ない`、`一向(に)〜ない`、`Nしか〜ない`、`どんな(に)〜(よ)うと`、`だけでなく〜も`、`にせよ〜にせよ`、`AからBにかけて`、`AからBへと`、`見れば見るほど`、`行くには行ったが`、`〜のは〜からだ` |
| `G5` | `adnominal_quotation` | 连体同位 | 小句/体言 → 后项体言的同位内容或例示限定桥 | `〜という`、`〜といった`、`〜との` |
| `G6` | `discourse_connective` | 话语接续 | 句间/分句间话语逻辑连接（不承担句内格角色） | `しかしながら`、`したがって`、`もっとも`、`なぜなら`、`そのうえ`、`それにしても` |
| `G7` | `idiomatic_collocation` | 惯用搭配 | 词汇—句法接口的固定论元—谓语搭配 | `比べ物にならない`、`耳を傾ける`、`目を合わせる`、`気を遣う`、`手を引く`、`口を開く`、`目もくれず` |

### 2.2 现代日语主要语法现象归属边界

| 语法板块 | 归属层 | 说明 |
| :--- | :---: | :--- |
| 用言活用、语态、体貌、常规补助动词链、复合动词、`かもしれない`/`べき`/`はず`/`なければならない`/`ていい`/`てたまらない` | **L4** | 具强马尔科夫性与递归性，保留在 L4；L9 不重复立条，在 G3/G7 尾部复用 L4 活用步骤，并在 Pass 3 消费 L4 极性/时态/条件/推量算子。 |
| 基础直接/间接引语补语（`S/「…」と/って + 言う/思う`） | **L7.4 / L8** | 由 L7.4 `QuoteComplement` 与 `QuoteScope` 覆盖基础格框；构式化引述表达（连体同位、引述谓语、引述接续、口语句末传闻、定义框架、引述话语接续）归 L9。 |
| 复合格助词、从句接续、引述桥与形式名词复合谓语、框式敬语、非连续呼应/比较/分裂/对称并列框架、连体同位、话语接续、格框架惯用搭配、书面文言残存构式 | **L9（本模块）** | 覆盖现代日语教育语法（N5–N1）具显性词汇或形态锚点的固定构式，并在统一复句关系层对 L4 基础接续助词（`と`/`たら`/`ながら`/`のに` 等）作形式化语义细化。 |
| 单格助词语义细分（`に/で/を/が/の`）、自由助词叠加栈（`とだけは`、`までには`、`なんかとは`）与双主结构（`AはBがC`） | **L8** | 无固定多词骨架，属单助词格框分类、组合栈拆解与主题—主语判定。 |
| 零指代、跨句指示词照应、跨句号远距呼应、无标连用中止语义、口语言いさし隐含后项、纯语境反语 | **L10** | 超出句内局部图边界或缺乏显性词汇锚点；L9 对局部未消歧多义项保留 `Candidate` 候选供 L10 消费。 |
| 无句法槽位的纯名词四字熟语/惯用名词（如 `一石二鳥`）或单语素词汇（如 UniDic 单动词 `間に合う`） | **词典 / L7.1** | 直接由词典与构词层处理，无需句法槽位匹配。 |

### 2.3 引语与引用（`と` / `って` / `という` / 引号域）及 `というわけ` 族分层覆盖

1. **成对引号域前接（`quoted_span`）**：当骨架紧接闭引号 `」`/`』` 时，若规则 `antecedent.accept` 包含 `quoted_span`，引擎直接绑定对应最外层闭合 `QuoteScope` 全区间作为 `antecedent`（如 `「明日出発する」という連絡`、`「準備は整った」とのことだ`），绕过普通标点截断与内外引号域隔离。
2. **可选引述桥宏（`reusable_slots.optional_quote_bridge`）与一体化吸收**：在 `わけ` / `こと` / `もの` / `ところ` 等形式名词谓语骨架首位声明 `{"$ref": "optional_quote_bridge"}`（编译期展开为 `という` / `っていう` / `って` 变体路径），并按骨架最大词元跨度动态计算锚点前溯窗口（最多 10 词元）。在 `失敗したというわけではない` 中，`g3.wake_dewa_nai` 直接覆盖 `[という][わけ][では][ない]` 并写入 `variant_ids: ["quotative_toiu"]`，在 Pass 1 冲突消解中自然胜出并消除 `g5.toiu_adnominal` 碎片双命中。
3. **引述全场景分工**：连体同位（`という` / `っていう` / `って` / `といった` / `との` / `なんて` / `なる`）归 `G5`；引述形式名词谓语（`〜（という）わけだ／わけではない／ことだ／ことになる／ものだ`、`とのことだ`）、被动一般化引述（`と言われている／とされている／と考えられる／と言える`）与口语句末传闻（`〜って`）归 `G3`；引述型从句接续（`といっても／とはいえ／としたら／となると／とあって／とあれば／というのに／というより／ということで／と言わんばかりに`）归 `G2`；定义话题与定义框架（`〜とは` / `〜ってのは` → `〜とは〜のことだ`）由 `G1` 经 Pass 3 升级为 `G4`；句首引述话语接续（`というわけで／ということは／というのは／というか／っていうか／だとしたら／となると／だからといって`）归 `G6`。

### 2.4 统一 12 类复句逻辑关系层（`ClauseRelationRef`）

在 `ConstructionArtifact.clause_relations` 中统一输出 12 类复句逻辑关系（`causal` 因果理由、`conditional` 条件假定、`concessive` 逆接让步、`temporal` 时间继起、`discovery` 既定发现、`purpose` 目的用途、`result` 结果归结、`contrast_parallel` 对比并列、`additive_progressive` 递进反差、`proportional_concomitant` 伴随比例、`manner_state` 方式付带、`cleft_explanation` 分裂解释）：
- **来源 1（L9 构式直出）**：全部未覆盖的 `G2` 从句接续与 `G4` 跨分句呼应框架通过规则声明的 `clause_relation_kind` 与 `refined_role` 生成复句关系项；
- **来源 2（L4 基础接续助词形式化细化）**：对未被 L9 覆盖的 L7 状语小句，基于确定性形式判据细化基础接续助词（`と`/`たら` + 过去主句 → `既定发现`，否则 `条件接续`；`ながら`/`つつ` 前接体言/形容词或后缀 `も` → `逆接让步`，否则 `同时伴随`；`のに` + 用途评价主句 → `用途基准`，否则 `逆接落差`；`から`/`ので` → `原因理由`；`ば`/`なら`/`ては`/否定条件 → `条件接续`；`ても`/`でも` → `让步条件`；`し` → `理由并列`；`が`/`けど` → `Candidate(逆接转折 / 对比并列)`；`ないで`/`ずに` → `否定付带`）。前端 `syntax/model.ts` 直接消费 `clause_relations` 精化 L7 句法图从句连线标签。

---

## 3. 声明式匹配器与容错机制

规则加载时在内存编译为**锚点倒排索引（`CompiledCatalog`）**，按三类匹配器拓扑与容错 UD 关系类执行匹配。

### 3.1 容错 UD 关系大类（`DepClass`）
为容忍 GiNZA 模型差异与粗标签波动，规则声明容错关系大类而非单一标签：

| `DepClass` | 允许的 UD 边标签集合 | 典型用途 |
| :--- | :--- | :--- |
| `any_connected` | 任意非 `punct` 依存边（双向）或同文节/相邻文节 | 局部骨架内部与通用连接验证 |
| `adnominal_or_compound` | `acl`, `compound`, `nmod`, `advcl`, `ccomp`, `amod`, `csubj`, `mark`, `aux`, `case`, `obl` | 前接连体/谓语小句挂接形式名词或功能谓语（兼容 `投げ出す--compound-->わけ`） |
| `case_or_fixed` | `case`, `mark`, `aux`, `fixed`, `obl`, `obj`, `advcl`, `nmod`, `compound` | 复合格助词与体言前项挂接（兼容 `結果--obj-->もと`、`性別--obj-->問わ`） |
| `nominal_modifier` | `nmod`, `acl`, `amod`, `det`, `obl`, `advcl`, `compound`, `case` | G5 `という/といった` 关联右侧被修饰体言 |
| `argument_to_predicate` | `obj`, `obl`, `nsubj`, `advcl`, `ccomp`, `iobj`, `nmod` | G7 格框架惯用搭配（`耳→傾ける`、`比べ物→なる`）与 G4 `しか→ない` |
| `clause_initial` | 位于逻辑句首或标点/并列连词之后，且无前接 `に/を/が` 格体言 | G6 话语接续词（区分句首 `したがって` 与句中 `指示に従って`） |

### 3.2 三类规则匹配拓扑
1. **`local_skeleton`（用于 Pass 1 与 Pass 2 的 G1 / G2 / G3 / G5 / G6）**
   - **骨架槽位序列（`skeleton`）**：声明 `name`、`role`（`prefix`/`quote_bridge`/`core`/`formal_noun`/`particle`/`auxiliary`/`optional_particle`/`variant_marker`）、`optional`、`allow_gap_tokens` 及内联变体路径 `alternatives`（并支持通过 `"$ref"` 引用 `schema_registry.reusable_slots` 编译期展开）。锚点前溯窗口按骨架最大词元数动态计算（3–10 词元），骨架内部仅要求按序局部连通且不跨硬边界，不限制内部单向 UD 方向。
   - **外部引数槽绑定（`antecedent` / `consequent`）**：`antecedent` 支持 22 类精细学校语法前接条件（含 `quoted_span` 引号域、`verb_dict`/`verb_te`/`verb_te_iru`/`verb_past`/`verb_negative`/`verb_continuative`/`verb_irrealis`/`verb_volitional`/`verb_conditional_ba`/`verb_tara`、`adj_i`/`adj_na_attributive`/`nominal_no`/`copula_dearu` 等）及声明式连体桥跳过（`の`/`な`/`である`/`だ`）；`consequent` 支持 `nominal`（G5 体言修饰）与 `host_clause`（G2 宿主主句谓语绑定）。
   - **尾部 L4 活用复用与阴影屏蔽**：通过 `tail_inflection_slot` 沿同文节与同 L4 链收集外延活用与终助词（完整涵盖断定、推量、样态传闻、接续助词、受身使役与补助动词）；通过 `shadow_l4_inside` 屏蔽骨架内部误拆的 L4 伪活用算子；通过 `clause_folding` 产出 L7 从句折叠提示。
   - **负向排除约束（`exclusions`）**：支持 `exclude_skeleton_verb_with_obj`、`exclude_antecedent_pos:<UPOS>`、`exclude_antecedent_lemmas:<csv>`、`exclude_trailing_surfaces:<csv>`、`exclude_preceded_by_surfaces:<csv>`、`exclude_followed_by_particle:<csv>`、`require_clause_initial`、`require_non_clause_initial`、`require_sentence_final`、`require_host_clause_negative`、`require_host_clause_past`、`exclude_preceded_by_case_ni`、`exclude_antecedent_volitional`、`exclude_if_followed_by_noun`、`exclude_followed_by_case_wo_ga`、`exclude_followed_by_speech_verb`。
2. **`collocation`（用于 Pass 2 的 G7 格框架惯用搭配）**
   - 声明 `arg_lemmas`、`allowed_particles`（含原格助词及焦点替换助词 `は/も/だけ/さえ`）、`pred_lemmas`、`predicate_polarity`（`any`/`negative`/`positive`）及 `dep_class`。自动跳过已被 Pass 1 G1 吸收的论元文节，允许论元与谓语之间任意插入修饰成分；在无 GiNZA 的纯 UniDic 模式下支持同文节内部及同逻辑句 4 文节有界窗口回退。
3. **`correlative`（用于 Pass 3 的 G4 非连续呼应与对称框架）**
   - 强制限定在同一 `QuoteScope` 与同一 `LogicalSentence` 内，除兼容既有 8 种专用模式（`advmod_to_tail`、`focus_particle_to_predicate`、`wh_to_concessive_tail`、`construction_to_sibling_particle`、`paired_constructions`、`particle_to_construction`、`particle_pair_in_clause`、`reduplicative_same_lemma`）外，新增通用双端点模式 **`bi_anchor`**：
     - `head` / `tail` 对称支持 `construction`、`l4_operator`、`lemma`、`particle`、`sequence`、`predicate_feature` 六类端点锚定及极性/时态过滤；
     - `relation.clause_topology` 支持有向小句拓扑校验（`same_clause`、`dep_to_parent_clause`、`sibling_clauses`、`advmod_chain`、`any_in_hops`），统一覆盖跨分句前提否定（`からといって〜わけではない`）、因果与焦点分裂句（`〜のは〜からだ／ことだ`）、概念定义句（`〜とは〜のことだ`）、必要/先决否定条件（`〜ないことには〜ない`、`〜てからでないと〜ない`）、比较取舍（`〜より〜ほうが`、`〜ほど〜ない`、`〜くらいなら〜ほうがましだ`）、陈述副词呼应（`もし〜たら`、`たとえ〜ても`、`まるで〜ようだ`、`たぶん〜だろう`、极性否定副词群）及对称并列（`〜し〜し`、`〜も〜ば〜も`、`〜ばかりか〜も`）。

---

## 4. 三层拓扑单向提取管线与冲突消解

```mermaid
flowchart TD
    In["输入：UniDic 形态素 + L4 MorphologyArtifact + GiNZA SourceAlignmentIndex + L7 PhraseArtifact"] --> P1
    P1["Pass 1 · 局部紧邻与核心谓语层<br/>锚点倒排索引 O(N) 唤醒 -> G1 / G3(含框式敬语) / G5 / G6 / 紧邻 G2<br/>输出扁平构式 + 写入浅层标签 + 标记 L4 阴影算子"] --> P2
    P2["Pass 2 · 跨文节接续与格搭配层<br/>读取 Pass 1 边界 -> 形式名词接续 G2 / 格框架搭配 G7<br/>避开已被 G1 吸收的伪动宾边；平级引用 Pass 1 的 G3 谓语"] --> P3
    P3["Pass 3 · 非连续呼应框架层<br/>同 QuoteScope + 1-2 跳小句邻域 -> G4 呼应/并列/重复框架<br/>消费 Pass 1/2 构式锚点、L4 极性与 same_lemma"] --> Resolve
    Resolve["冲突消解与索引构建<br/>同跨度择优 / 跨层平级关联 / 构建三类查询索引"] --> Out["输出 ConstructionArtifact"]
```

### 冲突消解与非递归共存规则
1. **同骨架跨度真冲突**：同层两条规则的 `skeleton_ranges` 重叠时，按「`priority` 高者 > 命中更具体结构约束者 > 覆盖骨架更长者」保留胜出项。
2. **Pass 1/2 跨层相邻平级共存**：例如「導入しようとしていた矢先に」中，Pass 1 的 `〜(よ)うとする` 与 Pass 2 的 `〜矢先に` 骨架不重叠，作为独立扁平对象并存，通过 `related_occurrence_ids` 记录引用关系。
3. **Pass 3 呼应框架升级关联**：例如「必ず成功するとは限らない」中，Pass 3 的 `必ず(しも)〜とは限らない` 关联并升级覆盖 Pass 1 的 `とは限らない`（写入 `supersedes_occurrence_ids` / `superseded_by_occurrence_id`），阅读器默认展示完整的呼应框架，被覆盖的子构式不重复铺开。

---

## 5. 正式阅读器呈现设计

正式阅读器接入完全沿用 [M3 气泡、侧栏与抽屉](../explanation_layout.md)、[L11 界面投影](presentation.md)、[L4 显示规范](morphology_display_conventions.md) 及 [L7 主阅读器接入设计](../l7_ui_integration_design.md) 的视觉与组织规范，不新增独立浮窗，不改变正文胶囊切分与标准阅读行距。

### 5.1 呈现底线与文案红线（正式准入约束）
所有面向阅读器用户的可见文本、标签与布局必须同时满足以下三条底线：

1. **不得暴露内部信息**：
   - 严禁出现系统分层与模块编号（`L4`、`L7`、`L8`、`L9`、`Pass 1/2/3`、`G1–G7`）、引擎与标注体系名（`GiNZA`、`UniDic`、`UD`）、规则与数据标识（`rule_id`、`concept_id`、`DepClass`、`QuoteScope`、`same_lemma`、`observed`、`candidate`、`skeleton`、`argument`、`tail`）以及 UD 边标签（`obj`、`obl`、`acl`、`advcl`、`fixed`）。
   - 规则编写者的工程备注（如“GiNZA 常将其拆为动宾”“在 Pass 3 升级为……”“前接意向形时归属 G3”）归入规则源的 `dev_notes` 字段，编译时剥离，禁止写入面向用户的词条正文。
2. **去繁就简，严禁字段间实质重复**：
   - **规范型与功能名分离**：规范型（`canonical_form`）独占日语构式形式（如 `〜について`）；功能标题（`function_title`）仅写简短纯中文功能名（如 `主题与对象`），禁止采用「主题与对象（〜について）」这类括号重复形式。
   - **形态变化与语义解说分离**：构式的变体形式（如连体形、对比提示、口语缩约）与尾部外延活用仅在词头形态栏呈现一次；语义摘要只阐述语法意义与本句语境功能，禁止在摘要末尾拼接“当前变体：……”“尾部实际活用：……”。
   - **句中构成单一表达**：本句的实际槽位组合由单一的「句中构成」行承载，不再并排堆砌“代入公式框 + 骨架组成小格子 + 接续高亮表”三套近似内容。
   - **多义判定静默落位**：语义分支已唯一确定时，直接以该分支释义作为摘要正文，不额外显示“语义分支判定 / 主选”外框；仅在存在合法未消歧义项时，采用与 `ReaderMorphologyEntry.vue` 一致的单字「候选」标签与折叠备选项。
3. **不得出现英文括号注释、对话体提示或内部规范自白**：
   - 所有界面标题与标签使用简洁全中文（如「构式」「接续」「用法」「辨析」「例句」「候选」）；禁止出现「构式骨架 (Skeleton)」「骨架组成元素（内部扁平 · 非递归）」「学校语法接续条件（高亮当前命中）」「主题/对象(について)」「请点击查看……」等工程注释或对话式文案。
   - 符号写法统一遵循 [L4 显示规范](morphology_display_conventions.md#名称与文字的编写约定)：并列用全角 `／`、组合用 `＋`、演变用 ` → `、同类属性分隔用 ` · `、正文引用日语形式用 `「」`，不用半角 `+` 或 `[...]` 占位括号。

> **针对现有原型 `rules.json` 的审计基线（迁移前必须完成清洗）**：
> - 60/60 条规则的 `entry.title` 均以括号重复了 `canonical_form`（需剥离括号日语形，仅留纯中文功能名）；
> - 7 条规则的 `dynamic_summary_template` 硬拼 `{variant_note}`、17 条硬拼 `{tail_note}`（需移出摘要，交由词头右栏形态区统一展示）；
> - 10 余条 `usage_notes` 直接包含 `GiNZA`、`obj`、`UD advmod`、`Pass 1/3`、`G1/G3/G6`、`same_lemma` 等内部实现说明（需拆迁至规则侧 `dev_notes`）；
> - 53 种 `variant_tag` 与 46 条 `refined_role_label` 存在「主题对比(については)」「主题/对象(について)」类括号拼接（需拆为结构化短标签，如变体仅标 `对比提示`、角色仅标 `主题对象`）。

### 5.2 从实验检查器到正式阅读器的重塑映射（对齐 L7 整合范式）
参照 [l7_ui_integration_design.md](../l7_ui_integration_design.md) 将 `l7-inspector.html` 精简接入主阅读器的组织逻辑，实验检查器中的元素按以下规则重塑进入正式阅读器：

| 实验检查器元素（`ginza-dependency-viewer.html`） | 正式阅读器落位与形态 | 重塑原则 |
| :--- | :--- | :--- |
| 顶部 L9 构式胶囊带 + 弧线图构式托盘 | **取消常驻条**；收束为正文焦点柔和联动高亮 + 双击全宽「语法结构图」协同 | 保持正文干净，遵循 L7「无 / 仅焦点」原则，不增加常驻视觉噪音与多余工具栏开关 |
| `G1–G7` 彩色徽章、`Pass 1–3`、`JLPT` 药丸堆砌 | **词头右栏普通中性文字**（全中文分类 + 语体，如 `复合格助词`、`复合谓语 · 书面`） | 对齐 `TooltipPanel` 第三栏与 `ReaderExplanationBubble` 双栏 Header 风格，不使用彩色药丸；JLPT 仅作词条元数据供后续筛选统计 |
| 代入公式框 + 骨架组成格子 + 变体/尾活用胶囊 | **合并为词头形态行 + 单行「句中构成」交互芯片** | 同一信息只呈现一次；句中构成沿用 `ReaderSyntaxPanel` 芯片风格，悬停联动高亮正文对应区间，点击切换焦点 |
| 「语义分支判定」独立区块 | **直接输出至释义正文；仅多义未定时附「候选」折叠区** | 与 `ReaderMorphologyEntry.vue` 视觉与交互完全一致 |
| 「学校语法接续条件（高亮当前命中）」 | **精简为「接续」小节（1–3 行紧凑列表，当前本句项左侧轻强调条）** | 仅在 `panel`/`sheet` 展示，悬浮气泡 `modal` 省略 |
| 内部对象审计、坐标区间、匹配证据、反例轨迹、原始 JSON | **完全移出正式阅读器**（仅保留于独立检查器与规则维护工作台） | 严格守住不暴露内部信息的底线 |

### 5.3 正式阅读器容器排布与路由规则

#### (1) 右侧固定栏（`panel`）与底部抽屉（`sheet`）分区组织
在 `ReaderDocumentView.vue` 现有的「词典 / 活用 / 接续 / 语法」四分区基础上，沿用统一的 `.dock-section-title`（`13px`, `600`, 中性灰）+ `20px` 内边距 + `#dce1e8` 底部分隔线样式，按正文点击命中角色动态决定首屏顺序：

```text
情形 A：点击命中构式本体（skeleton）或构式尾活用（tail_inflection）
├── 1. 构式（首屏焦点；若已被外层呼应框架覆盖，默认呈现完整呼应框架）
│   ├── 双栏 Header（复用 ReaderExplanationBubble 固定态头部布局）
│   │   ├── 左栏：功能名（如「必然否定」）＋ 规范型（如「〜わけではない」）
│   │   └── 右栏（左细竖线分隔）：构式类型 · 语体（如「复合谓语 · 通用」）
│   │                         ＋ 实际形态演变（仅当本句存在变体或尾活用时显示，
│   │                            如「わけではなかった · 过去」；与规范型一致时省略）
│   ├── 句中构成（单行交互片段，复用 ReaderSyntaxPanel 芯片规范）
│   │   └── 例：［嘘をつく］ ＋ ［わけではなかった］（非连续用「…」连接两端）
│   │       悬停高亮正文对应片段；点击引数片段切至该成分查询
│   ├── 释义（单段纯净语境解说；多义未消歧时附单字「候选」与折叠备选义项）
│   ├── 接续（紧凑列表，无冗余括号说明；命中项以左侧 2px 强调条标示）
│   ├── 用法与辨析（有内容时按需渲染；极简短句，无内容则不占空块）
│   ├── 例句（最多 2 条，直接复用 DictionaryExamples.vue）
│   └── 关联构式（仅当存在平级关联或外层呼应框架时，底部单行跳转项，如「呼应框架：決して〜ない →」）
├── 2. 活用（仅点击尾部外延 L4 活用时按需保留；被 shadowed_l4_operator_ids 屏蔽的内部伪活用不展示）
├── 3. 词典（退居构式之后，供按需查阅字面词义；无可用词典词条时遵循 L7 规范隐藏词典选择条）
└── 4. 语法（ReaderSyntaxPanel.vue：文节构成 / 词组构成，角色名消费纯净全中文 refined_role）

情形 B：点击命中构式引数区间（argument，如「環境問題について」中的「環境問題」）
├── 1. 词典（维持常规词汇查询为主首屏，不喧宾夺主）
├── 2. 活用 / 接续（如该引数本身为活用词，维持常规展示）
└── 3. 语法（ReaderSyntaxPanel.vue）
    ├── 文节构成 / 词组构成
    └── 语法解说槽位（<slot name="grammar-explanation" />）：单行紧凑入口
        例：「构式　〜について · 主题与对象 →」（悬停高亮构式本体，点击切至该构式说明）
```

#### (2) 悬浮气泡（`modal`）紧凑排布
复用 `ReaderExplanationBubble` 悬浮态尺寸约束（`width: min(310px, calc(100vw - 24px))`），仅保留三层最小信息，避免气泡超高遮挡正文：
1. **双栏 Header**：左栏「功能名 + 规范型」｜右栏「构式类型 +（必要时）本句实际形态演变」；
2. **单行句中构成**：本句槽位片段（如 `環境問題 ＋ について`）；
3. **一句本句释义**：单义或已判定分支的一句话中文解说（未消歧仅附「候选」微标）。
接续表、用法、近义辨析与例句在固定栏/抽屉展开查看，不塞入悬浮气泡。

#### (3) 正文高亮、内部箭头取代与 L7 全宽「语法结构图」协同
- **正文范围高亮（不增设构式下方托盘）**：不改变现有词典胶囊切分，也**不在正文叠加层或结构图下方新增额外的构式托盘层**；构式仅通过范围高亮与查词/解释面板体现。焦点激活构式时，本体区间使用柔和强调底色与下划线（非连续呼应框架同步高亮两端），直接关联的引数区间使用浅虚线底边轻标；悬停侧栏「句中构成」芯片时同步聚焦正文对应片段。
- **直接取代覆盖骨架的内部关系箭头**：UD 在构式骨架内部（如 `わけ→には→いかない`、`こと→が→できた`、`を→もと→に`、`に→ほか→ならない`）产出的碎片化依存箭头缺乏可读语法意义，因此在正文叠加层与双击全宽「语法结构图」的统一句法边构建中：
  1. **屏蔽骨架内部边**：源文节与目标文节均落于同一构式骨架（含尾部外延活用）内部的 UD 关系箭头一律移除，不再绘制无意义的碎片箭头；
  2. **保留并精化骨架与内容/外层之间的边**：前接内容/引数指向构式骨架的边、以及构式整体指向外层主辞/谓语的边予以保留，并优先采用 L9 纯净中文 `refined_role`（如 `主题对象`、`评价立场`、`消极原因`、`例外排除`）替代粗糙的通用格/从句标签；若原骨架内存在多条重复出边，仅保留主干一条。
- **从句折叠**：双击全宽「语法结构图」（`SyntaxStructureDiagram.vue`）与范围托盘消费 `clause_folding_hint`，合并功能谓语造成的机械双层从句（如 `導入しようとしていた` 与外层从句合并）。

---

## 6. 预制存储与管理 JSON 格式（源目录分治与编译契约）

参照 L4 成熟配置体系（[L5 活用规则与配置维护](morphology_configuration.md) 与 [L6 词条、用法与解说资源](entries.md)），将当前原型阶段单一的 `configs/unidic-nlp/constructions/rules.json` 演进为**「规则源与词条源解耦维护 + 单一词表约束 + 静态编译双产物」**的正式管理结构。

### 6.1 目录规划与编译管线

```text
configs/unidic-nlp/constructions/
├── source/                           # 唯一人工维护与规则工作台读写入口
│   ├── schema_registry.json          # 枚举、DepClass、排除项、角色与用户侧中文分类名单一定义源
│   ├── rules/                        # 纯识别规则（匹配拓扑、机器分支条件与维护备注 dev_notes）
│   │   ├── g1_postpositions.json
│   │   ├── g2_connectives.json
│   │   ├── g3_predicates.json
│   │   ├── g4_correlatives.json
│   │   ├── g5_adnominal.json
│   │   ├── g6_discourse.json
│   │   └── g7_collocations.json
│   ├── entries/                      # 纯面向用户的教育语法词条（不含任何机器条件与工程备注）
│   │   ├── g1_postpositions.json
│   │   ├── g2_connectives.json
│   │   ├── g3_predicates.json
│   │   ├── g4_correlatives.json
│   │   ├── g5_adnominal.json
│   │   ├── g6_discourse.json
│   │   └── g7_collocations.json
│   └── regression/                   # 规则自带的正/反例回归测试集
│       └── cases.json
├── compiled/                         # 由 scripts/build_construction_catalog.py 生成的运行产物
│   ├── construction_matcher.json     # Rust readux-nlp 编译期嵌入：纯匹配规则与轻量标签
│   ├── construction_entries.json     # 前端阅读器消费：按 entry_id 索引的纯净用户词条包
│   └── manifest.json                 # schema、catalog_revision、内容哈希与统计清单
└── rules.json                        # [原型过渡文件] 迁移至 source/ + compiled/ 后移除
```

**动静分离与缓存收益**：
1. 规则与词条分离维护，支持多条规则（如地域/书面变体或同概念构式）复用同一 `entry_id`；
2. Rust 分析输出 `ConstructionOccurrence` 不再将整段 `usage_notes`、`contrast_notes`、`examples`、`connections` 文本复制到每个句子实例中，消除 `CompleteUnit` 磁盘缓存（`cache-v2.sqlite`）中的百倍文本冗余；
3. `manifest.json` 输出的 `catalog_revision`（内容摘要哈希）与 `construction::SCHEMA` 一并纳入 `AnalysisEngine::complete_cache_digest()`，对齐 [L7 双层缓存版本校验](../l7_ui_integration_design.md#22-版本标识与缓存失效策略)。

### 6.2 单一词表注册文件（`source/schema_registry.json`）
供编译器、Rust 校验与规则工作台共同消费，消除前后端硬编码枚举漂移：

```json
{
  "schema": "readux.construction-registry.v2",
  "categories": {
    "compound_postposition": { "code": "G1", "user_label": "复合格助词", "default_pass": "pass1_local_core" },
    "clausal_connective":    { "code": "G2", "user_label": "从句接续",   "default_pass": "pass2_cross_bunsetsu" },
    "functional_predicate":  { "code": "G3", "user_label": "复合谓语",   "default_pass": "pass1_local_core" },
    "correlative_frame":     { "code": "G4", "user_label": "呼应框架",   "default_pass": "pass3_correlative_frame" },
    "adnominal_quotation":   { "code": "G5", "user_label": "连体同位",   "default_pass": "pass1_local_core" },
    "discourse_connective":  { "code": "G6", "user_label": "话语接续",   "default_pass": "pass1_local_core" },
    "idiomatic_collocation": { "code": "G7", "user_label": "惯用搭配",   "default_pass": "pass2_cross_bunsetsu" }
  },
  "variant_labels": {
    "adnominal": "连体形",
    "topic_contrast": "对比提示",
    "additive": "追加提示",
    "colloquial_contraction": "口语缩约",
    "literary": "书面形式",
    "conditional": "条件形"
  },
  "dep_classes": ["any_connected", "case_or_fixed", "adnominal_or_compound", "nominal_modifier", "argument_to_predicate", "clause_initial"],
  "antecedent_kinds": ["nominal", "clause", "verb_past", "sahen_nominal_no", "verb_volitional", "verb_irrealis", "verb_continuative", "clause_negative"],
  "exclusions": [
    "exclude_skeleton_verb_with_obj",
    "exclude_antecedent_pos:",
    "exclude_trailing_surfaces:",
    "require_clause_initial",
    "exclude_preceded_by_case_ni",
    "exclude_antecedent_volitional",
    "exclude_if_followed_by_noun",
    "exclude_followed_by_case_wo_ga"
  ]
}
```

### 6.3 规则源格式（`source/rules/*.json`）
协议版本：`readux.construction-rules-source.v2`。规则文件只承载**识别匹配条件、机器分支判定与维护备注**，不含任何大段面向用户的释义文本：

```json
{
  "schema": "readux.construction-rules-source.v2",
  "category": "compound_postposition",
  "rules": [
    {
      "id": "g1.ni_tsuite",
      "entry_id": "construction.ni_tsuite",
      "pass": "pass1_local_core",
      "priority": 100,
      "status": "reviewed",
      "matcher": {
        "kind": "local_skeleton",
        "anchors": { "fixed_surfaces": ["について"], "lemmas": ["つく", "就く", "付く"] },
        "skeleton": [
          { "name": "case_ni", "role": "particle", "alternatives": [[{ "surfaces": ["に"] }]] },
          { "name": "verb_tsuku", "role": "core", "alternatives": [[{ "surfaces": ["つい", "就い", "付い"] }]] },
          { "name": "conn_te", "role": "particle", "alternatives": [[{ "surfaces": ["て"] }]] },
          {
            "name": "outer_mod",
            "role": "optional_particle",
            "optional": true,
            "alternatives": [
              [{ "surfaces": ["の"], "variant_id": "adnominal" }],
              [{ "surfaces": ["は"], "variant_id": "topic_contrast" }],
              [{ "surfaces": ["も"], "variant_id": "additive" }]
            ]
          }
        ],
        "antecedent": { "accept": ["nominal"], "dep_class": "case_or_fixed", "expand": "phrase" },
        "exclusions": ["exclude_skeleton_verb_with_obj"],
        "shadow_l4_inside": true,
        "clause_folding": false,
        "refined_role": "主题对象"
      },
      "branch_rules": {
        "connections": [
          { "branch_id": "nom_no", "when": "variant:adnominal" },
          { "branch_id": "nom", "when": "nominal" }
        ],
        "senses": []
      },
      "dev_notes": [
        "exclude_skeleton_verb_with_obj 用于拦截带直接宾语的实义动词用法（如「席につく」之外的动宾结构）。"
      ]
    }
  ]
}
```

**相对原型的关键收敛**：
- 变体使用 `variant_id` 引用 `schema_registry.json` 的统一中文标签，消除散落重复的括号字符串（如 `主题对比(については)`）；
- 精化角色 `refined_role` 仅写纯中文句法角色（如 `主题对象`），去除括号构式重复；
- 接续与多义的机器触发条件（`when`）从词条侧迁回规则侧 `branch_rules`，保证词条文件完全无机器逻辑；
- 工程备注统一沉淀到 `dev_notes`，编译生成 `construction_entries.json` 时彻底剔除。

### 6.4 面向用户的教育语法词条源格式（`source/entries/*.json`）
协议版本：`readux.construction-entries-source.v2`。每个字段对应正式阅读器中的唯一视觉位置，职责互不重叠：

```json
{
  "schema": "readux.construction-entries-source.v2",
  "entries": [
    {
      "id": "construction.ni_tsuite",
      "canonical_form": "〜について",
      "function_title": "主题与对象",
      "category_label_override": null,
      "register": "通用",
      "jlpt": "N4",
      "composition_pattern": "{antecedent} ＋ {skeleton}",
      "summary": {
        "generic": "标示谈论、调查、思考或说明所围绕的主题与对象。",
        "contextual_template": "以「{antecedent}」作为谈论、调查、思考或说明所围绕的主题与对象。"
      },
      "senses": [],
      "connections": [
        { "id": "nom", "text": "名词 ＋ について" },
        { "id": "nom_no", "text": "名词 ＋ についての ＋ 名词" }
      ],
      "usage_notes": [
        "多搭配「話す・考える・調べる・説明する」等言说、思考或调查类谓语。",
        "修饰后续名词时用「〜についての」；表对比或追加时可加「は／も」。"
      ],
      "contrast_notes": [
        "「について」侧重对象本身；「に関して」偏书面且涵盖外围相关领域；「に対して」强调动作指向对象或对比关系。"
      ],
      "examples": [
        { "ja": "環境問題について調査を行った。", "zh": "就环境问题开展了调查。" }
      ],
      "review_status": "reviewed"
    }
  ]
}
```

多义构式（如 `〜(よ)うとする`、`〜ため`、`〜以上`）的 `senses` 结构如下（每项包含 `id`、`title`、`generic`、`contextual_template`，命中单支时直接取该支的 `contextual_template` 作为正文释义，未消歧时取主支并折叠列出其余 `senses`）：

```json
"senses": [
  {
    "id": "attempt",
    "title": "尝试与企图",
    "generic": "表示主体正试图实施某一动作。",
    "contextual_template": "表示主体正试图实施「{antecedent}」这一动作。"
  },
  {
    "id": "about_to",
    "title": "即将发生",
    "generic": "用于非意志变化，表示某事即将发生。",
    "contextual_template": "表示「{antecedent}」这一自然变化即将发生。"
  }
]
```

**词条各字段职责与防重复契约**：

| 字段 | 正式 UI 唯一落位 | 编写与校验约束 |
| :--- | :--- | :--- |
| `canonical_form` | 词头左栏（日文规范形） | 仅写规范日语形式，多并列形用全角 `／` |
| `function_title` | 词头左栏（中文功能名） | 2–8 字纯中文功能名；禁止括号重复日语形式 |
| `category_label_override` | 词头右栏（默认取 `schema_registry` 的 `user_label`） | 仅特殊子类覆盖（如框式敬语覆写为 `敬语框架`） |
| `register` | 词头右栏（仅非「通用」时附加，如 `书面`、`敬语`） | 限定集合：`通用`、`书面`、`口语`、`敬语`、`正式` |
| `jlpt` / `review_status` | 后台管理、筛选与学习统计元数据 | **不直接渲染在阅读气泡与侧栏词头** |
| `composition_pattern` | 句中构成单行展示 | 使用全角 `＋` 或 `…` 连接槽位，禁用 `[...]` 与半角 `+` |
| `summary` / `senses` | 释义正文（`modal` 仅此段） | 只写语义功能；禁止拼入变体标签、尾活用或内部术语 |
| `connections` | 接续区（仅 `panel`/`sheet`） | 1–3 条简洁接续式，不含机器条件字段 |
| `usage_notes` / `contrast_notes` | 用法与辨析区（仅 `panel`/`sheet`，空则隐藏） | 每条 1–2 句纯学习者语言，严禁工程实现说明 |
| `examples` | 例句区（复用 `DictionaryExamples.vue`） | 1–2 条日中双语例句，体现本构式核心语境 |

### 6.5 回归用例库格式（`source/regression/cases.json`）与编译期强制校验
为使 `cargo test` 与可视化规则工作台共用同一回归基线，用例库采用统一声明：

```json
{
  "schema": "readux.construction-regression.v1",
  "cases": [
    {
      "id": "pos.ni_tsuite_01",
      "kind": "positive",
      "text": "環境問題について、市民に対して調査を行い、その結果をもとに報告書をまとめた。",
      "expect_rules": ["g1.ni_tsuite", "g1.ni_taishite", "g1.wo_moto_ni"],
      "forbid_rules": []
    },
    {
      "id": "neg.ijou_num_01",
      "kind": "counter",
      "text": "昨日は5人以上が集まり、大きな机の上で本を読んだ。",
      "expect_rules": [],
      "forbid_rules": ["g2.ijou", "g2.ta_uede"],
      "notes": "数量基准与空间实名词反例，要求零误报。"
    }
  ]
}
```

**编译器（`scripts/build_construction_catalog.py`）强制校验清单**：
1. **结构与引用完整性**：`rule.id` 全局唯一；每个 `entry_id` 在 `source/entries/` 中存在；`branch_rules` 引用的 `branch_id` 在对应 `entry.connections` / `entry.senses` 中存在；Pass 3 引用的 `head_rule_ids` / `tail_rule_ids` / `supersedes_tail_rule_ids` 均有效；模板占位符均已由对应规则的槽位声明。
2. **锚点完备性**：每条 `local_skeleton` 规则至少声明一个编译期锚点；`tail_inflection_slot` 必须指向有效骨架槽位。
3. **用户文案纯净度检查（阻断编译失败）**：
   - 扫描 `source/entries/*.json` 与 `refined_role` / `variant_labels` 中所有用户可见文本；
   - 拦截内部术语黑名单（`GiNZA`、`UniDic`、`UD`、`L4/L7/L8/L9`、`Pass 1/2/3`、`G1–G7`、`obj/obl/acl/advcl/fixed`、`same_lemma`、`QuoteScope`、`DepClass`、`observed/candidate`、`skeleton/antecedent/consequent`）；
   - 拦截额外英文括号注释（如 `(Skeleton)`、`(about_to)`）与对话体/自白短语（如“请点击”“本条不归入”“内部扁平”）；
   - 拦截 `function_title` 重复包含 `canonical_form` 核心词面或括号日语形；
   - 拦截 `contextual_template` 残留 `{variant_note}` / `{tail_note}`。

### 6.6 运行时分析产物轻量化演进（`ConstructionOccurrence` v2）
正式接入阅读器前，将运行时 `ConstructionOccurrence` 收束为**纯本句实例数据**，静态教育语法词条由前端投影层（`src/reader/construction/model.ts`）按 `entry_id` 从 `construction_entries.json` 读取并即时合成：

| 类别 | 保留在 Rust `ConstructionOccurrence`（写入缓存） | 移交前端 `construction_entries.json`（按 `entry_id` 索引） |
| :--- | :--- | :--- |
| 身份与索引 | `id`、`rule_id`、`entry_id`、`pass`、`category`、`status` | `canonical_form`、`function_title`、`register`、`jlpt` |
| 坐标与槽位 | `skeleton_ranges`、`full_span_range`、`morpheme_indices`、`slots`（含 `name`/`role`/`surface`/`char_range`） | `composition_pattern`（由前端按本句 `slots` 渲染） |
| 形态与分支判定 | `variant_ids`、`tail_inflection`、`matched_connection_id`、`resolved_sense_id`、`candidate_sense_ids` | `summary`、`senses`、`connections`、`usage_notes`、`contrast_notes`、`examples` |
| 跨层协同 | `related_occurrence_ids`、`supersedes_occurrence_ids`、`superseded_by_occurrence_id`、`shadowed_l4_operator_ids`、`clause_folding_hint`、`refined_role` | — |

---

## 7. 规则查看、整理与编辑工作台（内部维护工具）

为支撑后续 150–300 条构式规则的持续扩展与回归整理，规则工作台已先期置入 [ginza-dependency-viewer.html](../../experiments/ginza-dependency-viewer.html)（「规则管理」标签页，源码见 [construction_rules_workbench.js](../../scripts/construction_rules_workbench.js) 与 [construction_rules_workbench.css](../../scripts/construction_rules_workbench.css)），确立以下交互形态供正式内部维护工具沿用：

1. **三种整理视角**：
   - **规则工作台（三栏联动）**：左栏按 G1–G7 / Pass 1–3 / 匹配拓扑 / JLPT 分组与检索（支持 `↑`/`↓` 连续巡检）；中栏展示交互式矢量 SVG 匹配拓扑图（`local_skeleton` 槽位链、`collocation` 格框架弧线、`correlative` 同引号域呼应桥）与结构化规则/词条面板；右栏提供正式阅读器 `Panel` / `Modal` 双态词条实时预览及语料命中/反例拦截/跨层引用/Schema 校验面板。
   - **整理总表**：全量规则横向高密度巡检表，支持多列排序与覆盖盲区/反例拦截/多义分支/尾活用筛选。
   - **锚点与冲突**：按 `CompiledCatalog` 编译期倒排索引聚类共享锚点规则，按 `priority` 降序标示同层竞争与跨层关联。
2. **浏览态与编辑态分离**：
   - 默认只读浏览态以规范排版呈现（不平铺禁用输入框），仅展示已生效的锚点、排除条件与语义分支；
   - 进入编辑态后就地切换为结构化表单，支持 7 类标准构式模板新建、槽位增删移、变体分支编辑、排除条件矩阵勾选、占位符一键插入、JSON 双向应用、行级基线 Diff 与还原导出。
3. **接入正式存储源后的演进**：切换为直接读写 `configs/unidic-nlp/constructions/source/` 下的分拆文件，并联动 `build_construction_catalog.py` 实时反馈文案红线校验与回归用例通过率。

---

## 8. 当前落地状态与后续扩展方向

### 8.1 已完成正式接入与全域扩充基线（v1.2）
1. **正式分治源目录、全域规则扩充与红线校验**：[configs/unidic-nlp/constructions/source/](../../configs/unidic-nlp/constructions/source/schema_registry.json) 已从 60 条基线扩充至 **229 条审定规则、229 条纯学习者词条与 59 条回归用例**（`G1` 复合格助词 37 条、`G2` 从句接续 69 条、`G3` 复合谓语与框式敬语 49 条、`G4` 呼应/比较/分裂/并列框架 30 条、`G5` 连体同位 7 条、`G6` 话语接续 24 条、`G7` 惯用搭配 13 条）；[build_construction_catalog.py](../../scripts/build_construction_catalog.py) 支持 `reusable_slots` 编译期展开、`clause_relation_kinds` / `consequent_kinds` / `bi_anchor` 校验与文案红线阻断校验。
2. **Rust 引擎原语升级（`ALGORITHM_REVISION = 3`）与统一复句关系层**：[construction.rs](../../crates/readux-nlp/src/construction.rs) 实现 `quoted_span` 成对引号域前接、动态锚点前溯窗口、`optional_quote_bridge` 引述桥一体化吸收（`というわけだ／というわけではない／ってわけだ／ということだ` 消除与 `G5` 割裂）、22 类精细 `antecedent_kinds` 与连体桥跳过（支持 `ところだ` 三体貌与 `ことがある` 经历/偶发精准分义）、完备化尾部 L4 外延活用、Pass 3 通用双端点 `bi_anchor` 匹配器、无 GiNZA 有界回退，以及贯通 L9 `G2`/`G4` 与 L4 基础接续助词的 12 类 `ClauseRelationRef` 输出；新增真实 UniDic 端到端回归测试 [l9_construction_regression.rs](../../crates/readux-core/tests/l9_construction_regression.rs)。
3. **前端投影、L4/L7 跨层协同与双阅读器集成**：
   - [src/reader/construction/](../../src/reader/construction/index.ts) 与 [src/types/nlp.ts](../../src/types/nlp.ts) 接入 `ClauseRelationKind`、`projectUnitClauseRelations` 与 `getClauseRelationLabel`，完成全局坐标投影、情形 A（本体/尾活用命中、呼应框架自动升级）与情形 B（引数紧凑入口）解析；
   - [lookupPresentation.ts](../../src/reader/lookupPresentation.ts) 消费 `shadowed_l4_operator_ids` 过滤构式内部伪活用算子，同时保留尾部外延 L4 活用；
   - [syntax/model.ts](../../src/reader/syntax/model.ts)、[syntax/presentation.ts](../../src/reader/syntax/presentation.ts)、[ParagraphSyntaxOverlay.vue](../../src/components/reader/syntax/ParagraphSyntaxOverlay.vue)、[PagedSyntaxOverlay.vue](../../src/components/reader/paged/PagedSyntaxOverlay.vue) 与 [SyntaxStructureDiagram.vue](../../src/components/reader/syntax/SyntaxStructureDiagram.vue) 统一消费 `constructions` 与 `clauseRelations`，在正文叠加层与双击全宽「语法结构图」中移除构式骨架内部碎片 UD 箭头、按 `refined_role` 与 L4 复句细化结果精化外部及从句连线标签，并按 `clause_folding_hint` 折叠机械双层从句。

### 8.2 后续演进方向
1. **多体裁长语料精度迭代**：结合带 GiNZA 的真实小说、新闻、社论与学术书库语料持续抽检 229 条规则与 12 类复句细化的长尾误报/漏报，并补齐书面文言残存长尾构式（如 `〜んがために`、`〜にあたらない`、`〜にたえない`、`〜を禁じ得ない`）。
2. **规则工作台直连分拆源**：将独立维护工作台（`construction_rules_workbench.js`）演进为直接读写 `source/` 分拆文件（含 `$ref` 槽位宏与 `bi_anchor` 表单），并联动 `build_construction_catalog.py` 实时反馈红线校验与回归通过率。
3. **L8 / L10 上下游衔接**：与 L8 单格助词语义细分/助词叠加栈及 L10 语境消歧层对接 `Candidate` 候选列表与复句语义标签。
