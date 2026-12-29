# 消歧义全链路入链、词条重构与词典面板融合终稿设计及实施方案

更新日期：2026-12-24  
涉及仓库：私有知识与训练真源仓 `readux-studio`（`knowledge/`、`ml/system1/`、`release/`）与公开引擎仓 `ReadUX`（`crates/readux-{system1,nlp,construction,core,wasm}`、`src/`）  
关联文档：[L10 联合消歧与局部挂靠修复](system1.md)、[L9 统一句级语法解释架构](l9_unified_grammar_design_and_plan.md)、[词典、查询目标与聚合](../dictionary.md)、[气泡、侧栏与抽屉](../explanation_layout.md)

---

## 文档全面索引

- [1. 背景、跨仓基线核查与现存断层归因](#1-背景跨仓基线核查与现存断层归因)
  - 1.1 产品宗旨与用户阅读查解诉求
  - 1.2 跨仓最新产物与分支基线核查
  - 1.3 现存五大链路断层与代码级归因
- [2. 现有词典面板各模块排版、实现与密度调研](#2-现有词典面板各模块排版实现与密度调研)
  - 2.1 `TooltipPanel` 纵向五层结构与三端视口约束
  - 2.2 四套词典样式体系（`generic` / `daijirin` / `shogakukan` / `crown`）横向对比
  - 2.3 融入词典面板的四项排版工程准则
- [3. 全量消歧义资产盘点与统一入链矩阵](#3-全量消歧义资产盘点与统一入链矩阵)
  - 3.1 八大消歧与语法解释维度全表（D1–D8）
  - 3.2 `readux-studio` 标注与模型槽位激活现状及分波次演进机制
- [4. 词条 Schema v4 扩编、字段补全与全量文案净化规范](#4-词条-schema-v4-扩编字段补全与全量文案净化规范)
  - 4.1 现有词条数据结构短板量化统计
  - 4.2 `readux.construction-entries.v4` 完整字段规格（词条级与义项级）
  - 4.3 `L4.passive_potential` 四义项专条与兜底语法词条同构化
  - 4.4 高置信替代标题（`resolved_title`）与词类分类补全标准及示范词条
  - 4.5 零内部术语与去晦涩化清洗规范、替换词表及编译器静态校验条件
- [5. 模型导出约束与 Rust / WASM 分析协议升级](#5-模型导出约束与-rust--wasm-分析协议升级)
  - 5.1 System 1 模型清单 `active_slots` 约束与 `.rmpack` 打包规范
  - 5.2 含 `literal_split` 可拆分构式的概率阈值与条件分布计算规则
  - 5.3 五态消歧裁决结构（`SenseResolutionKind` / `SenseCandidateScore`）与 L9/L4 无损写回
  - 5.4 会话裁剪投影、Layer B2 缓存键与桌面 / Web WASM / 冻结分片跨端一致性
- [6. 置信度分级、默认折叠/全展开状态机与双序排列机制](#6-置信度分级默认折叠全展开状态机与双序排列机制)
  - 6.1 校准置信度与次优间隔（Margin）双条件判定依据
  - 6.2 五种裁决状态到两类 UI 展开态的确定性映射矩阵
  - 6.3 「默认顺序」与「置信度顺序」切换逻辑、固有义项圆标锚定与偏好持久化
- [7. 词典面板融合 UI 架构、DOM/CSS 规格与多面板去重协同](#7-词典面板融合-ui-架构domcss-规格与多面板去重协同)
  - 7.1 查询链路去短路：语境语法词典块与三方 `.kdict` 词典并行呈现
  - 7.2 `DictionaryGrammarBlock.vue` DOM 结构与词典 CSS 类名复用映射
  - 7.3 三种典型视图形态线框规格（高置信折叠态 / 低置信全展开态 / 单义构式态）
  - 7.4 垂直空间预算控制与窄屏防溢出策略
  - 7.5 说明容器全局去重：退役 `ParticleGrammarPopover` 与底部 `ReaderGrammarPanel` 收敛定位
  - 7.6 滚动端、分页端、语法指南、竖排模式与墨水屏主题同步要求
- [8. 分阶段实施路线图、原子提交规划与验证矩阵](#8-分阶段实施路线图原子提交规划与验证矩阵)
  - 8.1 工作区分支基线整合（对齐 `feat/pack-phase2` 与最新 `readux-studio` 产物）
  - 8.2 六阶段原子实施计划（Phase 1–Phase 6）与 Commit Scope 规划
  - 8.3 自动化测试与跨端交互验收清单

---

## 1. 背景、跨仓基线核查与现存断层归因

### 1.1 产品宗旨与用户阅读查解诉求

ReadUX 的核心设计目标是降低日文原版阅读中的即时查解阻力，将分词、活用推导、句法依存、构式识别与上下文多义消歧整合到统一的阅读交互流中。针对日语高频功能词（助词、助动词、助词叠加栈）与多词构式表达，读者在点击查词时存在两项互补需求：

1. **语境精准定位与多义对比**：传统国语或双语词典（如《大辞林》《小学馆日中》《Crown 日中》）中，单个格助词（如「に」「で」）往往罗列十余至二十余条古今义项，缺乏当前句法环境下的指向；而多词构式（如「〜ため（に）」「〜わけではない」「〜について」）按词干切分后仅查出单字本义（「ため」「わけ」「つく」），丢失整块构式的语法意义。读者需要在词典面板首屏直接获得贴合本句上下文、排版符合专业词典习惯的编撰释义，并在存在语境歧义时按置信度或词典默认逻辑有序对比候选义项。
2. **权威词典无损共阅**：语境编撰词条不应剥夺读者查阅第三方权威词典原条目的权利。无论点击助词还是构式骨架词元，语境语法内容块与第三方 `.kdict` 词典释义均应在同一词典面板内协调共存。

### 1.2 跨仓最新产物与分支基线核查

经核查本地多仓库与工作树状态，当前最新资产与代码分布如下：

1. **私有知识与训练真源仓（`d:\PROJ\GIT\readux-studio`）**：
   - **知识包产物**：`release/build_packs.py` 编译 `knowledge/` 单一真源，已产出最新 `dist/full.rkpack`（414.6 KB，含 376 条 L9 词条、288 条构式规则、65 条关系规则、37 条连续活用规则、155 个 L4 算子、217 篇语法概念解说、25 条内置助词与 7 条内置助动词）与 `dist/free.rkpack`（85.6 KB）。
   - **System 1（L10）消歧模型产物**：已完成第六轮（R6，`modernbert-ja-30m` 10 层 + `SenseHeadV3`，`schema = "readux.system1.modernbert.v3"`）与第七/八轮架构演进（R7/R8，三异构教师联合蒸馏，`modernbert-ja-70m` 周期对齐 10 层 + `SenseHeadV3/V4` 同缓存横向对照，`schema = "readux.system1.modernbert.v3" | "v4"`）。在 R6 五折按书隔离 OOF 验证集（`n = 1,359`）上，已受训的 10 个核心条目整体准确率达 **`88.08%`**（较规则默认基线 `45.93%` 提升 **`+42.15%`**），温度校准后 `ECE = 0.0165`，在阈值 `0.85` 下覆盖率达 **`80.85%`**、高置信精确率达 **`94.46%`**（跨作者子集 `@0.85` 精确率 `92.86%`），INT8 单句编码均值 `9.34 ms`（Colab CPU）/ `38.23 ms`（本机单线程 CPU）。
2. **公开引擎仓分支差异（`kotoclip` vs `feat/pack-phase2`）**：
   - 主目录 `d:\PROJ\GIT\kotoclip` 当前停留在较早的 `feat/system1-distill`（`288037a`）；
   - 完整的 `.rkpack` / `.rmpack` 容器加载内核（`crates/readux-pack`）、运行期前端知识包水合（`src/reader/knowledgePack.ts`）、桌面与 WASM 资产包导入设置界面（`38c318d`），以及适配 `readux-studio` R6–R8 的 `modernbert.v3` / `modernbert.v4` 推理代码，均位于同一仓库的 `feat/pack-phase2` 分支（对应工作树 `.worktrees/system1-runtime-clean` 及兄弟检出目录 `ReadUX`）。
   - 本方案以 **`feat/pack-phase2`（含 v3/v4 推理适配）+ `readux-studio` 最新 `.rkpack` / `.rmpack` 产物**作为统一实施基线。

### 1.3 现存五大链路断层与代码级归因

通过追踪从 ONNX 推理到前端词典面板渲染的完整调用链，定位出阻碍消歧义实际落地与用户利用的五处结构性问题：

1. **未受训模型槽位缺乏运行期屏蔽（静默伪概率问题）**：
   - `readux-studio/ml/system1/export.py` 的 `catalog_slots()` 将 `disambiguation_pool` 中全部 32 个 `fast_local` 条目（共 109 个槽位）写入 `manifest.json` 的 `slots` 列表。
   - 然而 `annotations.sqlite` 当前已完成标注并参与训练校准的仅有 **10 个核心条目（51 个槽位）**（即 `entry_temperatures` 中的 `ni, de, to, ha, ga, mo, kara, yori, no_attributive, L4.passive_potential`），其余 **22 个条目（58 个 `zero_support_slots`）** `labeled = 0`，分类头对应列未受监督训练且 `slot_biases` 填 `0.0`。
   - `crates/readux-system1/src/model.rs` 的 `Model::score` 与 `Model::score_v4` 仅检查 `self.slots.get(global_slot_key)` 是否存在，未校验该条目是否已受训激活，导致运行期对 22 个未训练条目输出基于未训练权重的随机概率分布，甚至可能对 `construction.tame` 误触发 `literal_split >= 0.85` 而销毁合法构式。
2. **Rust L9/L4 裁决写回与会话投影丢弃完整概率分布及折叠候选**：
   - 在 `crates/readux-construction/src/disambiguation.rs` 中，`select_construction_senses` 与 `select_remaining_senses` 仅遍历 `filter(|r| r.applied)`（即 `confidence >= 0.85`）的记录：一旦命中高置信，直接执行 `candidate_sense_ids.clear()` 并丢弃 `confidence` 与 `option_scores`，使前端丧失“默认折叠其他义项、按需展开并按置信度/默认序查看”的数据来源；
   - 而当 `confidence < 0.85`（`applied == false`）时，引擎完全不写回模型已算出的校准分数 `option_scores`，退回无分数的静态规则默认项，使前端无法获知各候选义项的实际置信度权重；
   - 在 `crates/readux-core/src/session_projection.rs` 第 96–97 行，`project_session_document` 执行 `slim.disambiguation.decisions.clear()`，彻底切断了裁决明细向前端传递的旁路。
3. **前端助词查询短路遮蔽三方词典，且停靠态下词典面板消失**：
   - `src/composables/reader/useReaderLookup.ts` 第 368–376 行的 `builtinParticleForTarget` 在检测到目标为助词或助动词时，直接将 `activeParticle` 赋值为内置单义/静态词条，将 `activeLookup` 置为 `null` 并提前返回，跳过 `fetchLookupDocument`，导致大辞林、小学馆、Crown 中收录的助词词条永远无法被查出；
   - 更严重的是，在固定侧栏/抽屉模式（`docked = true`）下，`ReaderExplanationDock.vue` 第 129 行因 `!activeParticle` 隐藏了 `TooltipPanel`，第 200 行又因 `suppressParticlePopover = true`（底部语法面板处于 `full` 态）隐藏了 `ParticleGrammarPopover`，导致点击助词时**侧栏顶部的词典区域完全消失**；而在悬浮气泡模式（`docked = false`）下，`l9RelationParticleLookup`（`src/grammar/particleEntries.ts` 第 172–279 行）仅截取单个 `resolvedSense` 塞入简陋的 `ParticleGrammarPopover`，丢失全部其余义项。
4. **构式、活用与词典容器割裂且侧栏上下重复渲染**：
   - 点击构式骨架词元时，固定侧栏的 `TooltipPanel` 仅显示单字原词词典，构式解释被推至侧栏最底部的 `ReaderGrammarPanel`；而悬浮气泡模式下 `ReaderConstructionEntry` 又互斥隐藏了 `TooltipPanel`，无法查阅原词词典；
   - L4 语态 `passive_potential` 在 `ReaderMorphologyEntry.vue` 中仅渲染单句摘要，未过阈值时在 `<details><summary>识别详情</summary>` 中直接拼接干瘪的候选名数组，缺乏词典级分项解说。
5. **现有编撰词条字段颗粒度不足且残留晦涩术语与工程占位文案**：
   - 全部 376 条 L9 词条（含 45 条多义词条、193 个 `senses`）**在 `sense` 层级均无独立的 `examples`、`connection`、`usage_tip`、`domain_tag` 与高置信替代标题 `resolved_title`**。所有例句和接续混堆在词条顶层，导致高置信单独展示第 $k$ 义项时错配第 1 义项的例句与接续；
   - 279 条词条 `category_label_override` 为空；58 条无 `usage_notes`；170 条无 `contrast_notes`；8 条多义词条总例句数仅 1 条（少于义项数）；
   - 静态扫描 `full.rkpack` 前端水合段检出：`l9_entries` 含 8 处内部规则控制描述（如「不作固定构式处理」「否定算子」「从句论元」）、173 处晦涩学术术语（如「体言」「用言」「事态」「真值条件」「命题」「当为」）、39 处与构成芯片机械重复的槽位模板（`以「{antecedent}」作为...`）；`grammar_frontend.explanations` 含 106 处「体言／用言」；`particleEntries.ts` 迁移映射硬编码了 `"接续规则映射到正式补助动词本体。"`、`"见正式 operator 接续条件。"` 等内部工程废话。

---

## 2. 现有词典面板各模块排版、实现与密度调研

为使助词与构式编撰词条自然融入词典面板，首先对现有词典组件（`TooltipPanel.vue`、`DictionaryContent.vue`、`DictionarySenseTree.vue`、`DictionaryExamples.vue`、`DictionaryChoiceBar.vue`、`DictionaryFormSelector.vue`）及四套词典样式表做定量与结构拆解。

### 2.1 `TooltipPanel` 纵向五层结构与三端视口约束

| 纵向分区 | 现有组件 / DOM 类名 | 排版规格与视觉参数 | 空间占用与交互职责 |
| :--- | :--- | :--- | :--- |
| **1. 分区标题与多栏表头** | `.dock-section-title` + `.tooltip-header` / `.header-grid--{single,double,triple}` | 侧栏宽 `clamp(340px, 32vw, 400px)`（内边距 `20px`，有效内容宽 `300–360px`）；气泡宽 `min(480px, 100vw - 24px)`（内边距 `14px`）。词头 `.base-form` 为 `700 1.25rem/1.35 var(--font-ja)` 主强调色；读音 `.reading` `0.78rem` 灰调；右两栏以 `1px solid` 左竖线分隔词性活用（`0.75rem`）与 L7 句法身份 | 高度约 `46–64px`。窄于 `360px` 时自动折叠为单列纵向分隔，防止三栏挤压换行溢出 |
| **2. 语境状态与活用简表** | `#context`（`.reader-dock-lookup__state`）与 `#summary`（`ReaderMorphologySummary`） | 状态行 `0.72rem` 左右两端对齐「已知/未标记 · 曝光 N」与状态按钮（`padding: 4px 8px`）。注：`ReaderExplanationDock` 传入了 `#summary` 插槽，但 `TooltipPanel.vue` 当前模板未挂载 `<slot name="summary" />` | 状态行高约 `34px`。对纯功能虚词（助词）展示生词曝光与“标为已知”无实际学习价值，应按目标词类按需省略以节省首屏高度 |
| **3. 表记与词典切换矩阵** | `DictionaryFormSelector` + `DictionaryChoiceBar`（词典 / 同形词条） | `grid-template-columns: auto minmax(0, 1fr)`，左列 `0.7rem` 粗体灰标（`表记` / `词典` / `词条` + `<kbd>` 快捷键徽章），右列横向胶囊流（`min-height: 29px; border-radius: 999px; padding: 3px 10px`），超 8 项自动切双行网格或 `<select>` | 单行约 `38px`，仅在 `forms.length > 1` 或多词典命中时渲染；无可用外部词典时自动整块隐藏 |
| **4. 结构化释义正文区** | `.tooltip-section.definitions` → `DictionaryContent` → `DictionarySenseTree` + `DictionaryExamples` | 基础字号 `0.9rem/1.65`（中文 `:lang(zh-CN)` 自动切 `var(--font-zh)`）；义项间距 `gap: 12px`，子层级缩进 `14px` + 左细竖线；例句默认每页 `pageSize = 2`，左边框 `2px solid` 浅底引用块，支持左右边缘悬停翻页与底部胶囊展开 | 核心阅读区。通过 `DictionaryExamples` 的 2 条分页机制严格限制长词条单义项例句刷屏 |
| **5. 衍生子节与关联跳转** | `.dictionary-section` + `.managed-relations`（`<details class="relation-group">`） | 顶部 `1px dashed` 或 `1px dotted var(--border-color)` 分隔；小节标题 `700 0.7rem var(--font-ui)` 灰调；关联词超过 6 项时 `<details>` 默认折叠，标题行左右显示类别名与 `N 项` 计数 | 尾部扩展区，兼顾深度查阅与默认折叠紧凑度 |

### 2.2 四套词典样式体系（`generic` / `daijirin` / `shogakukan` / `crown`）横向对比

| 维度 | `generic.css`（结构化标准底座） | `daijirin.css`（三省堂大辞林） | `shogakukan.css`（小学馆日中） | `crown.css`（Crown 日中） |
| :--- | :--- | :--- | :--- | :--- |
| **义项序号** | `.sense-marker`：`1.55rem` 圆形浅主色底（`var(--accent-light)`）+ 主色粗体字（`0.72rem`）；二级为空心细框 `1.3rem` | `.no` / `.deco`：`1.5–1.8em` 主色粗体或圆角浅底编号徽章 | `p[data-orgtag="meaning"] b`：`1.1em` 主色粗体序号，`margin-right: 8px` | `.kg_gogi`：`1.05em` 主色粗体序号，`margin-right: 6px` |
| **语义分类与标签** | `.dictionary-tag`：`1px solid` 圆角 `4px`、`700 0.65rem/1.5`；`.sense-gloss__qualifier`：`[...]` `0.7rem` 灰调前置限定 | `kh`（实心主色块）、`ku`（浅底主色胶囊 `999px`）区分品词与用法 | `span[type="語義区分2"]`：`0.85em` 灰调语义分类前缀；`.white-square` 细框标签 | `.mean_kubun`：`0.85em` 灰调语义区分括注 |
| **核心释义层级** | `.sense-gloss-group`：`650 0.96rem/1.55 var(--font-zh)` 主文字色；`.sense-definition` 次行补充说明（`--dictionary-secondary`） | `.bss` `1.03em` 粗体主干义 + 正文详述 | `p[data-orgtag="meaning"]` `500` 字重主文字色核心对译 | `.mean_yakugo` `600` 字重核心译语 |
| **例句排版** | `DictionaryExamples`：`.example-pair` 左 `2px` 边框 + `55%` 次级浅底，日文 `--dictionary-secondary`、中文 `--dictionary-muted`，2 条分页 | `.rei` / `blockquote`：左 `2px` 边框缩进 `9–10px`，单语古今书证 | `p[data-orgtag="example"]`：左缩进 `12px` + 左 `2px` 边框，日中同行紧凑排布 | `.mean_yoreiyaku`：左缩进 `12px` + 左 `2px` 边框，隐藏原生 `▶` 改用统一左线 |
| **用法与辨析专栏** | `.sense-note`（`0.78rem` 灰调）+ `.dictionary-section`（顶部 `1px dashed` 虚线分隔小节） | `.annot` / `.small`（`0.76–0.78em` 灰调附注） | `type="注意"`：圆角 `6px`、浅主色底 + 左 `3px` 主色实线提示框（`0.88em`） | `.item_sub_column`：圆角 `6px`、次级浅底细框专栏 + `.kg_data_hikaku` 浅主色胶囊标头（如 `日中比较`） |

### 2.3 融入词典面板的四项排版工程准则

综合以上调研，编撰的助词与构式词条块融入词典面板必须满足四项准则：

1. **CSS 类名与视觉 Token 零分叉复用**：编撰内容块直接包裹在 `.dictionary-content.dictionary-content--grammar` 容器内，100% 复用 `generic.css` 的 `.sense-tree`、`.sense-node`、`.sense-main`、`.sense-marker`、`.sense-gloss-group`、`.dictionary-tag`、`.sense-definition`、`.sense-note`、`DictionaryExamples.vue` 及 `.dictionary-section`；用法与辨析吸收小学馆/Crown 的紧凑专栏徽章风格，不另起炉灶定义割裂的字体与配色体系。
2. **详细程度与权威双语学习词典看齐**：每个义项具备「圆标序号 + 语义区分小类 + 精炼核心释义 + 本句语境点拨 + 专属接续公式 + 适用边界提示 + 1–2 条精准双语短例」，词条尾部配备「跨义项通则用法与近义辨析」，既比传统大辞林古今混排更聚焦现代阅读，又比简陋句型卡片具备完整的词典学层次。
3. **首屏垂直空间硬预算**：
   - 高置信/单义默认态首屏高度控制在 **`160–220px`**（仅展开当前命中义项及 1–2 条短例，其余义项收合为 1 行 `28px` 虚线折叠条）；
   - 低置信多义全展开态下，当候选义项 `>= 4` 时默认折叠各义项下属例句（点击行内微按钮按需展开单义项例句），使 5–9 义项全展开总高仍控制在 **`210–280px`**，确保下方三方词典切换栏在常规桌面侧栏（高 `700–900px`）首屏内直接可见。
4. **窄容器（`300px` 内容净宽）零溢出**：所有标题栏、排序切换胶囊、句中槽位芯片均采用 `flex-wrap: wrap` + `min-width: 0` + `overflow-wrap: anywhere`；所有操作按钮文案限制在 `2–4` 个汉字以内。

---

## 3. 全量消歧义资产盘点与统一入链矩阵

### 3.1 八大消歧与语法解释维度全表（D1–D8）

本方案将 `readux-studio` 与公开引擎中**现存全部消歧义与语法解释对象**无遗漏纳入统一分析协议与词典面板展示管线：

| 维度 | 覆盖范围与规则源 | 条目/槽位规模（`readux-studio` 最新真源） | 分析裁决路径 | 词典面板融合行为 |
| :--- | :--- | :--- | :--- | :--- |
| **D1：核心格助词与提示/副助词** | `bundles/relation.case.{ni,de,to,ha,ga,mo,kara,yori}.json` + `wo`, `hodo`, `adverbial_ha` | **8 个核心条目（42 槽位）已受训校准**；`ha/kara/de` 等兼有硬判分支；`wo`（4 义项，硬判优先+并列）、`hodo`（2 义项，确定分支） | L7 `CaseRelation` → L9 `RelationExplanation` → L10 `SelectSense` | 点击助词时：**上方展示语境助词消歧词典块，下方保留三方 `.kdict` 助词词典矩阵** |
| **D2：连体与从句接续修饰关系** | `bundles/relation.mod.{no_attributive,te_clause,to_tara_clause,kedo_ga_clause,nagara_clause,noni_clause,shi_clause,adnominal_clause,continuative_mod,tte_quote}.json` + `causal_clause`, `conditional_clause` 等 | `no_attributive`（5 义项）**已受训校准**（准确率 `96.15%`）；其余 9 个已建 `fast_local` 候选池（25 槽位）；另有规则确定多分支 | L7 `Modification` / `ClauseLink` → L9 `RelationExplanation` → L10 `SelectSense` | 点击显式标记词（`の/て/で/と/たら/けど/が/ながら/のに/し/って/ば/なら/から/ので`）或点击句法弧线短标签时，在词典面板展示对应助词/从句接续词典块 |
| **D3：多层助词叠加栈** | `bundles/relation.stack.{ni_ha,ni_mo,de_mo,to_ha,toka}.json` + `no_case` (5), `quote_focus` (4), `dake_de` (2), `kara_ha` (2) 等 | 5 个已建 `fast_local` 候选池（14 槽位，含硬判分支）；4 个多分支规则确定项；均携带 `particle_stack` 逐层角色 | L7 复合标记 → L9 `RelationExplanation` → L10 `SelectSense` | 点击叠加助词任一词元时，在词典面板展示**复合助词叠加词典块**（内含逐层功能拆解微栏），下方保留三方词典查询 |
| **D4：多词构式与呼应框架（`G1–G7`）** | `constructions/source/{bundles,rules,entries}/`（288 条规则） | • 运行时消歧构式 4 条：`tame`（含 `literal_split`）、`toiu_adnominal` (3)、`you_to_suru` (2)、`tsumori_da` (2)<br/>• 静态并列/确定多义构式 6 条：`mono_da` (3)、`koto_da` (2)、`ka_to_omou` (2)、`shidai` (2)、`koto_ga_aru` (2)、`tokoro_da` (3)<br/>• 其余 ~275 条单义构式及可拆分回退构式 | L9 `Pass 1–3` → L10 Stage 1 `select_construction_senses`（`literal_split >= 0.85` 时可逆销毁并回流底层关系） | 点击构式骨架或尾活用词元（`hitRole` 为 `skeleton` 或 `tail_inflection`）时：**上方展示构式表达词典块，下方保留被点词元的原词 `.kdict` 词典矩阵**；仅命中构式引数（`argument`）时不侵入词典面板 |
| **D5：连续活用整行分组（`E1`）** | `rules/e1_morphology_groups.json`（37 条规则） | • 运行时消歧组 4 条：`explanatory_nda` (3)、`te_ita` (3)、`copula_past` (2)、`te_shimatta` (2)<br/>• 其余 33 条确定性连续活用组 | L4 算子链 → L9 `MorphologyGroupExplanation` → L10 Stage 2 `select_remaining_senses` | 点击连续活用尾部词元或在接续图中点选分组行时，在词典面板展示连续活用表达词典块，下方保留核心用言原词词典 |
| **D6：L4 语态与多义活用算子** | `L4.passive_potential`（`れる・られる` 4 义项：被动/可能/尊敬/自发）及 `そう`（样态/传闻）等 | `L4.passive_potential`（4 槽位）**已受训校准**（1,152 条标注，OOF 准确率 `89.44%`，`entry_temperature = 1.288`）；`そう` 按前接形态硬判区分样态/传闻 | L4 状态机 → L10 Stage 2 `apply_voice` | 焦点落在 `れる／られる` 助动词区间或接续图对应节点时：词典面板展示四义项语态消歧词典块（同时同步精化下方活用步骤标题与摘要），消除旧版 `<details>识别详情</details>` 简陋列表 |
| **D7：无句法上下文兜底助词/助动词** | `grammar/particles.json` (25) + `grammar/auxiliaries.json` (7) | 32 条内置基础虚词词条（覆盖终助词 `よ/ね/な/わ/ぞ/ぜ`、独立搜词及无 L9 命中场景） | 前端 `fallbackBuiltinGrammarBlock` 同步映射 | 转换为与 L9 完全同构的词典块模型（按 `UnscoredAmbiguous` 默认全展开 + 默认序渲染），彻底统一视觉组件 |
| **D8：L7 局部依存挂靠修复与 System 2 边界** | `disambiguation/attachment.rs` + `readux-core/src/llm/dictionary.rs` | L7 挂靠保持 `READUX_SYSTEM1_REPAIR` 独立评估开关；`DeepReasoning` 承接长难句/双引号低置信动态降级项 | L7 改挂在 L9 前透明修正文节中心；`DeepReasoning` 项保留 `option_scores` 标记 `ModelAmbiguous` | 触发 `DeepReasoning` 降级的条目在本地无云端介入时按「中低置信默认全展开」安全呈现完整候选与模型参考权重 |

### 3.2 `readux-studio` 标注与模型槽位激活现状及分波次演进机制

基于对本机 `annotations.sqlite` 与 `round1-result (6)/(7)` 的只读核查，32 个已登记 `fast_local` 消歧条目按当前训练就绪度分为两波：

- **第一波（已就绪，共 10 个高频核心条目、51 个活跃槽位、12,830 条已确认标注）**：
  - `relation.case.ni`（2,105 条，9 槽位）、`relation.case.de`（1,981 条，7 槽位）、`relation.case.to`（1,416 条，5 槽位）、`relation.case.ha`（1,345 条，5 槽位）、`relation.mod.no_attributive`（1,309 条，5 槽位）、`L4.passive_potential`（1,152 条，4 槽位）、`relation.case.ga`（1,025 条，3 槽位）、`relation.case.mo`（1,017 条，4 槽位）、`relation.case.kara`（1,002 条，6 槽位）、`relation.case.yori`（478 条，3 槽位）。
  - 这 10 个条目占日文真实文本中多义功能词出现频次的 **75% 以上**，随当前 `.rmpack` 立即启用模型置信度分级（高置信默认折叠其他 + 高置信替代标题；低置信默认全展开 + 置信度/默认双序切换）。
- **第二波（规则与词条已就绪，语料待在 `readux-studio` 扩标入训，共 22 个条目、58 个槽位）**：
  - 包括 4 个构式（`tame`, `toiu_adnominal`, `tsumori_da`, `you_to_suru`）、4 个连续活用（`explanatory_nda`, `te_ita`, `copula_past`, `te_shimatta`）、9 个从句/修饰关系（`te_clause`, `to_tara_clause`, `kedo_ga_clause`, `nagara_clause`, `noni_clause`, `shi_clause`, `adnominal_clause`, `continuative_mod`, `tte_quote`）与 5 个助词叠加（`ni_ha`, `ni_mo`, `de_mo`, `to_ha`, `toka`）。
  - **平滑演进机制**：在本方案实施第一阶段，这 22 个条目的词条内容同样完成 **100% 词典级扩编与清洗**。在当前模型包尚未激活其槽位时，硬判分支（如 `de_mo`、`ni_mo` 的确定分支）自动走 `RuleDeterministic`（默认折叠其他），其余分支自动走 `UnscoredAmbiguous`（默认全展开 + 词典默认序，不输出任何伪概率）。后续 `readux-studio` 每完成一批条目的标注、蒸馏校准并导出新版 `.rmpack`，主应用热加载 `.rmpack` 后，对应条目即刻自动切换为模型置信度驱动，**无需修改任何 Rust 或前端代码**。

---

## 4. 词条 Schema v4 扩编、字段补全与全量文案净化规范

### 4.1 现有词条数据结构短板量化统计

对 `readux-studio/dist/full.rkpack` 内 376 条 `l9_entries`（含 193 个 `senses`）及 `grammar_frontend` 的全量扫描暴露以下具体短板：

1. **义项级（`sense`）颗粒度缺失（193/193 项 = 100% 缺失）**：现有 `ConstructionSenseEntry` 仅含 `{ id, title, generic, contextual_template }`，没有任何义项拥有专属双语例句、专属接续公式、语义区分标签或高置信替代主标题。
2. **分类标签缺失（279/376 条 = 74.2% 为 `null`）**：279 条构式词条未填写 `category_label_override`，回退到粗粒度 `ConstructionCategory`（如将情态、体貌、否定、评价构式统称为「复合谓语」），缺少符合词典体例的语法分类与语义归属。
3. **用法与辨析缺漏**：58 条词条 `usage_notes` 为空，170 条词条 `contrast_notes` 为空；`relation.stack.kara_ha`、`construction.ka_to_omou` 等多义词条甚至 `usage_notes` 为 0；8 条多义词条总例句数仅 1 条，无法覆盖其各个分义项。
4. **总括标题在高置信态下失焦**：如 `relation.case.de` 的 `function_title` 为 `"格助词与断定中顿"`，`relation.case.ni` 为 `"场所、时间与对象"`，`construction.mono_da` 为 `"本质感叹与当为"`。当模型以 `95%` 置信度判定当前「で」为交通工具手段时，顶层仍显示 `"格助词与断定中顿"` 会造成严重的信息错位。

### 4.2 `readux.construction-entries.v4` 完整字段规格（词条级与义项级）

在 `readux-studio/knowledge/unidic-nlp/constructions/source/`（含 `bundles/*.json` 与 `entries/*.json`）及编译产物 `l9_entries.json` 中升级至 `readux.construction-entries.v4`（前端水合器同时兼容 `v3` / `v4`）：

```typescript
/** 义项级双语例句（对齐 DictionaryExamples 输入） */
export interface AuthoredExampleItem {
  ja: string;
  zh: string;
  /** 可选简短语境/搭配注记，渲染于例句下方 .example-note */
  note?: string;
}

/** 结构化近义辨析项（兼容旧版纯字符串） */
export interface AuthoredContrastItem {
  /** 对比目标表达，如 "〜ように"、"〜で" */
  contrast_form?: string;
  /** 可选关联词条 ID（若在当前知识包中存在则支持点击参照） */
  target_entry_id?: string;
  /** 精炼辨析正文（1–2 句，聚焦搭配条件与语义差异） */
  explanation: string;
}

/** 义项级完整词典单元（编译阶段已物理剥离 id === "literal_split" 的内部控制项） */
export interface ConstructionSenseEntryV4 {
  /** 稳定义项槽位键（与 disambiguation_pool 及 ONNX slot key 保持一致） */
  id: string;
  /** 1-based 固有词典义项序号（排除 literal_split 后按默认编撰顺序连续编号：1, 2, 3...） */
  sense_number: number;
  /** 2–4 字语义/功能细分标签（渲染为义项行首 .dictionary-tag，如 "空间位置"、"行为目的"、"手段工具"） */
  domain_tag: string;
  /** 多义列表态紧凑义项标题（3–6 字，如 "存在与停留地点"、"动作手段与工具"） */
  title: string;
  /**
   * 【核心新增】高置信替代显示标题（4–10 字）：
   * 当该义项处于 ModelHighConfidence 或 RuleDeterministic 态时，
   * 直接替代词条总括 overview_title 作为词典块头部主功能标题显示。
   */
  resolved_title: string;
  /** 义项专属语体标签（可选，仅在该义项特殊时填写，如 "文语残留"、"口语"、"书面"） */
  register_tag?: string | null;
  /** 词典级核心释义（1 句独立、自然、无占位符、零黑话的现代汉语定义） */
  gloss: string;
  /**
   * 本句语境化补充说明模板（可选，含 {source}/{target}/{antecedent} 等槽位）：
   * 仅当所引用的槽位在本句全部非空，且提供独立于构成芯片的语义关系说明时作为次行语境注记展示；
   * 保留旧字段名 generic / contextual_template 的编译期兼容映射。
   */
  contextual_template: string;
  /** 【核心新增】该义项专属的接续形式（全角 ＋ 连接，如 "场所名词 ＋ に ＋ 存在・停留动词（いる・ある・住む等）"） */
  connection?: string | null;
  /** 【核心新增】该义项专属的一句话用法边界提示（如相对时间词不加「に」的规则） */
  usage_tip?: string | null;
  /** 【核心新增】该义项专属的双语例句（每义项 1–2 条，严禁跨义项混用） */
  examples: AuthoredExampleItem[];
}

/** 词条级完整静态定义（readux.construction-entries.v4） */
export interface ConstructionStaticEntryV4 {
  id: string;
  /** 规范日语词头，如 "〜に"、"〜ため（に）"、"〜（ら）れる" */
  canonical_form: string;
  /** 规范假名读音（含汉字构式必填，如 "ために"、"わけではない"；纯假名助词可为 null） */
  reading?: string | null;
  /**
   * 规范词典品词/语法大类（必填，消除全部 279 个 null）：
   * 受控词表：格助词 | 提示助词 | 副助词 | 接续助词 | 终助词 | 准体助词 | 助词叠加 | 助动词 |
   *          复合格助词 | 从句接续 | 句末情态 | 体貌・补助表达 | 呼应构式 | 连体・同位表达 | 话语接续 | 惯用搭配 | 连续活用
   */
  pos_category: string;
  /** 语义功能域归属（2–6 字，如 "空间・时间・对象"、"因果・目的"、"部分否定"、"语态・可能・敬语"） */
  semantic_category: string;
  /** 多义全展开或索引态总括标题（兼容原 function_title，控制在 10 字以内，自然得体） */
  function_title: string;
  /** 单义词条的高置信精炼标题（多义词条高置信时优先取命中 sense.resolved_title） */
  resolved_title?: string | null;
  /** 语体标签：通用 | 口语 | 书面 | 正式书面 | 近代・文语（"通用" 在 UI 中默认隐藏以减噪） */
  register: string;
  jlpt: string;
  composition_pattern: string;
  sense_display_mode?: "resolved" | "parallel";
  summary: {
    generic: string;
    contextual_template: string;
  };
  senses: ConstructionSenseEntryV4[];
  /** 词条级通则接续（供单义词条或跨义项共性接续使用） */
  connections: { id: string; text: string }[];
  /** 跨义项通则用法说明（正面表述搭配规律、省略规则与语体特征） */
  usage_notes: string[];
  /** 结构化近义辨析（编译器同时支持纯字符串自动升级与结构化对象） */
  contrast_notes: (string | AuthoredContrastItem)[];
  /** 高频典型搭配短语（可选，如 ["合格するには（要想及格）", "私には難しい（对我来说太难）"]） */
  collocations?: string[];
  /** 词条级兜底双语例句（单义词条直接消费；多义词条优先消费各 sense.examples） */
  examples: AuthoredExampleItem[];
  inflection_variants?: {
    id: string;
    form_title?: string;
    syntax_role?: string;
    contextual_usage?: string;
    connection_id?: string;
  }[];
}
```

### 4.3 `L4.passive_potential` 四义项专条与兜底语法词条同构化

1. **新增 `voice.passive_potential` 标准四义项词条**：
   - 废除 `crates/readux-nlp/src/disambiguation/schema.rs` 中仅靠 4 行硬编码短句 `VOICE` 支撑 UI 解说的做法（保留 `VOICE` 仅作底层 fallback 标签），在 `readux-studio` 知识真源中建立与 L9 `ConstructionStaticEntryV4` 完全同构的专条 `voice.passive_potential`（词头 `〜れる／〜られる`，品词分类 `助动词`，语义分类 `语态・可能・敬语`），完整编撰 `passive`（被动承受）、`potential`（能力与条件可能）、`honorific`（尊敬礼遇）、`spontaneous`（自然自发）四个义项的 `resolved_title`、`domain_tag`、`gloss`、`connection`（区分五段接 `れる` 与一段/カ变/サ变接 `られる`）、`usage_tip`（如五段可能动词 `読める` 与 `ら抜き言葉` 现代口语现象、自发动词限定于 `思う・思い出す・案じる・偲ぶ` 等心理感知词群、尊敬语与 `お〜になる` 敬度对比）及每义项 2 条典型双语例句。
2. **内置兜底助词/助动词（`particles.json` / `auxiliaries.json`）同构编译**：
   - 在 `build_grammar_catalog.py` / 前端适配层将 `particles.json`（25 条）与 `auxiliaries.json`（7 条）按同一 `AuthoredGrammarBlockModel` 规范化：每个 `sense` 自动映射 `sense_number`、`domain_tag`（取规范化中文词性小类，如 `终助词`、`副助词`）、`title`、`gloss`（原 `meaning`）、`connection` 与 `examples`，消除两套渲染模板。

### 4.4 高置信替代标题（`resolved_title`）与词类分类补全标准及示范词条

**编写规范**：
- `function_title`（多义总括标题）：用于多义全展开态表头，概括该助词/构式的核心功能谱系，禁用「格助词与断定中顿」这类把品词名和功能名混拼的写法，改用 `动作场所・手段・原因与断定中顿` 或简明 `场所・手段・原因等`。
- `senses[].resolved_title`（高置信替代标题）：用于高置信折叠态表头，必须**单独成义、精准直白、4–10 个汉字**，让读者在不展开正文的情况下仅扫一眼词头行（如 `〜で` `动作借用的手段・工具`）即完成 80% 的阅读理解。

以下给出核心代表条目的完整 Schema v4 编修标准示范：

| 条目 ID (`canonical_form`) | `pos_category` / `semantic_category` | 总括 `function_title`（低置信全展开显示） | 义项 `id` | `domain_tag` | 列表短名 `title` | 高置信替代标题 `resolved_title`（高置信主显） | 义项级 `connection` / `usage_tip` 要点 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **`relation.case.ni`** (`〜に`) | `格助词` / `空间・时间・对象` | `所在・时间・终点与对象` | `location_exist` | `空间位置` | `存在与停留地点` | `人或事物存在・停留的位置` | 场所词 ＋ に ＋ 存在动词（いる・ある・住む）；动态动作用「で」 |
| 同上 | 同上 | 同上 | `time_point` | `时间节点` | `发生时刻与次序` | `动作发生的具体时间点` | 具体时刻・日期・星期 ＋ に；「今日・毎日」等相对时间词后不加 |
| 同上 | 同上 | 同上 | `goal_destination` | `移动终点` | `到达点与附着点` | `移动的目的地或附着位置` | 场所・位置名词 ＋ に ＋ 移动/附着动词（着く・入る・乗る・書く） |
| 同上 | 同上 | 同上 | `target_recipient` | `指向对象` | `动作与授受对象` | `动作、授受或评价指向的对象` | 人物・对象名词 ＋ に（会う・教える・聞く・似ている） |
| 同上 | 同上 | 同上 | `agent_passive` | `动作主体` | `被动与能力主体` | `被动句的动作发出者或能力主体` | 人物名词 ＋ に ＋ 被动・使役・可能谓语 |
| 同上 | 同上 | 同上 | `result_change` | `变化结果` | `变化结果与选定角色` | `事物变化后的结果或状态` | 名词・形容动词词干 ＋ に ＋ 变化/选定动词（なる・する・選ぶ） |
| 同上 | 同上 | 同上 | `purpose` | `行为目的` | `移动目的与用途` | `外出或往来行动的目的` | 动词连用形／动作性名词 ＋ に ＋ 往来动词（行く・来る・帰る） |
| 同上 | 同上 | 同上 | `manner_state` | `方式样态` | `动作姿态与方式` | `动作进行时的姿态或方式` | 形容动词词干・状态词 ＋ に |
| 同上 | 同上 | 同上 | `cause_basis` | `原因基准` | `心理诱因与比例基准` | `引发心理反应的原因或比例单位` | 起因名词 ＋ に（驚く・困る）；数量时段 ＋ に ＋ 次数（週に三回） |
| **`relation.case.de`** (`〜で`) | `格助词・助动词` / `场所・手段・原因` | `场所・手段・原因与中顿` | `location_action` | `动作场所` | `动作与事件发生地` | `动作或事件发生的场所` | 场所・机构名词 ＋ で ＋ 动态动词 |
| 同上 | 同上 | 同上 | `means_tool` | `手段媒介` | `手段・工具・材料` | `动作借用的工具、交通手段或材料` | 工具・交通・语言・原料名词 ＋ で |
| 同上 | 同上 | 同上 | `manner_state` | `伴随状态` | `方式・状态与数量单位` | `动作进行时的伴随状态或数量条件` | 状态・数量短语 ＋ で（笑顔で・三人で・百円で） |
| 同上 | 同上 | 同上 | `acting_party` | `团体主体` | `实施动作的组织主体` | `负责实施动作的机构或群体` | 组织・部门・集体名词 ＋ で |
| 同上 | 同上 | 同上 | `cause_reason` | `原因理由` | `客观原因与诱因` | `导致结果的客观原因或理由` | 事故・自然现象・生理状态名词 ＋ で |
| 同上 | 同上 | 同上 | `scope_limit` | `范围基准` | `比较范围与期限上限` | `限定评价、最级比较的范围或期限` | 范围・领域・时间上限名词 ＋ で（世界で一番・今日で終わる） |
| 同上 | 同上 | 同上 | `ellipsis_or_copula` | `断定中顿` | `断定中顿与句末省略` | `名词谓语句的并列中顿或句末余韵` | 名词・形容动词词干 ＋ で（助动词「だ」连用形，连接后句或句末停顿） |
| **`construction.tame`** (`〜ため（に）`, `ために`) | `从句接续` / `原因・目的` | `客观原因与行为目的` | `cause` | `原因理由` | `客观原因与理由` | `引发后句结果的客观原因` | 动词・形容词过去形/普通形・名词＋の ＋ ため（に）；后句多为既成事实 |
| 同上 | 同上 | 同上 | `purpose` | `行为目的` | `行动目标与受益方` | `意志行动所要达成的目的` | 意志动词辞书形・名词＋の ＋ ため（に）；前后句主语通常一致 |
| **`voice.passive_potential`** (`〜（ら）れる`) | `助动词` / `语态・可能・敬语` | `被动・可能・尊敬与自发` | `passive` | `被动承受` | `被动与受害影响` | `承受他人动作或受客观事件波及` | 五段未然形＋れる／一段等未然形＋られる；动作发出者多用「に」标示 |
| 同上 | 同上 | 同上 | `potential` | `能力可能` | `能力具备与条件允许` | `具备某种能力或客观条件允许` | 一段未然形＋られる（如「見られる」）；现代五段多用可能动词（如「読める」） |
| 同上 | 同上 | 同上 | `honorific` | `尊敬礼遇` | `主语尊敬表达` | `对动作主体表达敬意（尊敬语）` | 不改变句子主宾格框（仍为「〜が〜を〜（ら）れる」），敬度略低于「お〜になる」 |
| 同上 | 同上 | 同上 | `spontaneous` | `心理自发` | `自然浮现的思绪感知` | `不由自主产生的回忆、担忧或感受` | 多接「思う・思い出す・案じる・偲ぶ・感じられる」等心理感知动词 |

### 4.5 零内部术语与去晦涩化清洗规范、替换词表及编译器静态校验条件

为保证没有任何内部对话、提示词、工程黑话或晦涩语言学术语进入用户界面，建立**「源数据全量清洗 + 编译期物理剥离 + 静态正则阻断」**三道防线：

1. **编译期物理剥离内部控制项**：
   - `build_construction_catalog.py` 在输出 `construction_entries.json`（即 `.rkpack` 的 `l9_entries` 段）时，**物理过滤所有 `sense.id == "literal_split"` 的对象**，并按剩余可见义项顺序自动生成 `sense_number = 1..K`；`literal_split` 仅保留在 `construction_matcher.json`（`l9_matcher` 段）的 `disambiguation_pool` 中供 Rust L10 引擎内部拆分判定使用。
2. **清理前端代码中的硬编码工程占位文本**：
   - 修改 `src/grammar/particleEntries.ts`：删除 `hydrateParticleEntries` 与 `particleLookup` 中硬编码的 `"接续规则映射到正式补助动词本体。"`、`"见正式 operator 接续条件。"`、`"补助动词本体；接续形式由独立 operator 表达。"`、`"见对应补助 operator。"`，统一改为按 `canonical_concept_id` 从已水合的 `grammar_frontend.explanations` 中提取真实中文功能摘要、接续条件与双语例句。
   - 修改 `src/components/reader/ReaderMorphologyEntry.vue`：移除向普通读者裸露内部诊断与原始候选列表的 `<details class="morphology-entry__diagnostics"><summary>识别详情</summary>...</details>`。
3. **全量晦涩术语与内部表达替换表（覆盖 `l9_entries`、`grammar/source/explanations`、`particles.json`、`auxiliaries.json`、`morphology/source`）**：

   | 需清洗的晦涩/内部表达（实测检出项） | 统一替换为自然、专业的现代汉语词典表述 |
   | :--- | :--- |
   | `体言`（如 `修饰后续体言`、`体言接续形`） | `名词` 或 `名词性词语`（如 `作定语修饰后续名词`） |
   | `用言` / `补助用言`（`l9_entries` 与 `explanations` 共 250+ 处） | `动词、形容词`（接续公式中统一写 `动词・形容词` 或具体词类；`补助用言` 改写为 `补助动词（或补助形容词）`） |
   | `述语` / `状态述语化` | `谓语` / `构成状态谓语` |
   | `前项事态` / `后项事态` / `既定事态` | `前句所述情况` / `后续结果（或动作）` / `既成事实` |
   | `从句论元` / `充当论元` / `斜格` / `格成分` | `从句中的修饰成分（如主语、宾语）` / `作句子成分` / `名词短语` |
   | `否定算子` / `辖域` / `不改变句子真值` / `真值条件` / `前接命题` | `否定表达（如「ない」）` / `否定所针对的范围` / `不改变句子的基本事实` / `句子成立的条件` / `前接判断（或句子内容）` |
   | `着点` / `存在点` / `舞台` | `到达点（或目的地）` / `所在位置` / `动作发生的场所` |
   | `施事` / `受事` | `动作发出者` / `动作承受者` |
   | `当为`（如 `本质感叹与当为`、`operator: obligation`） | `情理应当` / `应当・义务` |
   | `不归入本条` / `本条不…` / `不作固定构式处理` / `另行建档` / `由…承接` | 全部删除内部边界自白，必要时改写为正面参见提示（如 `表“……”时参见「……」`） |
   | 槽位复述模板（39 处 `以「{antecedent}」作为...`、`结合上下文判断「{source}」在句中的作用`） | 删去空洞套话；确需语境注记时直指本句具体语义关系，否则留空由清晰独立的 `gloss` 主导展示 |

4. **打包编译器静态阻断校验（`release/build_packs.py` & `build_construction_catalog.py`）**：
   - 对所有打入 `l9_entries.json`、`grammar_frontend.json`、`morphology_frontend.json` 的用户可见文本字段执行静态校验：
     - 阻断一切 AI/提示词/系统内部词（`提示词|prompt|LLM|DeepSeek|Claude|GPT|Codex|System\s*[12]|GiNZA|UniDic|Vibrato|\bUD\b|\bL[0-9]+\b|\bG[1-7]\b|\bR[12]\b|\bE1\b|Pass\s*[123]|literal_split|fast_local|deep_reasoning|置信度|算子|论元|辖域|真值|兜底|不归入本条|不作固定构式|operator`）；
     - 阻断多义词条（可见 `senses.length >= 2`）中任一可见 `sense` 缺失 `resolved_title`、`domain_tag`、`gloss` 或 `examples` 为空的情况；
     - 阻断 `pos_category` 不在受控词表或为空的情况。

---

## 5. 模型导出约束与 Rust / WASM 分析协议升级

### 5.1 System 1 模型清单 `active_slots` 约束与 `.rmpack` 打包规范

1. **扩展 `manifest.json` 活跃槽位声明（`readux-studio/ml/system1/calibrate_and_eval.py`）**：
   - 在校准完成后写出 `manifest.json` 时，除既有 `slots`（109 项固定槽位索引表，保证增量训练编号稳定）外，新增两个显式字段：
     - `supported_entries: Vec<String>`：在训练与校准集中具备有效正样本且完成温度校准的条目 ID 列表（如 R6/R8 当前的 10 个核心条目）；
     - `active_slots: Vec<String>`：实际参与监督训练的槽位键子集（排除 `zero_support_slots`）。
   - 在 `release/build_packs.py`（或 `ml/system1/pack_rmpack.py`）中提供标准 `.rmpack` 打包入口，将 `manifest.json`、`tokenizer.json`、`encoder.onnx`、`sense.onnx`、`attachment.onnx` 封装为带 SHA-256 段校验与 Ed25519 签名的 `dist/system1.rmpack`。
2. **`crates/readux-system1/src/model.rs` 运行期安全过滤**：
   - `Model` 加载 `Manifest` 时构建 `active_entries: HashSet<String>`：
     - 若 `manifest.supported_entries` 非空，直接采用该集合；
     - 向后兼容现有 R6/R7 模型目录：若 `supported_entries` 缺省但 `entry_temperatures` 非空，则以 `entry_temperatures.keys()` 作为已校准受训条目集（防止旧模型包对 22 个未训练条目静默打分）。
   - 在 `Model::score` 与 `Model::score_v4` 中，若某 `DecisionPoint` 所属 `entry_id`（或 `L4.passive_potential`）不在 `self.active_entries` 中，**直接跳过该点的分类头推理（不返回 `DecisionOutcome`）**。该裁决点随后在 L9 中自然归入 `SenseResolutionKind::UnscoredAmbiguous`，既消除随机伪概率，又节省无效的分类头矩阵运算耗时。

### 5.2 含 `literal_split` 可拆分构式的概率阈值与条件分布计算规则

对于同时包含可见构式义项 $S_{\text{vis}} = \{s_1, \dots, s_m\}$ 与内部非构式拆分项 $s_{\text{split}} = \text{literal\_split}$ 的构式（如 `construction.tame`，$S_{\text{vis}} = \{\text{cause}, \text{purpose}\}$）：

1. **第一阶段拆分判定**：若 $p_{\text{raw}}(s_{\text{split}}) \ge 0.85$，按既有可逆回流机制将该构式标记为 `superseded_by_occurrence_id = "split:literal"`，释放底层休眠的格关系/连体关系进入第二阶段消歧，该构式不进入前端词典面板。
2. **未触发拆分时的门控与展示概率**：若 $p_{\text{raw}}(s_{\text{split}}) < 0.85$，构式保留：
   - **高置信折叠判定必须使用含 $s_{\text{split}}$ 的全空间原始校准概率 $p_{\text{raw}}$**，而不能用剥离 $s_{\text{split}}$ 后重归一化的概率。设可见义项中最高原始概率为 $p_{(1)} = \max_{s \in S_{\text{vis}}} p_{\text{raw}}(s)$，全候选（含 $s_{\text{split}}$）中次高概率为 $p_{(2)}$：仅当 $p_{(1)} \ge 0.85$ 且 $p_{(1)} - p_{(2)} \ge 0.20$ 时，才判定为 `ModelHighConfidence`；否则（例如 $p(\text{purpose}) = 0.48, p(\text{cause}) = 0.04, p(\text{literal\_split}) = 0.48$）判定为 `ModelAmbiguous`（默认全展开），避免因剔除 $s_{\text{split}}$ 重归一化把 $0.48 / 0.52 = 92.3\%$ 误判为高置信。
   - 写入实例 `sense_scores` 时过滤掉 `literal_split` 项，仅保留可见义项的原始校准概率 $p_{\text{raw}}(s)$，排序单调性与全空间完全一致，且概率数值诚实反映模型校准置信度。

### 5.3 五态消歧裁决结构（`SenseResolutionKind` / `SenseCandidateScore`）与 L9/L4 无损写回

在 `crates/readux-nlp/src/disambiguation/schema.rs` 中定义跨层共享的轻量裁决结果结构，并内联挂载至 `ConstructionOccurrence`、`RelationExplanation`、`MorphologyGroupExplanation` 与 `MorphologyOperator`：

```rust
/// 面向下游投影与 UI 排版决策的五态消歧分类
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SenseResolutionKind {
    /// 词条仅含 1 个用户可见义项（不含内部 literal_split）
    #[default]
    Monosemous,
    /// 多义词条命中声明式硬判分支（resolution == "hard" 或确定性子规则）
    RuleDeterministic,
    /// 模型已校准推理，Top-1 概率 >= 0.85 且 (Top-1 - Top-2) >= 0.20，未触发复杂句降级
    ModelHighConfidence,
    /// 模型已校准推理，但未达高置信双条件或触发复杂句动态降级，附带完整校准分布
    ModelAmbiguous,
    /// 多义词条但无模型评分（未加载模型 / 未激活槽位 / static_parallel 并列词条）
    UnscoredAmbiguous,
}

/// 单个可见候选义项的评分与规则倾向快照
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SenseCandidateScore {
    pub sense_id: String,
    /// 模型温度校准后的概率 [0.0, 1.0]；无模型评分时为 None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f32>,
    /// 是否为 L9 规则求值命中的默认/启发式分支
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_rule_default: bool,
}
```

**`crates/readux-construction/src/disambiguation.rs` 写回逻辑改造**：
1. **高置信命中（`ModelHighConfidence`，`p1 >= 0.85 && margin >= 0.20 && tier == FastLocal`）**：
   - 更新 `resolved_sense_id = Some(top1_id)`、`status = AnalysisStatus::Observed`，并同步更新句法图短标签 `short_label`、`refined_role_title`、`row_label`；
   - **保留完整 `sense_scores`（按词条 `candidate_pool` 编撰默认顺序存储所有可见义项及其校准 `score`）**，并将 `resolution_kind` 设为 `SenseResolutionKind::ModelHighConfidence`、`confidence = Some(p1)`；不再丢失其余被折叠义项的数据。
2. **模型中低置信（`ModelAmbiguous`，存在有效 `outcome` 但未满足高置信双条件或触发 `DeepReasoning`）**：
   - 句法图弧线短标签维持稳健（保留规则启发式标签且 `status = AnalysisStatus::Candidate`）；
   - 将 `resolution_kind = SenseResolutionKind::ModelAmbiguous`、`confidence = Some(p1)` 以及全部可见候选的 `sense_scores` **完整写回实例**（不再像旧版那样因 `!r.applied` 而丢弃 `outcome`）。
3. **规则硬判（`RuleDeterministic`）与未评分多义（`UnscoredAmbiguous`）**：
   - 多义词条命中 `resolution: "hard"` 分支时：写入 `resolution_kind = RuleDeterministic`，`sense_scores` 仍填入该词条其余可见义项（`score: None`，命中项 `is_rule_default: true`），以便用户在词典面板点击“其他用法”时仍能查阅该助词的完整词典义项；
   - 未加载模型或命中未激活槽位条目或 `static_parallel` 条目时：写入 `resolution_kind = UnscoredAmbiguous` 与全量可见 `sense_scores`（`score: None`）。
4. **L4 `apply_voice` 同步改造**：
   - 对 `MorphologyOperator`（`kind == "passive_potential"`）及关联 `MorphologyOccurrence` 同样写入 `resolution_kind`、`resolved_sense_id`（高置信时）与 4 项 `sense_scores`。高置信时 `op.label` 更新为具体语态名（`被动` / `可能` / `尊敬` / `自发`）；中低置信或未评分时 `op.label` 保持紧凑总称，详细四义项对比交由词典面板语法块呈现。

### 5.4 会话裁剪投影、Layer B2 缓存键与桌面 / Web WASM / 冻结分片跨端一致性

```mermaid
flowchart LR
    subgraph Studio["ReadUX-Studio (单一真源)"]
        K["knowledge/ (Schema v4 词条 + 清洗后解说)"] --> RK["dist/full.rkpack & free.rkpack"]
        M["ml/system1/ (校准 + active_slots)"] --> RM["dist/system1.rmpack"]
    end

    subgraph Engine["Rust 分析与缓存层 (Desktop & WASM)"]
        RK --> L9["readux-construction (L9 匹配)"]
        RM --> S1["readux-system1 (活跃槽位推理)"]
        L9 --> Pipe["两阶段裁决写回\nresolution_kind + sense_scores"]
        S1 --> Pipe
        Pipe --> B2["CacheV2 Layer B2 / Frozen Shards\n(内联紧凑 sense_scores, 剥离重型 SentenceInput)"]
    end

    subgraph UI["前端词典与阅读器视图 (Scroll / Paged / Guide)"]
        RK --> Hydrate["knowledgePack.ts 运行期水合"]
        B2 --> Block["dictionaryGrammarBlock.ts\n置信度分级 + 默认序/置信度序"]
        Hydrate --> Block
        Kdict[".kdict 多词典查询 (不短路)"] --> Panel["TooltipPanel.vue\n上方：助词/构式词典块\n下方：三方通用词典矩阵"]
        Block --> Panel
    end
```

- **载荷开销核算**：`project_session_document` 继续清空 `slim.disambiguation.sentences` 与 `slim.disambiguation.decisions`。由于 `resolution_kind` + `sense_scores` 直接内联在 L9/L4 实例上，按每分析单元（~768 字）平均约 18–25 个多义裁决点、每点 3–6 个 `(sense_id, f32)` 计算，单单元序列化体积仅增加约 **`0.9–1.4 KB`**（Zstd 压缩后 `< 350 B`），零额外 IPC 往返。
- **缓存隔离与修订号递增**：递增 `readux_construction::construction::ALGORITHM_REVISION`（`15 -> 16`），仅触发 `cache-v2.sqlite` 的 **Layer B2（`linguistic_units`）** 重建，**Layer A（GiNZA/UniDic）与 Layer B1（L4/L7）缓存 100% 保留命中**。
- **桌面端与 Web/WASM 端行为一致性**：
  - 桌面端加载 `.rmpack` 后实时产出 `ModelHighConfidence` / `ModelAmbiguous`；
  - 静态书库与 Web 端匹配预分析冻结分片时，直接从分片 `UnifiedDocument` 读取已持久化的 `sense_scores`，浏览器无需运行重型推理即可完整呈现置信度折叠与双序切换；
  - Web 端对用户本地新导入书籍执行纯 WASM Worker 分析时，硬判分支产出 `RuleDeterministic`（默认折叠其他），其余多义分支产出 `UnscoredAmbiguous`（默认全展开 + 默认序），同一套前端组件无缝处理。

---

## 6. 置信度分级、默认折叠/全展开状态机与双序排列机制

### 6.1 校准置信度与次优间隔（Margin）双条件判定依据

单靠 Top-1 概率阈值无法覆盖二义项近似平分之外的边缘分布，结合 R6 校准实验（`ECE = 0.0165`，`@0.85` 精确率 `94.46%`），高置信自动收起其他义项必须同时满足两项条件：

$$
p_{(1)} \ge T_{\text{high}} \quad \land \quad p_{(1)} - p_{(2)} \ge \Delta_{\min}
$$

其中：
- $T_{\text{high}} = 0.85$（高置信主阈值，在 R6 验证集上覆盖 `80.85%` 的样本且精确率达 `94.46%`）；
- $\Delta_{\min} = 0.20$（Top-1 与 Top-2 最小概率间隔；当 $p_{(1)} \ge 0.85$ 时客观上必有 $p_{(2)} \le 0.15$，故 $p_{(1)} - p_{(2)} \ge 0.70 > 0.20$ 自然成立；显式保留 $\Delta_{\min}$ 可在未来支持按条目微调 $T_{\text{high}} \in [0.75, 0.85]$ 时防止 $0.58$ vs $0.42$ 类的双峰竞争被误折叠）；
- 同时未触发长难句动态降级条件（即不满足 `p1 < 0.85 && (quote_depth >= 2 || pred_absent || (tokens > 64 && nested_coordination))`）。

### 6.2 五种裁决状态到两类 UI 展开态的确定性映射矩阵

| `SenseResolutionKind` | 触发场景 | UI 展开模式 | 头部主标题取值 | 排序切换控件 (`默认序 \| 置信度序`) | 概率标签展示 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`Monosemous`** | 单义构式/关系（可见 `senses.length <= 1`） | **单义直展**（无折叠区） | `entry.resolved_title ?? entry.function_title` | 隐藏（仅 1 项） | 不显示 |
| **`RuleDeterministic`** | 多义词条命中确定性硬判分支 | **情况 A：默认折叠其他**<br/>仅展开命中义项；其余 `K-1` 项收入底部 `其他用法（K-1 项）` 折叠栏 | **命中义项的 `sense.resolved_title`** | 隐藏（硬判无其余项概率分布，折叠栏展开后固定按默认序排列） | 主选显示极简标签 `句中匹配`（不标 `100%`） |
| **`ModelHighConfidence`** | 模型已校准且 $p_{(1)} \ge 0.85$ | **情况 A：默认折叠其他**<br/>首屏完整展开 Top-1 主选义项（含专属接续、用法、例句）；其余 `K-1` 项默认折叠 | **Top-1 义项的 `sense.resolved_title`** | 折叠状态下隐藏以保持首屏极简；**展开「其他用法」后在折叠区头部右侧显示**，可切换其余项（或全表）的排列顺序 | 主选及展开后的各候选附低调百分比微标（如 `94%`、`4%`） |
| **`ModelAmbiguous`** | 模型已校准但 $p_{(1)} < 0.85$ 或动态降级 | **情况 B：默认全展开**<br/>全部 `K` 个可见候选义项以词典 `.sense-tree` 全量展开 | **词条总括标题 `entry.function_title`** | **块头部右侧直接显示** `[置信度序 \| 默认序]`（有模型分数时首次默认 `置信度序`，用户切换后记忆偏好） | 各义项标题行附低调校准百分比（如 `54%`、`36%`、`10%`），Top-1 圆标实心高亮 |
| **`UnscoredAmbiguous`** | 未加载模型 / 未激活槽位条目 / `static_parallel` 并列词条 / 内置兜底词条 | **情况 B：默认全展开**<br/>全部 `K` 个可见义项以标准词典 `.sense-tree` 全量展开 | **词条总括标题 `entry.function_title`** | **隐藏**（无模型校准分数时不提供伪置信度排序，固定按词典语言学默认序排列；若 `static_parallel` 命中硬判首选则加星标提示） | 不显示任何百分比数字 |

### 6.3 「默认顺序」与「置信度顺序」切换逻辑、固有义项圆标锚定与偏好持久化

1. **固有词典义项圆标（`① ② ③...`）锚定规则**：
   - 每个可见义项在编译期拥有按语言学核心义 → 引申义编排的固定 `sense_number`（`1..K`，渲染为圆圈数字或 `.sense-marker` 数字 `1, 2, 3`）。
   - 在**默认顺序（`default`）**下，义项按 `sense_number` 升序排列（`1 → 2 → 3 → ...`），符合传统词典固定编号查阅习惯；若存在模型 Top-1 或规则倾向项，通过主色实心 `.sense-marker` 与柔和浅底左边框标示当前句倾向项，不打乱词典固有次序。
   - 在**置信度顺序（`confidence`）**下，义项按校准 `score` 降序排列（分数相同时按 `sense_number` 升序打破平局）。**每个义项依然保留其固有 `sense_number` 圆标**（例如第 `3` 义项 `61%` 排在首行、第 `1` 义项 `28%` 排在次行）：读者既能第一时间看到当前句概率最高的解释，又能保持对“这是该词第 3 义项”的稳定认知锚点，在点击切换 `默认序 / 置信度序` 时不会发生编号与内容错位。
2. **排序偏好持久化**：
   - 在 `localStorage` 维护轻量键值 `readux.reader.grammarSenseOrder`（`"confidence" | "default"`，默认 `"confidence"`）。当词条存在有效模型校准分数时读取该偏好；当词条无模型分数时自动回退 `"default"`。

---

## 7. 词典面板融合 UI 架构、DOM/CSS 规格与多面板去重协同

### 7.1 查询链路去短路：语境语法词典块与三方 `.kdict` 词典并行呈现

改造 `src/composables/reader/useReaderLookup.ts` 与 `src/components/TooltipPanel.vue` 的数据流：

1. **移除 `useReaderLookup.ts` 中的助词短路返回**：
   - 在 `queryTarget` 与 `queryComponentTarget` 中，**不再因 `builtinParticleForTarget` 非空而跳过 `fetchLookupDocument`**。无论用户点击实词、助词还是构式词元，统一向后端请求当前 `target` 的 `.kdict` 多词典查询结果写入 `activeLookup`。
   - 若用户仅安装了极简 `starter.kdict`（未收录某虚词）导致 `activeLookup` 无可展示词条（`!hasAvailableDictionaries`），且当前存在语境语法词典块（`grammarBlock !== null`），`TooltipPanel` **静默隐藏空的「未找到……的词条」提示与空词典切换栏**，仅干净展示语境语法词典块；若用户安装了大辞林、小学馆或 Crown，下方正常渲染三方词典切换栏与权威原词释义。
2. **同步派生 `activeGrammarBlock`（零异步等待）**：
   - 新增纯函数投影模块 `src/reader/dictionaryGrammarBlock.ts`，根据当前激活焦点 `focusRange`、所属单元 `UnifiedDocument` 与运行期水合的 `ConstructionStaticEntryV4` / 内置语法库，同步解析当前应在词典面板展示的语法/构式内容块（仲裁优先级与句法层严格一致：**外层呼应构式骨架 > 局部构式骨架/尾活用 > 2 层以上助词叠加栈 > 单助词/接续标记关系 > 连续活用分组 > L4 `passive_potential` 语态助动词 > 无句法命中时的内置兜底助词/助动词**；若点击位置仅为某构式或格关系的实词论元 `argument`，返回 `null`，绝不干扰纯实词查词）。

### 7.2 `DictionaryGrammarBlock.vue` DOM 结构与词典 CSS 类名复用映射

新建 `src/components/dictionary/DictionaryGrammarBlock.vue`，挂载于 `TooltipPanel.vue` 的 `.tooltip-header` 下方、通用词典切换栏上方，直接导入并复用 `src/styles/dictionaries/generic.css`：

| 视觉组件要素 | 复用的词典 CSS 类名 / 新增极简修饰类 | 样式与排版行为说明 |
| :--- | :--- | :--- |
| **外层节容器** | `.tooltip-section.dict-grammar-block` + `.dictionary-content` | 沿用 `.tooltip-section` 的 `1px solid var(--border-color)` 顶分隔线与 `10px` 内边距；字体、行高与语言族完全继承 `.dictionary-content` |
| **块表头栏** | `.dictionary-section__header.dict-grammar-block__head` | 左：`canonical_form`（主色日文粗体）+ `【reading】`（可选）+ **动态主标题**（高置信取 `sense.resolved_title`，全展开取 `entry.function_title`）+ `.dictionary-tag`（品词分类如 `格助词`、语域如 `书面`）；右：紧凑分段胶囊 `[置信度序 \| 默认序]` |
| **本句构成与叠加微栏** | `.dict-grammar-block__context` | 紧凑单行弹性流（`gap: 4px; margin: 6px 0 8px`）：渲染本句槽位交互短芯片（`[部屋] ＋ [に] → [いる]`，悬停联动正文高亮，点击触发 `focusRange`）；若 `particleStack.length >= 2` 紧随展示叠加拆解微签；若有构式当前活用变形则以 `.dictionary-tag` 前缀单行说明 |
| **义项列表** | `<ol class="sense-tree">` → `<li class="sense-node">` → `.sense-main` | 100% 复用 `DictionarySenseTree` 的网格布局（`grid-template-columns: minmax(1.65rem, auto) minmax(0, 1fr); gap: 7px`） |
| **义项编号圆标** | `.sense-marker`（主推项加 `.is-primary`） | 复用 `1.55rem` 圆形徽章显示固有 `sense_number`；非主推候选在全展开态下使用次级浅描边态（对齐 `sense-tree--depth-1 .sense-marker` 的空心圆样式），主次对比一目了然 |
| **义项标题、分类与释义** | `.sense-gloss-group` + `.dictionary-tag` + `.sense-definition` | 首行：`.dictionary-tag`（`domain_tag`，如 `手段媒介`）+ 粗体义项标题/核心释义 `gloss` + 右侧低调置信度胶囊（`font-variant-numeric: tabular-nums`）；次行 `.sense-definition` 渲染本句语境补充注记（非空且不重复时） |
| **义项接续与用法提示** | `.sense-note` | 复用 `0.78rem` `--dictionary-muted` 紧凑排布 `接续：...` 与 `提示：...` |
| **义项双语例句** | `<DictionaryExamples :examples="..." />` | 100% 复用现有词典左竖线浅底例句浏览器与 2 条分页机制 |
| **高置信折叠其他义项栏** | `.dictionary-section` + `<details class="relation-group">` | 100% 复用 `TooltipPanel.vue` 底部的虚线分隔折叠栏样式：`<summary><span>其他用法 · 行动目的、被动主体等</span><span>8 项</span></summary>`，展开后内部渲染含其余义项的 `<ol class="sense-tree">` 与排序切换钮 |
| **用法通则与近义辨析小节** | `.dictionary-section`（专栏徽章参考 `crown.css` `.kg_data_hikaku`） | 以 `用法` / `辨析` 浅主色微标签引导紧凑条目；在多义全展开态下若超过 2 条则自动置入 `<details class="relation-group">` 折叠收纳 |

### 7.3 三种典型视图形态线框规格（高置信折叠态 / 低置信全展开态 / 单义构式态）

#### 形态一：高置信默认折叠其他（以「バスで行く」点击「で」为例，`ModelHighConfidence`, `p = 0.94`）
```text
┌──────────────────────────────────────────────────────────┐
│ で                         │ 格助词        │ 手段格       │ ← TooltipPanel 原生三栏表头
│                            │ 无活用        │ 修饰「行く」 │
├──────────────────────────────────────────────────────────┤
│ 〜で  动作借用的工具、交通手段或材料      [格助词] [94%] │ ← resolved_title 高置信替代标题
│ [バス] ＋ [で] → [行く]                                  │ ← 本句槽位联动微芯片
│                                                          │
│ (2) [手段媒介] 表示动作所使用的交通工具、器具、语言或原料│ ← .sense-marker(固有②) + gloss
│     接续：工具・交通手段・语言・原料名词 ＋ で           │ ← .sense-note (义项专属接续)
│     ┃ 毎日バスで会社に通っている。                       │ ← DictionaryExamples (义项专属例句)
│     ┃ 每天坐公交车上下班。                               │
│ ╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌ │
│ ▸ 其他用法（动作场所、伴随状态、原因理由等）       6 项  │ ← 默认折叠（展开后可切 默认序|置信度序）
│ ▸ 用法与近义辨析（で vs に）                       2 项  │
├──────────────────────────────────────────────────────────┤
│ 词典 [D]  ( 大辞林 ) ( 小学館日中 ) ( クラウン )         │ ← 下方无损保留三方权威词典！
│ (1) 格助詞。動作・作用の行われる場所を表す……             │
└──────────────────────────────────────────────────────────┘
```

#### 形态二：中低置信默认全展开（以歧义句「雨で試合を見送った／会場で…」或边界句为例，`ModelAmbiguous`, `53% / 35% / 12%`）
```text
┌──────────────────────────────────────────────────────────┐
│ 〜で  场所・手段・原因与中顿     [格助词] [置信度序|默认序]│ ← 总括标题 + 双序切换分段胶囊
│ [広場] ＋ [で] → [集まる]                                │
│                                                          │
│ (1) [动作场所] 动作或事件发生的场所         53%  [例 ▾]  │ ← 按置信度降序，圆标保留固有编号
│     接续：场所・机构名词 ＋ で ＋ 动态动词               │
│ ○3  [伴随状态] 动作进行时的状态或范围条件   35%  [例 ▾]  │ ← 次高竞争项清晰并列
│     接续：状态・数量・方式名词 ＋ で                     │
│ ○5  [原因理由] 导致结果的客观原因或诱因     12%  [例 ▾]  │
│     接续：事件・现象名词 ＋ で                           │
│ ╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌ │
│ ▸ 其余低权重用法（3 项） / 用法与辨析（2 项）            │
├──────────────────────────────────────────────────────────┤
│ 词典 [D]  ( 大辞林 ) ( 小学館日中 ) ( クラウン )         │
└──────────────────────────────────────────────────────────┘
```
> 注：在「默认全展开」态下，所有候选义项均展开显示标题、语义标签、核心释义与接续；当某条目总义项极多（如 `に` 9 项）且末尾若干项校准概率极低（`< 3%`）时，在 `置信度序` 下前 4–5 个有效竞争义项直接完整展开，概率 `< 3%` 的极长尾零星项可紧凑列于同列表底部或单键全部拉平；切至 `默认序` 时 1..K 项严格按词典序号全量展开。

#### 形态三：构式表达与原词词典上下协同（以「嘘をつくわけではない」点击「わけ」为例，单义构式）
```text
┌──────────────────────────────────────────────────────────┐
│ 訳 【わけ】                │ 名词          │ 复合谓语核心 │ ← 原词表头与句法角色
├──────────────────────────────────────────────────────────┤
│ 〜わけではない 【わけではない】 部分否定与委婉澄清 [句末情态]│ ← 构式词典块首屏直达
│ [嘘をつく] ＋ [わけではない]                             │
│     对前句所述内容作部分否定或委婉澄清，表示并非完全如此。│
│     接续：动词・形容词普通形／名词＋の・形容动词＋な ＋ …│
│     ┃ 彼が嫌いなわけではないが、意見は合わない。         │
│     ┃ 并不是讨厌他，只是意见合不来。                     │
│ ▸ 近义辨析（わけにはいかない・わけがない）         2 项  │
├──────────────────────────────────────────────────────────┤
│ 表记  ( 訳 · わけ ) ( 理由 · わけ )                      │ ← 下方照常可查名词「訳」原词词典！
│ 词典 [D]  ( 大辞林 ) ( 小学館日中 ) ( クラウン )         │
└──────────────────────────────────────────────────────────┘
```

### 7.4 垂直空间预算控制与窄屏防溢出策略

1. **按义项数量自适应例句折叠**：
   - 折叠其他态（情况 A）或单义态：首屏仅 1 个激活义项，**直接展开**该义项的 `DictionaryExamples`（1–2 条）；
   - 全展开态（情况 B）：若展开义项数 `<= 3`，为首项默认展开 1 条短例，其余项点击 `[例 ▾]` 展开；若展开义项数 `>= 4`，全部义项默认收起例句块，点击任一义项标题行或 `[例 ▾]` 独立切换展开，防止 9 个义项 × 2 条例句把面板拉长至 `1,200px` 以上。
2. **纯虚词隐藏生词曝光操作栏**：
   - 在 `ReaderExplanationDock.vue` 中，当目标词性主类为 `助詞` 或 `助動詞`（且无独立实词词干）时，不渲染 `.reader-dock-lookup__state`（「未标记 · 曝光 N / 标为已知」），直接将 `38px` 黄金首屏空间让渡给词典释义。
3. **补齐 `TooltipPanel.vue` 的 `#summary` 活用简表插槽并防重**：
   - 在 `TooltipPanel.vue` 挂载 `<slot name="summary" />`，但仅当目标为活用实词且当前未由 `L9 MorphologyGroup` 或 `L4.passive_potential` 语法块完整展示同一步骤时显示，避免信息重复。

### 7.5 说明容器全局去重：退役 `ParticleGrammarPopover` 与底部 `ReaderGrammarPanel` 收敛定位

1. **统一收口并退役 `ParticleGrammarPopover.vue`**：
   - 在 `ReaderExplanationDock.vue`、`GrammarGuideExample.vue` 与 `L7InspectorApp.vue` 中，全部移除独立挂载的 `ParticleGrammarPopover`；所有助词、助动词与叠加栈均通过 `TooltipPanel` 内的 `DictionaryGrammarBlock` 渲染。
2. **解除悬浮气泡模式下构式与词典的互斥**：
   - 移除 `ReaderExplanationDock.vue` 第 101–126 行在 `!docked` 下用独立 `ReaderExplanationBubble + ReaderConstructionEntry` 顶替 `TooltipPanel` 的分支；悬浮气泡模式与固定侧栏/抽屉模式完全一致，均在 `TooltipPanel` 内同时提供「构式词典块 + 原词三方词典」。
3. **收敛侧栏底部 `ReaderGrammarPanel.vue` 为「本句语法概览导航栏」**：
   - 当上方 `TooltipPanel` 已激活并渲染了当前焦点的 `DictionaryGrammarBlock` 时，底部 `ReaderGrammarPanel` **自动切入紧凑 `brief` 概览导航模式**（不再在侧栏底部二次渲染同一条目的 `grammar-full` 标题、构成、释义、接续、用法、辨析与例句），仅列出本句包含的语法点摘要卡片（当前正在词典面板查看的项标示高亮选中态，点击同句其他语法点即联动聚焦并更新上方词典面板）；
   - 仅当用户在未打开任何词汇查词目标的情况下直接点击纯句法结构边（如无显式标记词的直接连体修饰从句 `relation.mod.adnominal_clause`）时，才在面板中展开该句法结构的完整词典化卡片。

### 7.6 滚动端、分页端、语法指南、竖排模式与墨水屏主题同步要求

遵守仓库双端同步约束，UI 接入必须同步覆盖以下五处环境：
1. **滚动阅读器（`ReaderDocumentView.vue` + `composables/reader/scroll/`）与分页阅读器（`PagedReaderView.vue` + `composables/reader/paged/`）**：统一通过共享 `useReaderLookup`、`useReaderGrammarFocus` 与 `ReaderExplanationDock.vue` 注入 `activeGrammarBlock`；验证点击正文胶囊、点击句法短标签/弧线/托盘、点击无行距简化装饰三条路径在双端行为完全一致。
2. **底部抽屉（`sheet`，视口 `<= 960px`）与悬浮气泡（`modal`）动态重测**：`DictionaryGrammarBlock` 内折叠展开「其他用法」、展开单义项例句或切换排序顺序时，`useReaderLookupSession.ts` 的 `ResizeObserver` 自动重算悬浮气泡坐标以防贴边裁切，`useExplanationSheet.ts` 正确按含语法块的 `TooltipPanel` 高度计算默认停靠位置。
3. **交互式语法指南（`GrammarGuideExample.vue`）**：例句点击助词或构式时复用同一 `TooltipPanel + DictionaryGrammarBlock`，消除指南与主阅读器的体验落差。
4. **原生竖排（`vertical-rl`）与墨水屏主题（`eink.css`）**：侧栏与气泡内部排版保持水平阅读流（`writing-mode: horizontal-tb`）；在 `eink.css` 高对比黑白主题下，禁用半透明渐变与过渡动画，圆标 `.sense-marker` 与切换胶囊使用实线高对比边框区分选中态。

---

## 8. 分阶段实施路线图、原子提交规划与验证矩阵

遵循仓库「单主题短寿命分支、`git worktree` 隔离、按独立可编译子阶段原子提交」的工程规范，整体实施拆分为 6 个有序闭环阶段。

### 8.1 工作区分支基线整合（对齐 `feat/pack-phase2` 与最新 `readux-studio` 产物）

- 在开始代码修改前，先核对并保护当前工作区未提交改动，基于最新的 **`feat/pack-phase2`（含 `readux-pack` 容器加载器、前端运行期 `.rkpack` 水合及 `readux-system1` v3/v4 协议支持）** 创建实施工作树与专题分支 `feat/disambiguation-dictionary-integration`；
- 在私有仓 `d:\PROJ\GIT\readux-studio` 同步建立对应知识与导出分支，通过 `READUX_KNOWLEDGE_PACK` 与 `READUX_SYSTEM1_DIR`（或 `.rmpack`）联调验证。

### 8.2 六阶段原子实施计划（Phase 1–Phase 6）与 Commit Scope 规划

| 阶段 | 目标仓库与涉及模块 | 核心实施内容 | 对应 Commit 格式（遵循 `lefthook` `scope` 白名单） | 阶段完成轻量验证命令 |
| :--- | :--- | :--- | :--- | :--- |
| **Phase 1：模型活跃槽位保护与 `.rmpack` 打包** | `readux-studio`: `ml/system1/{calibrate_and_eval,export}.py`, `release/build_packs.py`<br/>`ReadUX`: `crates/readux-system1/src/model.rs` | 1. 校准导出 `manifest.json` 写入 `supported_entries` 与 `active_slots`，增加 `.rmpack` 标准封装输出；<br/>2. `readux-system1` 加载期解析活跃条目集（兼容旧版回退 `entry_temperatures` 键集），推理期跳过未受训条目，阻断随机伪概率；<br/>3. 补充未受训槽位零输出与已受训槽位精确打分的 Rust 单测 | `fix(system1): 过滤未受训模型槽位并支持活跃条目清单校验` | `cargo test -p readux-system1 --lib -q` |
| **Phase 2：`readux-studio` 词条 Schema v4 扩编与全量文案净化** | `readux-studio`: `knowledge/unidic-nlp/constructions/source/**`, `knowledge/grammar/**`, `knowledge/unidic-nlp/morphology/source/**`, `release/build_packs.py`<br/>`ReadUX`: `scripts/build_construction_catalog.py`, `scripts/build_grammar_catalog.py` | 1. 升级编译器支持 Schema v4 字段，编译 `l9_entries.json` 时物理剥离 `literal_split` 并生成 `sense_number`；<br/>2. **全量扩编 45 个 L9 多义词条 + 新增 `voice.passive_potential` 四义项专条**：逐义项补齐 `resolved_title`、`domain_tag`、`gloss`、`connection`、`usage_tip` 与 `1–2` 条专属双语例句；<br/>3. **补齐其余 331 个单义 L9 词条**的 `pos_category`（清零 279 个 `null`）、`reading`、缺失 `usage_notes` 与核心辨析；<br/>4. **全量去黑话清洗**：替换 `l9_entries`、`explanations`、`particles`、`auxiliaries` 中全部「体言/用言/述语/事态/论元/算子/真值/着点/当为」与槽位机械复述模板，开启打包编译器纯净度静态阻断校验，重编产出最新 `dist/full.rkpack` 与 `dist/free.rkpack` | `feat(dev-tools): 升级词条编译器至 v4 并剥离内部拆分项与黑话校验`（公开仓）<br/>+ `readux-studio` 知识包构建与 `packs/free.rkpack` 同步 | `npm run pack:check`、`python -X utf8 release/build_packs.py --sync-public-free` |
| **Phase 3：Rust L9/L4 五态消歧分布无损协议与 WASM 对齐** | `ReadUX`: `crates/readux-nlp/src/{disambiguation/schema.rs,morphology.rs}`, `crates/readux-construction/src/{construction/schema.rs,disambiguation.rs}`, `crates/readux-core/src/session_projection.rs`, `crates/readux-wasm/`, `src/types/nlp.ts` | 1. 定义 `SenseResolutionKind` 与 `SenseCandidateScore`，挂载至 L9 三类解释对象与 L4 `MorphologyOperator`；<br/>2. 实现 `p1 >= 0.85 && margin >= 0.20`（对含 `literal_split` 构式基于原始概率判定）的五态归类，无损保留高置信折叠候选与中低置信完整概率分布；<br/>3. 递增 `construction::ALGORITHM_REVISION`（仅失效 Layer B2，保留 Layer A 与 B1）；同步更新 `src/types/nlp.ts` 与 WASM 协议校验 | `feat(readux-nlp): 保留五态消歧裁决与全候选校准分布协议` | `cargo test -p readux-nlp -p readux-construction -p readux-core --lib -q` |
| **Phase 4：词典语法块模型、组件与查词去短路** | `ReadUX`: `src/reader/dictionaryGrammarBlock.ts`, `src/components/dictionary/DictionaryGrammarBlock.vue`, `src/components/TooltipPanel.vue`, `src/composables/reader/useReaderLookup.ts`, `src/grammar/particleEntries.ts` | 1. 实现 `dictionaryGrammarBlock.ts` 统一映射 L9 构式/关系/连续活用、L4 语态及内置兜底虚词，支持高置信默认折叠其他、低置信默认全展开、默认序/置信度序切换与固有圆标锚定；<br/>2. 清理 `particleEntries.ts` 迁移占位文案；<br/>3. 解除 `useReaderLookup.ts` 助词查词短路；<br/>4. 编写 `DictionaryGrammarBlock.vue`（复用 `generic.css` 与 `DictionaryExamples`）并接入 `TooltipPanel.vue` | `feat(reader-grammar): 新增词典语法消歧内容块并解除助词查词短路` | `npx vue-tsc --noEmit`、`npm run test:ui:quiet` |
| **Phase 5：双端阅读器、说明面板去重与语法指南同步** | `ReadUX`: `src/components/reader/{ReaderExplanationDock,ReaderMorphologyEntry,ReaderDocumentView}.vue`, `src/components/reader/paged/PagedReaderView.vue`, `src/components/reader/syntax/ReaderGrammarPanel.vue`, `src/components/grammar/GrammarGuideExample.vue`, `src/l7-inspector/L7InspectorApp.vue`, `src/styles/eink.css` | 1. 退役独立 `ParticleGrammarPopover` 与悬浮态构式互斥气泡，隐藏纯虚词的生词曝光行，移除 `ReaderMorphologyEntry` 裸露的「识别详情」；<br/>2. 当顶部词典面板已展示当前焦点语法块时，将底部 `ReaderGrammarPanel` 收敛为同句语法概览导航栏，消除侧栏上下重复；<br/>3. 同步验证滚动端、分页端、语法指南、窄屏抽屉、竖排与墨水屏主题，补充双端联动单测 | `feat(reader-ui): 融合双端词典语法块展示并消除侧栏重复面板` | `npx vue-tsc --noEmit`、`npm run test:ui:quiet`、`npm run wasm:build && npm run wasm:verify` |
| **Phase 6：全量语料回归与第二批 22 条目模型平滑扩训** | `readux-studio` + `ReadUX` | 1. 以最新 `full.rkpack` + `system1.rmpack` 运行 `qa/run_full_regression.py` 及真实书籍（小说、论说文、轻小说）抽样走查；<br/>2. 在 `readux-studio` 按配额推进第二波 22 个多义条目的标注、R8 `70m-10L` 蒸馏校准并热更新 `.rmpack`，验证其余条目从 `UnscoredAmbiguous` 自动跃迁至模型置信度驱动 | `docs(docs): 更新消歧义词典融合架构与资产包回归记录` | `python -X utf8 qa/run_full_regression.py`、`npm run check:fast` |

### 8.3 自动化测试与跨端交互验收清单

1. **协议与模型边界单测（Rust）**：
   - 已激活条目（如 `relation.case.ni`、`L4.passive_potential`）在 $p_{(1)} = 0.91$ 时产出 `ModelHighConfidence`、主选更新且其余候选概率完整保留于 `sense_scores`；
   - 已激活条目在 $p_{(1)} = 0.54, p_{(2)} = 0.36$ 时产出 `ModelAmbiguous`、句法短标签不跳变且 `sense_scores` 完整保留；
   - 含 `literal_split` 条目（`construction.tame`）在 $p(\text{literal\_split}) = 0.88$ 时触发拆分回流底层格关系；在 $p(\text{purpose}) = 0.48, p(\text{literal\_split}) = 0.48$ 时判定为 `ModelAmbiguous` 而非误判高置信，且前端 `sense_scores` 不含 `literal_split`；
   - 未激活条目（`zero_support_slots`）或未加载 `.rmpack` 时严格产出 `UnscoredAmbiguous`（硬判分支除外，产出 `RuleDeterministic`），绝无伪概率输出。
2. **纯净度与字段完备性测试（Python 打包校验）**：
   - `full.rkpack` 与 `free.rkpack` 前端水合段零内部术语、零提示词残留、零 `literal_split` 义项泄漏、零「体言／用言／算子／论元／真值」黑话残留；
   - 全部 46 个多义条目每个可见义项 100% 具备 `resolved_title`、`domain_tag`、`gloss` 与非空 `examples`。
3. **前端投影与双端 UI 交互验收（Node UI 单测 + 桌面/Web 实机核对）**：
   - **助词查词共阅**：点击「部屋に猫がいる」中的「に」，词典面板顶部显示高置信替代标题「人或事物存在・停留的位置」、展开第 ① 义项及存在句例句、折叠其余 8 项，同时下方词典切换栏正常展示《大辞林》《小学馆日中》《Crown》的「に」词条；
   - **排序与折叠交互**：展开折叠区或在低置信全展开态点击 `[置信度序 | 默认序]`，列表即时重排，各义项圆标 `① ② ③` 保持固有词典编号不错乱，刷新后排序偏好保持；
   - **构式与原词共阅**：点击「嘘をつくわけではない」中的「わけ」，词典面板上方展示构式「〜わけではない（部分否定与委婉澄清）」，下方仍可查阅名词「訳【わけ】」原词词典；点击构式引数「嘘」时，词典面板仅查名词「嘘」，不侵入构式大卡；
   - **上下去重与双端一致**：固定侧栏、窄屏底部抽屉（`<= 960px`）、悬浮气泡在滚动阅读器、分页阅读器及语法指南例句中表现一致，侧栏底部 `ReaderGrammarPanel` 不再重复渲染上方已展开的完整词条正文。
