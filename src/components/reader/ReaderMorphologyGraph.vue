<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, shallowRef, useId, watch } from "vue";
import { interpolateNumber } from "d3-interpolate";
import { morphologyGraphLink, type GraphLink, type GraphNode, type MorphologyGraphLayout } from "../../reader/morphologyGraph";
import { useTouchBrush } from "../../composables/useTouchBrush";

const MIN_READABLE_SCALE = 0.94;

const props = defineProps<{
  layout: MorphologyGraphLayout;
  label: string;
  height?: number;
  flow?: boolean;
  fitAll?: boolean;
  clickableIds?: ReadonlySet<string>;
  linkedHoverKey?: string | null;
}>();
const emit = defineEmits<{
  toggle: [key: string];
  select: [id: string];
  selectGroup: [groupId: string];
  hoverRange: [range: [number, number] | null];
  hoverNodeKey: [key: string | null];
  step: [delta: -1 | 1];
  collapse: [];
  resize: [height: number, zoomOnly?: boolean];
  viewportState: [state: { overflowingX: boolean; offCenter: boolean }];
}>();

const touchBrush = useTouchBrush("[data-touch-brush]", (_element, id) => emit("select", id));
const current = shallowRef<MorphologyGraphLayout>(props.layout);
const viewport = shallowRef<HTMLDivElement | null>(null);
const viewportWidth = shallowRef(0);
const viewportHeight = shallowRef(0);
const uid = useId().replace(/:/g, "");
const markerId = `morphology-arrow-${uid}`;
const clipPrefix = `morphology-clip-${uid}`;

const overflow = shallowRef({ top: false, bottom: false, left: false, right: false });
const panning = shallowRef(false);
const hoveredRow = shallowRef<{ nodeId: string; rowId: string } | null>(null);
const scaleTransitioning = shallowRef(false);

function canonicalNodeKey(node: GraphNode) {
  return node.range ? `sentence:${node.range[0]}:${node.range[1]}` : node.id;
}

function isNodeClickable(node: GraphNode) {
  return Boolean(node.action || node.kind === "sentence" || props.clickableIds?.has(node.id));
}

function isNodeLinkedHover(node: GraphNode) {
  if (!props.linkedHoverKey) return false;
  return canonicalNodeKey(node) === props.linkedHoverKey || node.id === props.linkedHoverKey;
}

function selectedBoundsFor(layout: MorphologyGraphLayout) {
  const nodes = layout.nodes.filter((node) => node.matched);
  if (!nodes.length) return null;
  const groups = nodes.filter((node) => node.kind === "group");
  const ranges = (groups.length ? groups : nodes).flatMap((node) => {
    if (node.kind !== "group" || node.compact) return [{ top: node.y, bottom: node.y + node.height }];
    // 规则栏居中显示当前命中的条目，展开列表中的其他条目保留手动滚动。
    let top = node.y + 35;
    const rows = (node.list ?? []).flatMap((row) => {
      const range = { top, bottom: top + row.height };
      top += row.height;
      return row.matched ? [range] : [];
    });
    return rows.length ? rows : [{ top: node.y, bottom: node.y + 28 }];
  });
  return {
    left: Math.min(...nodes.map((node) => node.x)),
    right: Math.max(...nodes.map((node) => node.x + node.width)),
    top: Math.min(...ranges.map((range) => range.top)),
    bottom: Math.max(...ranges.map((range) => range.bottom)),
  };
}

function computeScale(layout: MorphologyGraphLayout, vpWidth: number, flow?: boolean, fitAll?: boolean) {
  if (vpWidth <= 16 || layout.width <= 0) return 1;
  if (fitAll) {
    return Math.min(1, (vpWidth - 8) / layout.width);
  }
  if (flow) {
    const ratio = (vpWidth - 8) / layout.width;
    // 仅在极轻微溢出（<= 6%）时微调收敛；否则维持 1:1 像素锐度并启用横向滚动。
    return ratio >= 1 ? 1 : ratio >= MIN_READABLE_SCALE ? ratio : 1;
  }
  const bounds = selectedBoundsFor(layout);
  if (!bounds) return 1;
  const span = Math.max(1, bounds.right - bounds.left);
  const ratio = (vpWidth - 8) / span;
  return ratio >= 1 ? 1 : ratio >= MIN_READABLE_SCALE ? ratio : 1;
}

const targetScale = computed(() => computeScale(props.layout, viewportWidth.value, props.flow, props.fitAll));
const currentScale = shallowRef(computeScale(props.layout, viewportWidth.value, props.flow, props.fitAll));

const nodeMap = computed(() => new Map(current.value.nodes.map((node) => [node.id, node])));
const orderedLinks = computed(() => [...current.value.links].sort((a, b) => Number(a.matched) - Number(b.matched)));
const clippedGroups = computed(() => current.value.nodes.filter((node) => node.kind === "group" && node.list?.length));

let frame = 0;
let scaleFrame = 0;
let scrollFrame = 0;
let positioned = false;
let observer: ResizeObserver | undefined;
let resizeRaf = 0;
let activeHoverRange: [number, number] | null = null;
let activeHoverKey: string | null = null;
let panState: { pointerId: number; startX: number; startY: number; scrollLeft: number; scrollTop: number; moved: boolean } | null = null;
let suppressPanClick = false;
let lastViewportState = { overflowingX: false, offCenter: false };

function clipId(nodeId: string) {
  const encoded = Array.from(nodeId)
    .map((ch) => (/[a-zA-Z0-9_-]/.test(ch) ? ch : `_${ch.codePointAt(0)!.toString(16)}_`))
    .join("");
  return `${clipPrefix}-${encoded}`;
}

function desiredScrollTarget(scaleValue = targetScale.value) {
  const element = viewport.value;
  const bounds = selectedBoundsFor(props.layout);
  if (!element || !bounds || !element.clientWidth) return null;
  const targetWidth = Math.max(element.clientWidth, props.layout.width * scaleValue);
  const targetHeight = Math.max(element.clientHeight, props.layout.height * scaleValue);
  const maxLeft = Math.max(0, targetWidth - element.clientWidth);
  const maxTop = props.flow ? 0 : Math.max(0, targetHeight - element.clientHeight);
  return {
    left: Math.max(0, Math.min((bounds.left + bounds.right) / 2 * scaleValue - element.clientWidth / 2, maxLeft)),
    top: props.flow ? 0 : Math.max(0, Math.min((bounds.top + bounds.bottom) / 2 * scaleValue - element.clientHeight / 2, maxTop)),
    maxLeft,
  };
}

function updateOverflow() {
  const element = viewport.value;
  if (!element) return;
  const next = {
    top: !props.flow && element.scrollTop > 2,
    bottom: !props.flow && element.scrollTop + element.clientHeight < element.scrollHeight - 2,
    left: element.scrollLeft > 2,
    right: element.scrollLeft + element.clientWidth < element.scrollWidth - 2,
  };
  if (
    next.top !== overflow.value.top
    || next.bottom !== overflow.value.bottom
    || next.left !== overflow.value.left
    || next.right !== overflow.value.right
  ) {
    overflow.value = next;
  }
  const naturalReadableWidth = props.layout.width * computeScale(props.layout, viewportWidth.value, props.flow, false);
  const overflowingX = viewportWidth.value > 16 && naturalReadableWidth > viewportWidth.value + 2;
  const target = desiredScrollTarget();
  const offCenter = Boolean(
    target
    && target.maxLeft > 4
    && (Math.abs(element.scrollLeft - target.left) > 24 || (!props.flow && Math.abs(element.scrollTop - target.top) > 24)),
  );
  if (overflowingX !== lastViewportState.overflowingX || offCenter !== lastViewportState.offCenter) {
    lastViewportState = { overflowingX, offCenter };
    emit("viewportState", lastViewportState);
  }
}

function centerSelection(forceAnimate = false) {
  const element = viewport.value;
  const target = desiredScrollTarget();
  if (!element || !target) return;
  if ((!positioned && !forceAnimate) || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    element.scrollLeft = target.left;
    if (!props.flow) element.scrollTop = target.top;
    positioned = true;
    updateOverflow();
    return;
  }
  if (Math.abs(element.scrollLeft - target.left) + (props.flow ? 0 : Math.abs(element.scrollTop - target.top)) < 1) {
    updateOverflow();
    return;
  }
  cancelAnimationFrame(scrollFrame);
  const from = { left: element.scrollLeft, top: element.scrollTop };
  const start = performance.now();
  const animate = (time: number) => {
    const progress = Math.min(1, (time - start) / 240);
    const eased = 1 - Math.pow(1 - progress, 3);
    element.scrollLeft = from.left + (target.left - from.left) * eased;
    if (!props.flow) element.scrollTop = from.top + (target.top - from.top) * eased;
    updateOverflow();
    scrollFrame = progress < 1 ? requestAnimationFrame(animate) : 0;
  };
  scrollFrame = requestAnimationFrame(animate);
}

defineExpose({ recenter: () => centerSelection(true) });

onMounted(() => {
  const element = viewport.value;
  if (!element) return;
  viewportWidth.value = element.clientWidth;
  viewportHeight.value = element.clientHeight;
  currentScale.value = targetScale.value;
  observer = new ResizeObserver(() => {
    if (resizeRaf) return;
    resizeRaf = requestAnimationFrame(() => {
      resizeRaf = 0;
      const el = viewport.value;
      if (!el) return;
      const nextW = el.clientWidth;
      const nextH = el.clientHeight;
      if (Math.abs(nextW - viewportWidth.value) >= 0.5) viewportWidth.value = nextW;
      if (Math.abs(nextH - viewportHeight.value) >= 0.5) viewportHeight.value = nextH;
      updateOverflow();
    });
  });
  observer.observe(element);
  void nextTick(() => {
    centerSelection();
    emit("resize", props.layout.height * targetScale.value);
    updateOverflow();
  });
});

watch(() => props.fitAll, () => {
  emit("resize", props.layout.height * targetScale.value, true);
  if (frame) return;
  cancelAnimationFrame(scaleFrame);
  const fromScale = currentScale.value;
  const toScale = targetScale.value;
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches || Math.abs(toScale - fromScale) < 0.002) {
    scaleTransitioning.value = false;
    currentScale.value = toScale;
    void nextTick(() => {
      centerSelection();
      updateOverflow();
    });
    return;
  }
  scaleTransitioning.value = true;
  const tween = interpolateNumber(fromScale, toScale);
  const start = performance.now();
  void nextTick(() => centerSelection(true));
  const animate = (time: number) => {
    const progress = Math.min(1, (time - start) / 240);
    const eased = 1 - Math.pow(1 - progress, 3);
    currentScale.value = tween(eased);
    if (progress < 1) {
      scaleFrame = requestAnimationFrame(animate);
    } else {
      scaleFrame = 0;
      scaleTransitioning.value = false;
      void nextTick(updateOverflow);
    }
  };
  scaleFrame = requestAnimationFrame(animate);
});

watch([() => props.layout.width, () => props.layout.height, viewportWidth, () => props.flow], () => {
  if (!frame && !scaleFrame) currentScale.value = targetScale.value;
  emit("resize", props.layout.height * targetScale.value, false);
});

watch([viewportWidth, viewportHeight, () => props.flow], async () => {
  await nextTick();
  centerSelection();
  updateOverflow();
}, { flush: "post" });

function textY(node: GraphNode, index: number) {
  const contentHeight = node.lines.reduce((sum, line) => sum + (line.kind === "secondary" ? 15 : 18), 0);
  const height = node.kind === "group" && !node.compact ? 28 : node.height;
  return (height - contentHeight) / 2 + 13 + node.lines.slice(0, index).reduce((sum, line) => sum + (line.kind === "secondary" ? 15 : 18), 0);
}

function groupTitleX(node: GraphNode) {
  if (node.kind !== "group" || !node.toggleWidth) return node.width / 2;
  const titleLen = Array.from(node.lines[0]?.text ?? "").reduce((w, ch) => w + (ch.codePointAt(0)! > 0x2ff ? 12 : 7), 0);
  if (node.width / 2 - titleLen / 2 >= node.toggleWidth + 4) return node.width / 2;
  return (node.toggleWidth + node.width) / 2;
}

function toggleLabel(action: NonNullable<GraphNode["action"]>) {
  return `${action.matchedCount}/${action.count}`;
}

function listGuides(node: GraphNode) {
  let y = 35;
  const branches = (node.list ?? []).map((row) => {
    const line = `M12,${y + 12}H23`;
    y += row.height;
    return line;
  });
  const last = node.list?.[node.list.length - 1];
  const bottom = last ? y - last.height + 12 : 28;
  return `M12,28V${bottom} ${branches.join(" ")}`;
}

function rowGuide(node: GraphNode, targetRowId?: string) {
  let y = 35;
  for (const row of node.list ?? []) {
    if (targetRowId ? row.id === targetRowId : row.matched) return `M12,28V${y + 12}H22`;
    y += row.height;
  }
  return "";
}

function clearHover() {
  if (activeHoverRange) {
    activeHoverRange = null;
    emit("hoverRange", null);
  }
  if (activeHoverKey) {
    activeHoverKey = null;
    emit("hoverNodeKey", null);
  }
}

function onNodeEnter(node: GraphNode) {
  const key = canonicalNodeKey(node);
  if (node.kind === "sentence" || props.clickableIds?.has(node.id) || node.kind === "target") {
    activeHoverKey = key;
    emit("hoverNodeKey", key);
  }
  if (node.range) {
    activeHoverRange = node.range;
    emit("hoverRange", node.range);
  }
}

function onNodeLeave(node: GraphNode) {
  const key = canonicalNodeKey(node);
  if (activeHoverKey === key) {
    activeHoverKey = null;
    emit("hoverNodeKey", null);
  }
  if (node.range && activeHoverRange && activeHoverRange[0] === node.range[0] && activeHoverRange[1] === node.range[1]) {
    activeHoverRange = null;
    emit("hoverRange", null);
  }
}

function onWheel(event: WheelEvent) {
  const element = viewport.value;
  if (!element) return;
  if (props.flow) {
    if ((event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) && element.scrollWidth > element.clientWidth + 1) {
      if (event.shiftKey && event.deltaY !== 0 && event.deltaX === 0) {
        element.scrollLeft += event.deltaY;
        event.preventDefault();
        updateOverflow();
      }
    }
    return;
  }
  const canScrollX = element.scrollWidth > element.clientWidth + 1;
  const canScrollY = element.scrollHeight > element.clientHeight + 1;
  if (canScrollX && !canScrollY && event.deltaY !== 0 && event.deltaX === 0) {
    element.scrollLeft += event.deltaY;
    event.preventDefault();
    updateOverflow();
  }
}

function onPointerDown(event: PointerEvent) {
  touchBrush.start(event);
  if (event.pointerType !== "mouse" || event.button !== 0) return;
  const element = viewport.value;
  if (!element) return;
  if (element.scrollWidth <= element.clientWidth + 1 && (props.flow || element.scrollHeight <= element.clientHeight + 1)) return;
  panState = {
    pointerId: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
    scrollLeft: element.scrollLeft,
    scrollTop: element.scrollTop,
    moved: false,
  };
  window.addEventListener("pointermove", onPanMove);
  window.addEventListener("pointerup", onPanEnd);
  window.addEventListener("pointercancel", onPanEnd);
}

function onPanMove(event: PointerEvent) {
  if (!panState || event.pointerId !== panState.pointerId) return;
  const element = viewport.value;
  if (!element) return;
  const dx = event.clientX - panState.startX;
  const dy = event.clientY - panState.startY;
  if (!panState.moved && Math.hypot(dx, dy) > 4) {
    panState.moved = true;
    panning.value = true;
  }
  if (!panState.moved) return;
  element.scrollLeft = panState.scrollLeft - dx;
  if (!props.flow) element.scrollTop = panState.scrollTop - dy;
  updateOverflow();
}

function onPanEnd(event: PointerEvent) {
  if (!panState || event.pointerId !== panState.pointerId) return;
  if (panState.moved) suppressPanClick = true;
  panState = null;
  panning.value = false;
  window.removeEventListener("pointermove", onPanMove);
  window.removeEventListener("pointerup", onPanEnd);
  window.removeEventListener("pointercancel", onPanEnd);
}

function onSvgClickCapture(event: MouseEvent) {
  if (suppressPanClick) {
    suppressPanClick = false;
    event.stopImmediatePropagation();
    event.preventDefault();
    return;
  }
  if (touchBrush.consumeClick()) {
    event.stopImmediatePropagation();
  }
}

function activateNode(node: GraphNode, event?: Event) {
  if (node.action) {
    emit("toggle", node.action.key);
    return;
  }
  if (node.kind === "sentence" || props.clickableIds?.has(node.id)) {
    emit("select", node.id);
    if (event instanceof KeyboardEvent) {
      void nextTick(() => {
        const nextEl = viewport.value?.querySelector<HTMLElement>(`[data-node-id="${CSS.escape(node.id)}"] [role="button"]`);
        nextEl?.focus({ preventScroll: true });
      });
    }
  }
}

function onViewportKeydown(event: KeyboardEvent) {
  if (event.key === "ArrowLeft") {
    event.preventDefault();
    emit("step", -1);
  } else if (event.key === "ArrowRight") {
    event.preventDefault();
    emit("step", 1);
  } else if (event.key === "Escape") {
    emit("collapse");
  }
}

watch(() => props.layout, (next) => {
  cancelAnimationFrame(frame);
  cancelAnimationFrame(scaleFrame);
  scaleFrame = 0;
  scaleTransitioning.value = false;
  clearHover();
  hoveredRow.value = null;
  const before = current.value;
  const fromScale = currentScale.value;
  const toScale = targetScale.value;
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches || (!before.nodes.length && !next.nodes.length)) {
    current.value = next;
    currentScale.value = toScale;
    void nextTick(() => {
      centerSelection();
      updateOverflow();
    });
    return;
  }
  const previous = new Map(before.nodes.map((node) => [node.id, node]));
  const nextMap = new Map(next.nodes.map((node) => [node.id, node]));
  const tweens = next.nodes.map((node) => {
    const matched = previous.get(node.id);
    const from = matched ?? (node.mergeId ? previous.get(node.mergeId) : undefined) ?? node;
    // 收起分类卡片时保留原有条目直至动画结束，由 clipPath 同步裁切隐藏。
    const collapsing = matched && node.kind === "group" && (matched.list?.length ?? 0) > (node.list?.length ?? 0);
    const tweenNode = collapsing ? { ...node, list: matched.list } : node;
    return {
      node: tweenNode,
      x: interpolateNumber(from.x, node.x),
      y: interpolateNumber(from.y, node.y),
      width: interpolateNumber(from.width, node.width),
      height: interpolateNumber(from.height, node.height),
      opacity: interpolateNumber(matched ? matched.opacity : 0, 1),
    };
  });
  const exiting = before.nodes.filter((node) => !nextMap.has(node.id)).map((node) => {
    // 缩约与展开切换时，拆分的连接器从合体句中节点位置淡出或归并回合体位置。
    const to = (node.mergeId ? nextMap.get(node.mergeId) : undefined) ?? node;
    return {
      node,
      x: interpolateNumber(node.x, to.x),
      y: interpolateNumber(node.y, to.y),
      width: interpolateNumber(node.width, to.width),
      height: interpolateNumber(node.height, to.height),
      opacity: interpolateNumber(node.opacity, 0),
    };
  });
  const activeNodeIds = new Set([
    ...tweens.map((tween) => tween.node.id),
    ...exiting.map((tween) => tween.node.id),
  ]);
  const beforeLinks = new Map(before.links.map((link) => [link.id, link]));
  const nextLinks = new Map(next.links.map((link) => [link.id, link]));
  const linkTweens = next.links.map((link) => {
    const prev = beforeLinks.get(link.id);
    return {
      link,
      opacity: interpolateNumber(prev ? (prev.opacity ?? 1) : 0, link.opacity ?? 1),
    };
  });
  const exitingLinks = before.links
    .filter((link) => !nextLinks.has(link.id) && activeNodeIds.has(link.source) && activeNodeIds.has(link.target))
    .map((link) => ({
      link,
      opacity: interpolateNumber(link.opacity ?? 1, 0),
    }));

  const width = interpolateNumber(before.width, next.width);
  const height = interpolateNumber(before.height, next.height);
  const scaleTween = interpolateNumber(fromScale, toScale);
  const start = performance.now();

  void nextTick(centerSelection);

  const animate = (time: number) => {
    const progress = Math.min(1, (time - start) / 280);
    const eased = 1 - Math.pow(1 - progress, 3);
    if (progress === 1) {
      current.value = next;
      currentScale.value = toScale;
      frame = 0;
      void nextTick(updateOverflow);
      return;
    }
    currentScale.value = scaleTween(eased);
    current.value = {
      width: width(eased),
      height: height(eased),
      rowGroups: next.rowGroups,
      links: [
        ...exitingLinks.map((item) => ({ ...item.link, opacity: item.opacity(eased) }) satisfies GraphLink),
        ...linkTweens.map((item) => ({ ...item.link, opacity: item.opacity(eased) }) satisfies GraphLink),
      ],
      nodes: [
        ...exiting.map((tween) => ({
          ...tween.node,
          x: tween.x(eased),
          y: tween.y(eased),
          width: tween.width(eased),
          height: tween.height(eased),
          opacity: tween.opacity(eased),
        })),
        ...tweens.map((tween) => ({
          ...tween.node,
          x: tween.x(eased),
          y: tween.y(eased),
          width: tween.width(eased),
          height: tween.height(eased),
          opacity: tween.opacity(eased),
        })),
      ],
    };
    frame = requestAnimationFrame(animate);
  };
  frame = requestAnimationFrame(animate);
});

onBeforeUnmount(() => {
  cancelAnimationFrame(frame);
  cancelAnimationFrame(scaleFrame);
  cancelAnimationFrame(scrollFrame);
  cancelAnimationFrame(resizeRaf);
  clearHover();
  observer?.disconnect();
  window.removeEventListener("pointermove", onPanMove);
  window.removeEventListener("pointerup", onPanEnd);
  window.removeEventListener("pointercancel", onPanEnd);
});
</script>

<template>
  <div
    class="morphology-graph-shell"
    :class="{
      'is-overflow-top': overflow.top,
      'is-overflow-bottom': overflow.bottom,
      'is-overflow-left': overflow.left,
      'is-overflow-right': overflow.right,
    }"
  >
    <div
      ref="viewport"
      class="morphology-graph"
      :class="{
        'morphology-graph--flow': flow,
        'morphology-graph--overflow-x': overflow.left || overflow.right,
        'is-panning': panning,
      }"
      :style="height === undefined ? undefined : flow ? { minHeight: `${scaleTransitioning ? current.height * currentScale : height}px` } : { height: `${height}px` }"
      tabindex="0"
      :aria-label="flow ? label : `${label}，可滚动`"
      @scroll.passive="updateOverflow"
      @wheel="onWheel"
      @keydown="onViewportKeydown"
    >
      <svg
        :width="current.width * currentScale"
        :height="current.height * currentScale"
        :viewBox="`0 0 ${Math.max(1, current.width)} ${Math.max(1, current.height)}`"
        role="group"
        :aria-label="label"
        @pointerdown="onPointerDown"
        @click.capture="onSvgClickCapture"
      >
        <defs>
          <marker :id="markerId" viewBox="0 0 7 7" refX="6" refY="3.5" markerWidth="7" markerHeight="7" markerUnits="userSpaceOnUse" orient="auto-start-reverse">
            <path d="M1,1 L6,3.5 L1,6" fill="none" stroke="context-stroke" stroke-width="1.1" />
          </marker>
          <clipPath v-for="node in clippedGroups" :key="node.id" :id="clipId(node.id)">
            <rect x="0" y="28" :width="node.width" :height="Math.max(0, node.height - 28)" />
          </clipPath>
        </defs>
        <g v-if="current.rowGroups?.length" class="morphology-graph__row-groups">
          <g
            v-for="group in current.rowGroups"
            :key="group.id"
            class="morphology-graph__row-group"
            :class="{ 'is-matched': group.matched }"
            @pointerenter="group.range && emit('hoverRange', group.range)"
            @pointerleave="emit('hoverRange', null)"
            @click.stop="emit('selectGroup', group.id)"
          >
            <title>{{ group.label }} · {{ group.surface }}</title>
            <rect
              class="morphology-graph__row-group-bg"
              :x="group.x"
              :y="group.y"
              :width="group.width"
              :height="group.height"
              rx="8"
            />
          </g>
        </g>
        <g class="morphology-graph__edges" aria-hidden="true">
          <g
            v-for="link in orderedLinks"
            :key="link.id"
            :class="{
              'is-matched': link.matched,
              'is-fold': link.vertical,
            }"
            :opacity="link.opacity ?? 1"
          >
            <path class="morphology-graph__edge-base" :d="morphologyGraphLink(link, nodeMap)" :marker-end="link.arrow === false ? undefined : `url(#${markerId})`" />
            <text
              v-if="link.label && nodeMap.get(link.source) && nodeMap.get(link.target)"
              :x="(nodeMap.get(link.source)!.x + nodeMap.get(link.source)!.width / 2 + nodeMap.get(link.target)!.x + nodeMap.get(link.target)!.width / 2) / 2 + 9"
              :y="(nodeMap.get(link.source)!.y + nodeMap.get(link.source)!.height + nodeMap.get(link.target)!.y) / 2 + 3"
            >{{ link.label }}</text>
          </g>
        </g>
        <g
          v-for="node in current.nodes"
          :key="node.id"
          class="morphology-graph__node"
          :class="[
            `is-${node.kind}`,
            {
              'is-matched': node.matched,
              'is-compact': node.compact,
              'is-insertion': node.inserted,
              'is-action': node.action,
              'is-clickable': isNodeClickable(node),
              'is-linked-hover': isNodeLinkedHover(node),
            },
          ]"
          :transform="`translate(${node.x},${node.y})`"
          :opacity="node.opacity"
          :data-node-id="node.id"
          :data-matched="node.matched ? '' : undefined"
          :data-path-id="node.compactPathId"
          :data-current-path="node.compact && node.matched ? '' : undefined"
          :data-touch-brush="node.kind === 'sentence' ? node.id : undefined"
          role="group"
          :aria-label="node.lines.map(line => line.text).join('，')"
          @pointerenter="onNodeEnter(node)"
          @pointerleave="onNodeLeave(node)"
        >
          <title>{{ node.lines.map(line => line.text).join(' · ') }}</title>
          <rect
            class="morphology-graph__header"
            :width="node.width"
            :height="node.kind === 'group' && !node.compact ? 28 : node.height"
            rx="6"
            :role="isNodeClickable(node) ? 'button' : undefined"
            :tabindex="isNodeClickable(node) ? 0 : undefined"
            :aria-label="node.action ? `${node.action.expanded ? '收起' : '展开'}${node.lines[0].text}的其他接续路径` : isNodeClickable(node) ? node.lines[0].text : undefined"
            :aria-expanded="node.action ? node.action.expanded : undefined"
            @click="activateNode(node, $event)"
            @keydown.enter.prevent="activateNode(node, $event)"
            @keydown.space.prevent="activateNode(node, $event)"
          />
          <template v-if="node.kind === 'sentence' && node.stackedLabel">
            <text :x="node.width / 2" y="14" text-anchor="middle" class="line-label" lang="zh-CN">{{ node.stackedLabel }}</text>
            <text :x="node.width / 2" y="31" text-anchor="middle" class="line-main" lang="ja">
              <template v-if="node.lines[0]?.runs">
                <tspan v-for="(run, runIndex) in node.lines[0].runs.filter((r) => r.role !== 'label')" :key="runIndex" :lang="run.lang" :class="`run-${run.role}`">{{ run.text }}</tspan>
              </template>
              <template v-else>{{ node.lines[0]?.text }}</template>
            </text>
            <text :x="node.width / 2" y="47" text-anchor="middle" class="line-secondary" lang="zh-CN">{{ node.lines[1]?.text }}</text>
          </template>
          <template v-else>
            <text
              v-for="(line, index) in node.lines"
              :key="index"
              :x="groupTitleX(node)"
              :y="textY(node, index)"
              text-anchor="middle"
              :class="`line-${line.kind}`"
              :lang="line.kind === 'actual' ? 'ja' : 'zh-CN'"
            >
              <template v-if="line.runs"><tspan v-for="(run, runIndex) in line.runs" :key="runIndex" :lang="run.lang" :class="`run-${run.role}`">{{ run.text }}</tspan></template>
              <template v-else>{{ line.text }}</template>
            </text>
          </template>
          <g v-if="node.action" transform="translate(8, 7)" class="morphology-graph__toggle" aria-hidden="true">
            <path :d="node.action.expanded ? 'M0,5L4,9L8,5' : 'M2,3L6,7L2,11'" />
            <text x="12" y="11">{{ toggleLabel(node.action) }}</text>
          </g>
          <g v-if="node.list?.length" :clip-path="`url(#${clipId(node.id)})`">
            <path class="morphology-graph__list-stem" :d="listGuides(node)" aria-hidden="true" />
            <path v-if="rowGuide(node)" class="morphology-graph__current-stem" :d="rowGuide(node)" :marker-end="`url(#${markerId})`" aria-hidden="true" />
            <path
              v-if="hoveredRow?.nodeId === node.id && rowGuide(node, hoveredRow.rowId)"
              class="morphology-graph__hover-stem"
              :d="rowGuide(node, hoveredRow.rowId)"
              :marker-end="`url(#${markerId})`"
              aria-hidden="true"
            />
            <foreignObject x="24" y="35" :width="Math.max(0, node.width - 36)" :height="Math.max(0, node.height - 35)" @click.stop>
              <div class="morphology-rule-list" role="list" :aria-label="`${node.lines[0].text}的细分类`">
                <div
                  v-for="row in node.list"
                  :key="row.id"
                  class="morphology-rule-list__row"
                  :class="{ 'is-current': row.matched, 'is-hovered': hoveredRow?.nodeId === node.id && hoveredRow?.rowId === row.id }"
                  role="listitem"
                  :data-path-id="row.id"
                  :data-current-path="row.matched ? '' : undefined"
                  @pointerenter="hoveredRow = { nodeId: node.id, rowId: row.id }"
                  @pointerleave="hoveredRow?.nodeId === node.id && hoveredRow?.rowId === row.id && (hoveredRow = null)"
                >
                  <div class="morphology-rule-list__heading"><span>{{ row.label }}</span><b v-if="row.actual">{{ row.actual }}</b></div>
                  <div v-if="row.condition" class="morphology-rule-list__condition">{{ row.condition }}</div>
                  <div v-if="row.examples?.length" class="morphology-rule-list__examples" lang="ja">例：{{ row.examples.join(" / ") }}</div>
                </div>
              </div>
            </foreignObject>
          </g>
        </g>
      </svg>
    </div>
    <span class="morphology-graph__fade morphology-graph__fade--top" aria-hidden="true" />
    <span class="morphology-graph__fade morphology-graph__fade--bottom" aria-hidden="true" />
    <span class="morphology-graph__fade morphology-graph__fade--left" aria-hidden="true" />
    <span class="morphology-graph__fade morphology-graph__fade--right" aria-hidden="true" />
  </div>
</template>

<style scoped>
.morphology-graph-shell { position: relative; min-width: 0; min-height: 0; }
.morphology-graph { min-width: 0; min-height: 0; max-width: 100%; overflow: auto; overscroll-behavior: contain; scrollbar-width: thin; scrollbar-color: color-mix(in srgb, var(--text-muted) 40%, transparent) transparent; user-select: none; -webkit-user-select: none; outline: none; }
.morphology-graph.is-panning { cursor: grabbing; }
.morphology-graph.is-panning * { cursor: grabbing !important; }
.morphology-graph__node rect { touch-action: pan-x pan-y; }
.morphology-graph::-webkit-scrollbar { width: 0; height: 5px; }
.morphology-graph::-webkit-scrollbar-track { background: transparent; }
.morphology-graph::-webkit-scrollbar-thumb { border-radius: 999px; background: color-mix(in srgb, var(--text-muted) 36%, transparent); }
.morphology-graph::-webkit-scrollbar-thumb:hover { background: color-mix(in srgb, var(--text-muted) 58%, transparent); }
.morphology-graph--flow { overflow-x: auto; overflow-y: hidden; }
.morphology-graph--overflow-x { padding-bottom: 4px; }
svg { display: block; margin: 0 auto; overflow: visible; font: 12px/1.4 var(--font-ui); }
.morphology-graph__fade { position: absolute; pointer-events: none; opacity: 0; transition: opacity 150ms ease; }
.morphology-graph__fade--top, .morphology-graph__fade--bottom { left: 0; right: 0; height: 14px; }
.morphology-graph__fade--top { top: 0; background: linear-gradient(to bottom, var(--bg-primary, #fff), transparent); }
.morphology-graph__fade--bottom { bottom: 0; background: linear-gradient(to top, var(--bg-primary, #fff), transparent); }
.morphology-graph__fade--left, .morphology-graph__fade--right { top: 0; bottom: 6px; width: 16px; }
.morphology-graph__fade--left { left: 0; background: linear-gradient(to right, var(--bg-primary, #fff), transparent); }
.morphology-graph__fade--right { right: 0; background: linear-gradient(to left, var(--bg-primary, #fff), transparent); }
.is-overflow-top > .morphology-graph__fade--top,
.is-overflow-bottom > .morphology-graph__fade--bottom,
.is-overflow-left > .morphology-graph__fade--left,
.is-overflow-right > .morphology-graph__fade--right { opacity: 0.92; }
.morphology-graph__row-group { cursor: pointer; }
.morphology-graph__row-group-bg { fill: color-mix(in srgb, var(--accent-color) 5%, transparent); stroke: color-mix(in srgb, var(--accent-color) 32%, var(--border-color)); stroke-width: 1; stroke-dasharray: 3 2; transition: fill 150ms ease, stroke 150ms ease; }
.morphology-graph__row-group.is-matched .morphology-graph__row-group-bg,
.morphology-graph__row-group:hover .morphology-graph__row-group-bg { fill: color-mix(in srgb, var(--accent-color) 10%, transparent); stroke: var(--accent-color); }
.morphology-graph__edge-base { fill: none; stroke: color-mix(in srgb, var(--text-muted) 45%, var(--border-color)); stroke-width: 1.1; transition: stroke 180ms ease, stroke-width 180ms ease; }
.morphology-graph__edges .is-matched .morphology-graph__edge-base { stroke: var(--accent-color); stroke-width: 1.6; }
.morphology-graph__edges .is-fold:not(.is-matched) .morphology-graph__edge-base { stroke: color-mix(in srgb, var(--accent-color) 65%, var(--border-color)); stroke-width: 1.6; }
.morphology-graph__edges text { fill: var(--text-muted); font-size: 10px; paint-order: stroke; stroke: var(--bg-primary, #fff); stroke-width: 4px; stroke-linejoin: round; transition: fill 180ms ease; }
.morphology-graph__edges .is-matched text { fill: var(--accent-color); }
.morphology-graph__header { fill: var(--bg-primary, #fff); stroke: var(--border-color); stroke-width: 1; transition: fill 180ms ease, stroke 180ms ease, stroke-width 150ms ease; }
.morphology-graph__node.is-insertion .morphology-graph__header { stroke-dasharray: 4 3; fill: color-mix(in srgb, var(--bg-primary, #fff) 94%, var(--accent-color)); }
.morphology-graph__node.is-matched > .morphology-graph__header { fill: color-mix(in srgb, var(--bg-primary, #fff) 92%, var(--accent-color)); stroke: var(--accent-color); stroke-width: 1.5; }
.morphology-graph__node.is-linked-hover > .morphology-graph__header { stroke: var(--accent-color); stroke-width: 2; fill: color-mix(in srgb, var(--bg-primary, #fff) 86%, var(--accent-color)); }
.morphology-graph__node text { pointer-events: none; fill: var(--text-primary); }
.morphology-graph__node .line-label { fill: var(--text-secondary); font: 500 10.5px var(--font-ui); }
.morphology-graph__node .line-main { font-weight: 500; font-size: 12px; }
.morphology-graph__node.is-group.is-compact .line-secondary { fill: var(--text-secondary); font: 500 11px var(--font-ui); }
.morphology-graph__node.is-group.is-compact .line-main { font: 500 12px var(--font-ui); }
.morphology-graph__node.is-group.is-compact.is-matched .line-main { fill: var(--accent-color); font-weight: 600; }
.morphology-graph__node.is-sentence .line-main, .morphology-graph__node.is-connector .line-main, .morphology-graph__node.is-target .line-main, .morphology-graph__node.is-predecessor .line-main { font: 600 15px var(--font-ja); }
.morphology-graph__node .line-secondary { fill: var(--text-secondary); font-size: 11px; }
.morphology-graph__node .line-actual { fill: var(--accent-color); font: 500 12px var(--font-ja); }
.morphology-graph__node .run-label { fill: var(--text-secondary); font: 12px var(--font-ui); }
.morphology-graph__node .run-form { font: 600 15px var(--font-ja); }
.morphology-graph__node .run-arrow { fill: var(--text-muted); font: 13px var(--font-ui); }
.morphology-graph__node.is-target .morphology-graph__header, .morphology-graph__node.is-connector.is-matched .morphology-graph__header { stroke: var(--accent-color); }
.morphology-graph__node.is-clickable > .morphology-graph__header { cursor: pointer; outline: none; }
.morphology-graph__node.is-clickable > .morphology-graph__header:hover,
.morphology-graph__node.is-clickable > .morphology-graph__header:focus-visible { stroke: var(--accent-color); stroke-width: 2; }
.morphology-graph__node rect:focus:not(:focus-visible) { outline: none; }
.morphology-graph__node rect:focus-visible { outline: none; stroke: var(--accent-color); stroke-width: 2; }
.morphology-graph__toggle text { fill: var(--text-muted); font: 11px var(--font-ui); }
.morphology-graph__toggle { pointer-events: none; }
.morphology-graph__toggle path, .morphology-graph__list-stem { fill: none; stroke: var(--text-muted); stroke-width: 1; }
.morphology-graph__current-stem { fill: none; stroke: var(--accent-color); stroke-width: 1.6; }
.morphology-graph__hover-stem { fill: none; stroke: var(--accent-hover, var(--accent-color)); stroke-width: 1.8; }
.morphology-rule-list { box-sizing: border-box; font: 12px/18px var(--font-ui); color: var(--text-primary); }
.morphology-rule-list__row { padding: 3px 0; }
.morphology-rule-list__heading { display: flex; align-items: baseline; gap: 4px; white-space: nowrap; transition: color 180ms ease; }
.morphology-rule-list__heading span { min-width: 0; }
.morphology-rule-list__condition { color: var(--text-secondary); font-size: 11px; line-height: 15px; overflow-wrap: anywhere; }
.morphology-rule-list__examples { margin-top: 2px; color: var(--text-muted); font: 400 11px/15px var(--font-ja); overflow-wrap: anywhere; }
.morphology-rule-list__heading b { margin-left: auto; color: var(--accent-color); font: 500 12px/18px var(--font-ui); white-space: nowrap; }
.morphology-rule-list__row.is-current .morphology-rule-list__heading,
.morphology-rule-list__row.is-hovered .morphology-rule-list__heading { color: var(--accent-color); }
:global(body.eink-mode) .morphology-graph__node.is-matched > .morphology-graph__header { fill: #ffffff; stroke: #000000; stroke-width: 2; }
:global(body.eink-mode) .morphology-graph__node.is-insertion .morphology-graph__header { fill: #ffffff; }
:global(body.eink-mode) .morphology-graph__fade { display: none; }
@media (prefers-reduced-motion: reduce) {
  .morphology-graph__edges .morphology-graph__edge-base, .morphology-graph__edges text, .morphology-graph__header, .morphology-rule-list__heading, .morphology-graph__fade { transition: none; }
}
</style>
