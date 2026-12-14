# ReadUX 分页阅读器一般性功能完善方案与模块设计文档

更新日期：2026-12-03  
状态：已实现  
适用范围：`PagedReaderView` 分页阅读体系（桌面端 Tauri 2 与静态 Web/WASM 双端）  
关联文档：[分页翻页阅读器基础架构设计](paged_reader_design.md)、[M2 阅读器与替换方向](reader.md)、[M3 气泡、侧栏与抽屉](explanation_layout.md)、[用户状态与输出](user_state.md)、[M1 书架、导入与书库](library.md)

---

## 1. 现状诊断与问题归因

基于当前仓库实现（`PagedReaderView.vue`、`ReaderProgressBar.vue`、`ReaderNavigationPanel.vue`、`AppHeader.vue`、`App.vue`、`src/reader/paged/*`、`src/reader/find.ts`、`src/reader/reading.ts`、`crates/readux-core/src/library.rs`、`crates/readux-core/src/import/epub.rs` 及 `crates/readux-core/src/reader_state.rs`），将现有 8 类缺失归纳为以下具体对象与成因：

| 编号 | 问题域 | 现有实现对象 | 具体表现与技术成因 |
| --- | --- | --- | --- |
| 1 | 常态页眉/页脚与呼出态控制条未分离 | `App.vue`、`AppHeader.vue`、`PagedReaderView.vue:1879,2158`、`ReaderProgressBar.vue` | 分页视图将操作按钮 `<Teleport>` 至常驻流式 `AppHeader`，底部常驻含滑块与 6 项文字的 `ReaderProgressBar`。`.is-immersive-hidden` 类无对应样式规则且无法控制外部 `AppHeader`，开启 `immersiveChrome` 后仅隐藏底栏，导致顶栏常驻而底栏完全盲读。 |
| 2 | 基础导航与跳转控件不完整 | `ReaderProgressBar.vue`、`ReadingHistoryStack`（`history.ts`）、`PagedReaderView.vue:464-473` | 缺少上一章/下一章入口、页码/百分比直达输入、滑块章节刻度与拖动预览；`ReadingHistoryStack` 已实现 `forward()` 与 `canForward`，但未暴露 `lastForwardEntry` 且底栏仅渲染后退按钮。 |
| 3 | 全文搜索缺少结果列表与持久状态 | `PagedReaderView.vue:516-525,1964-1984`、`src/reader/find.ts` | `findTextMatches` 仅返回 `[start, end]` 坐标数组，采用 `Array.from` + 逐字符比较；UI 仅提供条状计数与上/下切换，无上下文片段、章节与页码列表，关闭后失去状态或无法以非遮挡浮窗持续浏览。 |
| 4 | 文本选择工具栏缺少通用基础动作 | `PagedReaderView.vue:2361-2377` | `.paged-selection-bar` 固定于底部中央，仅含「查词」与 4 色高亮，缺少复制、书内搜索及一步「高亮并写笔记」入口。 |
| 5 | 书签与笔记列表管理能力不足 | `ReaderNavigationPanel.vue:144-199`、`PagedReaderView.vue:140,2439-2454` | `pageNumberForOffset` 已传入组件但仅用于目录项，书签与笔记卡片均未展示页码与创建时间；缺少目录检索与全部展开/折叠、笔记按颜色/批注/关键词筛选，以及笔记导出按钮（`exportSelections` 事件已声明但未接线）。 |
| 6 | 全屏阅读与沉浸态可靠唤出机制缺失 | `src/reader/paged/gestures.ts:29-70`、`src-tauri/capabilities/default.json` | 无桌面端/浏览器端全屏切换与 `F11` 绑定（Tauri capabilities 未声明 `core:window:allow-set-fullscreen`）；`classifyTap` 中 `hitTextOrCapsule` 优先于 `toggle-chrome`，满页正文时用户难以命中空白区唤出菜单。 |
| 7 | 真实阅读统计与书籍详情面板缺失 | `src/reader/reading.ts:100-112`、`PagedReaderView.vue:769-784`、`library.rs:25-41,265-310`、`epub.rs:65-70` | 剩余时间按固定 400 字/分钟估算；`books.reading_seconds` 虽已入库但未在 `LibraryBookSummary` 中返回；前端上报 `seconds` 未剔除挂机空闲时长，且无按日统计表；EPUB 未提取 `dc:description` / `dc:publisher`，阅读器内无书籍详情面板。 |
| 8 | 跨页选区与富文本脚注交互不完整 | `PagedReaderView.vue:1263-1289,1346-1416,2426-2436` | 拖选被单块 `blockRange` 与 `.paged-stage__clip` 截断，翻页即清空 `pendingSelection`；`findAnchorBlock` 仅顶层匹配块且 `extractBlockPlainText` 丢弃嵌套标记与链接，脚注弹窗仅渲染纯文本 `<p>`，缺少内部滚动区控制与「跳转到原脚注所在页」按钮。 |

---

## 2. 总体架构与设计原则

### 2.1 设计原则

1. **坐标同源不变**：新增的全文检索、跨页选区、脚注富文本渲染、书签与笔记页码标注全部继续基于准备后 Unicode scalar 字符坐标 `[start, end)`，与 `DocumentSession`、`RichBookAst` 和 `L7SessionIndex` 保持同一基准。
2. **控制条零重排（Zero-Reflow Chrome）**：呼出态顶部控制栏与底部控制栏在沉浸/全屏模式下采用绝对/固定定位覆盖层，与常态页眉/页脚严格分层。切换控制条显隐不改变 `.paged-stage__clip` 的可视尺寸，避免触发 `ResizeObserver` 重分页和阅读位置抖动。
3. **正文查词与阅读控件低冲突**：维持 ReadUX 核心的「点击正文查词、5px 拖选合并、Shift 自由选区」交互优先级；通过独立边缘热区与状态化跨页选区，解决菜单唤出与跨页划线的冲突。
4. **简洁、通用、防溢出**：界面参考常规分页阅读器（如 KOReader、Foliate、Apple Books）的成熟分层模型，但只保留高频通用的必要控件，不做冗杂嵌套配置。所有工具条与状态栏使用弹性截断（`min-width: 0`、`text-overflow: ellipsis`）和视口边界钳制，避免窄屏或长标题下组件溢出。
5. **桌面与 Web/WASM 同构降级**：全屏控制、剪贴板复制、阅读统计存储均封装于前端适配层，桌面端接入 Tauri 2 原生窗口与 SQLite，静态 Web 端平滑降级至浏览器 Fullscreen API 与 `localStorage`。

### 2.2 模块划分与分层结构

```mermaid
flowchart TB
    subgraph Shell["宿主与 Chrome 分层 (App.vue / ReaderHost.vue / PagedReaderView.vue)"]
        Passive["M1 常态页眉/页脚 (PagedRunningHeader / PagedRunningFooter)"]
        ActiveChrome["M1 呼出态顶/底控制层 (AppHeader 覆盖态 + PagedControlBar)"]
        Hotspot["M6 边缘热区 / 手势状态机 + useReaderFullscreen"]
    end

    subgraph Navigation["导航、检索与整理模块"]
        NavCtrl["M2 切章 / 历史前后 / ChapterScrubber / PageJumpPopover"]
        Search["M3 增强检索 find.ts + PagedSearchPanel (非遮挡持久面板)"]
        SidePanel["M5 ReaderNavigationPanel (目录检索 + 书签/笔记筛选与导出)"]
    end

    subgraph ReadingTools["选区、脚注与统计信息模块"]
        SelBar["M4 PagedSelectionToolbar (查词/复制/高亮/写笔记/搜索/跨页)"]
        CrossSel["M8 跨页选区状态机 (CrossPageSelectionState)"]
        Footnote["M8 PagedFootnotePopover (递归富块渲染 + 滚动 + 跳转原处)"]
        StatsInfo["M7 useReadingStats (活跃计时/EWMA 校准) + BookInfoModal"]
    end

    subgraph Storage["双端持久化层"]
        DesktopDB["桌面端: library.sqlite + reader-state.sqlite (reading_daily_stats)"]
        WebStore["Web 端: localStorage (stats / search session / prefs)"]
    end

    Hotspot --> ActiveChrome
    ActiveChrome --> NavCtrl
    ActiveChrome --> Search
    ActiveChrome --> SidePanel
    ActiveChrome --> StatsInfo
    SelBar --> CrossSel
    SelBar --> Search
    StatsInfo --> DesktopDB
    StatsInfo --> WebStore
```

### 2.3 新增与修改文件规划

| 模块 | 路径 | 变更类型 | 职责摘要 |
| --- | --- | --- | --- |
| M1 / M6 | `src/components/reader/paged/PagedRunningHeader.vue` | 新增 | 常态只读页眉（书名、当前章名） |
| M1 / M6 | `src/components/reader/paged/PagedRunningFooter.vue` | 新增 | 常态只读页脚（本章/全书页码、百分比、剩余时间、系统时钟） |
| M1 / M6 | `src/composables/reader/useReaderFullscreen.ts` | 新增 | Tauri 2 与浏览器 Fullscreen API 统一全屏状态管理 |
| M1 / M6 | `src/composables/reader/useImmersiveChrome.ts` | 新增 | 顶/底栏呼出、边缘热区延迟显隐与浮层锁定（`chromePinned`）状态机 |
| M1 / M6 | `src/reader/paged/gestures.ts` | 扩展 | `classifyTap` 支持上下边缘热区判定 |
| M1 / M6 | `src/App.vue`、`src/components/reader/ReaderHost.vue` | 扩展 | 支持分页沉浸/全屏态下 `AppHeader` 覆盖隐藏与点击书名打开书籍详情 |
| M1 / M6 | `src-tauri/capabilities/default.json` | 扩展 | 新增 `core:window:allow-is-fullscreen`、`core:window:allow-set-fullscreen` |
| M2 | `src/reader/paged/history.ts` | 扩展 | 增加 `lastForwardEntry` getter |
| M2 | `src/reader/paged/navigation.ts` | 新增 | 章节导航列表构建、上一章/下一章定位、刻度计算与跳转输入解析 |
| M2 | `src/components/reader/paged/ChapterScrubber.vue` | 新增 | 带章节分界刻度与浮动预览气泡的寻页滑块 |
| M2 | `src/components/reader/paged/PageJumpPopover.vue` | 新增 | 页码/百分比直达输入浮层 |
| M2 | `src/components/reader/ReaderProgressBar.vue` | 重构/升级 | 升级为呼出态底部控制栏（切章、刻度滑块、历史前后、页码直达、快捷入口） |
| M3 | `src/reader/find.ts` | 扩展 | UTF-16→Unicode scalar 快速检索、选项过滤、上下文片段与章节投影 |
| M3 | `src/composables/reader/useReaderSearch.ts` | 新增 | 按书持久化搜索状态、防抖执行与折叠胶囊状态 |
| M3 | `src/components/reader/paged/PagedSearchPanel.vue` | 新增 | 非全屏遮挡的浮动搜索面板（结果列表 + 上下文高亮 + 折叠态） |
| M4 / M8 | `src/components/reader/paged/PagedSelectionToolbar.vue` | 新增 | 选区工具栏（查词、复制、4 色高亮、一步写笔记、书内搜索、跨页延伸） |
| M4 / M8 | `src/reader/paged/crossPageSelection.ts` | 新增 | 跨页选区状态机与范围合并工具函数 |
| M5 | `src/reader/exportNotes.ts` | 新增 | 笔记与划线导出格式化器（JSON 与按章分组的 Markdown） |
| M5 | `src/components/reader/ReaderNavigationPanel.vue` | 扩展 | 目录搜索与全部展开/折叠；书签/笔记页码与时间显示、筛选、排序与导出 |
| M7 | `src/reader/paged/readingStats.ts` | 新增 | 活跃计时切片、空闲剔除、EWMA 动态速度校准纯逻辑 |
| M7 | `src/composables/reader/useReadingStats.ts` | 新增 | 计时器生命周期、翻页统计采集与双端统计同步 |
| M7 | `src/components/reader/paged/BookInfoModal.vue` | 新增 | 书籍详情与阅读统计浮层面板 |
| M7 | `src/reader/reading.ts`、`src/reader/library.ts` | 扩展 | 扩展 `ReaderAppearance` 字段、`readingEstimate` 可选速度参数、`LibraryBookSummary` 元信息与累计时长 |
| M7 | `crates/readux-core/src/import/epub.rs`、`library.rs`、`reader_state.rs`、`src-tauri/src/lib.rs` | 扩展 | 提取 `dc:description`/`dc:publisher`、`LibraryBookSummary` 暴露 `readingSeconds`、新增 `reading_daily_stats` 表与命令 |
| M8 | `src/reader/paged/footnote.ts` | 新增 | 递归锚点块解析与尾注连续块收集 |
| M8 | `src/components/reader/paged/PagedFootnotePopover.vue` | 新增 | 富文本脚注弹窗（复用 `PagedBlockNode`、内部滚动控制与跳转原页） |

---

## 3. 功能模块详细设计

### 3.1 模块 M1 & M6：分层 Chrome、常态页眉/页脚、沉浸模式与全屏控制

#### 3.1.1 两层界面职责与布局几何

将分页阅读器的外围界面拆分为**常态只读层**与**呼出控制层**：

1. **常态只读层（位于 `.paged-stage` 内部上下边距带，不参与主内容高度争夺）**：
   - **常态页眉（`PagedRunningHeader.vue`）**：
     - 位置：`position: absolute; top: 0; left: var(--page-pad-x); right: var(--page-pad-x); height: 24px;`。
     - 内容：左端显示书名（视口宽 `< 640px` 时隐藏以保证章名可读），右端显示当前章名；`font-size: 0.7rem`，`color: var(--text-muted)`，`opacity: 0.78`，`pointer-events: none`。
   - **常态页脚（`PagedRunningFooter.vue`）**：
     - 位置：`position: absolute; bottom: 0; left: var(--page-pad-x); right: var(--page-pad-x); height: 24px;`。
     - 内容（通过 `statusBarMode` 配置）：
       - `full`（默认常规态）：左侧显示 `本章 X/Y · 全书 P/Q (ZZ%)`，右侧显示 `剩余约 M 分钟 · HH:mm`（系统时间每 30 秒同步一次）。
       - `minimal`（沉浸/全屏态默认自动收敛档位）：仅保留 `P/Q (ZZ%)` 与 `HH:mm`（低饱和度无背景色），确保无工具栏时仍有基础阅读进度与时间反馈。
       - `off`：完全隐藏常态页眉与页脚。
     - 常态页脚不放置可拖拽滑块；点击页码文本可直接呼出底部控制栏或打开页码直达弹窗（桌面端 `pointer-events: auto` 仅作用于页码胶囊区域，避免阻挡翻页）。
   - **版心内边距协同**：当启用常态页眉/页脚时，`.paged-stage` 的有效最小上下留白下限为 `max(appearance.pageMarginY, 28px)`，确保常态文字不与正文首末行或 L7 句法弧线重叠。

2. **呼出控制层（仅在交互态显示，覆盖于舞台边缘，不触发重排）**：
   - **顶栏覆盖机制（`App.vue` 联动）**：
     - `ReaderHost` 向 `App.vue` 暴露/回传 `chromeOverlayMode`（`boolean`，当处于 `paged` 模式且 `appearance.immersiveChrome || isFullscreen` 时为 `true`）与 `chromeVisible`（`boolean`）。
     - 当 `chromeOverlayMode === false`（非沉浸、非全屏常规桌面窗口）时，`AppHeader` 维持现有流式布局；底部常态页脚常驻，底部控制栏（`ReaderProgressBar`）支持「常规底栏态」或通过底部悬停/点击状态栏呼出，避免常态下大面积占用正文高度与误触滑块。
     - 当 `chromeOverlayMode === true`（沉浸模式或全屏模式）时，`App.vue` 为 `.reader-app` 添加 `.is-chrome-overlay` 类：
       - `AppHeader` 切换为 `position: fixed; top: 0; left: 0; right: 0; z-index: 55;`；
       - `chromeVisible === false` 时应用 `transform: translateY(-100%); opacity: 0; pointer-events: none;`；
       - `chromeVisible === true` 时应用 `transform: translateY(0); opacity: 1; pointer-events: auto;`。
       - `.paged-stage` 高度始终为 `100vh`，开关控制栏不触发 `ResizeObserver`，实现零重排切换。
   - **底部呼出控制栏（升级 `ReaderProgressBar.vue`）**：
     - 定位：`position: absolute; left: 0; right: 0; bottom: 0; z-index: 38;`。
     - 在沉浸/全屏或「控制栏自动收起」模式下，通过 `transform: translateY(100%)` 收起，收起后露出下层的常态页脚。

#### 3.1.2 沉浸态与全屏态的可靠唤出机制（`useImmersiveChrome.ts`）

针对 `classifyTap` 中正文命中覆盖空白点击的问题，建立三路互补的唤出通道：

1. **桌面端上下边缘指针热区**：
   - 在 `.paged-stage` 顶部放置 `16px` 高、底部放置 `24px` 高的透明感应区（`.paged-chrome-hotspot--top` / `--bottom`，`z-index: 30`）。
   - 指针进入热区且未处于拖选/滑动中：延迟 `160ms` 自动设置 `chromeVisible = true`；点击热区则立即呼出。
   - 指针离开顶栏、底栏与上下热区后，若 `chromePinned === false`，延迟 `450ms` 自动收起。
2. **锁定态（`chromePinned`）**：
   - 当以下任意面板处于打开或聚焦状态时，`chromePinned = true`，禁止自动隐藏控制栏：
     - 正在拖动寻页滑块（`scrubberDragging`）；
     - `PageJumpPopover`、`PagedSearchPanel`（输入框聚焦时）、`ReaderNavigationPanel`、`ReaderAppearancePanel`、`BookInfoModal`、`RubyModeMenu`、`ReaderSyntaxMenu` 打开。
3. **触摸屏与通用点击热区（`gestures.ts` 扩展）**：
   - 扩展 `classifyTap` 入参增加 `clientY: number`、`viewportTop: number`、`viewportHeight: number`、`chromeVisible: boolean`：
     - 定义顶/底菜单唤出带：`topBand = 36px`、`bottomBand = 40px`。
     - 当 `config.immersiveChrome` 启用且 `!params.chromeVisible` 时，若点击落入顶带或底带，**优先于 `hitTextOrCapsule`** 返回 `{ kind: "toggle-chrome" }`；
     - 若点击位于正文区域但未命中文本/胶囊，维持原逻辑返回 `{ kind: "toggle-chrome" }`；
     - 当 `chromeVisible === true` 时，点击舞台空白区（无其他可关闭浮层时）隐藏控制栏。
4. **键盘唤出**：新增快捷键 `M`（无输入框聚焦时）切换顶/底控制栏显隐。

#### 3.1.3 全屏阅读模式（`useReaderFullscreen.ts`）

```ts
export interface UseReaderFullscreenReturn {
  isFullscreen: Readonly<Ref<boolean>>;
  supported: boolean;
  toggleFullscreen: () => Promise<void>;
  setFullscreen: (next: boolean) => Promise<void>;
}
```

- **桌面端（Tauri 2）**：
  - 使用 `@tauri-apps/api/window` 的 `getCurrentWindow()`：`await win.setFullscreen(next)`、`await win.isFullscreen()`；
  - 在 `src-tauri/capabilities/default.json` 的 `permissions` 数组中增加 `"core:window:allow-is-fullscreen"` 与 `"core:window:allow-set-fullscreen"`；
  - 监听窗口 `onResized` 事件同步外部快捷键或系统按钮引发的全屏变化。
- **Web 端**：
  - 调用 `document.documentElement.requestFullscreen()` / `document.exitFullscreen()`，监听 `fullscreenchange`。
- **交互约定**：
  - 快捷键 `F11` 拦截浏览器默认全屏行为并调用 `toggleFullscreen()`；
  - 进入全屏时记录进入前的 `chromeVisible` 并自动收起控制栏（进入沉浸覆盖态）；退出全屏时恢复原状态；
  - 在 `AppHeader` 右侧动作区及底部呼出控制栏均提供全屏切换按钮（`Maximize2` / `Minimize2`），离开阅读器返回书架时自动退出全屏或保持状态可控（推荐离开阅读器时若由阅读器触发进入则可选保持，或在 `AppHeader` 仍可见退出入口）。

---

### 3.2 模块 M2：基础导航与跳转控件补全

#### 3.2.1 章节导航模型（`src/reader/paged/navigation.ts`）

```ts
export interface ChapterNavPoint {
  id: string;
  title: string;
  level: number;
  charOffset: number;
  sectionIndex: number;
  globalPageIndex: number;
}

export interface ScrubberTick {
  id: string;
  title: string;
  charOffset: number;
  globalPageIndex: number;
  percent: number; // 0 - 100
}
```

- **章节序列构建（`buildChapterNavPoints`）**：
  1. 优先深度优先展平 `richAst.toc`（按 `charOffset` 升序排列，对 `charOffset` 相同的节点保留层级更浅者）；
  2. 若 `richAst.toc` 为空，回退至 `readerDocument.chapters`；
  3. 若仍为空，回退至 `richAst.sections`（以分节序号命名）。
  4. 为每个节点结合 `BookPaginationIndex` 计算 `sectionIndex` 与 `globalPageIndex`。
- **上一章 / 下一章定位（`resolveAdjacentChapter`）**：
  - 当前所在章索引 `idx` 为满足 `point.charOffset <= currentPage.charRange[0]` 的最后一个节点；
  - **下一章**：取 `points[idx + 1]`，若不存在则禁用按钮；
  - **上一章**：取 `points[idx - 1]`，若不存在则禁用按钮（若 `idx === 0` 且当前不在全书第 1 页，可跳转至 `points[0].charOffset`）。
  - 切章调用 `jumpToCharOffset(target.charOffset, true, currentChapterTitle.value)`，自动压入历史栈。
  - 快捷键：新增 `[`（上一章）与 `]`（下一章），无输入框聚焦时生效。

#### 3.2.2 跳转历史前进与后退

- 在 `src/reader/paged/history.ts` 的 `ReadingHistoryStack` 类中补充：
  ```ts
  get lastForwardEntry(): ReadingHistoryEntry | undefined {
    return this.forwardStack[this.forwardStack.length - 1];
  }
  ```
- 在 `PagedReaderView.vue` 中增加 `canForwardHistory` 与 `lastForwardHistoryLabel` 计算属性，并将 `forwardHistory` 事件接线至 `ReaderProgressBar.vue`。
- 底部控制栏左侧以紧凑按钮组展示「后退 / 前进」：
  - 至少有一侧可用时展示该组（不可用侧置 `disabled` 保持按钮位置稳定，避免连续点按后退/前进时界面跳动）；
  - `title` 明确显示目标章节名与快捷键（`返回：<章名> (Alt+←)` / `前进：<章名> (Alt+→)`）。

#### 3.2.3 带章节刻度与浮动预览的寻页滑块（`ChapterScrubber.vue`）

1. **轨道刻度生成（`buildScrubberTicks`）**：
   - 取一级章节（若一级章节少于 2 个则取全部 `ChapterNavPoint`）；
   - 按 `percent = (globalPageIndex / Math.max(1, totalPages - 1)) * 100` 投影至轨道；
   - 视觉稀疏化：过滤首尾端点（`< 1%` 或 `> 99%`），相邻刻度间距 `< 1.8%` 时跳过次要节点，保证刻度清晰不重叠。
2. **拖动浮动预览卡片**：
   - 触发条件：`pointerdown` / `input` 拖动期间，或指针悬停滑块轨道上预览目标位置（悬停预览与拖动预览复用同一浮层，拖动时优先跟随当前 `draftPage`）。
   - 显示内容：
     - 目标章节标题（单行省略，`max-width: 240px`）；
     - `第 X / Y 页 · ZZ%`；
     - 页差提示：`当前页` / `前进 N 页` / `后退 N 页`（根据 `draftPage - currentBookPage` 计算）。
   - 位置约束：水平跟随指针/滑块百分比，并钳制在 `[12px, barWidth - tooltipWidth - 12px]` 内。
3. **取消与方向语义**：
   - 拖动过程中按 `Esc` 取消本次寻页，恢复滑块至 `bookPage` 且不发射 `seekPage`；
   - 滑块统一采用「左 0% → 右 100%」的线性进度条语义（与桌面播放器/进度条一致），在提示与左右切章按钮上清晰标明「上一章 / 下一章」文字语义，避免 RTL 书籍滑块反向造成误解。

#### 3.2.4 页码 / 百分比直达（`PageJumpPopover.vue`）

- 触发方式：点击底部控制栏或常态页脚中的页码/百分比胶囊按钮（同时支持快捷键 `Ctrl/Cmd + G`）。
- 交互结构：
  - 顶部双段切换：`页码` / `百分比`（同时智能识别后缀 `%`：在页码模式下输入 `45%` 自动按百分比解析）；
  - 文本/数字输入框：自动聚焦并选中当前值，提示范围 `1 – totalPages` 或 `0 – 100%`；
  - 实时目标预览行：输入合法时展示 `目标：第 X 页 · <目标章名>`，非法时给出简洁范围提示并禁用提交；
  - 快捷按钮：「确认跳转 (`Enter`)」；提交后计算对应 `charOffset`（页码通过 `paginationIndex.fromGlobalPageIndex(page - 1)`，百分比通过 `Math.round(totalChars * pct / 100)`），调用 `jumpToCharOffset(..., true)` 并关闭浮层。

---

### 3.3 模块 M3：全文搜索结果列表面板与持久状态

#### 3.3.1 高效检索与结果投影（`src/reader/find.ts`）

现有 `findTextMatches` 对全文调用 `Array.from(text)` 并执行双重遍历。重构为兼容原签名并扩展检索能力的模块：

```ts
export interface FindOptions {
  caseInsensitive?: boolean; // 默认 true
  maxResults?: number;       // 默认 500
}

export interface FindMatch {
  start: number; // Unicode scalar 起点（含）
  end: number;   // Unicode scalar 终点（不含）
}

export interface FindResultBundle {
  matches: FindMatch[];
  truncated: boolean;
}

export interface SearchHitPreview {
  index: number;
  start: number;
  end: number;
  before: string;
  match: string;
  after: string;
  chapterTitle: string;
  pageNumber?: number;
}
```

- **算法实现**：
  1. 预处理目标串与查询串（`caseInsensitive` 时执行 `.toLocaleLowerCase()`，需注意大小写折叠不改变字符索引的场景校验，对日文及拉丁文本按 code unit 映射并在存在长度差异时回退至标量遍历）；
  2. 循环调用 `haystack.indexOf(needle, fromUtf16)` 收集 UTF-16 命中起点，达到 `maxResults` 时置 `truncated = true` 并提前停止；
  3. 仅对命中列表按升序执行一次单趟 UTF-16 → Unicode scalar 偏移推进计算，得到精确 `[start, end)`；
  4. `buildSearchHitPreviews(preparedChars, matches, chapters, pageNumberForOffset)` 按需生成上下文片段（命中前 `16` 字、后 `24` 字，折叠连续换行与空白为单个空格）与所属章名、页码。

#### 3.3.2 持久状态与非遮挡面板（`useReaderSearch.ts` + `PagedSearchPanel.vue`）

1. **状态持久化**：
   - `useReaderSearch(bookIdRef)` 在内存中以 `Map<string, BookSearchSession>` 按 `bookId` 保存：`query`、`activeIndex`、`options`、`viewMode`（`"closed" | "compact" | "expanded"`）、`recentQueries`（最多 8 条，持久化至 `localStorage["readux.search.recent"]`）与列表滚动位置 `listScrollTop`。
   - 输入框采用 `180ms` 防抖触发计算；翻页、查词、打开目录均不清空搜索状态。
2. **面板形态（非全屏遮挡）**：
   - **展开态（`expanded`，默认打开态）**：停靠于分页舞台右上角（若右侧解说面板展开，则自动紧贴主舞台右内侧 `right: 14px`），宽 `min(360px, calc(100% - 28px))`，高 `min(68vh, 520px)`，不设全屏遮罩，底层正文保持完全可交互与翻页可见。
     - 头部：搜索输入框（支持 `Enter` 下一条、`Shift+Enter` 上一条）、忽略大小写切换按钮（`Aa`）、命中计数（`i / N` 或 `i / 500+`）、上一条/下一条、收起为紧凑条按钮、关闭按钮。
     - 空查询时展示最近搜索词胶囊（可一键填入或清空）。
     - 结果列表区：每条结果显示「章节名（左）+ `P.xx`（右）」与「上下文片段（命中词使用主题高亮色背景标注）」。点击条目跳转至目标页并更新 `activeIndex`，**面板保持打开**以便连续浏览。
   - **紧凑态（`compact`）**：点击「收起」后折叠为单行浮条（显示当前关键词、`i / N`、上/下切换、展开列表、清除关闭），兼顾阅读视野与连续跳转。
   - **完全关闭（`closed`）**：清除舞台内 `readux-search-hit` 高亮，但保留上次 `query` 与 `activeIndex`；再次按 `Ctrl/Cmd + F` 时自动全选原关键词并恢复列表。

---

### 3.4 模块 M4：文本选择菜单（Selection Toolbar）补全

抽离独立组件 `PagedSelectionToolbar.vue`，替代 `PagedReaderView.vue` 内联的 `.paged-selection-bar`。

#### 3.4.1 标准动作列表

| 顺序 | 动作 | 行为逻辑 | 约束与反馈 |
| --- | --- | --- | --- |
| 1 | **查词** | 调用 `lookupPendingSelection()` | 始终可用；超长文本（如 `> 40` 字）在按钮 `title` 提示建议选取词句 |
| 2 | **复制** | 将 `pendingSelection.surface`（准备后纯正文，不含 `<rt>` 注音）写入剪贴板 | 优先 `navigator.clipboard.writeText`，失败时回退至隐藏 `<textarea>` + `execCommand("copy")`；成功后按钮短时显示「已复制」(`1200ms`) |
| 3 | **4 色高亮** | 黄色 / 绿色 / 蓝色 / 粉色圆点，点击立即保存高亮并记住 `lastHighlightColor` | 保存后关闭选区条并清除原生选区 |
| 4 | **写笔记** | 使用 `lastHighlightColor`（默认 `yellow`）立即保存高亮，并直接弹出 `editingHighlight` 批注弹窗且自动聚焦 `<textarea>` | 消除「先高亮、再点高亮、再写批注」的二次点击流程 |
| 5 | **书内搜索** | 取选区文本（去换行、上限 40 字）写入 `search.query`，展开 `PagedSearchPanel` 并自动定位至当前选区所对应的命中项 | 自动关闭选区条 |
| 6 | **跨页延伸** | 进入跨页选区模式（详见 3.7.1 节），锁定当前选区起点以允许翻页后选择终点 | 仅单页普通选区时显示；处于跨页态时替换为跨页状态栏 |
| 7 | **取消** | 清空 `pendingSelection` 与原生选区 | — |

#### 3.4.2 定位与防溢出策略

- 选区产生时记录选区包围盒 `anchorRect`（拖选合并取起始与终止元素包围盒并集，原生选区取 `range.getBoundingClientRect()`）。
- 定位规则：
  - 横排模式：优先居中置于 `anchorRect.top - barHeight - 10`；若顶部空间不足（`< 56px`）则置于 `anchorRect.bottom + 10`；
  - 竖排模式：优先置于选区上方或左右空闲侧，避免遮挡当前竖列文字；
  - 水平边界钳制：`left = clamp(12, targetLeft, viewportWidth - barWidth - 12)`；
  - 若 `anchorRect` 不可用（如跨页选区完成时），回退至舞台底部居中（位于控制栏上方）。

---

### 3.5 模块 M5：书签与笔记管理的检索、整理与导出

对 `ReaderNavigationPanel.vue` 三个标签页进行功能补全，并新增 `src/reader/exportNotes.ts`。

#### 3.5.1 目录栏（TOC）

- 顶部增加紧凑控制行：
  - **目录过滤输入框**：实时按标题不区分大小写过滤树节点；匹配到子节点时自动保留并展开其全部祖先路径，清空搜索后恢复原折叠状态。
  - **全部展开 / 全部折叠按钮**：仅当 `richAst.toc` 存在任意含子节点的项时显示，一键切换 `collapsedIds`（全部折叠时将所有父节点 ID 写入集合，全部展开时清空集合）。
  - **定位当前章按钮**：将当前高亮的 `activeTocId` 目录项平滑滚动至侧栏视野中央。

#### 3.5.2 书签栏（Bookmarks）

- 顶部控制行：关键词过滤框（匹配 `chapterTitle` 与 `excerpt`）+ 排序切换按钮（`按位置` / `按时间`）。
- 卡片结构升级：
  - 元信息行：章节名（左，单行截断）+ `P.xx` 页码徽标（调用已有 `pageNumberForOffset(bm.charOffset)`）+ 简洁时间（`formatCompactTime(bm.createdAt)`，如当年显示 `MM-DD HH:mm`，跨年显示 `YYYY-MM-DD`）。
  - 正文摘录：最多 2 行截断（`-webkit-line-clamp: 2`）。

#### 3.5.3 笔记与划线栏（Notes & Highlights）

- 顶部筛选与工具区（两行紧凑排版，避免窄侧栏溢出）：
  - 第 1 行：关键词过滤框（匹配 `surface`、`base_form`、`note`）+ 排序切换（`按位置` / `按时间`）。
  - 第 2 行：颜色筛选点组（`全部` + 4 色点）+ `仅批注` 过滤开关。
- 卡片结构升级：
  - 元信息行：颜色圆点 + 所属章节名（通过 `chapterTitleForOffset(sel.start)` 解析）+ `P.xx` 页码徽标（调用 `pageNumberForOffset(sel.start)`）+ `created_at` 格式化时间。
  - 原文区：划线表记 `sel.surface`（最多 3 行折叠）。
  - 批注区：若存在 `sel.note`，以独立缩进块渲染批注内容。
  - 快捷操作：点击卡片跳转至目标页；右侧提供「编辑笔记」与「删除」按钮（编辑触发行内 `textarea` 或复用批注编辑逻辑，发射 `updateSelection` 事件）。
- 底部导出栏（当 `selections.length > 0` 时固定于列表底部）：
  - 左侧显示条数摘要（筛选态显示 `筛选 X / 共 Y 条`）；
  - 右侧提供导出按钮，支持两种格式（下拉或双按钮）：
    - **导出 Markdown**（`exportSelectionsAsMarkdown`）：按书籍标题、导出时间、章节顺序分组，每条输出页码、颜色标签、引用块正文与用户批注；
    - **导出 JSON**：触发既有 `emit("exportSelections")`，复用 `App.vue` 的 JSON 导出逻辑。

---

### 3.6 模块 M7：真实阅读统计、动态速度校准与书籍详情面板

#### 3.6.1 活跃阅读计时与动态速度校准（`src/reader/paged/readingStats.ts`）

1. **有效活跃时长统计规则**：
   - 维护状态：`lastInteractionAt`（由翻页、查词、点击、按键、滑块操作更新）、`lastTickAt`、`isDocumentVisible`（监听 `visibilitychange` 与 `window.blur`/`focus`）。
   - 仅当 `isDocumentVisible === true` 且 `now - lastInteractionAt <= IDLE_TIMEOUT_MS`（默认 `120_000ms`，2 分钟）时累计活跃秒数。
   - 单次翻页/停留片段计入时长钳制在 `MAX_PAGE_DWELL_SECONDS = 300`（5 分钟），避免离开电脑未锁屏导致单页时长异常。
2. **翻页阅读字数采集规则**：
   - 仅当用户执行**连续顺向翻页**（`turnPage(1)`）且满足停留时长在有效区间 `[MIN_PAGE_DWELL_SEC = 2, MAX_PAGE_DWELL_SEC = 300]` 时，将刚读完页的有效字符数 `pageChars = Math.max(0, prevPage.charRange[1] - prevPage.charRange[0])` 记入 `validCharsRead` 与 `validDwellSeconds`，同时 `pagesRead += 1`。
   - 目录跳转、搜索跳转、滑块拖动、反向回翻或快翻（停留 `< 2s`）**不计入速度样本**，防止读速估算失真。
3. **动态速度校准公式（平滑先验 + 钳制）**：
   - 设先验基准速率 $V_0 = 400$ 字/分钟，先验等效时长权重 $W_0 = 5$ 分钟；汇总近 30 天（或本书 + 全局近期）有效阅读字数 $C_{\text{valid}}$ 与有效分钟数 $T_{\text{valid}}$：

   $$V_{\text{calibrated}} = \text{clamp}\left(\frac{W_0 \cdot V_0 + C_{\text{valid}}}{W_0 + T_{\text{valid}}},\ 80,\ 1200\right)$$

   - 特性：新用户初始显示接近 `400 字/分`；随着有效阅读时长增加，估算速率平滑收敛至用户真实阅读速度；`readingEstimate(current, total, now, charsPerMinute)` 接收该校准值计算 `remainingMinutes` 与 `completionLabel`。
   - 提供「重置速度校准」能力（清除用于速度校准的统计基线或重置校准时间戳，不影响累计阅读时长）。

#### 3.6.2 后端与存储扩展

1. **EPUB 元数据与 `library.sqlite` 扩展**：
   - `crates/readux-core/src/import/epub.rs`：
     - `Metadata` 与 `ImportedEpub` 新增可选字段 `description: Option<String>`、`publisher: Option<String>`；在 `read_metadata` 中提取 OPF `dc:description`（剥离 HTML 标签并规范空白）与 `dc:publisher`。
   - `crates/readux-core/src/library.rs`：
     - `books` 表幂等 `ALTER TABLE` 补充 `description TEXT`、`publisher TEXT`、`published_date TEXT`；
     - `LibraryBookSummary`（Rust 与 `src/reader/library.ts` 同步）新增：
       - `readingSeconds: number`（从现有 `books.reading_seconds` 列直接读取返回）；
       - `description?: string | null`；
       - `publisher?: string | null`；
       - `publishedDate?: string | null`。
2. **按日阅读统计存储（`reader-state.sqlite` 与 Web `localStorage`）**：
   - 桌面端在 `crates/readux-core/src/reader_state.rs` 将 `PRAGMA user_version` 升级至 `3`，新建表：
     ```sql
     CREATE TABLE IF NOT EXISTS reading_daily_stats (
         date TEXT NOT NULL,
         book_id TEXT NOT NULL,
         active_seconds INTEGER NOT NULL DEFAULT 0,
         chars_read INTEGER NOT NULL DEFAULT 0,
         pages_read INTEGER NOT NULL DEFAULT 0,
         speed_chars INTEGER NOT NULL DEFAULT 0,
         speed_seconds INTEGER NOT NULL DEFAULT 0,
         PRIMARY KEY (date, book_id)
     );
     CREATE INDEX IF NOT EXISTS idx_reading_daily_stats_book
         ON reading_daily_stats(book_id, date DESC);
     ```
     注：`speed_chars` 与 `speed_seconds` 专门记录满足有效性过滤的翻页样本，与总活跃时长 `active_seconds` 分离，保证查词/做笔记耗时不干扰纯翻页速率或在用户重置校准时仅清空速度样本。
   - 新增 Tauri 命令（同步在 `src/services/webWasmDriver.ts` 与 `staticLibrary.ts` 实现 `localStorage` 版本）：
     - `reader_stats_record({ bookId, date, activeSeconds, charsRead, pagesRead, speedChars, speedSeconds })`
     - `reader_stats_summary({ bookId, todayDate, lookbackDays = 30 })` → 返回 `ReadingStatsSummary`：
       ```ts
       export interface ReadingStatsSummary {
         bookTotalSeconds: number;
         bookTotalPagesRead: number;
         todayBookSeconds: number;
         todayAllBooksSeconds: number;
         todayPagesRead: number;
         calibratedCharsPerMinute: number;
         speedSampleMinutes: number;
       }
       ```
     - `reader_stats_reset_speed()`：清零速度校准样本列（或记录基准日期）。

#### 3.6.3 书籍详情与阅读统计面板（`BookInfoModal.vue`）

- **触发入口**：
  1. 阅读态下点击 `AppHeader` 中的书籍封面/标题区域；
  2. 底部呼出控制栏或导航侧栏顶部的「书籍信息（`Info`）」按钮。
- **信息编排（复用 `ReaderSurface` `variant="modal"`）**：
  - **上部：书籍概览**：封面图（无封面时显示占位图标）、书名、作者、出版社与日期、语言与当前排版方向、总字数、总章数、当前排版估算总页数、来源文件名、标签列表；存在 `description` 时展示书籍简介（超过 4 行支持展开/收起）。
  - **中部：阅读进度与统计卡片网格（2×2 或 3 列紧凑布局）**：
    - 阅读进度：`ZZ%`（当前第 `P / Q` 页、当前章名）；
    - 本书累计时长 / 今日阅读时长；
    - 本次会话：已读时长与已读页数；
    - 预估剩余：`remainingLabel`（预计 `HH:mm` 完成）与实时读速 `约 XXX 字/分`（附小号「重置校准」链接）。
  - **下部：快捷入口**：书签数（点击直达导航侧栏书签页）、划线与笔记数（点击直达笔记页）。

---

### 3.7 模块 M8：跨页选区与富文本脚注弹窗补全

#### 3.7.1 跨页选区 / 划线状态机（`src/reader/paged/crossPageSelection.ts`）

分页模式下正文按章挂载并通过 `translate3d` 裁剪单页，原生浏览器拖选无法跨越不可见页边界。采用「两阶段锚点跨页选区 + 可选边缘自动翻页」机制：

```ts
export interface CrossPageSelectionState {
  anchorStart: number;      // 起始锚点区间起点
  anchorEnd: number;        // 起始锚点区间终点
  focusStart: number;       // 当前终点区间起点
  focusEnd: number;         // 当前终点区间终点
  resolvedRange: [number, number]; // [min(anchorStart, focusStart), max(anchorEnd, focusEnd)]
}
```

- **交互流程**：
  1. **启动跨页选区**：
     - 路径 A（显式入口，桌面与触摸通用）：在页内拖选（普通合并或 `Shift` 自由选区）弹出 `PagedSelectionToolbar` 后，点击「跨页延伸」按钮，创建 `crossPageSelection`（以当前选区为 `anchor`），同时关闭普通选区条，在舞台顶部出现紧凑状态条：`跨页选区中（已选 N 字）· 翻页后点击结束位置 · [完成] [取消]`。
     - 路径 B（桌面端拖拽自动翻页增强）：在 `Shift` 自由选区拖动期间，当指针靠近舞台左/右边界（`<= 28px`）持续 `550ms` 时，自动将当前 `mergeDraft` 提升为 `crossPageSelection`、触发对应方向 `turnPage(delta)` 并保持选区延续，指针移动至新页文本处实时更新 `focus` 范围，释放鼠标即进入选区完成态。
  2. **跨页期间行为**：
     - `onPageChanged()` 检查 `crossPageSelection.value !== null` 时，**不清除**该状态；
     - 用户可正常使用键盘、滚轮、左右翻页按钮或触摸滑动翻到下一页或上一页；
     - 在目标页点击任意正文文本片段（`[data-part-key][data-char-start][data-char-end]`）时，拦截普通查词，更新 `focusStart/focusEnd` 并重新计算 `resolvedRange`（施加单次最大跨度上限 `5000` 字防误选全书）；
     - `PagedSectionRenderer` 将 `crossPageSelection.resolvedRange` 注入临时高亮层（复用 `CSS.highlights` 的独立命名高亮 `readux-cross-select`，不支持时回退 class 样式），当前页内所有与 `resolvedRange` 相交的片段均实时呈现选区底色。
  3. **提交与复用**：
     - 用户点击「完成」（或在选定终点后直接展示简化版 `PagedSelectionToolbar`）即可对完整跨页文本 `preparedChars.slice(start, end).join("")` 执行**复制、4 色高亮、一步写笔记、书内搜索**；
     - 保存后的跨页 `SavedSelection` 无需修改数据结构，翻阅涉及的任意页面时均由既有 `CSS.highlights` 按全局 `[start, end)` 自动高亮；
     - 按 `Esc` 或点击「取消」退出跨页选区模式并恢复正常查词。

#### 3.7.2 富文本脚注弹窗（`src/reader/paged/footnote.ts` + `PagedFootnotePopover.vue`）

1. **递归锚点解析（`resolveFootnoteTarget`）**：
   ```ts
   export interface ResolvedFootnote {
     section: RichSectionNode;
     sectionIndex: number;
     blocks: RichBlockNode[];
     targetCharOffset: number;
     pageNumber?: number;
   }
   ```
   - 递归查找 `RichSectionNode.blocks` 及其嵌套容器（`aside`、`blockquote`、`list.items`）中 `anchorIds` 包含 `targetAnchorId` 的目标块；
   - 若命中的是 `aside` 或 `blockquote`，提取其完整 `children` 块列表（若 `children` 为空则回退该块本身）；
   - 若命中的是普通 `paragraph` / `heading`，向后扫描同一父容器中连续的、不带新脚注 `anchorId` 且属于 `variant === "note"` 的后续段落一并纳入，保证多段尾注完整展示。
2. **弹窗渲染与交互（`PagedFootnotePopover.vue`）**：
   - **头部**：左侧显示「脚注」及目标页码徽标（如 `P.214`）；右侧依次提供：
     - **跳转原页按钮**（`ExternalLink` / `ArrowUpRight`，文本「前往原处」）：调用 `jumpToCharOffset(targetCharOffset, true, currentChapterTitle)` 将当前阅读页压入历史栈并跳转至原脚注页，便于查看完整尾注上下文后通过历史后退一键返回；
     - **复制按钮**：复制该脚注纯文本；
     - **关闭按钮**。
   - **内容区**：
     - 复用 `PagedBlockNode` 渲染解析得到的 `RichBlockNode[]`（固定使用横排 `horizontal-tb`、略小字号 `0.86rem`、行距 `1.75`），保留 `<ruby>` 作者注音、着重号、强调格式与链接；
     - 支持在脚注弹窗内直接点击胶囊查词（复用 `openLookupForPart`），点击脚注内普通书内链接则跳转并压入历史栈；
     - 容器设定 `max-height: min(46vh, 340px); overflow-y: auto; overscroll-behavior: contain;`；在 `PagedReaderView.vue` 的 `onStageWheel` 中豁免 `.paged-footnote-popover`，防止滚轮阅读长脚注时误触发正文翻页。
   - **视口定位**：基于触发锚点 `rect` 计算安全弹出坐标（优先下方，下方不足时翻转至上方），宽高限制 `width: min(380px, 88vw)`，不超出视口四边。

---

## 4. `ReaderAppearance` 与快捷键规范更新

### 4.1 `ReaderAppearance` 扩展字段（`src/reader/reading.ts`）

所有新增字段均在 `normalizeAppearance` 中提供默认值，保持与既有 `localStorage["readux.reader.appearance"]` 兼容：

| 字段 | 类型 | 默认值 | 说明 |
| --- | --- | --- | --- |
| `statusBarMode` | `"full" \| "minimal" \| "off"` | `"full"` | 常态页脚信息档位（沉浸/全屏下 `full` 自动收敛为 `minimal`） |
| `showRunningHeader` | `boolean` | `true` | 是否显示页内常态页眉（书名/当前章名） |
| `showClockInStatusBar` | `boolean` | `true` | 是否在常态页脚右侧显示系统时间 |
| `lastHighlightColor` | `HighlightColor` | `"yellow"` | 记住最近一次高亮颜色，供「一步写笔记」默认采用 |

### 4.2 快捷键增补与 `Esc` 关闭层级

新增快捷键（输入框聚焦时不拦截，除 `Ctrl/Cmd + F`、`Ctrl/Cmd + G`、`F11`、`Esc` 外）：

| 快捷键 | 功能 | 说明 |
| --- | --- | --- |
| `F11` | 切换全屏阅读模式 | 桌面端 Tauri 窗口全屏 / Web 端浏览器全屏 |
| `M` | 切换顶/底控制栏显隐 | 沉浸模式与常规模式均有效 |
| `[` / `]` | 上一章 / 下一章 | 压入跳转历史栈 |
| `Ctrl/Cmd + G` | 打开页码/百分比直达弹窗 | 自动聚焦输入框 |
| `I` | 打开/关闭书籍详情与阅读统计面板 | 无输入框聚焦时生效 |

`Esc` 键按以下优先级逐层关闭最顶层状态：
1. `ImageLightbox`（插图灯箱）
2. `PageJumpPopover`（页码直达弹窗）
3. `PagedFootnotePopover`（脚注弹窗）
4. `editingHighlight`（高亮批注弹窗）
5. `crossPageSelection` / `pendingSelection`（跨页或普通选区）
6. `PagedSearchPanel`（展开态先关闭或折叠）
7. `diagramOpen`（底部 L7 语法结构图抽屉）
8. `lookup` / `morphologyLayout`（浮动解说面板）
9. `BookInfoModal`（书籍详情面板）
10. `appearanceOpen` / `showRubyMenu` / `showSyntaxMenu`
11. `navOpen`（左侧导航侧栏）
12. `isFullscreen`（若当前处于全屏且无上述浮层，则退出全屏）

---

## 5. 分阶段实施计划与验收标准

按模块依赖关系与风险梯度分为 4 个阶段实施，每阶段独立可测、不破坏既有 `scroll` 模式与 `paged` 核心分页能力。

### 阶段 1：分层 Chrome、沉浸唤出、全屏与基础导航（M1 + M2 + M6）

- **改动范围**：
  - 实现 `PagedRunningHeader.vue`、`PagedRunningFooter.vue`、`useImmersiveChrome.ts`、`useReaderFullscreen.ts`；
  - `App.vue` 与 `ReaderHost.vue` 接入 `AppHeader` 沉浸覆盖态，配置 `src-tauri/capabilities/default.json` 全屏权限；
  - 扩展 `gestures.ts` 顶/底边缘热区点击判定；
  - 实现 `navigation.ts`、`ChapterScrubber.vue`、`PageJumpPopover.vue`，补全 `ReadingHistoryStack.lastForwardEntry`，重构 `ReaderProgressBar.vue` 为呼出态底部控制栏。
- **验收条件**：
  - 开启沉浸模式或按 `F11` 进入全屏后，`AppHeader` 与底部控制栏收起且 `.paged-stage__clip` 高度不变化、不触发重分页；常态页脚仍显示最小进度与时间；
  - 在满页正文状态下，通过鼠标移近顶/底边缘、点击顶/底热区或按 `M` 均可稳定唤出顶/底栏；
  - 底部控制栏支持上一章/下一章、历史后退/前进、点击页码直达（页码与百分比）、拖动滑块显示章节刻度与浮动预览气泡（含章名、页码与页差）。

### 阶段 2：全文搜索结果面板、选区工具栏与侧栏管理补全（M3 + M4 + M5）

- **改动范围**：
  - 优化 `src/reader/find.ts` 并新增 `useReaderSearch.ts`、`PagedSearchPanel.vue`；
  - 新增 `PagedSelectionToolbar.vue` 替换内联 `.paged-selection-bar`，补全复制、书内搜索、一步写笔记；
  - 升级 `ReaderNavigationPanel.vue`（目录检索与全展/全折、书签与笔记页码及时间显示、多维筛选排序、导出 Markdown/JSON）并新增 `src/reader/exportNotes.ts`。
- **验收条件**：
  - `Ctrl+F` 打开非全屏遮挡搜索面板，列表展示上下文高亮、章节名与 `P.xx`，点击条目跳转不关闭面板；折叠为紧凑胶囊后翻页不丢失状态；
  - 选区工具栏「复制」写入不含 `<rt>` 的纯正文，「书内搜索」直接拉起搜索结果列表，「写笔记」一次点击即创建高亮并聚焦批注框；
  - 导航侧栏目录支持搜索与全展/全折；书签与笔记均显示页码与时间；笔记支持按颜色/仅批注/关键词筛选，并可成功导出 JSON 与 Markdown 文件。

### 阶段 3：真实阅读统计、动态速度校准与书籍详情面板（M7）

- **改动范围**：
  - Rust：`epub.rs` 提取 `dc:description`/`dc:publisher`；`library.rs` 幂等迁移并在 `LibraryBookSummary` 暴露 `readingSeconds` 与元信息；`reader_state.rs` 升级至 `user_version = 3` 新增 `reading_daily_stats` 表与汇总接口；`src-tauri/src/lib.rs` 注册统计命令；
  - 前端：`webWasmDriver.ts` / `staticLibrary.ts` 实现同构本地统计存储；新增 `readingStats.ts`、`useReadingStats.ts`、`BookInfoModal.vue`；更新 `reading.ts` 中 `readingEstimate` 接入校准速率。
- **验收条件**：
  - 窗口挂机超过 2 分钟或切后台后不累加活跃阅读时长；连续正常翻页后动态速度平滑校准，状态栏与书籍详情面板的剩余时间同步更新；
  - 目录/搜索/滑块大跨度跳转不拉高读速样本；
  - 点击书名或控制栏入口可打开书籍详情面板，正确展示封面、元数据、简介、本书累计时长、今日阅读时长、实时速度及书签/笔记统计。

### 阶段 4：跨页选区与富文本脚注弹窗（M8）与双端回归

- **改动范围**：
  - 新增 `crossPageSelection.ts` 并接入 `PagedReaderView.vue`、`PagedSelectionToolbar.vue` 与 `PagedSectionRenderer.vue`；
  - 新增 `footnote.ts` 与 `PagedFootnotePopover.vue`，替换纯文本脚注弹窗并在 `onStageWheel` 豁免滚轮事件；
  - 补充 `npm run test:ui` 与 `cargo test -p readux-core` 测试用例，在桌面端（Tauri）与 Web 端（`paper`/`sepia`/`dark`/`oled`/`eink` 五主题及横排/竖排）完成回归核验。
- **验收条件**：
  - 通过「跨页延伸」或 `Shift` 边缘自动翻页可完成跨页甚至跨段选区，支持复制、高亮与写笔记，且跨页高亮在所涉各页正确渲染；
  - 嵌套于 `<aside>` 或多段落的尾注在弹窗内完整渲染（保留注音与格式），长脚注支持内部滚轮滚动不误翻正文，且支持弹窗内查词与「前往原处」跳转并可按历史返回原正文页。
