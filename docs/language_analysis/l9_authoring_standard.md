# L9 构式、句法关系与连续活用编写规范

更新日期：2026-12-14。本文为 L9 统一句级语法解释层（`configs/unidic-nlp/constructions/source/`）的独立编写与审阅规范，面向子域 A（`G1–G7`）、子域 B/D（`R1–R2`）与子域 C（`E1`）的规则设计、跨层边界划分、词典级解说文案体例及界面呈现对齐约束。总体架构与协议见 [L9 统一句级语法解释架构设计与实施记录（v2.0）](l9_unified_grammar_design_and_plan.md)，源文件字段说明见 [constructions/source/README.md](../../configs/unidic-nlp/constructions/source/README.md)。

---

## 一、体系分层与跨层归属边界

L9 消费 L4 与 L7 的已有分析产物，不替代底层词法活用机与基础依存边界。编写或修订规则时须遵守以下四层职责边界：

| 层级 | 负责对象 | 边界与禁止事项 |
| :--- | :--- | :--- |
| **L4（活用状态机）** | 词内活用变化、补助动词链、焦点插入与紧邻否定延续（如 `copula_de` + `insertion`（`は/も/さえ/こそ`）+ `negative` 构成的「なさそうでもない」「静かでもない」）。 | 能由 L4 形成单一连续活用链的形态（含 `copula_de_focus`、`若くはない` 等 `insertion`），应留在 L4；[structure.rs](../../crates/readux-nlp/src/phrase/structure.rs) 对谓语文节内部夹在助动词之前的插入助词及 [case_relations.rs](../../crates/readux-nlp/src/phrase/structure/case_relations.rs) 对全量落入 L4 `insertion` 的标记不再生成 `BasicCaseRelation`。 |
| **L7（基础句法结构）** | 规范文节、引号域（`QuoteScope`）、小句层级、修饰/并列/格关系拓扑与短标签底座。 | 负责边拓扑与短标签归属；L9 子域 B 对粗粒度边作语义细分，但不改动 L7 的合法拓扑边界。`case_relations.rs` 同步排除紧接 `て`/`で` 后的 `は` 及已建 `ClausalAdverbial` 的 `の`/`ん` 重复标记。 |
| **L9 子域 A（`G1–G7`）** | 多词固定构式、复合接续、框式谓语、非连续呼应与惯用搭配；以及 UniDic 拆分后需整体吸收的高频复合功能词（如名词后让步「〜だって」`g1.datte`、`〜はともかくとして` `g1.wa_tomokaku`）。 | 仅对骨架内部存在词法误拆的多词功能单元设置 `shadow_l4_inside: true`；不得用子域 A 替代常规单步 L4 活用或一般格助词。存在字面拆分可能的构式应配置 `idiomatic` / `literal_split` 义项并在 [disambiguation.json](../../configs/unidic-nlp/constructions/source/disambiguation.json) 归入 `fast_local`。 |
| **L9 子域 B / C（`R1–R2` / `E1`）** | 子域 B 对 L7 边提供格细类、助词叠加栈、修饰/从句语义分支与关联 G1/G4 绑定；子域 C 对 L4 连续算子序列做整行分组解释（仅写入 `encloses_operator_ids`）。 | 子域 C 绝不写入 `shadowed_l4_operator_ids`；已由子域 A（`G1/G2/G3/G4/G5/G7`）主导或骨架覆盖的边应由构式抑制或接管，避免双层重复解释与入队（可拆分构式通过休眠缓冲在 `literal_split` 选中后恢复底层关系）。 |

---

## 二、语言学与结构编写约束

### 2.1 子域 A（`G1–G7`）：骨架序列、前接检验与排除条件

1. **多词元骨架必须显式声明词元序列**
   - `skeleton[].alternatives` 中的每个备选项（`Vec<TokenMatcherSpec>`）按词元顺序逐项匹配，不得把多词元固定表达（如 `と・し・て`）错写为多个单词元互斥备选。
   - 对已知存在分词切分差异的写法（如 `ともかく` + `として` 与 `ともかく` + `と` + `し` + `て`），应在同一 `skeleton` 槽位内提供对应的多词元序列或独立可选槽。

2. **前接 `accept` 禁止依赖所属文节属性越权放行助词**
   - [local_pass.rs](../../crates/readux-nlp/src/construction/local_pass.rs) 的 `classify_antecedent_kind` 在判定 `is_nominal_head` 与 `is_pred_head` 时，严格以 `head_m` 自身词性、`ud_pos`、GiNZA 对齐词性及文节主辞归属（`head_morpheme_indices.contains(&head_m)`）为准，禁止因 `head_m`（如格助词「の」、断定助动词「だ」）位于名词性或谓语性文节内部而连带继承 `clause`、`predicate_any` 或 `nominal` 资格。
   - 规则编写不得利用宽泛 `"clause"` 绕过前接形态约束：例如目的构式 `g2.you_ni_purpose` 仅接受 `["verb_dict", "verb_negative"]`；比况比喻构式 `g2.you_ni_simile` 独立建档并接受 `["nominal_no", "adj_na_attributive", "adj_i", "verb_dict", "verb_past", "verb_te_iru", "clause_plain"]`，避免「名詞＋の＋ように＋非感知动词」（如「薔薇のように咥えて」）误落入目的义。
   - 若前接可接受疑问小句（如「好きかどうかはともかくとして」），应在 `antecedent.accept` 中显式使用已登记的 `"interrogative_clause"` 并配合 `"expand": "clause_or_phrase"`。

3. **高频黏着固定表达与互斥边界**
   - 当 UniDic 将高频黏着词拆分为「助动词＋助词」（如名词后「女同士だって」切为 `だ + って`）时，应建立高优先级独立构式规则（如 `g1.datte`、`priority: 120`、`shadow_l4_inside: true`），同时在近形规则 `g1.tte_topic` 中配置 `exclude_preceded_by_surfaces:だ` 实现显式互斥。
   - 对只在句中充当接续/提示而不在句末作独立谓语的功能项，使用 `require_non_sentence_final` 排除句末位置；全部新增 `antecedent_kinds` 与 `exclusions` 必须先在 [schema_registry.json](../../configs/unidic-nlp/constructions/source/schema_registry.json) 登记。

### 2.2 子域 B（`R1–R2`）：UD 依存、词性校验、反空泛兜底与无谓语约束

1. **严禁以覆盖率或检查指标为目的编写空泛、错误或无条件兜底规则**
   - 禁止在 `r1_case_and_stacks.json` / `r2_clause_and_mod.json` 编写空匹配（`match: {}`）、无格/引述锚点校验的宽泛 `min_layers: 2`、无形态/句末排除约束的通用 `clausal_adverbial` 兜底规则。
   - [lexicon.rs](../../crates/readux-nlp/src/construction_relations/lexicon.rs) 的 `classify_particle_layer` 必须校验 `pos0`（限定助词或明确认可的口语引述/接续/终助形式），绝不将助动词（如 `だろ`/`た`/`ない`）或其他非助词成分默认归类为 `"格关系"`；引用助词「と」（含 `としか` 等引用叠焦）必须归为 `quotative`（引述标记），不得混同为共同格关系。
   - [builders.rs](../../crates/readux-nlp/src/construction_relations/builders.rs) 未命中任何专有关系规则时应返回 `None`，保留 L7 原有句法边与短标签，不得强行构造 `relation.mod.general_dep`（「一般句法关联」「格成分关联」）充数。

2. **区分「真实格助词」与「断定连用形／句末省略」**
   - [construction_relations.rs](../../crates/readux-nlp/src/construction_relations.rs) 在 `eval_atomic_condition` 中提供 `pred_absent`、`pred_present`、`dep_is_root_or_cop`、`marker_is_copula_de` 与 `sentence_final` 原子条件。
   - 编写 `r1.case.*` 分支时，不得无条件假设存在目标谓语（`target_b`）：当 `pred_absent` 成立（如句末省略或倒装「しかも昨日のきょうで。」）或 `marker_is_copula_de & !pred_present` 成立时，必须进入专用的时间背景／句末省略／断定中顿分支（如 `temporal_or_ellipsis`、`ellipsis_or_copula`），禁止落入 `location_action` 兜底分支。

3. **高频副助词建档、构式抑制回退与 G4 呼应关联**
   - 对具有典型程度、比较、方式焦点或限定语义的高频表达（如 `r1.case.hodo`、`r1.case.adverbial_ha`、`r1.stack.quote_focus`），应补齐独立 R1 规则及词条，避免落入通用叠加或无解释状态。
   - 在 `explain_case_relation` 命中规则后，引擎会自动检查 `ConstructionCategory::CorrelativeFrame`（G4）是否覆盖 `representative_range` 并写入 `related_occurrence_id`，使前端可直达对应的呼应框架（如「〜ほど〜ない」`g4.hodo_nai`）而非呈现双层冲突卡片。
   - 当底层 `CaseRelation`/`Modification`/`Coordination`/`BunsetsuDep` 被可拆分构式（`candidate_sense_ids` 含 `literal_split`）抑制或接管时，[construction_relations/mod.rs](../../crates/readux-nlp/src/construction_relations/mod.rs) 通过 `build_relation_explanations_with_dormant` 生成未治理回退条目存入休眠缓冲；若第一阶段构式裁决输出 `literal_split`，则自动恢复底层关系进入第二阶段消歧。
   - **可拆分构式词条约定**：在 `entries/*.json` 中为其 `senses` 配置 `idiomatic` 与 `literal_split`（`title: "非构式拆分"`）两项，阅读器投影层（[unifiedGrammar.ts](../../src/reader/construction/unifiedGrammar.ts)、[constructions.ts](../../src/reader/construction/constructions.ts)）在普通阅读视图中自动隐藏 `literal_split` 候选与已拆分构式。

4. **短标签与子类型受控词表**
   - `short_label` 必须严格取自 `schema_registry.json` 的 `short_labels`（`preserved_l7` / `refined_clause` / `refined_case` / `refined_adnominal`），`default_sense_id` 与 `sense_branches[].sense_id` 对格关系须同步登记于 `case_subtypes`。

### 2.3 子域 C（`E1`）：末算子、活用形（`cForm`）与句末分支划分

1. **禁止将不同终结/接续形态的尾部算子强行合并为单一语义标签**
   - 若连续活用序列末尾既可能是终止/连体形（如「受け止められた。」），也可能是て形接续（如「受け止められて」），原则上应拆分为独立规则（如 `e1.passive_past` 与 `e1.passive_te`），或通过 `sense_branches` 按末算子动态切换。

2. **使用 `sense_branches` 感知末算子、`cForm` 与句末位置**
   - [schema.rs](../../crates/readux-nlp/src/construction/schema.rs) 中 `MorphologyGroupRuleSpec` 支持 `sense_branches: Vec<MorphologyGroupBranchSpec>`，单条分支支持以下匹配条件：
     - `last_op_kinds`：限定序列最后一个命中算子的 `kind`（如 `["past"]` vs `["te_connection"]`）；
     - `last_cforms`：匹配最后词素 UniDic `cForm` 字段前缀（如 `["終止形", "連体形"]`）；
     - `sentence_final`：布尔值，判断最后词素是否位于句末（允许后随终助词及句末标点）；
     - 覆盖字段：`row_label`、`entry_id`、`sense_id`。
   - 示例参考：`e1.causative_passive` 通过 `sense_branches` 在句末或终止/连体形时输出「使役被动」，在 `te_connection` 时输出「使役被动连接」。

### 2.4 代表范围（`representative_range`）与连续源范围（`source_range`）契约

1. **消除跳词断裂（连续 `source_range`）**
   - 在 `explain_case_relation` 中，当 `cr.argument_phrase_id` 为空且 `head_morpheme_range` 与 `marker_ms` 之间存在同文节连续非标点词素时，必须将中间的活用/助动词片段一并纳入 `source_range` 与 `source_morpheme_indices`，不得出现跳过中间词尾的残缺片段。

2. **显式标记词与词干分离（精确 `representative_range`）及从句闭包（`source_range`）**
   - 在 `explain_modification` 中：
     - 对于 `AdnominalClause`（连体修饰句）：`source_range` 消费 `mr.modifier_constituent_ranges` 中包含 `mr.modifier_range` 的完整从句范围（如 `酸素を取り込んだ`），`representative_range` 指向连体谓词自身（`取り込んだ`，不含句中顿号）；当 `representative_range` 落于 `source_range` 内部时，前端 `buildRelationPresentationView` 不再追加重复的 `＋ [marker]` 芯片。
     - 对于带显式助词/助动词标记的 `NoAttributive`、`CaseAttributive`、`ClausalAdverbial`、`CopulaAttributive`、`AppositiveToiu` 与 `AdverbialDirect`：`representative_range` 指向该标记词元（`の`、`て`、`な`、`と`），同时将 `source_range` 收敛至标记之前（`わたし`、`静か`、`のたのた`），消除 `[わたしの] ＋ [の]` 等重复；
     - 仅当不存在显式标记词元（`marker_ms.is_empty()`，如光杆副词或无助词连用形直接修饰）及 `Determiner` 时，`representative_range` 才与 `source_range` 重合，前端据此区分「点击标记词直达完整解释」与「点击修饰词干展示简要提示」。

---

## 三、词典级自然汉语解说体例

L9 `entries/*.json` 对齐《大辞林》等规范日语词典的释义颗粒度与 L4 [显示规范](morphology_display_conventions.md)、[Wiki 编写标准](morphology_rule_authoring_guide.md) 的文风要求，各字段职责严格分离：

### 3.1 各字段职责矩阵

| 字段 | 职责定位 | 编写规范 |
| :--- | :--- | :--- |
| **`function_title`** | 简洁中文功能标题（2–10 字） | 仅写语法功能名，禁止夹带括号假名重复 `canonical_form` 或包含内部后缀。 |
| **`canonical_form`** | 规范日语词头 | 统一使用标准日语形式（如 `〜ように`、`〜はともかく（として）`、`〜で`）。 |
| **`composition_pattern`** | 构成结构模板 | 仅用中文描述与全角 `＋` 连接（禁止半角 `+` 与方括号 `[...]`）。 |
| **`summary.generic` / `summary.contextual_template`** | 核心释义（1–2 句完整中文） | 概括语法语义、语域倾向或基本适用条件；禁止复述上方「句中构成」芯片已呈现的槽位组合。 |
| **`senses[]`** | 多义分项释义 | 与规则 `sense_branches` 一一对应；每项提供精炼 `title`、`generic` 与 `contextual_template`。 |
| **`connections[]`** | 接续规则列表 | 简明列出前接词类与活用形（如 `动词连体形 ＋ ように`），使用全角 `＋`；不得混入机器判定条件字段。 |
| **`usage_notes[]`** | 使用条件与限制 | 使用自然客观的语言学汉语说明语义限定、搭配偏好与语体限制（口语/书面）。 |
| **`contrast_notes[]`** | 近义辨析与易混对照 | 通过具体搭配或典型短例对比语义差异，避免生硬造词或抽象黑话。 |
| **`examples[]`** | 双语例句（建议 2 条） | 完整自然日语原句（`ja`）与准确中文译文（`zh`），禁止残句；多义或含口语缩约词条应分别覆盖。 |

### 3.2 禁用写法与修订对照

1. **废除槽位复述机械模板**
   - 禁止在 `summary.contextual_template` 或 `senses[].contextual_template` 使用「以『{antecedent}』标示『{consequent}』的……」「标示『{source}』为动作『{target}』的……」等与上方「句中构成」芯片高度重复的句型。
   - **正例**：`以实现「{antecedent}」为目标开展后续动作。`、`表示后续动作或状态如同「{antecedent}」一般。`
   - **反例**：`以「{source}」标示动作「{target}」发生的场所。`

2. **禁止空槽位回退失效**
   - 前端 `renderSummaryTemplate`（[unifiedGrammar.ts](../../src/reader/construction/unifiedGrammar.ts)）已约定：凡 `contextual_template` 中引用的任意 `{var}` 在本句为空（如无谓语省略句 `{target}` 为空），将直接回退至对应的 `generic` 释义，防止界面拼接出空引号 `「」`。
   - 编写词条时，必须保证 `summary.generic` 与每个 `senses[].generic` 自身即是一句完整、独立、不依赖 `{...}` 插值的自然中文释义；凡可能出现单端省略的规则（如 R1 格助词），其 `senses[].generic` 与 `contextual_template` 均须自洽。

3. **禁止内部规则描述泄露与生硬术语**
   - 禁止在 `usage_notes` / `contrast_notes` 中写入实现层的规则边界描述（如「排除紧接『する／なる』的复合谓语用法」「不归入本条」「跳过……」等）。
   - 禁止使用非自然自造术语（如「舞台」「存在点」「着点」作为正文解说词；`short_label` 词表中的固定 2 字标签除外）；在 `usage_notes` / `contrast_notes` 中改用「动作发生的场所」「事物存在的地点」「移动到达的目标或结果」等标准汉语语法表述。
   - 严禁出现 `GiNZA`、`UniDic`、`UD`、`L4/L7/L8/L9`、`G1–G7`、`R1/R2`、`E1`、`Pass 1/2/3`、英文依存标签、英文括号注释或对话体自白。

---

## 四、编译校验与当前门禁边界

1. **现行编译器阻断项（[scripts/build_construction_catalog.py](../../scripts/build_construction_catalog.py)）**
   - Schema 与枚举合法性：校验 `schema_registry.json` 注册的分类、短标签、`case_subtypes`、`antecedent_kinds`、`consequent_kinds`、`exclusions`、`registers`、`variant_labels`。
   - 词条静态完整性：校验 `canonical_form`、`function_title`（禁止重复日语形）、`composition_pattern`（禁止半角 `+` 与 `[...]`）、`connections`（禁止半角 `+` 与判定字段）、`examples` 非空且成对、模板占位符 `{...}` 已在对应规则槽位声明。
   - 文案纯净度红线：阻断内部术语（`INTERNAL_TERM_RE`）、英文括号注释（`ENGLISH_PAREN_RE`）与对话体自白（`FORBIDDEN_PHRASES`）。
   - `sense_branches` 透传：编译 `morphology_group_rules` 时透传 `sense_branches` 供引擎读取。

2. **现阶段不纳入编译门禁的编写准则**
   - 本规范第三章关于「禁用『以……标示……』机械模板」「禁止生硬辨析术语（如『舞台』『存在点』）」「禁止自然语言描述的规则排除备注」以及「`usage_notes`/`contrast_notes` 丰度」属于**人工编写与审阅准则**。
   - **暂不**在 `scripts/build_construction_catalog.py` 中新增阻断性文案风格 lint（待后续专项全量清洗既有词条后再行评估是否收紧校验）。

---

## 五、L9 界面呈现对齐原则（供后续 UI 专项参考）

后续优化右侧「语法」面板与阅读器交互时，应遵循以下对齐原则（参照 [ReaderExplanationBubble.vue](../../src/components/reader/ReaderExplanationBubble.vue) 与 [ReaderGrammarPanel.vue](../../src/components/reader/syntax/ReaderGrammarPanel.vue)）：

1. **视觉词头与密度对齐 L4 气泡/停靠区**
   - 统一词头比例、CSS Token、单字状态标签（如「候选」）及 [DictionaryExamples.vue](../../src/components/dictionary/DictionaryExamples.vue) 的例句间距，保持词典、活用与语法三个纵向分区视觉连续，防止按钮与芯片在小宽度侧栏内溢出。

2. **信息主次分层与按需折叠**
   - 首屏优先展示：**词头 + 句中构成芯片（+ 2 层及以上叠加层次）+ 本句核心释义**；
   - 将「接续」「用法」「辨析」「例句」「相关语法」按主次紧凑分层或折叠呈现（例如高频单格助词不默认全量展开长篇辨析与全部例句，避免占据过多垂直高度）。

3. **冗余助词弹窗抑制与单一解释入口**
   - 在分页与滚动双端阅读器中，当停靠栏已针对当前焦点进入 `mode === "full"`（包括 `construction`、`relation` 与 `morphology_group` 三类，由 [shouldSuppressPagedParticlePopover](../../src/reader/paged/syntaxHelpers.ts) 统一判断）时，应抑制重复的内置 `ParticleGrammarPopover`（如避免在 `g4.hodo_nai` 已展开时上方再叠出兜底助词卡），同时保持外部真实词典查词不受影响。
   - 选中正文句法标签或简化正文装饰的代表助词时，通过 `resolveUnifiedGrammarFocus` 与 `l9RelationParticleLookup`（[particleEntries.ts](../../src/grammar/particleEntries.ts)）直接进入对应 L9 完整解释或 `relatedOccurrenceGlobalKey` 关联构式，不回退至无上下文的静态助词表。

---

## 六、误判排查标准流程（SOP）与反馈最小信息

为降低长 JSON 与多轮试错造成的上下文噪音，排查或提交 L9 误判按以下最小契约执行：

1. **用户反馈建议附带的三项最小信息**
   - **完整原句**（保留省略号、引号与相邻上下文）；
   - **当前误判现象**（右侧面板标题、构成片段、叠加层次或弧线短标签）；
   - **运行模式**（桌面 Tauri / Web WASM `?runtime=wasm` / 静态预览 `frontend:dev`，因是否运行 GiNZA 及缓存存储位置不同）。
2. **Agent 排查四步法**
   - **低噪音复现**：运行 `python -X utf8 scripts/inspect_l9_sentence.py "例句"`；涉及 GiNZA 依存切分/标签（如 `advcl`/`mark`/`ccomp`）时加 `--ginza`（经 `stdio` 执行 `analyze` + `enrich`），改过 Rust 源码后加 `--build`；若手头已有缓存 JSON，用 `--json <path>`。禁止直接将 `readux-nlp inspect` 全量输出打入上下文；
   - **定层归因**：先检查 `[L7 Bunsetsu / CaseRelations / Modifications]`（重点排查 `adjustments`、引号域 `QuoteScope`、接续词/助动词是否误入 `connective_morpheme_indices` 或错连 `advcl`），再检查 `[L9 Occurrences / RelationExplanations / MorphologyGroups]` 的 `rule_id`、`particle_stack` 与 `evidence`；
   - **精准查规则**：运行 `python -X utf8 scripts/inspect_json_summary.py --id <rule_id_or_entry_id>` 直接查看对应规则与词条，禁止整文件读取源 JSON；
   - **补用例与联动提醒**：对依赖 GiNZA `dep_label`（如 `advcl`/`ccomp`/`dep`）才能触发的问题，须在 [construction_relations/tests.rs](../../crates/readux-nlp/src/construction_relations/tests.rs) 构造显式单元回归；改完后若涉及浏览器 `?runtime=wasm`，提示重建 `npm run wasm:build` 并清理 IndexedDB `readux-web-vault.v1/unit_cache`。

---

## 七、提交与回归核对清单

新增或修改 L9 规则、词条或底层识别逻辑时，须依次完成以下核对：

1. 运行 `npm run constructions:build` 与 `npm run constructions:check`（若涉及 L4 插入/路径，同步运行 `npm run morphology:build` 与 `npm run morphology:check`）。
2. 在 `configs/unidic-nlp/constructions/source/regression/cases.json` 补充正反例，并同步核对 [l9_construction_regression.rs](../../crates/readux-core/tests/l9_construction_regression.rs) 中端到端断言。
3. 运行静默测试验证：
   - `cargo test -p readux-nlp --lib -q`
   - `cargo test -p readux-core --test l9_construction_regression -q`（若本机运行中的 `readux-nlp.exe` 占用默认 `target/debug/`，使用 `--target-dir target-lookup-review` 隔离运行）
   - `npm run test:ui:quiet` 与 `npx vue-tsc --noEmit`
4. 使用 `python -X utf8 scripts/inspect_json_summary.py --git-diff` 核查 JSON 变更条目数与 ID 分布。
