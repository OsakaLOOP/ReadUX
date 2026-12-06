# L9 · 定位调整、统一句级语法解释架构与完整实施计划（v2.0 规划）

更新日期：2026-12-06。本文在既有 [L9 构式识别设计（v1.2）](construction_patterns.md) 与 [L8 格关系设计草案](case_dependencies.md) 的基础上，完成 **L9 定位调整、范围扩展、多形态 UI 呈现规范与分阶段完整实施计划（M0–M6 TODO）**。初步语料覆盖率与盲区统计基线见 [L9 语料统计审计报告（2026-12-06）](l9_corpus_audit_2026-12-06.md)。

---

## 1. 定位调整背景与核心问题

现行实现（`ALGORITHM_REVISION = 3`、229 条 G1–G7 规则）仅覆盖了固定多词构式与局部 `advcl` 边文字重标，存在四类结构性缺口：

1. **职责边界碎片化（L8 未实现、格助词与 UD 关系缺少词条讲解）**：
   - [unify.rs](../../crates/readux-nlp/src/unify.rs) 管线从 L4 → L7 直接进入 L9，原规划的 L8 未实现；
   - 格助词仍停留在 [particles.json](../../configs/grammar/particles.json) 的 18 条静态查表，不结合 UD 格框与前后项，不支持助词叠加栈（如 `とだけは`、`なんかとは`），缺失 `けど`、`だけど`、`し`、`ながら`、`のに` 等高频项；
   - L7 产出的 `状修`、`连用`、`斜格`、`对象`、`复合格` 等粗粒度标签与 L9 `ClauseRelationRef` 均仅输出字符串标签，缺少可展开的语法词条对象。
2. **与 L4 的关系表现为互斥屏蔽而非包含分层**：
   - 现行模型仅有 `shadow_l4_inside` 屏蔽内部伪活用与 `tail_inflection` 附挂尾标签，缺乏对高频连续活用组合（如 `だった`、`させられている`、`ていた`、`てしまった`、`んだけど`）作为整体语法/语用单元的连贯讲解；
   - 已有活用元素在句法关系中的角色语义（如 `て` 作状语修饰、`し` 中顿列举与句末理由、形容词/形动连用修饰与中顿）未被建模为可解释对象。
3. **构式与话语连接覆盖存在系统性遗漏**：
   - 缺失大量在真实文本高频出现的半固定谓语与表达（如 `〜気がする（気がした）`、`〜もいいところだ`、`〜かと思う（かと思った）`）；
   - 话语/分句连接词偏重书面语（`しかしながら`、`したがって`），大量口语高频连接词（`だけど`、`でも`、`しかし`、`だから`、`それで`、`だって`、`ただ` 等）缺失；
   - 部分已有规则前接条件过窄导致真实语料漏报（例如 `g3.you_ni_suru` 的 `antecedent.accept` 仅限 `clause`，未对齐 `g3.you_ni_naru` 的 `verb_dict`/`verb_negative` 容错）。
4. **UI 形态割裂且旧「语法」面板缺乏阅读价值**：
   - 旧 [ReaderSyntaxPanel.vue](../../src/components/reader/syntax/ReaderSyntaxPanel.vue) 直接转储 L7/UD 原始结构（重复词头、机械拆解文节内部语素、大块「词组构成」卡片与空置的 `grammarNotes`）；
   - 段落中插入的全宽句下结构图与正文弧线/托盘功能重叠，并造成段落纵向中断；
   - L9 单一顶置「构式」卡片无法同时适应构式、格关系、UD 修饰关系与连续活用组合等多类语法对象。

---

## 2. 调整后的总体分层与 L9 范围

正式**取消独立的 L8 层**，将格助词与 UD 关系细化统一并入 L9。四层分工如下：

| 层级 | 核心职责 | 与相邻层的关系 |
| :--- | :--- | :--- |
| **L4（活用状态机）** | 词内形态生成与局部接续推导（词干变形、逐步助动词/补助动词接入、前接条件树）。 | 底层形态基础；除明确词法误拆外，**不被 L9 替代**。 |
| **L7（基础句法结构）** | 消费 UniDic + GiNZA UD，产出纯净结构骨架（文节、词组、引号域、逻辑句、小句树、基础修饰/格/并列拓扑）。 | 仅负责结构边界与有向边拓扑；其约半数简洁自洽短标签（`句根`/`主语`/`主题`/`直宾`/`の连体`/`并列`/`引用` 等）继续保留作图上索引。 |
| **L9（统一句级语法解释层）** | 消费 L4 + L7 + UD，对句中**所有具备教学意义的语法实体、UD 句法关系、格助词与叠加栈、连续活用组合**产出结构化、带本句槽位绑定的语法解释对象。 | **包含并叠加在 L4 与 L7 之上**：既覆盖构式与格/UD 关系，也对连续活用提供整体讲解，并向 L7 图表和 L4 接续图提供精化标签与分组范围。 |
| **L10（上下文消歧）** | 消费 L9 产出的 `Candidate` 多义候选项（如多义 `に`/`で`/`て`、跨句照应、隐含主语）。 | 只做候选排序与消歧更新，不改变 L9 对象结构。 |

### L9 内部四大正交子域

1. **子域 A · 构式与半固定语法表达（扩展原 G1–G7）**
   - 保留既有 7 类构式（复合格助词、从句接续、复合谓语与框式敬语、呼应框架、连体同位、话语接续、惯用搭配）；
   - 系统补全真实语料高频盲区：感知/判断/程度评价半固定谓语（`〜気がする`、`〜感じがする`、`〜もいいところだ`、`〜かと思う`、`〜ところがある` 等）、口语高频话语连接词（`だけど`、`でも`、`しかし`、`だから`、`それで`、`だって` 等），并修补既有规则的脆弱前接条件（如 `g3.you_ni_suru`）。
2. **子域 B · UD 句法关系与格助词/叠加栈解释（原 L8 职责并入）**
   - 直接绑定到 L7 中每一条有意义的句法边（`case_relations`、`modifications`、`coordinations`、`clauses` 及有效文节依存边），使所有关系具备**短标签（图上索引）+ 可下钻完整词条（面板讲解）**双层结构；
   - **格助词语义细分**：基于前项词类/ENE 实体、谓语格框与 L4 语态，对 `に`/`で`/`を`/`が`/`から`/`と`/`まで`/`へ`/`より` 与提示助词 `は`/`も` 输出细分类别、本句动态解说与多义候选；
   - **助词叠加栈（`ParticleStack`）**：拆解 `とだけは`、`なんかとは`、`までには`、`からこそ`、`には`、`では`、`とは` 等组合层次并生成整体关系说明；
   - **修饰与从句关系全覆盖**：覆盖 `て` 形状语（继起/方式/原因/并列）、`し` 中顿列举与句末理由、形容词/形动连用（修饰 vs 中顿）、动词连用中止、`けど`/`だけど`/`のに`/`ながら`/`から`/`ので`/`と`/`たら`/`ば`/`なら`，以及 `AのB`（连体从句主语/同位资格/方位/动作论元/属性限定）与 `acl`（内关系定语/外关系同位内容）。
3. **子域 C · 连续活用整体解释（包含而非替代 L4）**
   - 基于 L4 `MorphologyChain` 中的连续算子序列，识别具有整体语法或语用意义的组合（如 `だった／でした`、`させられる／させられている`、`ていた／ている`、`てしまった`、`なければならない／なきゃ`、`じゃないか`、`だけど／ですけど`、`ておく` 等）；
   - 输出其覆盖的 `l4_operator_ids` 区间与整体解释词条，**不屏蔽内部 L4 算子**，供接续图调整分行逻辑并平行呈现整行讲解与单步拆解。
4. **子域 D · 形态—句法接口对象**
   - 统一衔接“L4 已有形态元素但缺少句法角色意义”的边界项（如 `て` 作状修、`し` 作中顿、连用形中止），在句法关系层（子域 B）产出带前后小句范围的关系对象，并与底层 L4 步骤互相关联，不互相覆盖。

---

## 3. 统一数据模型与编译存储演进

### 3.1 运行时产物协议（`readux.construction-artifact.v3`）

在保留 `ConstructionOccurrence` 向后兼容的基础上，扩展 `ConstructionArtifact`（或后续重命名为统一 `GrammarArtifact`）：

```rust
pub const SCHEMA: &str = "readux.construction-artifact.v3";

pub struct ConstructionArtifact {
    pub schema: String,
    /// 子域 A：固定构式与半固定表达（G1-G7）
    pub occurrences: Vec<ConstructionOccurrence>,
    /// 子域 B：全量有意义 UD 关系与格助词/叠加栈解释（取代旧仅含字符串的 ClauseRelationRef）
    pub relation_explanations: Vec<RelationExplanation>,
    /// 子域 C：连续活用整行分组与整体解释（绑定 L4 chain_id 与 operator_ids，包含而非替代）
    pub morphology_groups: Vec<MorphologyGroupExplanation>,
    /// 向后兼容保留的复句关系摘要（由 relation_explanations 派生）
    pub clause_relations: Vec<ClauseRelationRef>,
    /// 词元级多角色反查索引（区分 Representative / MorphologyGroup / ArgumentScope）
    pub morpheme_index: BTreeMap<usize, Vec<MorphemeGrammarRef>>,
    pub category_index: BTreeMap<String, Vec<String>>,
    pub shadowed_l4_operator_ids: Vec<String>,
    pub diagnostics: Vec<ConstructionDiagnostic>,
}
```

核心新增结构要点：
- **`RelationExplanation`**：
  - `id`、`target_kind`（`case_relation` | `modification` | `coordination` | `clause_link` | `bunsetsu_dep`）、`l7_ref_id`（直连 L7 边 ID）；
  - `entry_id`、`short_label`（2–4 字，用于图上精化标签；若原 L7 标签已简洁自洽可复用原短标）、`refined_role_title`；
  - `status`（`Observed` | `Candidate`）、`resolved_sense_id`、`candidate_sense_ids`；
  - `representative_range`（关系标记词范围，如助词/接续助词/叠加栈范围）、`source_range`（前项/论元/从句范围）、`target_range`（目标谓语/中心体言范围）；
  - `particle_stack: Vec<ParticleStackLayer>`（可选，记录叠加助词逐层角色与词条 ID）。
- **`MorphologyGroupExplanation`**：
  - `id`、`chain_id`（关联 L4 `MorphologyChain`）、`encloses_operator_ids: Vec<String>`（显式包含的 L4 算子列表，不写入 `shadowed_l4_operator_ids`）；
  - `char_range`、`surface`、`entry_id`、`row_label`（短标签，用于接续图行头/行标）、`resolved_sense_id`、`candidate_sense_ids`。
- **`MorphemeGrammarRef`**：
  - 区分三类命中角色以支撑 UI 优先级（**代表 > 活用 > 组成**）：
    1. `Representative`（构式骨架、关系标记词、话语连接词）；
    2. `MorphologyGroup`（连续活用整行成员）；
    3. `Composition`（构式引数、关系源/目标内容范围、所属小句成员）。

### 3.2 源目录分治与旧助词库收敛

沿用 `configs/unidic-nlp/constructions/` 的动静分离与用户文案规范校验管线（[build_construction_catalog.py](../../scripts/build_construction_catalog.py)），扩展目录如下：

```text
configs/unidic-nlp/constructions/source/
├── schema_registry.json          # 统一注册分类、短标签词表、格细类、关系类、变体与校验规则
├── rules/
│   ├── g1_postpositions.json ... g7_collocations.json   # 子域 A 构式规则
│   ├── r1_case_and_stacks.json                          # 子域 B 格助词细类与助词叠加栈规则
│   ├── r2_clause_and_mod.json                           # 子域 B 修饰/从句/并列关系分类规则
│   └── e1_morphology_groups.json                        # 子域 C 连续活用算子序列匹配规则
├── entries/
│   ├── g1_postpositions.json ... g7_collocations.json
│   ├── r1_case_and_stacks.json                          # 承接并替代旧 particles.json 静态助词讲解
│   ├── r2_clause_and_mod.json                           # て/し/けど/だけど/连用/の/acl 等句法关系词条
│   └── e1_morphology_groups.json                        # だった/させられている/ていた/なきゃ 等整行词条
└── regression/
    └── cases.json
```

> **旧 `configs/grammar/particles.json` 迁移策略**：M2 落地后，有 GiNZA/L7/L9 分析结果时优先走 L9 `RelationExplanation` 与 `r1_case_and_stacks.json`；旧 `particles.json` 降级为纯无句法上下文时的兜底查表，待全量覆盖验证通过后再逐步合并词条源消除双份维护。

---

## 4. 多形态 UI 与交互呈现规格

L9 覆盖范围广、对象拓扑不同，不采用单一卡片组件，也不在右侧竖栏内做互相顶替的冲突模式，而是按**“融入已有组件 + 右侧语法组件自身态切换与自动滚动”**落地：

### 4.1 总体布局与容器原则
1. **取消句下全宽内联结构图**：移除段落下方插入的 [SyntaxStructureDiagram.vue](../../src/components/reader/syntax/SyntaxStructureDiagram.vue) 内联展开（其信息与正文弧线/托盘重复并增加段落纵向中断），语法讲解与结构解说统一以**右侧固定竖栏**（及窄屏底部抽屉）为主。
2. **右侧竖栏不删词典与活用**：竖栏保持统一垂直流（词典 / 活用与接续 / 语法），点击代表词时不删除或覆盖其原有的词典释义或单步活用说明。
3. **以「语法组件」替代旧 [ReaderSyntaxPanel.vue](../../src/components/reader/syntax/ReaderSyntaxPanel.vue)**：废除旧组件直接消费 L7/UD 生成的机械「文节构成」「词组构成」「构成部件重复列举」与重复词头，改由新版 L9 语法组件承接语法提示与完整讲解。

### 4.2 右侧「语法」组件的两种展示态与跳转机制

| 展示态 | 触发条件 | 组件内呈现内容 | 正文联动与竖栏滚动 |
| :--- | :--- | :--- | :--- |
| **简要提示态** | 点击正文**关联内容 / 组成范围**（如构式引数、关系前项/后项实词、从句内部实词） | 仅以紧凑单行条提示当前词参与的语法角色，如：「作『动作对象(を)』→ 省みて」「参与构式：〜気がした」「组成从句：〜て（继起）」。**不展开完整释义，不展示结构卡片。** | 悬停提示条轻高亮对应语法全范围；点击提示条直接切换至该语法实体的**完整解释态**并选中其整体范围。 |
| **完整解释态** | ① 点击正文**语法骨架 / 代表实体**（伴随其自身词典或单步活用）；<br/>② 点击正文**弧线 / 标签 / 托盘 / 简化装饰**；<br/>③ 从任意简要提示条或伴随态一键切换 | 完整渲染该语法实体的 L9 讲解：双栏词头（功能名 + 规范形 / 类别与形态演变）、代入本句的交互槽位构成、本句语境释义（多义附「候选」折叠区）、接续条件、用法、辨析、例句及关联跳转。 | 正文高亮该语法实体的完整关联范围（骨架＋内容/前后小句或非连续两端）；若从弧线/托盘/简化装饰/提示入口触发，右侧竖栏**自动展开并滚动定位**到该语法组件。 |

- **命中代表实体时的伴随规则**：当点击正文的代表词本身（如 `気がした` 的 `気`、`ようにして` 的 `して`、`大変だったけど` 的 `けど`）时，词典（如有）与活用保留在竖栏内，语法组件同步展示对应解释，并支持从语法组件处一键切换为完整聚焦视图（高亮完整语法范围）。
- **焦点优先级总体框架**：当同一位置存在多重命中时，默认遵循 **`代表实体（骨架/关系标记） > 活用 > 组成（关联内容/小句范围）`**；多重嵌套与并存时的具体排序、折叠上限与仲裁细则，结合语料重叠密度统计结果在 M5 实施前定稿。

### 4.3 接续图（L4 × L9 融入）：按连续活用范围分行 + 行/单步双粒度
- 改造 [morphologyBubble.ts](../../src/reader/morphologyBubble.ts) 与 [morphologyGraph.ts](../../src/reader/morphologyGraph.ts) 的 `layoutSentenceChain`：
  - 消费 L9 `morphology_groups` 中识别出的连续活用范围，调整 `SentenceChainPart.breakBefore` 分行逻辑，使同一连续活用组合（如 `だった`、`させられている`、`ていた`、`てしまった`）处于**同一行**；
  - 为包含整行解释的行附加**行级标签**（或平行呈现整行讲解区），同时保留行内**单个活用节点**的独立点击与说明；
  - 用户可在“按行看整体连续活用意义”和“按单节点看逐层形态接续”之间直接切换，实现包含而非替代。

### 4.4 正文叠加层：L7 短标签选择性精化 + 关闭弧线时的无行距简化装饰
1. **L7 弧线与短标签（索引层，而非讲解层）**：
   - **保留**现有约半数简洁自洽的结构短标签（`句根`、`主语`、`主题`、`直宾`、`の连体`、`な连体`、`连体句`、`同位`、`限定`、`并列`、`引用`、`副修`、`感叹`、`插入`）；
   - **仅精化**高混杂粗标签为同等 2–4 字短标：`状修` → 逻辑短标（`继起`/`方式`/`原因`/`条件`/`让步`/`转折`/`伴随`/`目的`/`发现`/`中顿`）、`斜格`/`对象` → 格角色短标（`场所`/`手段`/`时间`/`着点`/`施事`/`起点`/`终点`/`基准`/`共同`/`结果`）、`连用` → `方式`/`中顿`、`复合格` → 2–4 字功能短标；
   - **交互下钻**：正文弧线、短标签与托盘均支持点击，直接定位并展开右侧 L9 语法组件的完整解释态。
2. **关闭弧线与托盘时的简化正文装饰**：
   - 允许在不增加任何行距（不触发行高重排、兼容横排与竖排）的前提下，叠加轻量装饰（如极细底线/侧线或轻弱范围指示），提示高价值语法对象的范围或大体类别；
   - 仅标记高信息量对象（构式骨架、呼应框架、助词叠加栈、话语连接词、连续活用组合），不对普通单格助词画常驻装饰以防视觉过载；点击后触发完整语法解释态并自动滚动右侧栏。

---

## 5. 完整实施分阶段 TODO（M0–M6）

### M0 · 语料覆盖率与盲区统计基线（当前阶段）
- [x] 编写可复用语料统计审计脚本 [scripts/audit_l9_corpus_coverage.py](../../scripts/audit_l9_corpus_coverage.py)，支持直接读取 `data/cache-v2.sqlite` 中的完整分析单元。
- [x] 在现有完整书籍语料上运行首轮统计，输出机器数据 `data/validation/l9_corpus_audit_2026-12-06.json` 与审计报告 [l9_corpus_audit_2026-12-06.md](l9_corpus_audit_2026-12-06.md)。
- [ ] 扩展多体裁语料复跑（纳入新闻、社论、非虚构/学术与青空文库样本），补齐书面语与口语双体裁盲区清单。

### M1 · 统一数据协议、短标签词表与编译体系扩展
- [ ] 在 [schema_registry.json](../../configs/unidic-nlp/constructions/source/schema_registry.json) 中统一定义：教育语法短标签词表（区分保留 L7 标与精化短标）、格细类枚举、关系解释类别、连续活用分组类别。
- [ ] 扩展 Rust 协议（[construction.rs](../../crates/readux-nlp/src/construction.rs)）与 TypeScript 类型（[src/types/nlp.ts](../../src/types/nlp.ts)），新增 `RelationExplanation`、`MorphologyGroupExplanation` 与三角色 `MorphemeGrammarRef`，升级协议版本与缓存摘要校验（`cache_v2` 自动失效）。
- [ ] 扩展 [build_construction_catalog.py](../../scripts/build_construction_catalog.py) 编译与校验 `r1_case_and_stacks`、`r2_clause_and_mod`、`e1_morphology_groups` 规则与词条源，沿用用户可见文案规范校验。

### M2 · UD 关系与格助词/叠加栈解释引擎（原 L8 职责并入 L9）
- [ ] 实现**格助词语义细分引擎**：消费 L7 `case_relations`、`phrases`、ENE 实体、L4 语态与副词/样态资格表，覆盖 `に`/`で`/`を`/`が`/`から`/`と`/`まで`/`へ`/`より`/`は`/`も` 细类与 `Candidate` 候选输出。
- [ ] 实现**助词叠加栈（`ParticleStack`）解析器**：拆解连续助词序列（`とだけは`、`なんかとは`、`までには`、`からこそ`、`には`、`では`、`とは`、`にも`、`でも` 等），生成分层槽位与组合语境解说。
- [ ] 实现**全量修饰与从句关系解释器**：覆盖 `て` 形状语（继起/方式/原因/并列）、`し` 中顿列举与句末理由、形容词/形动连用（修饰 vs 中顿）、动词连用中止、`けど`/`だけど`（转折/对比/铺垫/言いさし）、`AのB` 细类与 `acl` 内外关系从句，并绑定至 L7 边 ID。
- [ ] 编写 `entries/r1_case_and_stacks.json` 与 `entries/r2_clause_and_mod.json` 核心词条，提供 Rust 端到端回归测试。

### M3 · 连续活用整行分组引擎与接续图融合
- [ ] 基于 M0 统计的高频连续活用序列，设计声明式算子序列匹配器，产出 `MorphologyGroupExplanation`（显式绑定 `encloses_operator_ids`，不屏蔽 L4）。
- [ ] 编写首批 30–50 条高频连续活用整行词条（`entries/e1_morphology_groups.json`，覆盖 `だった`/`でした`、`させられる`/`させられている`、`ていた`/`ている`、`てしまった`、`なければならない`/`なきゃ`、`じゃないか`、`んだけど`/`だけど`、`ておく`/`てみる`/`てくる` 复合时态等）。
- [ ] 改造 [morphologyBubble.ts](../../src/reader/morphologyBubble.ts) 与 [morphologyGraph.ts](../../src/reader/morphologyGraph.ts)，按 `morphology_groups` 调整分行逻辑使同一连续活用处于同行，并在 `ReaderConnectionTree.vue` / `ReaderMorphologyEntry.vue` 支持行级标签、平行整行解释与单节点切换。

### M4 · 高频构式与话语连接补全 + 既有规则修补
- [ ] 修复既有规则漏报：重点修补 `g3.you_ni_suru`（放宽 `antecedent.accept`、支持焦点助词插入与补助动词尾），核查 `g2.you_ni_purpose` 竞争与 `〜ように言う/見える/感じる` 分义。
- [ ] 补齐 M0 暴露的高频半固定谓语与表达：`〜気がする（気がした）`、`〜感じがする`、`〜思いがする`、`〜もいいところだ`、`〜ところがある`、`〜かと思う（かと思った）`、`〜かと思えば`、`〜かのように`、`〜ことにしている`、`〜ことになっている` 等。
- [ ] 补齐口语高频话语/分句连接词（`g6_discourse`）：`だけど`、`けど`、`でも`、`しかし`、`だから`、`それで`、`だって`、`それに`、`ただ`、`じゃあ`、`というか` 等及其句中/句首双场景区分。
- [ ] 按 M0 统计清单分批补充剩余高频漏报构式并扩充 `source/regression/cases.json` 正反例。

### M5 · 新版右侧「语法」组件重构与正文交互接入
- [ ] 移除正文句下全宽内联结构图展开逻辑，收拢至右侧竖栏与底部抽屉。
- [ ] 实现新版 L9「语法」组件并替代旧 [ReaderSyntaxPanel.vue](../../src/components/reader/syntax/ReaderSyntaxPanel.vue)：
  - 支持「简要提示态」与「完整解释态」模式切换；
  - 保留右侧竖栏中的词典与活用（不互斥顶替）；
  - 从弧线、托盘、简化装饰或提示入口触发时，自动切换完整解释态、高亮正文全范围，并自动滚动竖栏定位。
- [ ] 基于 M0 重叠密度统计，制定并落地 `代表 > 活用 > 组成` 的具体多重嵌套排序与提示条数量上限规则。
- [ ] 升级 [ParagraphSyntaxOverlay.vue](../../src/components/reader/syntax/ParagraphSyntaxOverlay.vue)、[PagedSyntaxOverlay.vue](../../src/components/reader/paged/PagedSyntaxOverlay.vue) 与 [syntax/model.ts](../../src/reader/syntax/model.ts)：
  - 消费 L9 `RelationExplanation.short_label` 替换粗粒度标签（保留简洁自洽的 L7 标签）；
  - 为弧线、短标签与托盘接入点击事件，定位至右侧完整语法解释；
  - 实现关闭弧线与托盘时的**无行距扩张简化正文装饰**（仅标记跨词构式及复合功能对象，可点击跳转）。

### M6 · 旧静态助词收敛、质量回归与覆盖率复测
- [ ] 将 `ReaderDocumentView.vue` 与 `particleEntries.ts` 的格助词/功能词查询切换至优先消费 L9 `RelationExplanation`，旧 [particles.json](../../configs/grammar/particles.json) 退为无句法分析兜底。
- [ ] 补齐前端单测（`construction/model.test.mjs`、`morphologyGraph.test.mjs`、`syntax/store.test.mjs`）与 Rust 回归测试（[l9_construction_regression.rs](../../crates/readux-core/tests/l9_construction_regression.rs)）。
- [ ] 重新运行 `scripts/audit_l9_corpus_coverage.py` 对比 M0 基线，核验收敛指标：粗粒度标签占比下降、M0 清单中的典型遗漏样例补齐、无讲解高频功能词/叠加栈建立明确归属。
