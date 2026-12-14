# L7 句法分析正式接入主阅读器与界面重构设计文档

更新日期：2026-11-25。本文定义将 L7 句法分析（`PhraseArtifact`）正式接入 ReadUX 主阅读器（`ReaderDocumentView.vue`）、右侧解说面板（`TooltipPanel.vue` 及配套语法面板）与分析缓存体系的完整工程方案。

前置关联文档：[L7 观察台现状与修订](l7_ui_inspector_and_integration.md)、[M2 阅读器](reader.md)、[M3 气泡、侧栏与抽屉](explanation_layout.md)、[L7 实现说明](language_analysis/phrases.md)。

---

## 1. 目标与边界

本轮接入将 L7 从独立观察台收束为面向学习者的正式阅读能力，覆盖五个核心要求：

1. **虚拟 DOM 严谨定位与交互协同**：在 `@tanstack/vue-virtual` 虚拟滚动列表内准确测量正文叠加层动态留白、多行行高撑开及下方全宽「语法结构图」高度，消除行间遮挡、滚动跳动与坐标漂移，且不干扰单选查词、拖选合并、自由选区、查找与复制。
2. **分析流程、数据结构、缓存与版本统一**：将 L7 显式纳入后端分析缓存版本与校验链，在前端以增量单元缓存架构接入 `DocumentSession`，支持整书（百余单元）与观察台前 10 单元两种运行模式共享同一套投影模型。
3. **精简阅读辅助选项与标准行距**：仅提供「语法高亮（无 / 仅焦点）」与「结构显示（文节结构 / 从句结构）」两类选项，废除全句/全段高亮与三档行距预设，统一使用标准阅读行距与既有焦点触发交互。
4. **双击触发的全宽「语法结构图」**：废除右侧面板与工具栏的手动触发按钮，改为双击正文句子元素在段落下方原位插入「语法结构图」，最大宽度可达页面减去右侧面板的全宽（不受文档版心宽度限制），直至失去焦点、按 `Esc` 或点击关闭按钮才关闭，期间与正文叠加层及右侧面板保持双向悬停、点击、高亮与自动滚动联动。
5. **右侧解说面板精简重构**：无可用词典结果时隐藏词典选择条；来自 L7 的语法身份以普通文本格式、全中文显示于词典 Header 右上第三栏；彻底重做下方语法面板，仅保留「文节构成」「词组构成」及后续语法解说承载区，完全融入右侧面板视觉体系。

---

## 2. 后端分析流程、数据结构、缓存与版本设计

### 2.1 L7 在原分析流水线中的位置

`crates/readux-nlp/src/unify.rs` 在 `assemble()` 中于 L4 形态分析与外部来源对齐之后同步执行 `crate::phrase::analyze()`，产出 `UnifiedDocument.phrase: PhraseArtifact`：

```text
PreparedText
  → UniDic (Vibrato) + GiNZA (ja_ginza_electra)
  → SourceAlignmentIndex + MorphologyArtifact (L4)
  → PhraseArtifact (L7: 词元身份 / 构词 / 引号域 / 逻辑句 / 文节 / 小句 / 词组 / 修饰 / 格关系)
  → Formation / Bunsetsu / Clause / LookupTargetGroup
  → CompleteUnit (document + lookup) → MessagePack 磁盘缓存 + 内存 LRU
```

### 2.2 版本标识与缓存失效策略

为避免 L7 规则或算法修订后命中陈旧缓存，引入双层显式版本控制：

| 层级 | 标识位置 | 当前值 | 语义 |
| --- | --- | --- | --- |
| L7 协议 Schema | `crates/readux-nlp/src/phrase/mod.rs::SCHEMA` | `"readux.phrase-artifact.v1"` | 序列化字段结构契约 |
| L7 算法修订号 | `crates/readux-nlp/src/phrase/mod.rs::ALGORITHM_REVISION` | `4` | 分句、文节合并、名词化从句、口语断句/悬垂/裸体言与修饰展开等算法修订号 |
| 完整单元磁盘缓存键 | `crates/readux-core/src/analysis_engine.rs::COMPLETE_UNIT_CACHE_VERSION` | `"readux.complete-unit.v9"` | 串联 `UnifiedDocument`、`PhraseArtifact` 与 `LookupTargetGroup` |
| 前端单元投影版本 | `src/reader/syntax/store.ts::L7_PROJECTION_VERSION` | `1` | 前端局部→全局坐标投影与辅助结构版本 |

缓存读写契约：
- `AnalysisEngine::complete_cache_digest()` 与内存 `base:` 缓存键均显式哈希 `(readux_nlp::phrase::SCHEMA, readux_nlp::phrase::ALGORITHM_REVISION)`。
- `AnalysisEngine::read_complete_cache()` 反序列化后校验 `unit.document.phrase.schema == readux_nlp::phrase::SCHEMA`，不符即视为未命中并触发重算。
- `AnalysisEngine::status()` 额外暴露 `phrase_schema` 与 `phrase_revision`。
- `scripts/generate_static_library.py` 在复查 `generation.sqlite` 单元缓存时校验 `document.phrase.schema` 及显式版本标记（并支持 `--force-refresh` 跳过旧单元缓存），确保静态书库全书或前 10 单元快照始终包含最新 L7 数据。

### 2.3 前端增量会话索引（`src/reader/syntax/`）

将原 `src/l7-inspector/l7Model.ts` 与 `l7Taxonomy.ts` 抽离并重构为公共模块：

| 模块 | 职责 |
| --- | --- |
| `src/reader/syntax/taxonomy.ts` | 全中文词性（`UdPos`）、功能子类、ENE 命名实体中文映射（`ENTITY_LABELS`）、构词/固定表达/修饰/格/小句/词组/句根标签与配色；对外不暴露英文内部标签 |
| `src/reader/syntax/types.ts` | 全局坐标 L7 实体类型、交互选项类型（`SyntaxDisplayOptions`）、段落度量类型（`ParagraphSyntaxMetrics`）、词典 Header 身份结构（`SyntaxHeaderIdentity`）、语法面板构成模型 |
| `src/reader/syntax/model.ts` | 单单元局部→全局投影（`projectUnitL7`）、按单元增量缓存的 `L7SessionIndex`（`syncSession(session)` 仅增量投影新增或 `artifact_revision` 变更的单元）、`buildL7CorpusIndex` 兼容入口、`sliceParagraphL7`（带段落切片缓存）、`resolveL7Focus`、统一句法边、主辞视觉角色、范围托盘嵌套、跨行代理布局与轨道分配 |

缓存键设计（前端）：
- 单单元缓存键：`${sessionId}:${generation}:${unitId}:${artifactRevision}:${phraseSchema}:v${L7_PROJECTION_VERSION}`。
- 当 `DocumentSession` 切换会话或代次变化时自动清空旧缓存；单单元更新仅重投影变更单元，随后轻量重建聚合索引视图与受影响段落的 `ParagraphL7Slice` 缓存，满足整书（100+ 单元）流畅运行。

---

## 3. 虚拟 DOM 定位与行高测量协议

### 3.1 布局解耦（支持全宽结构图与稳定版心）

主阅读器虚拟列表层级调整如下：

```text
.reader-view__workspace (CSS Grid: [minmax(0, 1fr)] [0 | --reader-side-panel-width])
 └─ .reader-view__scroll (滚动容器，宽度 = 页面宽 - 右侧面板宽)
     └─ .reader-view__content (width: 100%，承载字号/行距/版心变量，不截断子行宽度)
         └─ .reader-row-layer (position: relative; height: virtualizer.getTotalSize())
             └─ .reader-row (position: absolute; width: 100%; transform: translateY(...))
                 ├─ .reader-row__body (margin-inline: auto; 受 --reader-text-width 约束)
                 │   └─ .reader-view__paragraph (承载动态 paddingTop / paddingBottom)
                 │       └─ .reader-view__paragraph-stage (position: relative; 无动态 padding)
                 │           ├─ ParagraphSyntaxOverlay (SVG 叠加层，inset: 0)
                 │           └─ <p> / <h2> (动态 minLineHeightPx 仅在多行叠加需要时覆盖)
                 └─ .reader-row__diagram (width: 100%; 不受 --reader-text-width 限制，最大占满阅读区全宽)
                     └─ SyntaxStructureDiagram (双击触发原位插入)
```

该结构同时满足三项约束：
1. 正文文字行宽与侧栏展开动画期间的版心锁定规则（`width: min(var(--reader-text-width), calc(100vw - var(--reader-side-panel-width) - 64px))`）保持不变；
2. 「语法结构图」位于 `.reader-row` 直接子层，天然享受页面减去右侧面板的完整可用宽度，无负边距或水平页面溢出；
3. `.reader-row` 作为 `@tanstack/vue-virtual` 的测量节点，其 `border-box` 高度严格等于「段落 + 动态上下留白 + 原位语法结构图」的总和。

### 3.2 虚拟行测量与防抖收敛机制

1. **测量触发时机**：
   - `ParagraphSyntaxOverlay` 在 `flush: "post"` 及内部 `stage` 的 `ResizeObserver` 中计算 `topPadding`、`bottomPadding` 与 `minLineHeightPx`，仅当差值 `>= 2px` 时上报 `metrics`。
   - 宿主更新 `paragraphMetrics[rowKey]` 或切换 `SyntaxStructureDiagram` 开关/内容后，在 `nextTick` + `requestAnimationFrame` 后调用 `syncRowMeasurement(rowKey)`，执行 `virtualizer.value.resizeItem(index, resolveReaderRowMeasurement(...))`。
   - 监听 `.reader-view__workspace` 的 `transitionend`（右侧面板展开/收起 220ms 动画结束）与窗口 `resize`，递增 `syntaxLayoutVersion` 触发可见叠加层重测与虚拟行重测。
2. **滚动定位（支持未渲染虚拟行）**：
   - 当用户通过弧线标签、代理出发词、侧栏项或结构图节点跳转到可能位于视口外的字符区间 `range` 时，先通过 `rowIndexForOffset(rows, range[0])` 判断对应 DOM 是否已挂载且在视口内；若不在则调用 `virtualizer.scrollToIndex(rowIndex, { align: "center" })`，等待渲染帧挂载完成，再精确定位 `[data-char-start][data-char-end]` 元素并触发激活与查词。
3. **行估算增强**：
   - `virtualization.ts::estimateReaderRow` 增加可选的 `extraHeight` 字段，传入当前行的 L7 动态留白与已展开结构图的实测/估算高度，降低快速滚动再回滚时的估算跳变。
4. **虚拟卸载保护**：
   - 滚动导致焦点段落暂时脱离虚拟视口时，保留激活的焦点与结构图逻辑状态（仅清理 DOM 引用与 observer），滚回时可无损恢复渲染。

---

## 4. 控制选项与交互规范

### 4.1 精简控制选项（持久化至 `readux.reader.syntaxOptions`）

| 选项组 | 控件形态 | 取值 | 默认值 | 行为说明 |
| --- | --- | --- | --- | --- |
| **语法高亮** | 二选一分段 | `无`（`off`） / `仅焦点`（`focus`） | `off`（主阅读器）/ `focus`（L7 观察台） | 废除全句/全段高亮；选择「仅焦点」即开启当前焦点的主辞/附属成分着色、焦点句法弧线与悬停范围高亮 |
| **结构显示** | 独立多选开关 | `文节结构`（`showBunsetsu`）、`从句结构`（`showClauses`） | `false`、`false` | 分别控制正文焦点句下方的文节托盘与范围（词组/从句/主句）托盘显示，两者可独立组合 |

- 行距统一使用阅读器标准行距（不提供紧凑/标准/宽松额外预设）；多行段落仅在叠加层需要净空时按需局部撑开，关闭后立即复原。
- 主阅读器顶部工具栏新增单个紧凑入口按钮「语法」，点击弹出简洁菜单（防止工具栏溢出），内含上述两组选项及一句操作提示（“双击正文句子展开语法结构图”）。
- 既有正文交互保持不变：点击（固定模式）或悬浮（悬浮模式）触发词典/活用/接续与 L7 焦点；5px 拖动触发合并查词；`Shift` 拖动自由选区；点击空白处或按 `Esc` 取消选择。

### 4.2 双击触发的「语法结构图」与双向联动

1. **唯一触发方式**：双击正文句子中的任意片段（`@dblclick`），解析该字符偏移所属的 `GlobalLogicalSentence`，在该段落虚拟行下方原位插入「语法结构图」；清除双击可能产生的原生文本选区。移除右侧面板及顶部工具栏的所有结构图按钮。
2. **关闭条件**：
   - 点击结构图右上角关闭按钮（`×`）；
   - 按 `Esc` 键；
   - 失去焦点：点击正文/结构图/右侧面板之外的空白处清空焦点，或点击切换到**另一逻辑句**的元素时，原句失去焦点并自动关闭结构图。
3. **同句激活期完整联动**：
   - **结构图 → 正文叠加层 & 右侧面板**：
     - 悬停结构图文节卡片 → 正文叠加层高亮该文节范围；
     - 悬停结构图句法弧线 → 正文叠加层同步置顶高亮对应 `edgeKey` 弧线，并绘制「起始成分（蓝）/ 中间标记（箭头同色）/ 目标主辞（目标角色色）」三段高亮；
     - 悬停结构图范围托盘 → 正文叠加层高亮该范围的全部非连续分段区间；
     - 点击结构图文节卡片 / 弧线 / 范围托盘 → 同步切换焦点至对应正文元素，更新正文胶囊、正文叠加层高亮与右侧词典/活用/语法面板；
   - **正文叠加层 & 右侧面板 → 结构图**：
     - 点击同句其他正文词条或右侧面板构成项 → 结构图 `activeBunsetsuKey` 实时跟随，并在水平溢出时自动平滑滚动结构图横向视口使当前文节居中可见；
     - 悬停正文叠加层弧线 → 同步传入 `hoveredEdgeKey` 使结构图对应弧线置顶高亮并淡化其余弧线；
     - 悬停右侧面板文节/词组项 → 同步高亮正文叠加层与结构图中的对应节点/范围；
   - **自动滚动**：结构图首次展开或切换至新文节时，若结构图卡片底部超出阅读器视口底部或激活正文行滚出视口上方，自动调整主滚动区使当前激活正文与结构图尽量同屏可见。

---

## 5. 右侧面板与词典表头精简重构

### 5.1 词典面板（`TooltipPanel.vue` 与 `ParticleGrammarPopover.vue`）

1. **无词典查询结果时不显示词典选择条**：
   - 定义 `hasAvailableDictionaries`：仅当存在至少一个非禁用词典（`dictionaryOptions.some((o) => !o.disabled)`）或存在可展示词条时才渲染 `DictionaryChoiceBar`（词典选择条）；无可用词典时同样隐藏无意义的空表记选择器，直接展示简洁的未命中提示。
2. **词典 Header 第三栏（L7 全中文语法身份）**：
   - 在 `TooltipPanel.vue` 新增可选 prop `syntaxIdentity?: SyntaxHeaderIdentity | null`（包含 `primaryLabel: string`、`secondaryLabels: string[]`）。
   - 当存在 `syntaxIdentity`（且不处于关联词跳查状态）时，`.header-grid` 扩展为三栏网格布局：
     - 第 1 栏：词头、读音与用法标记；
     - 第 2 栏：词典/词形词性及活用形；
     - 第 3 栏（右上）：L7 句中语法身份，采用普通文字排版风格（与第 2 栏一致的左侧细竖线分隔、克制字号与中性色，不使用彩色药丸徽章），全中文显示（如 `专有名词` / `人名`，`动词 · 独立动词` / `复合名词` 等）。
   - `ParticleGrammarPopover.vue` 同步支持 `syntaxIdentity` 第三栏，确保助词与实词头部结构一致。
   - 废除原观察台顶部独立的 `L7SidePanelSection(mode="strip")` 彩色摘要条。

### 5.2 重做右侧「语法」面板（`ReaderSyntaxPanel.vue`）

彻底替换原冗杂的 `L7SidePanelSection.vue`（移除重复的语法身份区、图中已有的出入边关系卡片、层级全套树、工程向语素对齐表、到句根路径与 JSON 复制按钮），采用与「词典」「活用」「接续」完全一致的 `.dock-section-title` + `20px` 内边距 + `#dce1e8` 底部分隔线样式，仅呈现三项精简内容：

1. **文节构成**：
   - 展示当前焦点所属文节的主辞（活用词轻注原型）与附属成分（助词/助动词等）；
   - 若文节内包含词级构词（接头/接尾/复合名词）或非活用固定功能表达，以紧凑一行列出其构词类型与表层；
   - 悬停高亮正文对应文节范围，点击聚焦该文节。
2. **词组构成**：
   - 列出包含当前焦点的有效闭合词组（已去重连续嵌套名词词组，并过滤与单文节范围完全重合的冗余项），每项展示中文词组类型、整体词类与表层文本；
   - 悬停高亮正文及结构图对应范围，点击聚焦。
3. **语法解说（预留扩展区）**：
   - 接收当前焦点命中的 `grammarNotes`（兼容 `UnifiedDocument.application.explanations` 与后续 L8/L9 语法规则解说），以「标题 + 简明说明」列表渲染，并提供 `<slot name="grammar-explanation" />` 扩展槽；无解说条目时不显示空占位块。

---

## 6. 实施与验收清单

1. **后端**：升级 `phrase::ALGORITHM_REVISION` 与 `complete-unit.v9` 缓存校验，验证 `cargo test`；更新 `scripts/generate_static_library.py` 缓存判定。
2. **前端投影层**：完成 `src/reader/syntax/` 抽离、增量缓存 `L7SessionIndex` 与 ENE 全中文映射，补充并运行 `npm run test:ui`。
3. **UI 组件**：完成 `TooltipPanel`、`ParticleGrammarPopover`、`ReaderSyntaxPanel`、`ParagraphSyntaxOverlay`、`SyntaxStructureDiagram`。
4. **阅读器与观察台接入**：完成 `ReaderDocumentView.vue` 与 `L7InspectorApp.vue` 集成，确保整书与前 10 单元静态数据均流畅可用；通过 `vue-tsc --noEmit`、`npm run build`、`npm run test:ui` 及实际页面渲染验证。
