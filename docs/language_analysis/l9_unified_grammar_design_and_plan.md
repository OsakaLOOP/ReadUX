# L9 · 统一句级语法解释架构设计与实施记录（v2.0）

更新日期：2026-12-14。本文为 L9 统一句级语法解释层现行主文档（承接已归档的 [L9 v1.2 设计](archive/construction_patterns_v1.2.md) 与 [L8 格关系草案](archive/case_dependencies_l8_draft.md)），说明 **L9 定位调整、统一句级语法解释架构（四大正交子域与 v3 运行协议）、构式优先抑制与可逆拆分机制、多形态界面呈现规范及实施状态**。源目录字段规范与校验见 [constructions/source/README.md](../../configs/unidic-nlp/constructions/source/README.md)；语料统计参见 [v3 多体裁复测报告](l9_corpus_audit_v3_2026-12-07.md)（v2 基线已归档至 [l9_corpus_audit_2026-12-06.md](archive/l9_corpus_audit_2026-12-06.md)）。

---

## 1. 定位调整背景与架构分工

既有 v1.2 实现（`readux.construction-artifact.v2`、229 条 G1–G7 规则）聚焦于固定多词构式与局部从句标签重标，存在四项结构性缺口：
1. 原规划的 L8 层未独立实现，单格助词停留在 [particles.json](../../configs/grammar/particles.json) 的 18 条静态查表，未结合 UD 格框与助词叠加层次，且 L7 的 `状修`、`连用`、`斜格`、`对象`、`复合格` 等粗粒度标签缺少结构化词条对象；
2. L9 与 L4 之间仅有内部伪活用屏蔽（`shadow_l4_inside`）与尾活用附挂（`tail_inflection`），缺少对高频连续活用组合（如 `だった`、`させられている`、`ていた`、`てしまった`、`んだけど`）的整体分组与平行解释；
3. 常用半固定谓语（如 `〜気がする`、`〜もいいところだ`、`〜かと思う`、`〜ところがある`）与口语/书面双体裁话语连接词存在系统性遗漏，部分既有规则前接条件或助词省略容错偏窄；
4. 旧 [ReaderSyntaxPanel.vue](../../src/components/reader/syntax/ReaderSyntaxPanel.vue) 直接转储 L7/UD 结构卡片，句下全宽内联结构图（`SyntaxStructureDiagram.vue`）导致段落纵向中断，且单一构式卡片难以统一承载构式、句法关系、助词叠加与连续活用等异构对象。

调整后**取消独立的 L8 层**，将格助词语义细分、助词叠加栈与 UD 句法关系解释统一并入 L9。调整后的四层分工如下：

| 层级 | 核心职责 | 与相邻层的关系 |
| :--- | :--- | :--- |
| **L4（活用状态机）** | 词内形态变化、局部接续推导、补助动词递归与前接条件树。 | 底层形态基础；除明确词法误拆（`shadowed_l4_operator_ids`）外，不被 L9 替代或屏蔽。 |
| **L7（基础句法结构）** | 消费 UniDic 与 GiNZA UD，产出文节、词组、引号域、逻辑句、小句树及基础修饰/格/并列拓扑。 | 负责结构边界与有向边拓扑；简洁自洽短标签（`句根`/`主语`/`主题`/`直宾`/`の连体`/`な连体`/`连体句`/`同位`/`限定`/`并列`/`引用`/`副修`）继续保留作图上索引。 |
| **L9（统一句级语法解释层）** | 消费 L4、L7 与 UD，对句中具有教学意义的构式、句法关系、格助词与叠加栈、连续活用组合产出结构化且绑定本句槽位的解释对象。 | 叠加并包含在 L4 与 L7 之上：为 L7 边提供选择性短标签精化与点击下钻词条，为 L4 接续图提供连续活用整行分组与平行说明。 |
| **L10（上下文消歧）** | 消费 L9 产出的 `Candidate` 多义候选列表（多义 `に`/`で`/`て`、跨句照应、隐含主语）。 | 执行候选排序与语境消歧，不改变 L9 协议结构。 |

---

## 2. L9 四大正交子域与模块组织

L9 在 Rust 核心包 `crates/readux-nlp/src/` 中按职责拆分为三个协同模块：

| 子域 | 覆盖对象 | 规则与词条源 | Rust 实现模块 |
| :--- | :--- | :--- | :--- |
| **子域 A · 构式与半固定表达** | 固定多词构式与搭配（G1 复合格助词、G2 从句接续、G3 复合谓语与框式敬语、G4 呼应框架、G5 连体同位、G6 话语接续、G7 惯用搭配） | `source/rules/g1–g7.json`<br/>`source/entries/g1–g7.json` | [construction/](../../crates/readux-nlp/src/construction/mod.rs) |
| **子域 B · 句法关系与格助词/叠加栈** | L7 格关系、修饰关系、并列关系及有效兜底依存边；单格助词语义细分（`が/を/に/で/へ/から/まで/より/と/は/も`、零标记时间数量、`副詞可能`/姿态`名詞＋に`）；通用多层助词叠加栈解析与声明式分支判定 | `source/rules/r1_case_and_stacks.json`<br/>`source/rules/r2_clause_and_mod.json`<br/>`source/entries/r1–r2.json` | [construction_relations/](../../crates/readux-nlp/src/construction_relations/mod.rs) |
| **子域 C · 连续活用整行分组** | L4 `MorphologyChain` 中具备整体语法或语用意义的连续算子序列（解释说明、断定时态与否定、使役被动复合、体貌时态、义务与比况样态等） | `source/rules/e1_morphology_groups.json`<br/>`source/entries/e1_morphology_groups.json` | [construction_morphology_groups.rs](../../crates/readux-nlp/src/construction_morphology_groups.rs) |
| **子域 D · 形态—句法接口** | L4 已有形态元素但缺少句法角色语义的边界项（`て`/`で` 状语从句、`し` 理由列举、连用修饰与中顿），通过 `related_l4_operator_ids` 与底层 L4 算子双向衔接 | 随子域 B 关系对象一并输出 | [construction_relations/](../../crates/readux-nlp/src/construction_relations/mod.rs) |

### 2.1 子域 B 通用设计原则
- **格助词语义细分**：综合前项实词的词类、ENE 实体标签、时间/手段/原因/范围词类特征、后项谓语格框以及 L4 语态（受身、使役、可能、愿望）进行分类。单义明确时输出 `Observed`；存在多个合法义项时按优先级写入默认 `resolved_sense_id`，并在 `candidate_sense_ids` 保留缩窄后的候选集合（`status = Candidate`）。方式副词化 `〜には`（如「上手には」）与副词/く形＋`は` 由确定性规则 `r1.case.adverbial_ha` 处理，避免误入 `relation.case.ha`；名词后「では」中 `で` 被标为 `助動詞 だ` 且后接非否定/非判断谓语时，在构建器中还原 `[で, は]` 叠加栈以命中 `r1.stack.de_ha`。
- **L7/L4 边界去重**：[case_relations.rs](../../crates/readux-nlp/src/phrase/structure/case_relations.rs) 跳过全部落入 L4 `insertion` 算子的标记（如「若くはない」「ではない」）、紧接接续助词 `て`/`で` 后的 `は`（如「投げ出されては」），以及同边已建 `ClausalAdverbial` 的准体「の／ん＋は」（其余「の／ん＋格/焦点」将「の／ん」并入标记层供 `r1.stack.no_case` 统一处理）。
- **助词叠加栈（`ParticleStack`）**：按日语功能助词的语法层次（`nominalizer` 名词化 → `case` 格关系 → `quotative` 引述 → `exemplification` 举例 → `limitative` 限定 → `emphatic` 强调 → `topic_contrast` 主题对比 → `additive` 追加 → `conjunctive` 接续 → `sentence_final` 句末语气）通用分解任意连续助词序列，不局限于枚举固定样本组合。
- **短标签选择性精化**：`schema_registry.json` 统一维护保留短标签集合（`preserved_l7`）与精化短标签集合（`refined_clause`、`refined_case`、`refined_adnominal`）。当 `RelationExplanation.preserves_l7_label = true` 时，正文叠加层保留原有 L7 短标签，仅挂载点击下钻键 `grammarKey`；当为 `false` 时，将 `状修`/`斜格`/`对象`/`连用`/`复合格` 等粗粒度标签替换为 2–4 字精化短标签。

### 2.3 构式优先抑制与可逆拆分（`literal_split`）
针对存在字面拆分可能的语法化构式，管线采用**「整体优先、单点消歧、内部决定性生成；可拆分构式保留 `literal_split` 回退分支」**策略（详见 [L10 联合消歧文档](system1.md)）：
1. **单点覆盖与休眠缓冲**：[construction_relations/mod.rs](../../crates/readux-nlp/src/construction_relations/mod.rs) 通过 `build_relation_explanations_with_dormant` 对落入构式骨架内部（含 `pred_b.is_none()` 或目标在同骨架内）、紧邻 `G1/G2` 骨架的出向格标记（如「為には」）、`g4.hodo_nai` 中间指向否定存在谓语的 `は` 论元边及 `g4.niwa_ga_same_lemma` 内部跨越 `には` 进行抑制或构式接管；对配置了 `literal_split` 候选的构式实例，同步生成未治理的回退 `RelationExplanation` 暂存于休眠缓冲（不输出、不入 `decisions`）。
2. **两阶段裁决与按需回流**：[construction/mod.rs](../../crates/readux-nlp/src/construction/mod.rs) 先调用 `select_construction_senses` 仅对构式执行 L10 裁决。若构式未触发拆分，仅以整体构式参与标注与句法展示；若裁决输出 `applied && selected_option_id == "literal_split"`，则将该构式标为 `superseded_by_occurrence_id = "split:literal"`，跳过 `morpheme_index`、`category_index`、`shadowed_set`、`clause_relations` 与 `grammar_index`，释放内部被屏蔽的 L4 算子，移除其治理边并从休眠缓冲恢复底层 `RelationExplanation` 参与第二段关系裁决 `select_remaining_senses`。

### 2.2 子域 C 连续活用分组原则
- 声明式算子序列规则在每条 L4 `MorphologyChain` 上按「优先级高 > 覆盖算子多 > 起始位置靠前」执行同链内无重叠贪心匹配。
- 命中的全部 L4 算子仅写入 `MorphologyGroupExplanation.encloses_operator_ids`，不写入 `shadowed_l4_operator_ids`，从而保留单步形态拆解能力；若某算子已被子域 A 构式屏蔽（例如复合格助词内部伪活用），则跳过分组匹配。

---

## 3. 统一数据协议与编译存储体系（v3）

### 3.1 运行时产物协议（`readux.construction-artifact.v3`）
Rust 协议定义位于 [construction/](../../crates/readux-nlp/src/construction/mod.rs)（`ALGORITHM_REVISION = 4`），TypeScript 对齐类型位于 [src/types/nlp.ts](../../src/types/nlp.ts)。`analysis_engine.rs` 在计算 Layer B 缓存摘要时纳入 `SCHEMA`、`ALGORITHM_REVISION` 与 `catalog_revision()`，升级后旧 `cache_v2` 缓存自动失效重建。

核心结构包含：
- `occurrences: Vec<ConstructionOccurrence>`（子域 A 构式实例）；
- `relation_explanations: Vec<RelationExplanation>`（子域 B/D 句法关系解释，含 `l7_ref_id`、`short_label`、`preserves_l7_label`、`particle_stack: Vec<ParticleStackLayer>`、`related_l4_operator_ids`、`related_occurrence_id`）；
- `morphology_groups: Vec<MorphologyGroupExplanation>`（子域 C 连续活用整行分组，含 `chain_id`、`encloses_operator_ids`、`row_label`）；
- `clause_relations: Vec<ClauseRelationRef>` 与 `morpheme_index: BTreeMap<usize, Vec<MorphemeConstructionRef>>`（向后兼容保留）；
- `grammar_index: BTreeMap<usize, Vec<MorphemeGrammarRef>>`（统一词元级三角色索引，按 `Representative` > `MorphologyGroup` > `Composition` 排序）。

### 3.2 源目录与编译校验管线
[scripts/build_construction_catalog.py](../../scripts/build_construction_catalog.py) 编译 `configs/unidic-nlp/constructions/source/` 下的全量规则与词条源（`schema_registry.json` v3、`g1–g7`、`r1–r2`、`e1`、`regression/cases.json`），产出：
- `compiled/construction_matcher.json`（`readux.construction-matcher.v3`，含 `rules`、`relation_rules`、`morphology_group_rules`，嵌入 Rust 二进制）；
- `compiled/construction_entries.json`（`readux.construction-entries.v3`，面向前端的纯净词条包与标签词表）；
- `compiled/manifest.json`（`readux.construction-manifest.v3`，含确定性 `catalog_revision` 与分类统计）。

全部面向用户的词条字段（含 G1–G7、R1–R2、E1）统一接受内部术语检测、英文括号注释检测、重复假名括号检测及模板占位符完整性校验。

---

## 4. 多形态 UI 呈现与交互规范

1. **取消句下全宽内联结构图**：滚动阅读器（[ReaderDocumentView.vue](../../src/components/reader/ReaderDocumentView.vue)）与分页阅读器（[PagedReaderView.vue](../../src/components/reader/paged/PagedReaderView.vue)）均已移除句下/底部全宽 `SyntaxStructureDiagram` 展开块，避免正文纵向断行。
2. **右侧固定竖栏与底部抽屉垂直共存**：保留词典（`TooltipPanel`）与活用/接续（`ReaderMorphologyEntry`、`ReaderConnectionTree`），以新版 [ReaderGrammarPanel.vue](../../src/components/reader/syntax/ReaderGrammarPanel.vue) 替代旧 `ReaderSyntaxPanel.vue`。
3. **双态切换与焦点仲裁（`resolveUnifiedGrammarFocus`）**：
   - 优先级顺序：**代表实体（构式骨架 / 关系标记词 / 话语连接词） > 连续活用 > 组成范围（引数 / 前后项实词）**。
   - **简要提示态**：点击组成范围时，以紧凑单行提示条展示当前词参与的语法角色（默认上限 3 条，超出提供展开按钮）；悬停提示条高亮正文对应全范围，点击后锁定并切换至完整解释态。
   - **完整解释态**：双栏词头、可交互「句中构成」芯片、助词叠加栈逐层分解条（2 层及以上时展示）、语境释义与「候选」折叠区、接续、用法、辨析、例句及关联跳转。从正文弧线、短标签、简化正文装饰、提示条或接续图连续活用标签触发时，自动展开右侧栏并平滑滚动至 `#reader-grammar-panel`。滚动与分页双端阅读器在投影层（[constructions.ts](../../src/reader/construction/constructions.ts)、[unifiedGrammar.ts](../../src/reader/construction/unifiedGrammar.ts)）自动过滤 `literal_split` 内部拆分候选与 `split:literal` 实例，仅在消歧标注工作台展示拆分选项。
4. **接续图（L4 × L9 融入）**：[morphologyBubble.ts](../../src/reader/morphologyBubble.ts) 与 [morphologyGraph.ts](../../src/reader/morphologyGraph.ts) 消费 `morphology_groups`，将同一连续活用组合的算子排布在同一行并生成 `rowGroups` 包围框；[ReaderConnectionTree.vue](../../src/components/reader/ReaderConnectionTree.vue) 在句中接续图下方平行呈现行级连续活用标签与整行概要，同时保持行内单节点独立点击拆解。
5. **正文叠加层与无行距简化装饰**：
   - 开启焦点弧线/托盘时，[ParagraphSyntaxOverlay.vue](../../src/components/reader/syntax/ParagraphSyntaxOverlay.vue) 与 [PagedSyntaxOverlay.vue](../../src/components/reader/paged/PagedSyntaxOverlay.vue) 消费 L9 `short_label` 精化粗标签，并分别为弧线与 `.l7-tray` 托盘挂载 `grammarKey`，点击直接触发右侧完整语法解释。
   - 关闭弧线与托盘时，滚动端 `ParagraphSyntaxOverlay.vue` 与分页端 `PagedSyntaxOverlay.vue`（按页内简化装饰存在性按需挂载）均仅对高信息量复合对象（构式骨架、呼应框架、2 层及以上助词叠加栈、话语连接词、2 步及以上连续活用）叠加零行距扩张的极细底线装饰（跳过普通单格助词），点击直接打开右侧完整解释并置位 `morphologyLayout.active`。
6. **旧静态助词表收敛**：[particleEntries.ts](../../src/grammar/particleEntries.ts) 新增 `l9RelationParticleLookup`，在存在 L9 `relation_explanations` 时优先输出结合本句语境与叠加层次的说明，旧 [particles.json](../../configs/grammar/particles.json) 退为无句法分析上下文时的兜底查表；右侧固定竖栏已展示 L9 关系完整解释时不再重复弹出旧静态助词卡片。

---

## 5. 分阶段实施状态（M0–M6）

### M0 · 语料覆盖率与盲区统计基线
- [x] 编写语料覆盖审计脚本 [scripts/audit_l9_corpus_coverage.py](../../scripts/audit_l9_corpus_coverage.py)（全面支持 v3 协议三角色统计、`user_probes` 全子域判定与 `--compare-baseline` 对比）。
- [x] 完成首轮单书语料统计基线 [l9_corpus_audit_2026-12-06.md](archive/l9_corpus_audit_2026-12-06.md)。
- [x] 接入青空文库、学术哲学、科普随笔、演讲评论文与法政文本共计 491 单元完成 v3 多体裁复跑对比统计，产出 [l9_corpus_audit_v3_2026-12-07.md](l9_corpus_audit_v3_2026-12-07.md)（全量边精化率提升至 95.05%）。

### M1 · 统一数据协议、短标签词表与编译体系扩展
- [x] 扩展 [schema_registry.json](../../configs/unidic-nlp/constructions/source/schema_registry.json) 至 `v3`，统一定义保留/精化短标签词表、格细类、助词层次角色与连续活用类别。
- [x] 扩展 Rust 协议（[construction/](../../crates/readux-nlp/src/construction/mod.rs)，`v3` / `ALGORITHM_REVISION = 4`）与 TypeScript 类型（[src/types/nlp.ts](../../src/types/nlp.ts)），新增 `RelationExplanation`、`MorphologyGroupExplanation` 与 `MorphemeGrammarRef`（`grammar_index`）。
- [x] 扩展 [build_construction_catalog.py](../../scripts/build_construction_catalog.py) 编译并校验 `r1_case_and_stacks`、`r2_clause_and_mod` 与 `e1_morphology_groups`。

### M2 · UD 关系与格助词/叠加栈解释引擎（原 L8 职责并入 L9）
- [x] 实现声明式关系规则驱动的 [construction_relations/](../../crates/readux-nlp/src/construction_relations/mod.rs)：覆盖 11 类核心格/提示助词（含结合 `adverb.rs` 与姿态词特征的 `名詞＋に` 方式状语）、零标记状语语义细分、通用多层 `ParticleStack` 拆解与专属叠加栈词条（`とだけは`、`なんかとは`、`までには`、`からこそ`、`だけで/だけでは/だけでも`、`までも`、`よりも`、`からは/からも`、`にしか`、`かも` 等）、全量修饰/从句/并列及兜底依存解释，以及子域 D `related_l4_operator_ids` 桥接。
- [x] 编写声明式 `r1_case_and_stacks.json` 与 `r2_clause_and_mod.json`（66 条关系规则、53 条通用词条，含 `sense_branches` 与 `related_l4_ops`）并补充 Rust 单元测试。

### M3 · 连续活用整行分组引擎与接续图融合
- [x] 实现声明式算子序列匹配器 [construction_morphology_groups.rs](../../crates/readux-nlp/src/construction_morphology_groups.rs) 与 `e1_morphology_groups.json`（36 条通用连续活用规则与词条，含 `e1.verb_tense_kedo`，包含而非屏蔽 L4）。
- [x] 改造 [morphologyBubble.ts](../../src/reader/morphologyBubble.ts)、[morphologyGraph.ts](../../src/reader/morphologyGraph.ts)、[ReaderMorphologyGraph.vue](../../src/components/reader/ReaderMorphologyGraph.vue) 与 [ReaderConnectionTree.vue](../../src/components/reader/ReaderConnectionTree.vue)，实现连续活用同行布局、包围框与整行/单步联动。

### M4 · 高频构式与话语连接补全 + 既有规则修补
- [x] 修补 `g3.you_ni_suru`、`g3.wake_ga_nai`、`g3.koto_ga_aru`、`g3.koto_wa_nai` 与 `g3.tokoro_da` 前接及口语省略助词容错，并新增 `g2.you_ni_directive` / `g2.you_ni_appearance` 与 `g2.you_ni_purpose` 的竞争分义消歧。
- [x] 补充高频半固定谓语与从句接续（`〜気がする`/`〜感じがする`/`〜思いがする`/`〜もいいところだ`/`〜ところがある`/`〜かと思う`/`〜かと思えば`/`〜かもだ・かも`/`〜思い通りになる`/`〜かのようだ`/`〜ことにしている`/`〜ことになっている`/`〜気はない`/`〜せいだ`/`〜おかげだ`）、16 条双体裁句首话语连接词（含 `g6.kedo`）及 `気になる`（`g7`），总计 263 条构式规则。
- [x] 扩充 `source/regression/cases.json` 至 78 条正反例，全部通过真实 UniDic 端到端回归测试。

### M5 · 新版右侧「语法」组件重构与正文交互接入
- [x] 移除滚动与分页阅读器中的句下/底部全宽 `SyntaxStructureDiagram` 展开块。
- [x] 实现双态 [ReaderGrammarPanel.vue](../../src/components/reader/syntax/ReaderGrammarPanel.vue) 替代旧 `ReaderSyntaxPanel.vue`，在右侧竖栏内与词典、活用和平共存，支持「代表 > 活用 > 组成」焦点仲裁、自动展开与平滑滚动定位，并在分页端 [PagedReaderView.vue](../../src/components/reader/paged/PagedReaderView.vue) 对齐自动展开、锁定态清除与重复助词弹窗抑制。
- [x] 升级 [syntax/model.ts](../../src/reader/syntax/model.ts)、[ParagraphSyntaxOverlay.vue](../../src/components/reader/syntax/ParagraphSyntaxOverlay.vue) 与 [PagedSyntaxOverlay.vue](../../src/components/reader/paged/PagedSyntaxOverlay.vue)，消费精化短标签、为弧线与托盘同步绑定 `grammarKey` 点击下钻，并使滚动与分页双端完整对齐无行距简化正文装饰。

### M6 · 旧静态助词收敛、全量回归验证与文档整理
- [x] 将 [particleEntries.ts](../../src/grammar/particleEntries.ts) 与双端阅读器助词展示收敛至优先消费 L9 `RelationExplanation`（[particles.json](../../configs/grammar/particles.json) 同步补充 `particle:ni:manner` 作为无句法上下文兜底）。
- [x] 补齐前端单测（[construction/model.test.mjs](../../src/reader/construction/model.test.mjs)、[syntax/store.test.mjs](../../src/reader/syntax/store.test.mjs)、[paged/l9Integration.test.mjs](../../src/reader/paged/l9Integration.test.mjs)）与 Rust 真实 UniDic 端到端回归测试（[l9_construction_regression.rs](../../crates/readux-core/tests/l9_construction_regression.rs)），完成静态书库 `v3` 重建与跨体裁对比复测（见 [l9_corpus_audit_v3_2026-12-07.md](l9_corpus_audit_v3_2026-12-07.md)）。

### M7 · 构式优先抑制、`literal_split` 可逆拆分与 `～は` 通道净化
- [x] 扩充高频文言/书面语法化构式规则（`g1.ni_itattewa`、`g3.ni_sooi_nai`、`g3.niwa_oyobanai`、`g3.hodo_dewa_nai`、`g3.ni_shiku_wa_nai`，补全 `g3.tewa_irarenai` 五段「おら＋れ」及各类文言否定尾）与确定性规则 `r1.case.adverbial_ha`（当前目录共 270 条构式规则、66 条关系规则、37 条连续活用规则、362 条词条、92 条回归用例）。
- [x] 为 14 个存在字面拆分可能的构式词条配置 `idiomatic` / `literal_split` 义项并纳入 `disambiguation.json` `fast_local`；实现 `build_relation_explanations_with_dormant`、两阶段裁决（`select_construction_senses` -> `literal_split` 休眠回流 -> `select_remaining_senses`）及 `L4` 去屏蔽。
- [x] 同步更新标注工作台（[AnnotationWorkspace.vue](../../src/components/annotation/AnnotationWorkspace.vue) 拆分标签、简版导出标注、[src-tauri/src/annotation.rs](../../src-tauri/src/annotation.rs) DeepSeek 提示词）与阅读器双端 `literal_split` 过滤。
