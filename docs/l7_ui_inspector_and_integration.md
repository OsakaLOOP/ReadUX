# L7 句法观察台现状、语言分析修订与正式界面接入计划

更新日期：2026-11-24。本文记录面向语言分析 L7 的独立静态 HTML 观察台（`l7-inspector.html`）的当前实现、在前 10 单元实测中识别并修订的 L7 语言分析边界条件、观察台自身后续改进项，以及将 L7 能力正式接入 ReadUX 主阅读器与解说界面的设计与分阶段实施计划。

相关前置文档：[L7 实现说明](language_analysis/phrases.md)、[L7 阶段交接](language_analysis/l7_handoff.md)、[L11 结果与解说投影](language_analysis/presentation.md)、[M2 阅读器](reader.md)、[M3 气泡、侧栏与抽屉](explanation_layout.md)、[E2 静态 Web 与部署](static_library.md)。

---

## 1. 观察台开发现状

### 1.1 入口、构建与数据范围

观察台以独立静态 HTML 入口方式挂载在现有前端工程中，不修改主入口 `index.html`、`App.vue` 及 `ReaderDocumentView.vue` 的既有行为：

| 项目 | 当前实现 |
| --- | --- |
| HTML 入口与构建配置 | [l7-inspector.html](../l7-inspector.html)，由 [vite.config.ts](../vite.config.ts) 多入口配置共同构建为 `dist/l7-inspector.html` |
| 本地预览脚本 | `npm run l7:dev`（[package.json](../package.json)）或 `npm run build && npx vite preview` 后访问 `/l7-inspector.html` |
| 数据来源与范围 | 读取 `public/library/catalog.json` 中已发布静态书籍的前 10 个分析单元（当前书籍为 7,412 字符、181 段落，覆盖 `analysis/0000.json.gz` 与 `analysis/0001.json.gz`），通过 `staticLibrary.ts` 与 `staticAnalysis.ts` 加载正文、查询快照与词典正文 |
| 统计基线（前 10 单元） | 4,855 个语素身份、210 个词级构词、68 个嵌套引号/括号域、269 个逻辑句（含 47 个跨界重整逻辑句）、1,758 个规范化文节、615 个句法小句（含 89 个非连续多段小句）、681 个闭合词组、645 条基础修饰关系、621 条基础格关系 |

### 1.2 代码模块划分

观察台源码集中于 `src/l7-inspector/`，直接复用主应用胶囊、词典与活用组件：

| 模块 | 职责 |
| --- | --- |
| [main.ts](../src/l7-inspector/main.ts) | 独立 Vue 应用挂载入口 |
| [L7InspectorApp.vue](../src/l7-inspector/L7InspectorApp.vue) | 静态书库前 10 单元加载、正文段落胶囊投影、多词典与活用查询调度、图层控制栏、预设切换、查找与排版面板集成 |
| [l7Model.ts](../src/l7-inspector/l7Model.ts) | 将各单元局部坐标的 `PhraseArtifact` 投影为去重后的全局坐标索引 `L7CorpusIndex`；提供段落切片 `sliceParagraphL7`、焦点上下文解析 `resolveL7Focus`、关系前项完整成分展开 `expandConstituentRanges` 及 8 类现象定位索引 |
| [l7Taxonomy.ts](../src/l7-inspector/l7Taxonomy.ts) | 统一维护 16 类 `UdPos`、功能子类、构词类型、固定表达群组、8 类修饰方法、7 类格角色、7 类词组、5 类小句、4 类引号域、边界修正与判定证据的中文名称与配色定义 |
| [ParagraphSyntaxOverlay.vue](../src/l7-inspector/ParagraphSyntaxOverlay.vue) | 基于 DOM 文本矩形测量的段落级 SVG 叠加层，负责主谓宾与成分着色、正交圆角依存/修饰弧线、防碰撞底部托盘、悬停完整前项范围高亮以及段内最小行高与段外留白计算 |
| [LogicalSentenceDrawer.vue](../src/l7-inspector/LogicalSentenceDrawer.vue) | 逻辑句级正交结构图组件（支持在激活段落正下方 `inline` 原位展开及底部抽屉模式），展示文节角色卡片、正交弧线、`ROOT` 顶标、闭合词组带、多段非连续小句带与引号域带 |
| [L7SidePanelSection.vue](../src/l7-inspector/L7SidePanelSection.vue) | 右侧解说栏中的 L7 信息组件，支持紧凑摘要条（`strip`）与三层完整面板（`full`），提供范围悬停预览、目标点击跳转与焦点 JSON 复制 |
| [L7ObservationIndex.vue](../src/l7-inspector/L7ObservationIndex.vue) | 左侧可收起的单元导航（`U01`–`U10`）与 L7 现象跳转面板（多段小句、重整逻辑句、固定聚合、词级构词、复合/引用格、多义候选、文节修界、引号域） |

### 1.3 既有阅读器能力继承

观察台未改变正文胶囊切分与查询协议，直接复用以下正式阅读器模块：
- **正文胶囊与注音**：沿用 `compileReaderDocumentAsync`、`readerCapsuleRanges`、`readerMorphologyHits`、`readerRubyAnnotations`、`capsulesForParts`、`componentForRange` 与 `ReaderCapsule.vue`，保持词干蓝色与活用黄色高亮分段；
- **词典与助词解说**：复用 `TooltipPanel.vue`（多词典切换、表记矩阵、关联跳转与返回历史、组分词典）及 `ParticleGrammarPopover.vue`（`grammarMorphemeLookup` 内置助词词条）；
- **活用与接续图**：复用 `ReaderMorphologySummary.vue`、`ReaderExplanationBubble.vue`、`ReaderMorphologyEntry.vue` 与 `ReaderConnectionTree.vue`（句中节点点击与正文焦点双向同步）；
- **工具面板**：复用 `ReaderAppearancePanel.vue`、`DictionarySettingsPanel.vue` 与 `ReaderSurface.vue` 查找框。

### 1.4 分类展示与五通道视觉结构

依据「标签类归入解说栏、关系与分组归入正文交互与装饰」的分类原则，观察台将 L7 数据分配至五个互不抢占空间的呈现通道：

| 通道 | 承载内容 | 视觉与交互规则 |
| --- | --- | --- |
| 通道 1：文字上方正交圆角弧线 | 格依存（`BasicCaseRelation`）、修饰关系（`ModificationRelation`）、文节依存（`NormalizedBunsetsu.dep`） | 垂直起笔 + 圆角水平横梁 + 垂直箭头落笔；起止点锚定文节主辞（`globalHeadRange`）中心并对部分重叠 DOM 文本节点按 Unicode 码点偏移精确裁剪，同目标多入边在目标中心窄带内紧凑错开（`distributeCenteredOffsets`）且悬停弧线置顶高亮；轨道高度按跨度与标签宽度联合防碰撞分配并避开 `<rt>` 注音；悬停弧线标签高亮前项完整句法成分区间与目标中心词 |
| 通道 2：正文成分风格着色 | 主语/主题、直接宾语、对象/斜格/复合助词、修饰语、谓语/句根及文节附属成分 | 以柔和底色与底边细线区分句法角色，附属功能成分以浅琥珀虚底线区分于主辞；句根 `ROOT` 红点标记置于谓语主辞底边正中央，避开顶部箭头落点与注音 |
| 通道 3：文字下方分层托盘与轻提示 | 文节托盘、闭合词组、句法小句；构词与固定功能表达贴边线；引号域虚线框 | 按 `文节托盘（单行固定、活用实词主辞显示原型并留出微隙，不做跨行防冲突） → 闭合词组（仅真实水平重叠 >1px 时错行） → 句法小句（仅真实水平重叠 >1px 时错行、多段同行虚线桥连）` 明确顺序与实际显隐状态分配轨道（`layoutBottomTrayLanes`），关闭或无数据的层不占空行；托盘范围先裁剪首尾纯空白以消除换行空块，跨行文节取最宽可容纳分段、跨行词组/小句按视觉行分别择宽展示标签；构词与固定聚合采用贴字底细线，不叠加工程噪声角标 |
| 通道 4：原位逻辑句正交结构图 | 完整逻辑句全景（含跨行长句与重整句） | 在激活段落正下方原位展开，提供「格 + 修饰 / 仅格依存 / 仅修饰 / 文节依存」切换，卡片分离主辞与附属成分并标示角色色条，同目标多入边同步集中于卡片中央窄带并支持悬停置顶，点击卡片同步联动正文与侧栏 |
| 通道 5：右侧解说栏 L7 分区 | 词元语法身份、构词、固定聚合、直接关系、层级路径与工程证据 | 按主次分为三层：第一层展示 `UdPos`/子类、ENE 实体、多义状态、构词/固定表达及出入边关系；第二层展示文节 → 闭合词组 → 小句 → 引号域 → 逻辑句层级路径；第三层默认折叠语素对齐明细表、到 `ROOT` 路径与 JSON 复制。支持「词典优先（顶部嵌紧凑摘要条）」与「L7 优先」两种排布切换 |

### 1.5 排版稳定性与交互机制

- **坐标系解耦**：`.l7-paragraph` 外层承担动态 `padding-top / padding-bottom`，内部 `.l7-paragraph__stage` 作为无动态内边距的相对定位容器包裹 SVG 与文本，`ParagraphSyntaxOverlay` 在 `flush: "post"` 阶段同步测量并监听 `border-box` 尺寸与字体就绪，消除外层留白变化引起的错位或延迟重排；
- **悬停高亮快照**：弧线悬停所用的 `sourceHighlightRects` 与 `targetHighlightRects` 在 `recompute()` 阶段随弧线一同预计算，不受滚动或外层留白变化影响；
- **多行段落内部行距自适应**：按每视觉行的下方托盘外伸高度与下一行上方弧线/注音高度计算段落内部所需的最小像素行高 `minLineHeightPx`，仅对存在多层叠加的多行段落生效，组件卸载时自动复原；
- **取消选择**：支持点击阅读区空白处、再次点击当前已选片段、按 `Esc` 或点击「取消选择」按钮清空焦点。

---

## 2. 实测发现的 L7 语言分析边界问题与已实施改动

在前 10 单元真实轻小说语料观察中，发现三处影响前端成分范围展示与下游 L8/L9 消费的 L7 边界逻辑问题，现已在 `crates/readux-nlp` 与前端协议中同步修订：

| 问题现象（前 10 单元实测样例） | 根因定位 | 已实施改动与文件 | 兼容性与影响范围 |
| --- | --- | --- | --- |
| 体言止句（如 `目指す先は屋上。`、`誰もいない、わたしだけの場所。`）中，右侧句主体被归入左侧连体小句（`目指す` 小句区间吞并 `先は屋上。`） | [clause.rs](../crates/readux-nlp/src/phrase/clause.rs) `resolve_owning_predicate` 在右侧无谓语时向左侧回退，未排除 `dep_label == "acl"` 的连体修饰谓语 | 左侧回退条件增加 `dep_label != Some("acl")`，仅回退至非连体谓语，防止体言止句主体被左侧定语从句吸收 | 保持 `SyntacticClause` 结构不变，减少连体小句区间污染，同步改善 L7.4 词组闭合与前端小句高亮 |
| 闭合名词词组吞入句首感叹语或跨省略号独立话语（如 `「ごめん！　わたし、あの、えと、ちょっと急な用事`、`あああ、ぜったい不審人物`） | [structure.rs](../crates/readux-nlp/src/phrase/structure.rs) `collect_nominal_closure` 吸收修饰项及连体小句成员时，未限制 `member_idx < head_idx`、未过滤 `INTJ`/`discourse`/`dep`，也未检测句号/省略号断隔 | 新增 `is_skipped_subtree_bunsetsu` 与 `has_utterance_break`，在 `collect_nominal_closure` 中限定左侧边界、过滤感叹/话语打断并阻断跨句末标点与省略号闭合 | 保持 `PhraseUnit` 与 `BasicCaseRelation` 协议不变，提升 L7.4 论元范围与 L8 格关系边界准确度 |
| 修饰关系仅提供末尾中心文节 `modifier_range`（如 `ない → 踊り場`、`ついた → 途端`、`上げるみたいに → 出し`、`校の → トップスター`），无法直接获取完整修饰成分（`人気のない`、`人気のない踊り場についた`、`限界まで潜った水中から顔を上げるみたいに`、`我が校の`） | [phrase/mod.rs](../crates/readux-nlp/src/phrase/mod.rs) `ModificationRelation` 仅保存单文节 `modifier_range` | `ModificationRelation` 新增 `#[serde(default)] pub modifier_constituent_ranges: Vec<[usize; 2]>`；[structure.rs](../crates/readux-nlp/src/phrase/structure.rs) 新增 `expand_modifier_constituent_ranges` 沿同逻辑句文节依存子树展开（体言节点仅吸收连体/构词/并列且不跨句末断隔，非连续成分保留分段）；同步更新 [nlp.ts](../src/types/nlp.ts) 与 [l7Model.ts](../src/l7-inspector/l7Model.ts) | 新增可选字段完全向后兼容 `readux.phrase-artifact.v1`；旧静态快照缺失该字段时由 `l7Model.ts` 自动回退至同构展开逻辑，新生成分析直接消费后端权威结果 |

> 注：完整单元缓存已升级至 `v8`，且已同步重新生成 `public/library/` 10 单元静态书库样例与 `readux-nlp` 构建产物，观察台与分析引擎均已携带修订后的文节闭引号及后随助词/引述聚合、`QuoteScope` 跨界依存修正、`clauses`、`phrases`、`QuoteComplement` 完整引号域范围与 `modifier_constituent_ranges`。

---

## 3. 观察台 UI 后续改进计划

面向继续打磨观察台并验证交互细节，后续改进按优先级分为三组：

### P1（可读性与长文本扩展）
1. **跨行长弧线呈现优化**：当前跨行弧线采用虚线 S 曲线连接上下行，在跨 2 行以上时视觉引导偏弱。计划为跨行弧线在源端增加「出站微标（`角色 → 目标词`）」、在目标端增加「入站短标」，悬停任一端同时高亮完整源成分与目标中心词，降低跨行连线穿越中间行的干扰。
2. **全书范围虚拟化适配**：当前观察台直接渲染前 10 单元（181 段落），适用于样本研究；若扩展至整书观察，需与 `@tanstack/vue-virtual` 的 `measureElement` 协同，将 `ParagraphSyntaxOverlay` 上报的 `minLineHeightPx` / `topPadding` / `bottomPadding` 纳入行高重测回调，避免虚拟列表滚动跳动。
3. **窄屏与键盘导航**：在 960 px 以下窄屏复用 `useExplanationSheet` 底部抽屉交互；为正文焦点增加 `ArrowLeft` / `ArrowRight` 按文节步进与 `Tab` 在关联论元/谓语间跳转的快捷键。

### P2（信息精度与研究效率）
1. **词级构词内部 B/A 级子词可视化**：在侧栏构词条目中将 `WordFormationUnit.sub_token_levels` 渲染为可悬停的切分层级条，直接对照词典外层/内层目标，辅助核查构词与查词边界。
2. **多义候选（`Candidate`）对照视图**：在侧栏顶部与观察索引中支持高亮并列展示主选身份与 `candidate_identities`（及口语倒装候选词组），为后续 L10 上下文消歧提供人工核验入口。
3. **侧栏信息去重**：当当前词为助词（已由 `ParticleGrammarPopover` 展示）或已含 L4 活用词条时，精简侧栏顶部摘要条与词典表头词性之间的重复字段，减少纵向滚动高度。

### P3（面向 L8 / L9 演进预留）
1. **L8 格义项挂载点**：在 `L7SidePanelSection.vue` 关系卡片与正文弧线提示中预留 `resolved_sense_id` / `candidate_sense_ids` 义项标题槽位及 `target_candidates` 跨从句备选谓语提示。
2. **L9 登记语法模式层**：在通道 3 底部托盘与侧栏中预留非连续呼应模式（如 `必ずしも〜とは限らない`）的多段高亮槽位。

### 独立待实现项目：副词表拓展与「に」格用法消歧（方式／样态修饰区分）
- **问题现象（前 10 单元实测）**：在 `後ろ手にドアを閉めてから` 与 `階段を一足飛びに昇った` 中，`後ろ手`（`名詞-普通名詞-一般`，ENE `Animal_Part`）与 `一足飛び`（`名詞` 复合名词 `CompoundNominal`）后接 `格助詞「に」`（GiNZA 依存边均为 `obl`），表示动作方式／姿态修饰，并非动作对象或移动着点。当前 [structure.rs](../crates/readux-nlp/src/phrase/structure.rs) 将除 `CompoundCase`/`TopicFocus` 外的 `に`/`へ` 格助词一律映射为 `BasicArgumentRole::IndirectTarget`（对象/着点），无法与 `学校に行く`、`先生に聞く` 等着点/对象用法区分；同时 [particles.json](../configs/grammar/particles.json) 中 `particle:ni` 当前仅含 `destination`、`existence`、`time`、`purpose`、`agent` 五个义项，尚缺「方式／样态（`manner`）」义项。
- **既有副词活用架构可复用模式**：
  - [build_adverb_lexicon.py](../scripts/build_adverb_lexicon.py)、[reviewed.json](../configs/unidic-nlp/morphology/source/adverbs/reviewed.json) 与 [adverb.rs](../crates/readux-nlp/src/adverb.rs) 已建立成熟的 UniDic `lemma_id` + `(lemma, reading)` 词元审定与运行期 O(1) 位标志查询机制（当前 `Capabilities` 包含 `NONE`/`SURU`/`NA_DA`/`TO_SURU`/`TARI`，导出阶段扫描 `副詞`/`形状詞`/`名詞` 后仅保留含 `副詞` POS 的 2,595 个词条）。
- **后续拓展与消歧方案**：
  1. **词表拓展（参考 `build_adverb_lexicon.py` 流程）**：扩展词元导出与审定表，将高频搭配「に」作方式/样态/程度状语的 `名詞` 与跨词性词元（如 `一足飛び`、`後ろ手`、`久々`、`順番`、`勝手`、`普通`、`一緒`、`逆`、`別`、`無事` 等）纳入审定映射，在 `Capabilities` 中新增「に方式/副词化资格（如 `NI_MANNER` / `ADVERBIAL_NI`）」标志，保持「UniDic 身份核验 + 人工审定 + 编译期打包」流程。
  2. **多源上下文消歧（L7.4 / L8 协同）**：结合三路信号对「名詞＋に」执行拆分与初判——① 命中拓展词表的 `NI_MANNER` 标志；② ENE 实体标签（`Date`/`Time` → 时间，`Location`/`City`/`Facility` → 着点/存在，`Person`/`Animal` + 受身/使役 → 施事/对象，`Animal_Part` 等身体姿态名词结合非存在/非移动谓语 → 方式）；③ 谓语格框排除（若谓语已有显式 `を` 直接宾语且非授受/着点/移动动词，则 `に` 格成分倾向方式/样态斜格而非对象/着点）。
  3. **格角色与义项落位**：在 L7.4 / L8 将确认的副词性/方式「〜に」归入 `Oblique`（方式斜格）或 `AdverbialDirect`（连用修饰），并在 `particles.json` 的 `particle:ni` 补充 `particle:ni:manner`（方式／样态）义项，使前端观察台与正式解说面板能够准确区分「对象/着点」与「方式/样态」（详见 [L8 格关系设计草案](language_analysis/case_dependencies.md#42-用法初判逻辑对接-configsgrammarparticlesjson)）。

---

## 4. L7 正式接入应用界面的设计与实施计划

### 4.1 设计原则与兼容性约束

将观察台验证成熟的能力迁入正式 ReadUX 阅读器（[M2](reader.md)、[M3](explanation_layout.md)、[L11](language_analysis/presentation.md)）时，遵循以下约束：

1. **正文胶囊与查词协议不变**：`readerCapsuleRanges`、`ReaderCapsule.vue`、`mergeLookup.ts` 的拖选合并及 `lookupPresentation.ts` 的蓝/黄活用高亮继续保持独立职责；L7 装饰仅作为只读叠加层挂载，不拆分、不吞并既有查询目标。
2. **默认阅读态低干扰**：正式阅读器默认不开启正文弧线与托盘，保持书页排版整洁；句法可视化作为可切换的阅读辅助模式（或按当前查询对象触发的按需展开），默认仅在说明侧栏/抽屉提供轻量语法身份与句中角色信息。
3. **容器与三视图一致**：所有新增 L7 解说内容同时适配 `modal`（悬浮气泡仅显示极简身份行，不塞入长层级列表）、`panel`（右侧栏展示完整身份、关系跳转与折叠层级）及 `sheet`（窄屏底抽屉按 `useExplanationSheet` 统一滚动测量）。
4. **单源投影复用**：将当前位于 `src/l7-inspector/l7Model.ts` 与 `l7Taxonomy.ts` 的纯逻辑抽离为公共模块，供正式阅读器 `ReaderDocumentView.vue`、语法指南 `GrammarGuideExample.vue` 与观察台共同消费。

### 4.2 正式界面信息落位设计

| 界面位置 | 默认阅读模式 | 开启「句法辅助」模式 |
| --- | --- | --- |
| **说明侧栏 / 抽屉 · 词典表头下方** | 展示 1 行紧凑 L7 身份与角色条：当前词 `UdPos`/子类、ENE 实体、构词/固定表达身份，以及 1–2 个直接句法去向胶囊（如 `主语(は) → 出した`、`连体句 → 水中`，悬停高亮目标） | 同左，额外提供「展开本句结构」入口按钮 |
| **说明侧栏 / 抽屉 · 独立「句法」分区** | 位于词典、活用、接续之后，默认收起或仅展示直接关系与所属小句/词组路径（不展示工程向的 `ginza_token_id`、原始 `evidence` 与 JSON） | 展开直接出入边关系、完整层级路径及跳转交互 |
| **悬浮气泡（`modal` 模式）** | 仅在词典表头或活用表头补充紧凑身份/角色微标，不增加独立悬浮窗，避免破坏 `placeExplanationPanels` 与 `placeMorphologyPanels` 的双面板几何布局 | 同左，通过切换固定布局查看完整句法结构 |
| **正文段落层** | 零常驻弧线与托盘；仅在悬停侧栏中的关系胶囊或层级路径时，临时高亮对应前项/目标或小句范围 | 可选开启「主谓宾成分着色」与「焦点正交弧线」（仅针对当前选中词直接关联的 1–4 条关系，并限制单行清晰净空）；支持按句在段下原位展开「逻辑句正交结构卡」 |
| **阅读器顶部工具栏** | 增加单个紧凑开关按钮「句法」（切换句法辅助态，含菜单可选「成分着色」「焦点弧线」「本句结构图」），不常驻多排调试工具条 | 激活态显示当前辅助子项，关闭即恢复默认阅读行距 |

### 4.3 分阶段实施计划

| 阶段 | 目标与范围 | 主要改动模块 | 验收标准 |
| --- | --- | --- | --- |
| **阶段 A：公共 L7 投影层抽离** | 将 `l7Model.ts`、`l7Taxonomy.ts` 中的单元级与会话级投影逻辑抽离为 `src/reader/syntax/`，支持按 `DocumentSession` 增量更新已加载单元（替代观察台一次性加载前 10 单元的方式），补充单测 | 新增 `src/reader/syntax/taxonomy.ts`、`src/reader/syntax/projection.ts` 及 `.test.mjs`；`src/l7-inspector/` 改为直接引用公共模块 | `npm run test:ui` 新增 L7 投影与前项展开单测通过；观察台功能无回归 |
| **阶段 B：侧栏与抽屉接入 L7 标签与关系跳转** | 在 `ReaderDocumentView.vue` 的 `panel` / `sheet` 视图中接入紧凑 L7 身份摘要条与折叠式「句法」分区；悬停关系或小句项时在正文显示临时范围高亮，点击目标跳转并激活对应词条查询 | `ReaderDocumentView.vue`、`TooltipPanel.vue`（或同级插槽）、复用精简版 `ReaderSyntaxSection.vue`、`docs/explanation_layout.md`、`docs/language_analysis/presentation.md` | 宽屏侧栏、窄屏抽屉与悬浮模式均不破坏现有词典/活用/接续定位与高度测量；不阻断拖选合并与查词历史 |
| **阶段 C：阅读器按需句法着色与聚焦弧线** | 在 `ReaderDocumentView.vue` 顶部工具栏加入「句法」开关；开启后对当前虚拟可见行中的激活逻辑句渲染主谓宾着色与焦点正交弧线，将 `ParagraphSyntaxOverlay` 上报的动态留白同步至 `@tanstack/vue-virtual` 的 `resizeItem` | `ReaderDocumentView.vue`、公共 `ParagraphSyntaxOverlay.vue`、`src/reader/virtualization.ts` | 虚拟列表滚动、窗口缩放、侧栏展开动画及行距切换期间无错位与行高抖动；关闭开关后完全恢复默认阅读排版 |
| **阶段 D：原位逻辑句结构图与 L8/指南联动** | 支持在阅读器激活段落下方按需展开正交逻辑句结构图；在语法指南（`GrammarGuideExample.vue`）中按需复用该结构图展示复杂句教学例句；衔接后续 L8 格义项与 L9 语法模式高亮 | `ReaderDocumentView.vue`、`GrammarGuideExample.vue`、公共 `SentenceSyntaxDiagram.vue`、`docs/analysis_graphs.md` | 与 L8 `CaseArtifact` 协议对接后，弧线与侧栏可直接展示消歧后的格助词中文义项，无需重构组件结构 |
