# ReadUX 分页翻页阅读器模块设计文档

更新日期：2026-12-01  
状态：已实现（持续验收与优化）  
技术选型：同源富结构 AST（`RichBookAst`）+ 原生竖排（`writing-mode: vertical-rl`）与 CSS Multi-column 分页  
关联文档：[M1 书架与导入](library.md)、[M2 阅读器与替换方向](reader.md)、[M3 气泡、侧栏与抽屉](explanation_layout.md)、[L7 句法接入设计（已归档）](archive/l7_ui_integration_design.md)、[阅读器 Engine](reader_engine.md)、[用户状态与输出](user_state.md)、[正式静态 Web 与 WASM 架构](web_wasm_architecture.md)

## 1. 背景、选型依据与平行开发边界

### 1.1 选型依据

ReadUX 的正文渲染、词典查询、L4 形态说明与 L7 句法叠加层共同依赖同一套准备后 Unicode scalar 字符坐标（半开区间 `[start, end)`）。相较于引入 `epub.js` 或 `iframe` 沙箱渲染器，「同源富结构 AST + 原生竖排与 CSS Multi-column 分页」方案基于以下四项结构条件：

1. **坐标同源**：`RichBookAst` 与提交给 `DocumentSession` 的 `analysisText` 在同一次解析遍历中生成，文本叶节点在构建阶段绑定全局 `charRange: [start, end)`，避免在运行时对任意 XHTML DOM 执行文本反向对齐。
2. **原生排版能力**：在主文档 DOM 中直接使用浏览器原生的 `writing-mode: vertical-rl`、`<ruby>`、`text-combine-upright: all`（纵中横）、`text-emphasis`（着重号）与 CSS Multi-column 布局，兼容 WebView2（Windows）、WKWebView（macOS）与现代桌面/移动浏览器，不增加第三方渲染引擎依赖。
3. **共享文档坐标系**：正文胶囊（`ReaderCapsule.vue`）、L7 句法叠加层、多色高亮层以及说明浮层（`TooltipPanel.vue`、`ReaderExplanationBubble.vue`）均位于主文档 DOM 与同一 Vue 组件树内，不需要跨 `iframe` 转发指针事件或换算视口坐标。
4. **桌面与 Web/WASM 复用**：`crates/readux-core/src/import/epub.rs` 中的 `import_epub_from_reader` 已同时支持桌面端文件读取与 `crates/readux-wasm` 内存切片读取，AST 构建逻辑可在两端共享。

### 1.2 平行开发与接入原则

为在开发阶段保持既有滚动阅读器可用，并支持后续在两种阅读视图间切换与对比验证，采用共享宿主组件（`ReaderHost.vue`）组织两套平行视图：

- **保留既有滚动视图**：现有 `ReaderDocumentView.vue`（基于 `@tanstack/vue-virtual`）作为 `scroll` 模式保留；新建分页阅读器逻辑与组件置于 `src/reader/paged/` 和 `src/components/reader/paged/`，作为 `paged` 模式平行接入。
- **抽离视图无关状态**：将 `DocumentSession` 调度、查词 LRU 缓存与并发去重、词典与说明面板状态（`useMorphologyLayout`、`useExplanationSheet`）、L7 增量索引（`L7SessionIndex`）、书签/摘录数据与进度防抖上报抽离为独立 Composables，由 `scroll` 与 `paged` 共同调用。
- **模式切换交接**：在 `scroll` 与 `paged` 间切换时不关闭当前 `DocumentSession`，通过共享的当前锚点字符偏移 `anchorCharOffset` 与当前激活查询目标进行状态交接。

## 2. 总体架构与模块划分

### 2.1 数据流与分层结构

```mermaid
flowchart TB
    subgraph Rust["Rust 同源导入层 (readux-core / readux-wasm)"]
        EPUB["source.epub (ZIP)"] --> Parser["import/epub.rs"]
        Parser --> MD["content.md (兼容既有管线)"]
        Parser --> AST["book.ast.json (readux.rich-ast.v1)"]
        Parser --> Assets["assets/* + LibraryResource"]
    end

    subgraph Worker["前端编译与兼容层 (document.worker.ts)"]
        AST --> Loader["AST 加载与校验"]
        MD --> Fallback["Markdown -> RichBookAst 转换器"]
        Loader --> Doc["ReaderDocument (含 richAst + analysisText)"]
        Fallback --> Doc
    end

    subgraph Shared["视图无关共享状态层 (src/composables/reader/)"]
        Doc --> Session["useDocumentSession + request_range"]
        Session --> L7["L7SessionIndex (src/reader/syntax/)"]
        Session --> Lookup["useReaderLookup (词典/活用/接续/LRU)"]
        Doc --> UserState["useReaderBookmarks / Selections / Progress"]
    end

    subgraph Views["平行渲染视图层 (ReaderHost.vue)"]
        ScrollView["ReaderDocumentView (既有虚拟滚动)"]
        PagedView["PagedReaderView (原生竖排 + 分页)"]
    end

    subgraph Overlays["叠加与说明层"]
        Capsule["ReaderCapsule (横/竖排渐变 + Ruby)"]
        SyntaxOverlay["PagedSyntaxOverlay (按栏裁剪 + 竖排拓扑映射)"]
        Diagram["SyntaxStructureDiagram (分页下采用底部覆盖抽屉)"]
        Explain["TooltipPanel / 活用 / 接续 (Modal / Panel / Sheet)"]
    end

    Shared --> ScrollView
    Shared --> PagedView
    PagedView --> Overlays
    ScrollView --> Overlays
```

### 2.2 文件清单与职责边界

| 路径 | 变更类型 | 职责 |
| --- | --- | --- |
| `crates/readux-core/src/import/rich_ast.rs` | 新增 | 定义 `RichBookAst`（`readux.rich-ast.v1`）数据结构、字符游标累加器及坐标一致性校验测试 |
| `crates/readux-core/src/import/epub.rs` | 扩展 | 在 `PackageDocument` 与 `DocumentRenderer` 遍历过程中同步生成 `RichBookAst`、OPF `page-progression-direction`、层级 TOC 与行内排版语义 |
| `crates/readux-core/src/library.rs` | 扩展 | 读写 `books/<id>/book.ast.json`，在 `LibraryBook` 中增加可选字段 `rich_ast`；对存在 `source.epub` 但缺少 `book.ast.json` 的旧书按需重建 |
| `crates/readux-core/src/reader_state.rs` | 扩展 | 新增 `reader_bookmarks` 表及读写接口；扩展 `reader_selections` 表结构以支持 `color`、`kind`、`created_at` 字段 |
| `crates/readux-wasm/src/lib.rs` | 扩展 | 导出同源 `RichBookAst` 解析结果供 Web/WASM 端使用 |
| `src/reader/ast/types.ts` | 新增 | `RichBookAst`、块级/行内节点联合类型、样式提示与目录树 TypeScript 类型定义 |
| `src/reader/ast/fromMarkdown.ts` | 新增 | Markdown / 纯文本到 `RichBookAst` 的转换器，复用 `document.ts` 中的 `preparedCharacterLength` 规则 |
| `src/reader/paged/axis.ts` | 新增 | 逻辑坐标轴适配函数，处理 `horizontal-tb` 与 `vertical-rl` 下的物理矩形与逻辑坐标换算及翻页方向映射 |
| `src/reader/paged/paginator.ts` | 新增 | 按章分页测量、页切分点计算、基于 `charOffset` 的二分寻页及全书页数估算缓存 |
| `src/reader/paged/sectionProjection.ts` | 新增 | 分节单元投影（以 `context_range[0]` 为坐标基并按 `anchor.char_range` 裁剪）、胶囊分层与跨章预取范围计算 |
| `src/reader/paged/gestures.ts` | 新增 | 指针、触摸、滚轮与点击热区的手势分发状态机 |
| `src/reader/paged/history.ts` | 新增 | 阅读跳转历史栈（前进与后退） |
| `src/reader/reading.ts` | 扩展 | 扩展 `ReaderAppearance` 字段定义与参数归一化函数 |
| `src/reader/markPlayback.ts` | 扩展 | 新增独立于 SMIL 时间轴的 `createBookTurnController`，驱动标题栏徽标书页同向翻页与跟手插值 |
| `src/composables/reader/useReaderLookup.ts` | 新增（抽离） | 滚动与分页双端共用的词典、活用、接续、L7 焦点及查词缓存逻辑 |
| `src/composables/reader/paged/*` | 拆分（模块化） | `usePagedPagination.ts`、`usePagedSyntaxLens.ts`、`usePagedSelectionAndHighlights.ts`、`usePagedStageInput.ts` |
| `src/composables/reader/useReaderBookmarks.ts` | 新增 | 书签与划线笔记的桌面 SQLite 与 Web `localStorage` 双端存储封装 |
| `src/components/reader/{ReaderExplanationDock,ReaderSettingsModals}.vue` | 抽取共用 | 滚动与分页双端共用的说明停靠栏与外观/注音/句法/词典设置弹窗 |
| `src/components/reader/ReaderHost.vue` | 新增 | 阅读器统一宿主，承接 `App.vue` 现有 Props 与 Emits，负责 `scroll` 与 `paged` 视图切换 |
| `src/components/reader/paged/PagedReaderView.vue` | 新增 | 分页阅读器主视图，通过 `#reader-header-actions` 复用全局单层标题栏，装配上述 paged composables 与共用停靠组件 |
| `src/components/reader/paged/PagedSectionRenderer.vue` | 新增 | 按单元缓存查找投影、CSS Custom Highlight 高亮与 `RichSectionNode` 渲染调度 |
| `src/components/reader/paged/PagedBlockNode.vue` | 新增 | `RichBookAst` 块级节点递归渲染组件 |
| `src/components/reader/paged/PagedInlineSegments.vue` | 新增 | `RichInlineNode` 行内语义（着重号、纵中横、链接、作者注音与词典胶囊）渲染组件 |
| `src/components/reader/paged/PagedSyntaxOverlay.vue` | 新增 | 分页视口级 L7 句法叠加层适配壳，复用 `src/reader/syntax/overlayLayout/` 共享几何引擎与 `SyntaxOverlaySvg.vue`，按裁剪盒过滤与横/竖排坐标映射 |
| `src/components/reader/paged/ImageLightbox.vue` | 新增 | 插图放大、缩放与拖拽查看浮层 |
| `src/components/common/ReadingMark.vue` | 扩展 | 暴露 `triggerPageTurn` / `scrubPageTurn` / `settlePageTurn`，联动翻页方向与触摸拖拽进度 |
| `src/branding/readux-animated.svg` | 扩展 | 在 `#book-root` 内增加独立翻页活页图层 `#book-turn-leaf-layer` 与投影遮罩 |
| `src/components/reader/ReaderAppearancePanel.vue` | 扩展 | 增加阅读模式、排版方向、栏数、字体族、字距、页边距、主题、注音策略与翻页动效设置 |
| `src/components/reader/ReaderNavigationPanel.vue` | 扩展 | 升级为「目录 / 书签 / 划线与笔记」三标签侧栏，目录支持树形折叠与页码标注 |
| `src/components/reader/ReaderProgressBar.vue` | 扩展 | 支持本章/全书页码显示、可拖动寻页滑块与历史返回按钮 |
| `src/explanation/geometry.ts` | 扩展 | `placeExplanationPanels` 与 `placeMorphologyPanels` 增加 `writingMode` 参数以支持竖排列旁定位 |
| `src/components/reader/ReaderCapsule.vue` | 扩展 | 增加 `writingMode` 属性，在竖排模式下将双色渐变角度由 `90deg` 调整为 `180deg` |

## 3. 同源富结构 AST 设计（`readux.rich-ast.v1`）

### 3.1 坐标约束条件

以下四项约束作为 `RichBookAst` 构建器与单元测试的验证条件：

1. **字符计数同源**：构建过程维护单个准备后字符游标 `cursor: usize`（按 Unicode scalar 计数）。每个文本叶节点（含 `<ruby>` 的底文 `base`）按照与 `crates/readux-nlp/src/prepare.rs::prepare_text` 相同的注音有效性规则推进 `cursor`，并写入半开区间 `charRange: [start, end)`。
2. **块间分隔符一致**：参与语言分析的相邻文本块在 `analysisText` 中以 `\n\n`（2 个 Unicode scalar）分隔；纯视觉节点（`figure`、`thematicBreak`、`pageBreak`、`lineBreak`、`inlineImage`）不增加分析字符数，仅记录 `charOffset = cursor`。
3. **作者注音对齐**：`<ruby>` 节点在 AST 中保存结构化分段 `runs: { base: string; reading: string; charRange: [number, number] }[]`，同时向 `analysisText` 输出与 `render_ruby` 相同的 `｜底文《读音》` 标记，使后端 `prepare_text` 解析出的注音范围与 AST 节点范围逐字符对应。
4. **区间有序无重叠**：按文档深度优先顺序遍历全部包含 `charRange` 的文本叶节点，各区间需满足单调非递减、互不重叠，且末节点 `end <= totalPreparedChars`。

### 3.2 Schema 定义（TypeScript 与 Rust 同构）

```ts
export const RICH_AST_SCHEMA = "readux.rich-ast.v1" as const;

export type PageProgression = "rtl" | "ltr" | "default";
export type BookWritingMode = "vertical-rl" | "horizontal-tb";
export type RenditionLayout = "reflowable" | "pre-paginated";

export interface RichBookAst {
  schema: typeof RICH_AST_SCHEMA;
  bookId?: string;
  /** 出版元数据：用于确定默认排版方向与翻页方向 */
  publication: {
    title: string;
    author: string;
    language: string;
    pageProgression: PageProgression;
    defaultWritingMode: BookWritingMode;
    renditionLayout: RenditionLayout;
  };
  /** 准备后总字符数，与 ReaderDocument.analysisText 准备长度相等 */
  totalPreparedChars: number;
  /** 层级目录树（优先 EPUB3 nav，其次 NCX，回退标题结构） */
  toc: RichTocNode[];
  /** 按 spine 划分的章节/分节，作为分页器按章挂载的基本单元 */
  sections: RichSectionNode[];
}

export interface RichTocNode {
  id: string;
  title: string;
  level: number;
  sectionId: string;
  targetBlockId?: string;
  charOffset: number;
  children: RichTocNode[];
}

export interface RichSectionNode {
  id: string;
  spinePath?: string;
  role: "cover" | "titlepage" | "toc" | "illustration" | "content" | "backmatter";
  /** 该分节的准备后字符范围（纯图片页为 [offset, offset]） */
  charRange: [number, number];
  /** 分节级排版覆盖（例如全图页或横排版权页） */
  writingModeOverride?: BookWritingMode;
  blocks: RichBlockNode[];
}

export type BlockAlign = "start" | "center" | "end" | "justify";

export interface BlockStyleHint {
  align?: BlockAlign;
  indent?: "auto" | "none" | "hanging";
  /** 语义样式分类，不透传原书私有 CSS class */
  variant?: "normal" | "epigraph" | "letter" | "verse" | "note" | "caption";
  pageBreakBefore?: boolean;
  pageBreakAfter?: boolean;
}

export type RichBlockNode =
  | {
      kind: "heading";
      id: string;
      level: 1 | 2 | 3 | 4 | 5 | 6;
      charRange: [number, number];
      inlines: RichInlineNode[];
      style?: BlockStyleHint;
      anchorIds?: string[];
    }
  | {
      kind: "paragraph";
      id: string;
      charRange: [number, number];
      inlines: RichInlineNode[];
      style?: BlockStyleHint;
      anchorIds?: string[];
    }
  | {
      kind: "blockquote" | "aside";
      id: string;
      charRange: [number, number];
      children: RichBlockNode[];
      style?: BlockStyleHint;
      anchorIds?: string[];
    }
  | {
      kind: "list";
      id: string;
      ordered: boolean;
      start?: number;
      charRange: [number, number];
      items: { id: string; charRange: [number, number]; blocks: RichBlockNode[] }[];
    }
  | {
      kind: "figure";
      id: string;
      charOffset: number;
      layout: "single" | "pair" | "symbols" | "full-page";
      images: {
        id: string;
        src: string;
        alt: string;
        width?: number;
        height?: number;
      }[];
      caption?: { charRange: [number, number]; inlines: RichInlineNode[] };
    }
  | {
      kind: "thematicBreak" | "pageBreak";
      id: string;
      charOffset: number;
      symbol?: string;
    }
  | {
      kind: "preformatted";
      id: string;
      charRange: [number, number];
      text: string;
    }
  | {
      kind: "table";
      id: string;
      charRange: [number, number];
      rows: {
        isHeader?: boolean;
        cells: { charRange: [number, number]; inlines: RichInlineNode[] }[];
      }[];
    };

export type RichInlineNode =
  | {
      kind: "text";
      text: string;
      charRange: [number, number];
    }
  | {
      kind: "ruby";
      /** 支持复合 ruby（如 <ruby>漢<rt>かん</rt>字<rt>じ</rt></ruby>） */
      runs: { base: string; reading: string; charRange: [number, number] }[];
      charRange: [number, number];
    }
  | {
      kind: "mark";
      marks: ("em" | "strong" | "bouten" | "tcy" | "sup" | "sub" | "underline")[];
      children: RichInlineNode[];
      charRange: [number, number];
    }
  | {
      kind: "link";
      /** 书内跳转目标（解析后的 sectionId 与 anchorId），外部链接降级为普通文本 */
      targetSectionId?: string;
      targetAnchorId?: string;
      isFootnoteRef?: boolean;
      children: RichInlineNode[];
      charRange: [number, number];
    }
  | {
      kind: "lineBreak";
      charOffset: number;
    }
  | {
      kind: "inlineImage";
      src: string;
      alt: string;
      width?: number;
      height?: number;
      charOffset: number;
    };
```

### 3.3 EPUB 解析与兼容规则（`crates/readux-core/src/import/epub.rs`）

1. **OPF 与样式表元信息提取**：
   - 解析 `<spine page-progression-direction="rtl|ltr">` 与 `<meta property="rendition:layout">`；
   - 对 `<link rel="stylesheet">` 指向的样式表执行受限词法扫描，仅提取顶层 `writing-mode`（`vertical-rl` / `horizontal-tb`）及与纵中横、着重号对应的 class 声明，不引入完整 CSS 级联引擎；结合 `page-progression-direction` 与 `language` 字段确定 `defaultWritingMode`。
2. **行内语义识别**：
   - `tcy`（纵中横）：映射原书 `text-combine-upright` 对应 class，并支持在竖排渲染期对 2 位连续半角数字或标点组合（如 `!?`、`!!`）应用可选自动纵中横规则；
   - `bouten`（着重号）：映射 `text-emphasis-style` 对应节点；
   - 脚注引用：识别 `epub:type="noteref"` 及目标 `epub:type="footnote"`/`"rearnote"`，在 `RichInlineNode(kind="link")` 中标记 `isFootnoteRef: true`。
3. **旧书与纯文本兼容**：
   - 桌面端读取 `LibraryBook` 时，若 `books/<id>/book.ast.json` 存在则直接加载；若不存在且 `source.epub` 存在，则在打开书籍时按需重新解析并写入 `book.ast.json`；
   - 纯 Markdown、粘贴文本及尚未包含 AST 的静态书库条目，在 `document.worker.ts` 中通过 `fromMarkdown.ts` 按标题层级切分为 `RichSectionNode`，构造结构等价的 `RichBookAst`。

## 4. 原生竖排与 CSS Multi-column 分页引擎

### 4.1 横排与竖排的布局原语差异

在 CSS Writing Modes Level 3 与 CSS Multi-column Layout 规范中，`writing-mode: vertical-rl` 将 inline 轴旋转为纵向（自上而下），将 block 轴旋转为横向（自右向左）。若在 `vertical-rl` 容器上设置 `column-width` 与 `column-fill: auto`，多栏布局会沿 inline 轴（纵向）切分为上、下两段，而非沿水平方向分页。

因此，分页引擎在统一接口 `PagedLayoutMetrics` 下区分两种 CSS 布局原语：

| 维度 | 横排模式（`horizontal-tb`） | 竖排模式（`vertical-rl`） |
| --- | --- | --- |
| **分页布局原语** | CSS Multi-column：`height: var(--page-inner-h)`、`column-width: var(--col-w)`、`column-gap: var(--col-gap)`、`column-fill: auto` | 块轴水平溢出：`writing-mode: vertical-rl`、`height: var(--page-inner-h)`、`width: max-content`（内容自右向左排布）；可选启用 `column-count: 2` 实现页内上下二段布局 |
| **单页与双页** | 单页：1 栏，`colW = innerW`；双页：2 栏，`colW = (innerW - colGap) / 2`，翻页步距 `pageStride = innerW + colGap` | 单页全高：不启用纵向分栏，翻页步距由列宽量化与块边界测量确定（见 4.2 与 4.3 节）；上下二段：页内上段结束后接下段，整页仍向左翻页 |
| **画布位移驱动** | LTR：第 `i` 页平移 `translate3d(-offsetPx, 0, 0)` | RTL：第 0 页位于最右侧，第 `i` 页平移 `translate3d(+offsetPx, 0, 0)` |

翻页位移统一采用 `overflow: hidden` 视口容器配合 `transform: translate3d(x, 0, 0)`，不依赖原生 `scrollLeft`，原因如下：
1. 不同浏览器引擎在 `vertical-rl` / RTL 场景下对 `scrollLeft` 的原点与符号定义存在实现差异；使用 `direction: ltr` 外壳容器配合 `translate3d` 可在 WebView2、WKWebView 与标准浏览器中保持一致的坐标计算；
2. 避免鼠标滚轮或触控板触发非整数页的自由滚动，便于统一处理拖拽跟手位移、过渡动画及墨水屏模式下的无动画切换。

### 4.2 竖排列宽量化与防半列裁切

在竖排模式中，若单页可用宽度 $W_{\text{available}}$ 不是单列行距 $\text{linePitch} = \text{fontSize} \times \text{lineHeight}$ 的整数倍，页边界可能落在文字列的中间位置。采用两层机制处理：

1. **列宽量化**：计算当前视口可容纳的最大整数列数：

   $$N_{\text{cols}} = \max\left(1, \left\lfloor \frac{W_{\text{available}}}{\text{linePitch}} \right\rfloor\right), \quad W_{\text{page}} = N_{\text{cols}} \times \text{linePitch}$$

   将余量 $W_{\text{available}} - W_{\text{page}}$ 均分至视口左右内边距，使规则正文列的页边界落在列间隙中。段落水平间距 `margin-block` 按 `round(paragraphGap / linePitch) * linePitch` 对齐至列网格。
2. **不规则块边界校准**：当章节中存在标题、引用块、插图等非网格宽度元素时，在 4.3 节的测量阶段依据节点 `getBoundingClientRect()` 动态计算每页精确切分点 `offsetPx`。若某列或单页可容纳的插图跨越当前页左边界，则将该元素整体推入下一页起点，避免半列或插图被裁切。

### 4.3 按章分页测量与全书页码缓存（`src/reader/paged/paginator.ts`）

```ts
export interface SectionPageMap {
  sectionId: string;
  pages: PageSlice[];
  /** true 表示已通过 DOM 测量；false 表示基于字符数估算 */
  measured: boolean;
  layoutSignature: string;
}

export interface PageSlice {
  pageIndexInSection: number;
  /** 目标画布平移距离（非负数，渲染时按 LTR/RTL 乘以 -1 或 +1） */
  offsetPx: number;
  /** 该页有效可视宽度 */
  widthPx: number;
  /** 该页包含的准备后字符范围 */
  charRange: [number, number];
}
```

测量与页码管理流程：

1. **按章挂载**：仅将当前 `RichSectionNode` 挂载至主分页舞台；相邻前后章按需在空闲帧预热，避免长篇书籍一次性渲染过多 DOM 节点或触发浏览器容器尺寸上限。
2. **页切分计算**：
   - 横排模式：读取 `stageEl.scrollWidth`，按 `pageStride = innerWidth + columnGap` 计算页数 `N = Math.max(1, Math.ceil((scrollWidth + columnGap) / pageStride))`，每页 `offsetPx = i * pageStride`；
   - 竖排模式：按 DOM 顺序扫描当前章块级与行内原子节点（`[data-char-start]`、`figure`）的矩形边界，从最右侧起点出发以 $W_{\text{page}}$ 为上限贪心划分每页的精确 `offsetPx` 与 `widthPx`。
3. **字符范围建索引**：扫描已挂载文本节点的 `[data-char-start][data-char-end]` 属性及其所在页索引，写入各 `PageSlice.charRange`。
4. **全书页数估算与缓存**：未挂载章节按 `ceil(sectionChars / estimatedCharsPerPage)` 估算页数，其中 `estimatedCharsPerPage` 根据已实测章节的平均值更新。测量结果按 `layoutSignature = hash(viewportW, viewportH, appearance, writingMode, sidePanelOpen)` 缓存，布局参数变化时失效并重新测量当前章。

### 4.4 重排锚点保持流程

触发重排的操作包括窗口尺寸变化、字号/行距/页边距调整、横竖排切换、单双栏切换、右侧解说栏展开/收起以及分析单元完成后注入注音。重排按以下四步执行：

1. **记录锚点**：重排前捕获 `anchorCharOffset`；若当前存在激活的查询词条，优先取该词条的 `range[0]`，否则取当前页的 `charRange[0]`。
2. **防抖与动画期间冻结**：窗口 resize 采用 `120ms` 防抖；右侧解说栏 220ms 宽度过渡期间暂缓重分页，监听 `transitionend` 后统一执行重排。
3. **重新测量**：重建当前章 `SectionPageMap`。
4. **二分定位**：在新的 `pages` 数组中二分查找满足 `page.charRange[0] <= anchorCharOffset < page.charRange[1]` 的页索引，并以无动画方式更新位移。

## 5. 现有叠加内容与说明系统的接入设计

### 5.1 文档会话调度与坐标归属（`DocumentSession`）

- **范围请求与帧避让**：分页模式替代 `computeCoreViewportRange`，向 `DocumentSession` 请求当前页及其前后各 2 页的合并字符区间（跨章时延伸至相邻章节起止 2 页）。翻页后的 `request_range` 与 `scrollWidth` 变化校验均延迟至位移过渡启动/完成后执行（`48ms` / `180ms`），避免阻塞翻页动画首帧；`PagedSectionRenderer` 按 `session_id:generation:unit_id:artifact_revision:contextOffset` 缓存已投影单元，使增量单元更新不触发未变更段落的重投影。
- **坐标基与重叠裁剪**：后端 `update.document`（`morphemes`、`morphology`、`ruby_validations`）与 `update.lookup`（`outer_targets`、`inner_targets`、`grammar_targets`）均以 `planUnit.context_range[0]` 为零点坐标。`collectSectionUnitLookups`、`touchBrush` 及拖选排除范围统一以 `context_range[0]` 对齐全局准备后坐标，并按 `planUnit.anchor.char_range` 裁剪相邻单元的上下文重叠区，确保分析注音边界、查词目标及划线高亮严格与正文一致。
- **分析发布后的布局校验**：单元状态变为 `complete` 并渲染 `<rt>` 注音后，横排与竖排默认行距保留 `2.05` 基准，并将 `rt` 的 `line-height` 设为 `1`。若单元更新后检测到 `stageEl.scrollWidth` 变化超过 `2px`，则执行 4.4 节锚点保持流程重新校准页切分点。

### 5.2 正文胶囊与注音（`ReaderCapsule.vue` 与 `capsuleRuns.ts`）

1. **渐变方向适配**：`ReaderCapsule.vue` 新增 `writingMode?: BookWritingMode` 属性。`highlightStyle()` 生成复合高亮背景时，横排使用 `linear-gradient(90deg, ...)`，竖排使用 `linear-gradient(180deg, ...)`。
2. **断行与轮廓样式**：保留 `box-decoration-break: clone; -webkit-box-decoration-break: clone;`。竖排模式下调整 `.reader-capsule--active` 轮廓偏移，避免覆盖文字右侧的 `<rt>` 注音。
3. **注音显示模式**：横排与竖排均使用 `ruby-position: over`（竖排中位于文字右侧）。注音切换（全部 / 仅作者 / 隐藏）通过外层容器类 `.ruby-mode--author-only` 与 `.ruby-mode--hidden` 控制 `<rt data-ruby-source="analysis">` 的可见性，不增删文本节点，不改变字符坐标。

### 5.3 词典、活用与接续说明界面（`src/explanation/geometry.ts`）

固定右侧栏（`panel`）与底部抽屉（`sheet`）沿用 `useMorphologyLayout`、`useExplanationSheet`、`TooltipPanel.vue`、`ReaderMorphologyEntry.vue`、`ReaderConnectionTree.vue` 与 `ReaderSyntaxPanel.vue`。

对于悬浮气泡模式（`modal`），在 `src/explanation/geometry.ts` 中为 `placeExplanationPanels` 与 `placeMorphologyPanels` 增加可选参数 `writingMode: BookWritingMode = "horizontal-tb"`：

- **横排模式**：保持现有上下定位逻辑，双词典面板水平并排。
- **竖排模式（列旁定位）**：
  - 竖排词条的 `anchor` 矩形通常高度大于宽度，气泡优先放置在锚点左侧或右侧，比较 `leftSpace = anchor.left - MARGIN` 与 `rightSpace = viewport.width - anchor.right - MARGIN`，选择可用宽度更大的一侧，避免遮挡当前竖列与相邻阅读列；
  - 选定侧宽度足够时，整体与内部双词典面板水平并排；单侧宽度不足时，改为垂直堆叠并约束在视口纵向边界内；
  - 活用与接续双气泡按相同水平空间逻辑放置：设同侧可用宽为 $F_x$、反侧可用宽为 $R_x$、活用气泡宽为 $E_x$，当 $R_x > F_x - E_x$ 时将接续气泡置于反侧，否则置于同侧外延；同步扩展 `isWithinPanelGroupTriangle` 支持水平方向指针过渡区域判断，配合 `140ms` 关闭宽限。

### 5.4 L7 句法叠加层（`PagedSyntaxOverlay.vue`）

分页与竖排场景下的 L7 句法叠加层复用了连续阅读器（`ParagraphSyntaxOverlay.vue`）的菜单入口与四层视觉规范，并针对 CSS Columns 分栏与竖排坐标系做如下适配：

1. **菜单与核心计算复用**：工具栏沿用 `GraphHubIcon` 与 `ReaderSyntaxMenu.vue`（持久化 `SyntaxDisplayOptions`：`highlight: "off" | "focus"`、`showBunsetsu`、`showClauses`）；图模型计算直接复用 `L7SessionIndex`、`resolveL7Focus`、`buildUnifiedSyntaxEdges`、`resolveBunsetsuVisualRole`、`buildSentenceScopeTrays`、`layoutTopArcLanes` 与 `layoutUnifiedBottomTrays`。
2. **四层同构绘制**：
   - `l7-layer-roles`：仅聚焦当前焦点文节及其直接关联成员，绘制柔和主辞底色、强调底边/侧边线、句根红点与附属成分虚线框；
   - `l7-layer-highlights`：悬停弧线或联动结构图时渲染出发词/标记/目标三段边框高亮；
   - `l7-layer-trays`：绘制带底色、描边与文字标签的圆角文节托盘与嵌套范围托盘（含 `outer/inner` 包裹区分与分段主句外侧绕行虚线 `buildLogicalBypassPath`）；
   - `l7-layer-arcs`：绘制正交圆角折线、起点圆点、终点箭头、`rx=4.5` 白底关系胶囊、独立语虚线插入标注及跨行/跨栏/跨页代理芯片（`l7-arc-proxy-chip`），支持悬停置顶与非悬停弧线淡化。
3. **裁剪盒与视口外边距协同**：测量阶段先以分页裁剪容器 `.paged-stage__clip` 过滤离页文本节点并对跨节点区间执行 Unicode scalar 文本切片，避免相邻页隐藏列渗入；SVG 容器本身覆盖外层 `.paged-stage`，使首行上方弧线与末行下方托盘可自然延展至舞台页边距而不被裁切。
4. **插入高度与逻辑坐标映射**：
   - 通过 `axis.ts` 将物理矩形转换为逻辑区间 `(inlineStart, inlineEnd, blockStart, blockEnd)`（横排：`inline = X, block = Y`；竖排：`inline = Y, block = -X`）；
   - **不注入 `lineStruts` 撑开元素**：根据当前字号与行距估算行/列间可用空隙（`interLineGap`），自适应选择紧凑轨道步距（`RAIL_GAP` 7.5–9px、`ARC_STEP` 14.5–16.5px、托盘厚度 12.5–13.5px），仅在可见 `<rt>` 存在时附加注音净空；多层堆叠弧线适度降低非悬停透明度并在悬停时置顶；
   - 竖排模式下弧线位于列右（注音外侧），关系标签保持水平胶囊并沿列间避让；托盘位于列左并采用竖排居中标签。

### 5.5 双击触发的语法结构图（`SyntaxStructureDiagram.vue`）

滚动模式中 `SyntaxStructureDiagram` 原位插入在段落下方，而在分页模式中原位撑开会改变分栏高度并导致当前句跨页移动。因此，分页模式保留「双击正文句子」的触发方式，将 `SyntaxStructureDiagram` 挂载于分页舞台底部进度条上方（`bottom: 44px`）的独立覆盖抽屉（`.paged-stage__diagram-dock`，默认高度 `260px`，支持顶部把手拖拽调整高度）。

结构图与正文叠加层、右侧面板保持双向悬停、点击与高亮联动；点击跨页文节时自动翻至目标页；按 `Esc`、点击关闭按钮、切换至另一逻辑句、点击舞台空白处失焦或主动翻页离开该句时自动关闭。

### 5.6 多色划线与高亮层

针对与当前章相交的 `SavedSelection`，在 `PagedSectionRenderer` 中通过只读高亮层渲染荧光底色或下划线：优先使用浏览器原生 CSS Custom Highlight API（`CSS.highlights`），不支持的环境回退至底层矩形叠加。该方式不拆分 `ReaderCapsule` 的 DOM 结构，不影响胶囊点击、注音与拖选合并。点击已有高亮区间弹出操作浮条，支持切换颜色、编辑笔记、删除与定位至侧栏列表。

## 6. EPUB 阅读器功能、调节与交互规范

### 6.1 外观与排版参数（`ReaderAppearance` 扩展）

继续使用 `readux.reader.appearance` 作为本地存储键，新增字段提供默认值以兼容既有配置：

```ts
export type ReaderViewMode = "scroll" | "paged";
export type ReaderWritingModeSetting = "auto" | "horizontal-tb" | "vertical-rl";
export type ReaderColumnMode = "auto" | "single" | "double";
export type ReaderFontFamily = "gothic" | "mincho" | "maru" | "system";
export type ReaderTheme = "paper" | "sepia" | "dark" | "oled" | "eink";
export type ReaderRubyMode = "all" | "author" | "none";
export type PageTurnAnimation = "slide" | "fade" | "none";

export interface ReaderAppearance {
  // 既有字段
  fontSize: number;          // 14 - 32 px，默认 19
  lineHeight: number;        // 1.5 - 2.8，默认 2.05
  paragraphGap: number;      // 8 - 40 px，默认 20
  contentWidth: number;      // 520 - 1040 px，默认 760

  // 分页与竖排新增字段
  viewMode: ReaderViewMode;              // 默认 "paged"
  writingMode: ReaderWritingModeSetting; // 默认 "auto"（跟随书籍 OPF，缺失时回退 horizontal-tb）
  columnMode: ReaderColumnMode;          // 默认 "auto"（视口宽 >= 1100px 双栏，否则单栏）
  fontFamily: ReaderFontFamily;          // 竖排默认 "mincho"，横排默认 "gothic"
  letterSpacing: number;                 // -0.02 - 0.12 em，默认 0
  pageMarginX: number;                   // 24 - 120 px，默认 56
  pageMarginY: number;                   // 24 - 88 px，默认 44
  paragraphIndent: boolean;              // 日文首行 1em 缩进，默认 true
  textAlign: "justify" | "start";        // 默认 "justify"
  theme: ReaderTheme;                    // 默认 "paper"
  rubyMode: ReaderRubyMode;              // 默认 "all"
  pageAnimation: PageTurnAnimation;      // 默认 "slide"（eink 或 prefers-reduced-motion 强制 "none"）
  tapZoneTurnPage: boolean;              // 点击左右边缘热区翻页，默认 true
  wheelTurnPage: boolean;                // 滚轮翻页，默认 true
  immersiveChrome: boolean;              // 沉浸模式（点击中央空白区切换顶/底栏显隐），默认 false
}
```

在 `src/styles/main.css` 补充日文字体栈变量：
- `--font-ja-mincho`: `"Hiragino Mincho ProN", "Yu Mincho", "YuMincho", "Noto Serif JP", "MS PMincho", serif`
- `--font-ja-gothic`: 沿用既有 `--font-ja`
- `--font-ja-maru`: `"Hiragino Maru Gothic ProN", "Rounded Mplus 1c", "Yu Gothic", sans-serif`

### 6.2 手势分发与键盘交互

#### 手势分发规则（`src/reader/paged/gestures.ts`）

手势判定以正文查词与拖选为高优先级，避免选词过程中误触发翻页：

| 输入类型 | 命中条件 | 触发行为 |
| --- | --- | --- |
| 鼠标单击 | 正文胶囊或文本节点 | 触发查词与 L7 焦点，不翻页 |
| 鼠标单击 | 左右边缘热区（各占视口宽 14%，且未命中文本节点） | 翻上一页或下一页；竖排 RTL 下左热区为下一页、右热区为上一页 |
| 鼠标单击 | 中央空白区（开启沉浸模式时） | 切换顶栏与底栏显隐 |
| 鼠标拖动 | 起点位于正文且欧氏位移 $\ge 5\text{px}$ | 进入合并查词拖选（普通）或自由选区（按住 `Shift`），拖动期间禁用翻页 |
| 触摸滑动 | 水平位移 $> 36\text{px}$ 或瞬时速度 $> 0.45\text{px/ms}$ | 拖动过程中实时更新画布位移与标题栏徽标书页翻角，释放后完成翻页或回弹；长按 $260\text{ms}$ 转入 `useTouchBrush` 刷选模式 |
| 鼠标滚轮 | 事件目标位于分页舞台且非内部可滚动面板 | 累计 `deltaY` 或 `deltaX` 超过阈值 `50` 且经过 `140ms` 冷却后触发单次翻页 |
| 边缘翻页按钮 | 点击左右翻页辅助按钮 | 阻断 `pointerdown`/`pointerup` 向舞台冒泡以防与边缘热区重复触发，直接翻页并触发徽标动画 |
| 鼠标双击 | 正文句子 | 展开底部全宽语法结构图，并清除双击产生的原生文本选区 |

#### 键盘快捷键映射

| 快捷键 | 横排（LTR） | 竖排（RTL） | 说明 |
| --- | --- | --- | --- |
| `ArrowRight` / `PageDown` / `Space` | 下一页 | `ArrowRight` 上一页；`PageDown`/`Space` 下一页 | 输入框聚焦时不拦截 |
| `ArrowLeft` / `PageUp` / `Shift+Space` | 上一页 | `ArrowLeft` 下一页；`PageUp`/`Shift+Space` 上一页 | 输入框聚焦时不拦截 |
| `Home` / `End` | 本章首页 / 末页 | 同左 | 配合 `Ctrl/Cmd` 跳至全书首/末页 |
| `Ctrl/Cmd + F` | 打开全文搜索 | 同左 | 命中结果支持跨章翻页与页内高亮 |
| `B` | 切换当前页书签 | 同左 | 无输入框聚焦时生效 |
| `T` | 切换导航侧栏 | 同左 | — |
| `Alt + ArrowLeft` / `Alt + ArrowRight` | 跳转历史后退 / 前进 | 同左 | 用于目录、内链、搜索跳转后返回 |
| `Esc` | 按层级关闭：灯箱 → 搜索栏 → 结构图 → 气泡/抽屉 → 侧栏 | 同左 | 每次按键关闭最顶层面板 |

### 6.3 书签、划线笔记、目录、搜索与进度保存

1. **书签管理**：
   - 字段结构：`{ id, bookId, textVersion, charOffset, sectionId, chapterTitle, excerpt, createdAt }`；
   - 桌面端在 `crates/readux-core/src/reader_state.rs` 将 `PRAGMA user_version` 升级至 `2`，创建 `reader_bookmarks` 表并注册对应 Tauri 命令（`reader_bookmarks_list`、`reader_bookmark_add`、`reader_bookmark_remove`）；Web 端存储于 `localStorage["readux.bookmarks.<bookId>"]`；
   - 页眉右上角提供当前页书签状态切换按钮。
2. **划线与笔记**：
   - 在 `SavedSelection` 中新增可选字段 `color?: "yellow" | "green" | "blue" | "pink"`、`kind?: "excerpt" | "highlight"`、`created_at?: string`，SQLite 采用幂等 `ALTER TABLE` 迁移以兼容既有记录；
   - `ReaderNavigationPanel.vue` 提供「目录 / 书签 / 笔记」三标签切换，点击条目通过 `jumpToCharOffset(offset)` 跳转并短暂高亮目标范围。
3. **页眉、页脚与标题栏徽标联动**：
   - 分页阅读器不渲染独立页眉，与连续阅读器统一复用全局 `AppHeader`，通过 `<Teleport to="#reader-header-actions">` 将目录/笔记、排版、语法显示（`GraphHubIcon`）、全文查找、书签、分析继续/重试及布局切换按钮组置于标题栏右侧，消除重复返回按钮；
   - 标题栏 `ReadingMark`（`readux-animated.svg`）内置独立于开合 SMIL 时间轴的 `#book-turn-leaf-layer` 翻页图层，由 `createBookTurnController` 驱动与屏幕翻页方向一致（横排 `rtl`/`ltr`、竖排反转）的实时翻页与拖拽跟手动画；
   - 全文搜索与书签摘录统一基于 `session.plan.prepared.text` 准备后 Unicode scalar 坐标执行，确保跨章翻页高亮与跳转定位准确；
   - `ReaderProgressBar.vue` 展示 `当前章名 · 本章 X/Y 页 · 全书 P/Q 页 (ZZ%) · 预计 HH:MM 完成`，并提供可拖动寻页滑块与「返回原处」按钮，拖动过程实时预览目标章节与页码，释放后执行跳转并将原位置压入历史栈。
4. **书内链接与脚注浮窗**：
   - 点击 `isFootnoteRef: true` 的 `RichInlineNode(kind="link")` 时，在同书 AST 中解析目标块并以轻量浮窗渲染（内部同样支持胶囊查词）；普通书内链接则压入历史栈并跳转至目标分节与锚点。
5. **进度防抖与退出提交**：
   - 翻页进度上报维持 `700ms` 防抖；在 `PagedReaderView` 卸载（`onBeforeUnmount`）、窗口 `beforeunload`、`visibilitychange (hidden)` 及切书前，同步调用进度提交函数，避免未触发的防抖计时器被清除导致最近一次位置丢失。

## 7. 宿主接口契约（`ReaderHost.vue` 与 `App.vue`）

`App.vue` 将 `<ReaderDocumentView ... />` 替换为 `<ReaderHost ... />`，既有 Props 与 Emits 签名保持兼容：

```ts
export interface ReaderViewProps {
  readerDocument: ReaderDocument; // 新增可选字段 richAst?: RichBookAst
  session: DocumentSession;
  book: LibraryBook | null;
  resources: LibraryResource[];
  appearance: ReaderAppearance;
  initialOffset: number;
  selections: SavedSelection[];
  retrying: boolean;
}
```

`ReaderHost.vue` 内部根据 `appearance.viewMode` 挂载 `ReaderDocumentView` 或 `PagedReaderView`，维护共享的 `currentAnchorOffset`、`activeLookupTarget` 与 `activeSyntaxFocus`，在切换视图模式时将 `currentAnchorOffset` 作为新视图的 `initialOffset` 传入。

## 8. 分阶段实施计划

### Phase 1：同源富结构 AST 与存储层（Rust + Worker）
- 新增 `crates/readux-core/src/import/rich_ast.rs`，实现 `RichBookAst` 结构定义、字符游标累加器与坐标一致性校验测试。
- 扩展 `crates/readux-core/src/import/epub.rs`，同源生成规范 Markdown 与 `RichBookAst`。
- 扩展 `crates/readux-core/src/library.rs` 持久化及按需重建 `book.ast.json`，并在 `crates/readux-wasm` 同步导出。
- 新增 `src/reader/ast/types.ts` 与 `src/reader/ast/fromMarkdown.ts`，接入 `document.worker.ts`。
- 阶段验证：`cargo test -p readux-core` 验证 AST 叶节点拼接后的准备字符数等于 `analysisText` 准备长度且 `charRange` 逐字符对应；`npm run test:ui` 通过 `fromMarkdown` 单元测试。

### Phase 2：共享状态抽离与宿主切换
- 从 `ReaderDocumentView.vue` 抽离 `useReaderLookup.ts`、`useReaderBookmarks.ts` 与进度同步提交逻辑。
- 扩展 `src/reader/reading.ts` 与 `crates/readux-core/src/reader_state.rs`（`reader_bookmarks` 表、`reader_selections` 扩展字段及 Tauri 命令）。
- 新增 `ReaderHost.vue` 接入 `App.vue`，验证 `scroll` 模式既有功能正常。

### Phase 3：分页引擎、原生竖排与 CSS Multi-column 舞台
- 实现 `src/reader/paged/axis.ts`、`paginator.ts`、`gestures.ts`、`history.ts`。
- 实现 `PagedSectionRenderer.vue`、`PagedReaderView.vue` 与 `ImageLightbox.vue`。
- 实现横排单栏、横排双栏、竖排单页（列宽量化与块边界校准）、按章挂载、全书估算页码缓存与锚点保持逻辑。
- 阶段验证：新增 `src/reader/paged/*.test.mjs`，覆盖逻辑坐标换算、列宽量化、二分寻页、历史栈与手势分发。

### Phase 4：叠加内容与说明系统接入
- 更新 `ReaderCapsule.vue`（竖排渐变角度与注音模式）与 `src/explanation/geometry.ts`（竖排列旁定位与过渡区域判断）。
- 接入分页版 `DocumentSession.request_range`（当前页 + 前后 2 页预取）与单元发布后的宽度变化校验。
- 实现 `PagedSyntaxOverlay.vue`（视口级按栏裁剪、跨栏/跨页代理芯片、竖排逻辑映射）及底部覆盖抽屉形态的 `SyntaxStructureDiagram.vue`。
- 接入多色高亮层、脚注浮窗、5px 拖选合并、`Shift` 自由选区与 `useTouchBrush`。

### Phase 5：阅读器调节面板、导航工具与主题适配
- 扩展 `ReaderAppearancePanel.vue`、`ReaderNavigationPanel.vue` 与 `ReaderProgressBar.vue`。
- 补充 `paper`、`sepia`、`dark`、`oled`、`eink` 五套主题变量及 `eink.css` 分页模式样式。
- 验证全文搜索跨章翻页高亮与退出前进度同步提交。

### Phase 6：桌面与 Web/WASM 联调与回归验收
- 在桌面端（`npm run dev:tauri`）与 Web/WASM 端（`npm run frontend:dev`、`npm run web:build`）完成双端联调与边界样本核验。

## 9. 验收矩阵与校验命令

### 9.1 边界场景验收清单

| 类别 | 测试场景 | 验收条件 |
| --- | --- | --- |
| **坐标一致性** | 含连续 `<ruby>`、混合空白、补充平面字符（UTF-16 代理对）、纵中横与插图的日文 EPUB | AST 叶节点 `charRange` 与 `DocumentSession` 准备坐标逐字符一致，查词与高亮无偏移 |
| **竖排与重排** | `page-progression-direction="rtl"` 竖排小说单页翻页、窗口 resize、调整字号/行距、开关右侧解说栏 | 右向左翻页顺序正确，页边界无半列文字裁切，重排后锚点字符位于当前页 |
| **横排双栏** | 视口宽度 $\ge 1100\text{px}$ 下的横排双栏布局、跨栏长段落、跨页插图 | 栏间断行正常，插图居中缩放不裁切，点击可打开灯箱 |
| **L7 句法叠加** | 横排双栏跨栏句、竖排修饰句、双击展开语法结构图 | 跨栏句法边转为代理芯片无错位连线；竖排弧线位于列右、托盘位于列左且不触发重分页；结构图与正文、侧栏双向联动 |
| **查词与浮层** | 竖排悬浮查词（`modal`）、固定侧栏（`panel`）、底部抽屉（`sheet`）、5px 拖选与 `Shift` 自由选区 | 竖排悬浮气泡定位于列左右侧不遮挡当前列；拖动选词不触发翻页；点击边缘热区翻页不触发查词 |
| **阅读工具与持久化** | 目录跳转、脚注浮窗、书签、多色划线笔记、全文搜索、寻页滑块与历史返回、墨水屏模式、重启恢复 | 功能行为符合第 6 节规范，桌面 SQLite 与 Web `localStorage` 重启后恢复至原页与原字符锚点 |

### 9.2 自动化校验命令

在完成本地依赖安装（`npm ci`）与开发资源配置（`npm run setup:dev`）后，按顺序执行以下校验命令：

```bash
# 1. Rust 核心测试（EPUB 导入、RichBookAst 坐标约束、书库与阅读状态 SQLite）
cargo test -p readux-core

# 2. 活用规则编译与前端单元测试（含 AST / 分页 / 几何定位测试）
npm run morphology:build
npm run test:ui

# 3. TypeScript 类型检查与生产构建
npx vue-tsc --noEmit
npm run build

# 4. WASM 构建与一致性核验（Web 端）
npm run wasm:build
npm run wasm:verify
```