export interface RectSnapshot {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export interface Size {
  width: number;
  height: number;
}

export interface PanelPlacement {
  left: number;
  top: number;
  width: number;
  height: number;
  maxHeight: number;
}

export interface PopoverPlacement {
  whole?: PanelPlacement;
  component: PanelPlacement;
}

const MARGIN = 12;
const GAP = 10;
const DEFAULT_PANEL_WIDTH = 420;
const MAX_PANEL_HEIGHT = 480;

export function snapshotRect(rect: DOMRect): RectSnapshot {
  return {
    left: rect.left,
    top: rect.top,
    right: rect.right,
    bottom: rect.bottom,
    width: rect.width,
    height: rect.height,
  };
}

/** 内部滚动的图示声明完整内容高度；其他面板通过 scrollHeight 读取固有高度。 */
export function measureIntrinsicPanel(panel: Pick<HTMLElement, "getBoundingClientRect" | "scrollHeight"> & Partial<Pick<HTMLElement, "clientHeight" | "querySelector">>): Size {
  const bounds = panel.getBoundingClientRect();
  const content = panel.querySelector?.<HTMLElement>('[data-natural-width]');
  const natural = Number(content?.dataset.naturalWidth);
  const naturalHeight = Number(content?.dataset.naturalHeight);
  return {
    width: natural > 0 ? natural + 22 : bounds.width,
    height: naturalHeight > 0 ? naturalHeight + 20
      : panel.scrollHeight + Math.max(0, bounds.height - (panel.clientHeight ?? bounds.height)),
  };
}

/** 两个上对齐气泡的高度差与较短气泡宽度构成指针过渡三角形。 */
export function isWithinPanelGroupTriangle(
  x: number,
  y: number,
  first: RectSnapshot,
  second: RectSnapshot,
  writingMode: "horizontal-tb" | "vertical-rl" = "horizontal-tb",
) {
  if (writingMode === "vertical-rl" && first.width !== second.width) {
    const narrower = first.width < second.width ? first : second;
    const wider = narrower === first ? second : first;
    const widthDifference = wider.right - narrower.right;
    if (widthDifference > 0 && narrower.height > 0 && x >= narrower.right && x <= wider.right) {
      const innerEdge = narrower.top > wider.top ? narrower.top : narrower.bottom;
      const outerEdge = narrower.top > wider.top ? narrower.bottom : narrower.top;
      const height = Math.abs(outerEdge - innerEdge);
      if (height > 0 && y >= Math.min(innerEdge, outerEdge) && y <= Math.max(innerEdge, outerEdge)) {
        const progress = Math.abs(y - innerEdge) / height;
        if (x <= wider.right - widthDifference * progress) return true;
      }
    }
  }
  if (first.height === second.height) return false;
  const shorter = first.height < second.height ? first : second;
  const taller = shorter === first ? second : first;
  const heightDifference = taller.bottom - shorter.bottom;
  if (heightDifference <= 0 || shorter.width <= 0 || y < shorter.bottom || y > taller.bottom) return false;

  const innerEdge = shorter.left > taller.left ? shorter.left : shorter.right;
  const outerEdge = shorter.left > taller.left ? shorter.right : shorter.left;
  const width = Math.abs(outerEdge - innerEdge);
  if (width <= 0 || x < Math.min(innerEdge, outerEdge) || x > Math.max(innerEdge, outerEdge)) return false;

  const progress = Math.abs(x - innerEdge) / width;
  return y <= taller.bottom - heightDifference * progress;
}

export function explanationPanelWidth(viewportWidth: number, paired: boolean) {
  const availableWidth = paired
    ? (viewportWidth - MARGIN * 2 - GAP) / 2
    : viewportWidth - MARGIN * 2;
  return Math.min(DEFAULT_PANEL_WIDTH, Math.max(0, availableWidth));
}

export function particlePopoverStyle(options: {
  docked?: boolean;
  x: number;
  y: number;
  width?: number;
  maxHeight?: number;
  viewport: Size;
}) {
  if (options.docked) return {};
  const width = options.width ?? Math.min(390, Math.max(0, options.viewport.width - MARGIN * 2));
  const left = options.width === undefined
    ? clamp(options.x, MARGIN, Math.max(MARGIN, options.viewport.width - width - MARGIN))
    : options.x;
  const top = options.maxHeight === undefined
    ? clamp(options.y, MARGIN, Math.max(MARGIN, options.viewport.height - MARGIN))
    : options.y;
  return {
    left: `${left}px`,
    top: `${top}px`,
    width: `${width}px`,
    maxHeight: options.maxHeight === undefined ? undefined : `${options.maxHeight}px`,
  };
}

export function isWithinPanelStackGap(x: number, y: number, first: RectSnapshot, second: RectSnapshot) {
  const upper = first.top < second.top ? first : second;
  const lower = upper === first ? second : first;
  return lower.top >= upper.bottom && lower.top - upper.bottom <= GAP + 2
    && y >= upper.bottom && y <= lower.top
    && x >= Math.max(upper.left, lower.left) && x <= Math.min(upper.right, lower.right);
}

/**
 * 先确定浮层组位于锚点上方或下方，再整体进行水平平移。
 * 双面板始终左右捆绑，不把上下分置作为桌面布局候选。
 */
export function placeExplanationPanels(
  anchor: RectSnapshot,
  componentAnchor: RectSnapshot,
  componentSize: Size,
  viewport: Size,
  wholeSize?: Size,
  writingMode: "horizontal-tb" | "vertical-rl" = "horizontal-tb",
): PopoverPlacement {
  if (writingMode === "vertical-rl") {
    return placeExplanationPanelsVertical(anchor, componentAnchor, componentSize, viewport, wholeSize);
  }
  let component = constrainedSize(componentSize, viewport);
  if (!wholeSize) {
    return {
      component: placeSinglePanel(componentAnchor, component, viewport),
    };
  }

  let whole = constrainedSize(wholeSize, viewport);
  const availableGroupWidth = Math.max(0, viewport.width - MARGIN * 2 - GAP);
  const combinedPanelWidth = whole.width + component.width;
  const widthScale = combinedPanelWidth > 0
    ? Math.min(1, availableGroupWidth / combinedPanelWidth)
    : 1;
  whole = { ...whole, width: whole.width * widthScale };
  component = { ...component, width: component.width * widthScale };
  const groupWidth = whole.width + GAP + component.width;
  const groupLeft = clamp(
    anchor.left + anchor.width / 2 - groupWidth / 2,
    MARGIN,
    Math.max(MARGIN, viewport.width - MARGIN - groupWidth),
  );
  const desiredHeight = Math.min(MAX_PANEL_HEIGHT, Math.max(whole.height, component.height));
  const vertical = chooseVerticalPlacement(anchor, desiredHeight, viewport);
  const top = vertical.side === "above"
    ? anchor.top - GAP - vertical.height
    : anchor.bottom + GAP;

  return {
    whole: placedPanel(groupLeft, top, whole, vertical.height),
    component: placedPanel(groupLeft + whole.width + GAP, top, component, vertical.height),
  };
}

function placeSinglePanel(anchor: RectSnapshot, size: Size, viewport: Size): PanelPlacement {
  const desiredHeight = Math.min(MAX_PANEL_HEIGHT, size.height);
  const vertical = chooseVerticalPlacement(anchor, desiredHeight, viewport);
  const left = clamp(
    anchor.left + anchor.width / 2 - size.width / 2,
    MARGIN,
    Math.max(MARGIN, viewport.width - MARGIN - size.width),
  );
  const top = vertical.side === "above"
    ? anchor.top - GAP - vertical.height
    : anchor.bottom + GAP;
  return placedPanel(left, top, size, vertical.height);
}

/** 词条与接续面板共用横向列宽。 */
export function morphologyPanelWidths(viewportWidth: number, preferredWidth = 440) {
  const available = Math.max(0, viewportWidth - MARGIN * 2 - GAP);
  const dictionary = Math.min(360, available * .34);
  return { dictionary, morphology: Math.min(Math.max(320, preferredWidth), available - dictionary) };
}

export function placeMorphologyPanels(
  anchor: RectSnapshot, entrySize: Size | null, connectionSize: Size, dictionarySize: Size, viewport: Size,
  writingMode: "horizontal-tb" | "vertical-rl" = "horizontal-tb",
) {
  if (writingMode === "vertical-rl") {
    return placeMorphologyPanelsVertical(anchor, entrySize, connectionSize, dictionarySize, viewport);
  }
  const widths = morphologyPanelWidths(viewport.width, connectionSize.width);
  const width = widths.morphology;
  const dictionaryWidth = widths.dictionary;
  const entryNaturalHeight = entrySize?.height ?? 0;
  const stackGap = entrySize ? GAP : 0;
  const desired = Math.min(entryNaturalHeight, 300) + stackGap + Math.min(connectionSize.height, 720);
  const available = chooseVerticalPlacement(anchor, Number.POSITIVE_INFINITY, viewport);
  const above = available.side === 'above';
  const oppositeHeight = Math.max(0, above
    ? viewport.height - anchor.bottom - GAP - MARGIN
    : anchor.top - GAP - MARGIN);
  const preferredEntryHeight = Math.min(entryNaturalHeight, 300, available.height);
  // 比较正文两侧的实际空间；同向时保留词条与外侧接续面板的堆叠布局。
  const connectionOpposite = Boolean(entrySize) && oppositeHeight > available.height - preferredEntryHeight;
  const vertical = { ...available, height: Math.min(available.height, Math.max(desired, Math.min(dictionarySize.height, MAX_PANEL_HEIGHT))) };
  const usable = Math.max(0, vertical.height - stackGap);
  const entryHeight = connectionOpposite ? preferredEntryHeight
    : Math.min(entryNaturalHeight, 300, usable * (entryNaturalHeight + connectionSize.height > usable ? .4 : 1));
  const connectionHeight = Math.min(connectionSize.height, 720,
    connectionOpposite ? oppositeHeight : Math.max(0, usable - entryHeight));
  const groupLeft = clamp(anchor.left + anchor.width / 2 - (dictionaryWidth + GAP + width) / 2,
    MARGIN, Math.max(MARGIN, viewport.width - MARGIN - dictionaryWidth - GAP - width));
  const left = groupLeft + dictionaryWidth + GAP;
  const entryTop = above ? anchor.top - GAP - entryHeight : anchor.bottom + GAP;
  const connectionTop = connectionOpposite
    ? above ? anchor.bottom + GAP : anchor.top - GAP - connectionHeight
    : above ? entryTop - stackGap - connectionHeight : entryTop + entryHeight + stackGap;
  const dictionaryHeight = Math.min(dictionarySize.height, MAX_PANEL_HEIGHT, vertical.height);
  return {
    entry: placedPanel(left, entryTop, { width, height: entryHeight }, entryHeight),
    connection: placedPanel(left, connectionTop, { width, height: connectionHeight }, connectionHeight),
    dictionary: placedPanel(groupLeft, above ? anchor.top - GAP - dictionaryHeight : anchor.bottom + GAP,
      { width: dictionaryWidth, height: dictionaryHeight }, dictionaryHeight),
  };
}

function constrainedSize(size: Size, viewport: Size): Size {
  return {
    width: Math.min(size.width, Math.max(0, viewport.width - MARGIN * 2)),
    height: Math.min(size.height, Math.max(0, viewport.height - MARGIN * 2)),
  };
}

function chooseVerticalPlacement(anchor: RectSnapshot, desiredHeight: number, viewport: Size) {
  const above = Math.max(0, anchor.top - GAP - MARGIN);
  const below = Math.max(0, viewport.height - anchor.bottom - GAP - MARGIN);
  const side = above >= desiredHeight && below < desiredHeight
    ? "above"
    : below >= desiredHeight && above < desiredHeight
      ? "below"
      : above >= below ? "above" : "below";
  return {
    side,
    height: Math.min(desiredHeight, side === "above" ? above : below),
  } as const;
}

function placedPanel(left: number, top: number, size: Size, maxHeight: number): PanelPlacement {
  return {
    left,
    top,
    width: size.width,
    height: Math.min(size.height, maxHeight),
    maxHeight,
  };
}

function clamp(value: number, minimum: number, maximum: number) {
  return Math.min(maximum, Math.max(minimum, value));
}


function placeExplanationPanelsVertical(
  anchor: RectSnapshot,
  componentAnchor: RectSnapshot,
  componentSize: Size,
  viewport: Size,
  wholeSize?: Size,
): PopoverPlacement {
  const leftSpace = Math.max(0, anchor.left - GAP - MARGIN);
  const rightSpace = Math.max(0, viewport.width - anchor.right - GAP - MARGIN);
  const side: "left" | "right" = leftSpace >= rightSpace ? "left" : "right";
  const sideSpace = side === "left" ? leftSpace : rightSpace;
  const maxAvailHeight = Math.max(120, viewport.height - MARGIN * 2);

  if (!wholeSize) {
    const width = Math.min(componentSize.width, Math.max(180, sideSpace));
    const height = Math.min(MAX_PANEL_HEIGHT, componentSize.height, maxAvailHeight);
    const left = side === "left"
      ? Math.max(MARGIN, anchor.left - GAP - width)
      : Math.min(viewport.width - MARGIN - width, anchor.right + GAP);
    const top = clamp(
      componentAnchor.top + componentAnchor.height / 2 - height / 2,
      MARGIN,
      Math.max(MARGIN, viewport.height - MARGIN - height),
    );
    return {
      component: placedPanel(left, top, { width, height }, height),
    };
  }

  // 选定侧宽度足够并排则水平并排，否则垂直堆叠
  const canSideBySide = sideSpace >= wholeSize.width + GAP + componentSize.width;
  if (canSideBySide) {
    const totalW = wholeSize.width + GAP + componentSize.width;
    const height = Math.min(MAX_PANEL_HEIGHT, Math.max(wholeSize.height, componentSize.height), maxAvailHeight);
    const groupLeft = side === "left"
      ? Math.max(MARGIN, anchor.left - GAP - totalW)
      : Math.min(viewport.width - MARGIN - totalW, anchor.right + GAP);
    const top = clamp(
      anchor.top + anchor.height / 2 - height / 2,
      MARGIN,
      Math.max(MARGIN, viewport.height - MARGIN - height),
    );
    return {
      whole: placedPanel(groupLeft, top, { width: wholeSize.width, height: wholeSize.height }, height),
      component: placedPanel(groupLeft + wholeSize.width + GAP, top, { width: componentSize.width, height: componentSize.height }, height),
    };
  }

  const stackWidth = Math.min(Math.max(wholeSize.width, componentSize.width), Math.max(180, sideSpace));
  const usableH = Math.max(120, maxAvailHeight - GAP);
  const wholeH = Math.min(wholeSize.height, Math.floor(usableH * 0.48));
  const compH = Math.min(componentSize.height, Math.max(100, usableH - wholeH));
  const totalH = wholeH + GAP + compH;
  const left = side === "left"
    ? Math.max(MARGIN, anchor.left - GAP - stackWidth)
    : Math.min(viewport.width - MARGIN - stackWidth, anchor.right + GAP);
  const top = clamp(
    anchor.top + anchor.height / 2 - totalH / 2,
    MARGIN,
    Math.max(MARGIN, viewport.height - MARGIN - totalH),
  );
  return {
    whole: placedPanel(left, top, { width: stackWidth, height: wholeH }, wholeH),
    component: placedPanel(left, top + wholeH + GAP, { width: stackWidth, height: compH }, compH),
  };
}

function placeMorphologyPanelsVertical(
  anchor: RectSnapshot,
  entrySize: Size | null,
  connectionSize: Size,
  dictionarySize: Size,
  viewport: Size,
) {
  const leftSpace = Math.max(0, anchor.left - GAP - MARGIN);
  const rightSpace = Math.max(0, viewport.width - anchor.right - GAP - MARGIN);
  const primarySide: "left" | "right" = leftSpace >= rightSpace ? "left" : "right";
  const fx = primarySide === "left" ? leftSpace : rightSpace;
  const rx = primarySide === "left" ? rightSpace : leftSpace;

  const entryWidth = Math.min(entrySize?.width ?? 340, Math.max(200, fx));
  const connectionOpposite = Boolean(entrySize) && rx > fx - entryWidth;
  const connWidth = Math.min(
    Math.max(260, connectionSize.width),
    Math.max(200, connectionOpposite ? rx : Math.max(200, fx - entryWidth - GAP)),
  );
  const dictWidth = Math.min(360, dictionarySize.width || 320, Math.max(200, fx));
  const maxAvailH = Math.max(160, viewport.height - MARGIN * 2);

  const entryH = Math.min(entrySize?.height ?? 0, 320, maxAvailH);
  const dictH = Math.min(dictionarySize.height, MAX_PANEL_HEIGHT, Math.max(120, maxAvailH - (entryH > 0 ? entryH + GAP : 0)));
  const connH = Math.min(connectionSize.height, 680, maxAvailH);

  const primaryLeft = primarySide === "left"
    ? Math.max(MARGIN, anchor.left - GAP - Math.max(entryWidth, dictWidth))
    : Math.min(viewport.width - MARGIN - Math.max(entryWidth, dictWidth), anchor.right + GAP);
  const entryTop = clamp(anchor.top, MARGIN, Math.max(MARGIN, viewport.height - MARGIN - Math.max(entryH, 120)));
  const dictTop = clamp(
    entryH > 0 ? entryTop + entryH + GAP : entryTop,
    MARGIN,
    Math.max(MARGIN, viewport.height - MARGIN - dictH),
  );

  const connLeft = connectionOpposite
    ? (primarySide === "left"
        ? Math.min(viewport.width - MARGIN - connWidth, anchor.right + GAP)
        : Math.max(MARGIN, anchor.left - GAP - connWidth))
    : (primarySide === "left"
        ? Math.max(MARGIN, primaryLeft - GAP - connWidth)
        : Math.min(viewport.width - MARGIN - connWidth, primaryLeft + entryWidth + GAP));
  const connTop = clamp(anchor.top, MARGIN, Math.max(MARGIN, viewport.height - MARGIN - connH));

  return {
    entry: placedPanel(primaryLeft, entryTop, { width: entryWidth, height: entryH }, Math.max(entryH, 120)),
    connection: placedPanel(connLeft, connTop, { width: connWidth, height: connH }, connH),
    dictionary: placedPanel(primaryLeft, dictTop, { width: dictWidth, height: dictH }, dictH),
  };
}
