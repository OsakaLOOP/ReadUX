// 连续阅读器虚拟列表测量、句法叠层行留白 metrics 同步与排版诊断探针。

import { computed, nextTick, reactive, ref, shallowReactive, type ComputedRef, type Ref } from "vue";
import { useVirtualizer, type Virtualizer } from "@tanstack/vue-virtual";
import type { ReaderAppearance } from "../../../reader/reading";
import {
  effectiveReaderContentWidth,
  estimateReaderRow,
  resolveReaderRowMeasurement,
} from "../../../reader/virtualization";
import { computeCoreViewportRange } from "../../../reader/viewportRange";
import type { ReaderRow } from "../../../reader/rows";
import { hasActiveSyntaxDecoration, type ParagraphSyntaxMetrics, type SyntaxDisplayOptions } from "../../../reader/syntax/options";
import type { CharRange, L7FocusContext } from "../../../reader/syntax/model";
import type { TextCapsule } from "./types";

export interface LayoutProbeEntry {
  seq: number;
  timeMs: number;
  kind: "resize" | "metrics" | "diagram" | "remeasure";
  rowKey?: string;
  index?: number;
  source?: string;
  prevSize?: number;
  nextSize?: number;
  delta?: number;
  scrollTopBefore?: number;
  scrollTopAfter?: number;
  totalSizeAfter?: number;
  detail?: unknown;
}

function lineStrutsMatch(
  a: ParagraphSyntaxMetrics["lineStruts"],
  b: ParagraphSyntaxMetrics["lineStruts"],
): boolean {
  const keysA = a ? Object.keys(a) : [];
  const keysB = b ? Object.keys(b) : [];
  if (keysA.length !== keysB.length) return false;
  for (const key of keysA) {
    const va = a?.[key];
    const vb = b?.[key];
    if (!va || !vb) return false;
    if (va.heightPx !== vb.heightPx || va.verticalAlignPx !== vb.verticalAlignPx) return false;
  }
  return true;
}

export function useScrollVirtualization(params: {
  rows: ComputedRef<ReaderRow[]>;
  scrollElement: Ref<HTMLElement | null>;
  appearance: ComputedRef<ReaderAppearance>;
  initialOffset: number;
  preparedTextLength: ComputedRef<number>;
  activeDiagram: Ref<{ sentenceKey: string; rowKey: string } | null>;
  activeDiagramSplit: ComputedRef<{ rowKey: string } | null>;
  syntaxOptions: Ref<SyntaxDisplayOptions>;
  syntaxLayoutVersion: Ref<number>;
  syntaxFocusRange: Ref<CharRange | null>;
  hoveredSyntaxRanges: Ref<CharRange[] | null>;
  activeSyntaxFocus: ComputedRef<L7FocusContext | null>;
  isDisposed: () => boolean;
}) {
  const rowElements = new Map<string, HTMLElement>();
  const paragraphSyntaxMetrics = reactive<Record<string, ParagraphSyntaxMetrics>>({});
  const paragraphStageElements = shallowReactive<Record<string, HTMLElement>>({});
  const diagramHeights = reactive<Record<string, number>>({});

  const currentOffset = ref(params.initialOffset);
  const offsetRestored = ref(!params.initialOffset);
  const scrollViewportTop = ref(0);
  const scrollViewportHeight = ref(0);

  function estimateRow(index: number): number {
    const row = params.rows.value[index];
    const images = row?.kind === "image" ? row.items : [];
    const imageWidth =
      row?.kind === "image" && row.layout === "pair"
        ? images.reduce((total, item) => total + (item.intrinsicWidth ?? 0), 0)
        : images[0]?.intrinsicWidth;
    const metrics = row?.kind === "text" ? paragraphSyntaxMetrics[row.key] : undefined;
    const hasDiagram = row?.kind === "text" && params.activeDiagram.value?.rowKey === row.key;
    const diagramExtra = hasDiagram ? (diagramHeights[row.key] ?? 220) : 0;
    const splitExtra = row?.kind === "text" && params.activeDiagramSplit.value?.rowKey === row.key ? 4 : 0;
    const extraHeight =
      (metrics?.topPadding ? metrics.topPadding + 6 : 0)
      + (metrics?.bottomPadding ? metrics.bottomPadding + 6 : 0)
      + diagramExtra
      + splitExtra;
    return estimateReaderRow({
      kind: row?.kind ?? "text",
      heading: row?.kind === "text" && Boolean(row.heading),
      viewportHeight: params.scrollElement.value?.clientHeight ?? window.innerHeight,
      fontSize: params.appearance.value.fontSize,
      lineHeight: params.appearance.value.lineHeight,
      contentWidth: effectiveReaderContentWidth(
        params.appearance.value.contentWidth,
        window.innerWidth,
        params.scrollElement.value?.clientWidth,
      ),
      text: row?.kind === "text" ? row.paragraph.text : undefined,
      paragraphGap: params.appearance.value.paragraphGap,
      extraHeight,
      imageWidth,
      imageHeight:
        images.reduce((height, item) => Math.max(height, item.intrinsicHeight ?? 0), 0) || undefined,
      imageLayout: row?.kind === "image" ? row.layout : undefined,
      hasCaption:
        row?.kind === "image"
        && row.layout !== "symbols"
        && images.some((item) => Boolean(item.image.title || item.image.alt)),
    });
  }

  function measureReaderRow(
    element: HTMLElement,
    entry: ResizeObserverEntry | undefined,
    instance: Virtualizer<HTMLElement, HTMLElement>,
  ): number {
    const index = Number(element.dataset.index);
    const row = params.rows.value[index];
    const rectHeight = element.isConnected ? element.getBoundingClientRect().height : 0;
    const observedSize = rectHeight > 0 ? rectHeight : entry?.borderBoxSize?.[0]?.blockSize;
    return resolveReaderRowMeasurement({
      kind: row?.kind ?? "text",
      imageState: element.querySelector<HTMLElement>("[data-image-state]")?.dataset.imageState,
      cachedSize: row ? instance.itemSizeCache.get(row.key) : undefined,
      estimatedSize: row?.kind === "image" ? estimateRow(index) : 0,
      observedSize,
      elementSize: observedSize ?? 0,
    });
  }

  const virtualizer = useVirtualizer<HTMLElement, HTMLElement>(
    computed(() => ({
      count: params.rows.value.length,
      getScrollElement: () => params.scrollElement.value,
      getItemKey: (index: number) => params.rows.value[index]?.key ?? index,
      estimateSize: estimateRow,
      measureElement: measureReaderRow,
      scrollMargin: 42,
      overscan: 6,
    })),
  );
  virtualizer.value.shouldAdjustScrollPositionOnItemSizeChange = (item, _delta, instance) =>
    item.end <= (params.scrollElement.value?.scrollTop ?? instance.scrollOffset ?? 0);

  const layoutProbeState = {
    liveLog: false,
    seq: 0,
    currentSource: "observer",
    entries: [] as LayoutProbeEntry[],
  };

  function pushLayoutProbe(entry: Omit<LayoutProbeEntry, "seq" | "timeMs">) {
    const full: LayoutProbeEntry = {
      seq: ++layoutProbeState.seq,
      timeMs: Number(performance.now().toFixed(2)),
      ...entry,
    };
    layoutProbeState.entries.push(full);
    if (layoutProbeState.entries.length > 240) layoutProbeState.entries.shift();
    if (layoutProbeState.liveLog) console.info("[ReadUX:LayoutProbe]", full);
  }

  const rawVirtualizerResizeItem = virtualizer.value.resizeItem;
  virtualizer.value.resizeItem = (index: number, size: number) => {
    const row = params.rows.value[index];
    const prevSize = row ? virtualizer.value.itemSizeCache.get(row.key) : undefined;
    const scrollTopBefore = params.scrollElement.value?.scrollTop;
    rawVirtualizerResizeItem(index, size);
    const nextSize = row ? virtualizer.value.itemSizeCache.get(row.key) : size;
    const delta = prevSize !== undefined && nextSize !== undefined ? nextSize - prevSize : undefined;
    if (delta !== 0) {
      pushLayoutProbe({
        kind: "resize",
        rowKey: row?.key,
        index,
        source: layoutProbeState.currentSource,
        prevSize,
        nextSize,
        delta,
        scrollTopBefore,
        scrollTopAfter: params.scrollElement.value?.scrollTop,
        totalSizeAfter: virtualizer.value.getTotalSize(),
      });
    }
  };

  function withResizeSource(source: string, fn: () => void) {
    const prev = layoutProbeState.currentSource;
    layoutProbeState.currentSource = source;
    try {
      fn();
    } finally {
      layoutProbeState.currentSource = prev;
    }
  }

  const visibleRows = computed(() =>
    virtualizer.value
      .getVirtualItems()
      .map((item) => ({ item, row: params.rows.value[item.index] }))
      .filter((entry): entry is typeof entry & { row: ReaderRow } => Boolean(entry.row)),
  );

  const coreViewportRange = computed<[number, number]>(() =>
    computeCoreViewportRange({
      offsetRestored: offsetRestored.value,
      initialOffset: params.initialOffset,
      currentOffset: currentOffset.value,
      scrollTop: scrollViewportTop.value,
      clientHeight: scrollViewportHeight.value || params.scrollElement.value?.clientHeight || window.innerHeight,
      textLength: params.preparedTextLength.value,
      rows: params.rows.value,
      virtualItems: visibleRows.value.map(({ item }) => ({
        index: item.index,
        start: item.start,
        end: item.end,
      })),
    }),
  );

  const visibleRange = computed<[number, number]>(() => {
    if (!offsetRestored.value) {
      const anchor = Math.max(0, params.initialOffset || 0);
      return [anchor, anchor + 2304];
    }
    const ranges = visibleRows.value
      .map(({ row }) => (row.kind === "text" ? row.paragraph.charRange : null))
      .filter((range): range is [number, number] => Boolean(range));
    if (ranges.length === 0) {
      const anchor = Math.max(0, currentOffset.value || params.initialOffset || 0);
      return [Math.max(0, anchor - 768), anchor + 2304];
    }
    return [
      Math.max(0, Math.min(...ranges.map((range) => range[0])) - 768),
      Math.max(...ranges.map((range) => range[1])) + 768,
    ];
  });

  function setParagraphStageRef(rowKey: string, node: unknown) {
    if (node instanceof HTMLElement) {
      if (paragraphStageElements[rowKey] !== node) paragraphStageElements[rowKey] = node;
    } else if (rowKey in paragraphStageElements) {
      delete paragraphStageElements[rowKey];
    }
  }

  const pendingRowMeasurements = new Set<string>();
  let rowMeasurementScheduled = false;

  function flushRowMeasurements() {
    rowMeasurementScheduled = false;
    if (params.isDisposed()) {
      pendingRowMeasurements.clear();
      return;
    }
    const keys = [...pendingRowMeasurements];
    pendingRowMeasurements.clear();
    withResizeSource("syncRowMeasurement", () => {
      for (const rowKey of keys) {
        const element = rowElements.get(rowKey);
        if (element?.isConnected) {
          const index = Number(element.dataset.index);
          if (!Number.isFinite(index) || params.rows.value[index]?.key !== rowKey) continue;
          const diagramEl = element.querySelector<HTMLElement>("[data-syntax-diagram]");
          if (diagramEl) diagramHeights[rowKey] = Math.ceil(diagramEl.getBoundingClientRect().height + 26);
          else delete diagramHeights[rowKey];
          virtualizer.value.resizeItem(index, measureReaderRow(element, undefined, virtualizer.value));
          continue;
        }
        delete diagramHeights[rowKey];
        const offscreenIndex = params.rows.value.findIndex((row) => row.key === rowKey);
        if (offscreenIndex >= 0 && virtualizer.value.itemSizeCache.has(rowKey)) {
          virtualizer.value.resizeItem(offscreenIndex, estimateRow(offscreenIndex));
        }
      }
    });
  }

  function syncRowMeasurement(rowKey: string) {
    pendingRowMeasurements.add(rowKey);
    if (rowMeasurementScheduled) return;
    rowMeasurementScheduled = true;
    void nextTick().then(flushRowMeasurements);
  }

  function remeasureMountedRows(invalidateUnmounted: boolean, source: string) {
    void nextTick().then(() => {
      if (params.isDisposed()) return;
      withResizeSource(source, () => {
        if (invalidateUnmounted) {
          const mountedKeys = new Set<string>();
          for (const [key, element] of rowElements) {
            if (element.isConnected) mountedKeys.add(key);
          }
          const staleSet = new Set(
            [...virtualizer.value.itemSizeCache.keys()].filter(
              (key): key is string => typeof key === "string" && !mountedKeys.has(key),
            ),
          );
          if (staleSet.size > 0) {
            for (let i = 0; i < params.rows.value.length; i++) {
              const key = params.rows.value[i].key;
              if (staleSet.has(key)) virtualizer.value.resizeItem(i, estimateRow(i));
            }
          }
        }
        for (const [rowKey, element] of rowElements) {
          if (!element.isConnected) continue;
          const index = Number(element.dataset.index);
          if (!Number.isFinite(index) || params.rows.value[index]?.key !== rowKey) continue;
          const diagramEl = element.querySelector<HTMLElement>("[data-syntax-diagram]");
          if (diagramEl) diagramHeights[rowKey] = Math.ceil(diagramEl.getBoundingClientRect().height + 26);
          virtualizer.value.resizeItem(index, measureReaderRow(element, undefined, virtualizer.value));
        }
      });
      pushLayoutProbe({
        kind: "remeasure",
        source,
        totalSizeAfter: virtualizer.value.getTotalSize(),
        detail: { invalidateUnmounted },
      });
    });
  }

  function updateParagraphSyntaxMetrics(rowKey: string, metrics: ParagraphSyntaxMetrics) {
    const prev = paragraphSyntaxMetrics[rowKey];
    if (
      prev
      && prev.topPadding === metrics.topPadding
      && prev.bottomPadding === metrics.bottomPadding
      && prev.minLineHeightPx === metrics.minLineHeightPx
      && lineStrutsMatch(prev.lineStruts, metrics.lineStruts)
    ) {
      return;
    }
    paragraphSyntaxMetrics[rowKey] = metrics;
    pushLayoutProbe({
      kind: "metrics",
      rowKey,
      detail: {
        topPadding: metrics.topPadding,
        bottomPadding: metrics.bottomPadding,
        strutCount: metrics.lineStruts ? Object.keys(metrics.lineStruts).length : 0,
      },
    });
    syncRowMeasurement(rowKey);
  }

  function paragraphLineHeightStyle(rowKey: string): string | undefined {
    const needed = paragraphSyntaxMetrics[rowKey]?.minLineHeightPx ?? 0;
    if (!needed) return undefined;
    const basePx = params.appearance.value.fontSize * params.appearance.value.lineHeight;
    return needed > basePx ? `${needed}px` : undefined;
  }

  function capsuleStrutStyle(
    rowKey: string,
    capsule: TextCapsule,
  ): { height: string; verticalAlign: string } | undefined {
    const struts = paragraphSyntaxMetrics[rowKey]?.lineStruts;
    if (!struts) return undefined;
    const lastKey = capsule.parts[capsule.parts.length - 1]?.key;
    const spec = (lastKey ? struts[lastKey] : undefined)
      ?? capsule.parts.map((p) => struts[p.key]).find(Boolean);
    if (!spec) return undefined;
    return {
      height: `${spec.heightPx}px`,
      verticalAlign: `${spec.verticalAlignPx}px`,
    };
  }

  function measureRow(node: unknown, key: string) {
    if (node instanceof HTMLElement) {
      if (rowElements.get(key) === node) return;
      rowElements.set(key, node);
      virtualizer.value.measureElement(node);
    } else {
      const previous = rowElements.get(key);
      if (previous && !previous.isConnected) rowElements.delete(key);
    }
  }

  async function measureSettledImage(key: string) {
    await nextTick();
    const element = rowElements.get(key);
    if (!element?.isConnected) return;
    const index = Number(element.dataset.index);
    if (params.rows.value[index]?.key === key) {
      virtualizer.value.resizeItem(index, measureReaderRow(element, undefined, virtualizer.value));
    }
  }

  function handleWorkspaceTransitionEnd(event: TransitionEvent) {
    if (event.propertyName !== "grid-template-columns") return;
    const hasOverlayOrDiagram =
      hasActiveSyntaxDecoration(params.syntaxOptions.value)
      || Boolean(params.activeDiagram.value)
      || Boolean(params.hoveredSyntaxRanges.value?.length);
    if (hasOverlayOrDiagram) {
      params.syntaxLayoutVersion.value += 1;
    }
    if (window.innerWidth <= 960 || hasOverlayOrDiagram) {
      remeasureMountedRows(false, "workspaceTransitionEnd");
    }
  }

  function installLayoutProbe() {
    const probe = {
      startTrace: () => { layoutProbeState.liveLog = true; return "已开启排版诊断实时日志"; },
      stopTrace: () => { layoutProbeState.liveLog = false; return "已关闭排版诊断实时日志"; },
      clear: () => { layoutProbeState.entries.length = 0; layoutProbeState.seq = 0; },
      getLog: () => layoutProbeState.entries.map((item) => ({ ...item })),
      snapshot: () => {
        const mountedRows = [...rowElements.entries()]
          .filter(([, el]) => el.isConnected)
          .map(([rowKey, el]) => {
            const index = Number(el.dataset.index);
            const cachedSize = virtualizer.value.itemSizeCache.get(rowKey);
            const domHeight = Number(el.getBoundingClientRect().height.toFixed(2));
            const estimatedSize = Number.isFinite(index) ? estimateRow(index) : undefined;
            const metrics = paragraphSyntaxMetrics[rowKey];
            return {
              rowKey,
              index,
              cachedSize,
              domHeight,
              diff: cachedSize !== undefined ? Number((domHeight - cachedSize).toFixed(2)) : null,
              estimatedSize,
              topPadding: metrics?.topPadding ?? 0,
              bottomPadding: metrics?.bottomPadding ?? 0,
              strutCount: metrics?.lineStruts ? Object.keys(metrics.lineStruts).length : 0,
              hasDiagram: Boolean(el.querySelector("[data-syntax-diagram]")),
            };
          })
          .sort((a, b) => a.index - b.index);
        return {
          scrollTop: params.scrollElement.value?.scrollTop ?? 0,
          totalSize: virtualizer.value.getTotalSize(),
          cacheCount: virtualizer.value.itemSizeCache.size,
          activeDiagram: params.activeDiagram.value ? { ...params.activeDiagram.value } : null,
          syntaxFocusRange: params.syntaxFocusRange.value ? [...params.syntaxFocusRange.value] : null,
          syntaxOptions: { ...params.syntaxOptions.value },
          mountedRows,
        };
      },
      checkAlignment: () => {
        const snap = probe.snapshot();
        const mismatches = snap.mountedRows.filter((r) => r.diff === null || Math.abs(r.diff) > 1);
        return {
          ok: mismatches.length === 0,
          scrollTop: snap.scrollTop,
          totalSize: snap.totalSize,
          mismatchCount: mismatches.length,
          mismatches,
        };
      },
    };
    (window as unknown as Record<string, unknown>).__readuxLayoutProbe = probe;
  }

  return {
    rowElements,
    paragraphSyntaxMetrics,
    paragraphStageElements,
    diagramHeights,
    currentOffset,
    offsetRestored,
    scrollViewportTop,
    scrollViewportHeight,
    virtualizer,
    visibleRows,
    coreViewportRange,
    visibleRange,
    estimateRow,
    setParagraphStageRef,
    syncRowMeasurement,
    remeasureMountedRows,
    updateParagraphSyntaxMetrics,
    paragraphLineHeightStyle,
    capsuleStrutStyle,
    measureRow,
    measureSettledImage,
    handleWorkspaceTransitionEnd,
    pushLayoutProbe,
    withResizeSource,
    installLayoutProbe,
  };
}
