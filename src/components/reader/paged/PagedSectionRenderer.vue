<script setup lang="ts">
import { computed, onBeforeUnmount, provide, ref, watchEffect } from "vue";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { BookWritingMode, RichBlockNode, RichSectionNode } from "../../../reader/ast/types";
import type { CapsuleActiveRange } from "../../../reader/capsuleRuns";
import type { LibraryResource } from "../../../reader/library";
import { resourceKey, resourceMap } from "../../../reader/library";
import {
  collectSectionUnitLookupsForWindows,
  mergeActivatedRanges,
  rangesOverlapSpan,
  type PagedCapsulePart,
  type ProjectedInlineSegment,
  type SectionUnitLookup,
} from "../../../reader/paged/sectionProjection";
import {
  claimCustomHighlightsOwner,
  clearCustomHighlightsForOwner,
  createScalarSubRange,
} from "../../../reader/paged/domRange";
import type { DocumentSession } from "../../../reader/session";
import type { LineStrutSpec } from "../../../reader/syntax/options";
import { isStaticTestMode, isWebWasmMode } from "../../../services/runtime";
import type { SavedSelection } from "../../../types/reader";
import PagedBlockNode from "./PagedBlockNode.vue";

const PAGED_PART_REGISTER_SYMBOL = Symbol.for("readux.pagedPartRegister");

const props = defineProps<{
  section: RichSectionNode;
  session: DocumentSession;
  resources: LibraryResource[];
  writingMode: BookWritingMode;
  rubyMode: "all" | "author" | "none";
  visibleCharRange?: [number, number] | null;
  deferProjection?: boolean;
  activeLookupKey?: string | null;
  activeRanges?: CapsuleActiveRange[];
  mergedRange?: [number, number] | null;
  selections: SavedSelection[];
  searchHighlightRange?: [number, number] | null;
  crossSelectionRange?: [number, number] | null;
  highlightsActive?: boolean;
  autoTcy?: boolean;
  lineStruts?: Record<string, LineStrutSpec>;
}>();

const emit = defineEmits<{
  lookupPart: [payload: { part: PagedCapsulePart; element: HTMLElement; event: MouseEvent; blockRange: [number, number] }];
  partEnter: [payload: { part: PagedCapsulePart; element: HTMLElement; event: PointerEvent; blockRange: [number, number] }];
  partLeave: [event: PointerEvent];
  dblclickSentence: [payload: { charOffset: number; event: MouseEvent }];
  openImage: [payload: { src: string; alt: string }];
  openFootnote: [payload: { targetSectionId?: string; targetAnchorId?: string; rect: DOMRect }];
  navigateLink: [payload: { targetSectionId?: string; targetAnchorId?: string }];
  selectHighlight: [payload: { selection: SavedSelection; rect: DOMRect }];
}>();

const MAX_UNIT_LOOKUP_CACHE = 96;
const EMPTY_LOOKUPS: SectionUnitLookup[] = Object.freeze([]) as unknown as SectionUnitLookup[];
const rootRef = ref<HTMLElement | null>(null);
const resLookup = computed(() => resourceMap(props.resources));
const unitLookupCache = new Map<string, SectionUnitLookup>();
let lastSessionKey = "";
let lastSectionId = "";
let lastRubyMode = "";
let lastSectionLookups: SectionUnitLookup[] = [];
let activatedWindows: Array<[number, number]> = [];
const blockLookupCache = new Map<string, SectionUnitLookup[]>();
const partRegistry = new Map<string, PagedCapsulePart>();
let activeHoverPartEl: HTMLElement | null = null;

function registerInlineSegments(segments: ProjectedInlineSegment[]) {
  for (const seg of segments) {
    if (seg.kind === "capsules") {
      for (const cap of seg.capsules) {
        for (const part of cap.parts) {
          partRegistry.set(part.key, part);
        }
      }
    } else if (seg.kind === "mark" || seg.kind === "link") {
      registerInlineSegments(seg.children);
    }
  }
}

provide(PAGED_PART_REGISTER_SYMBOL, registerInlineSegments);

// 仅在启用全注音时投影整节词法；作者注音/无注音模式下采用单向累积窗口，仅对已访问过的邻域块挂载胶囊且不在回翻时销毁旧块 DOM。
const targetLookupWindow = computed<[number, number]>(() => {
  const [secStart, secEnd] = props.section.charRange;
  if (props.rubyMode === "all" || secEnd <= secStart) {
    return [secStart, secEnd];
  }
  if (props.deferProjection) {
    return [secStart, secStart];
  }
  const vis = props.visibleCharRange;
  if (vis && vis[1] > vis[0]) {
    const pad = 1200;
    return [Math.max(secStart, vis[0] - pad), Math.min(secEnd, vis[1] + pad)];
  }
  return [secStart, Math.min(secEnd, secStart + 2400)];
});

const sectionWindows = computed<Array<[number, number]>>(() => {
  const sessionKey = `${props.session.session_id}:${props.session.generation}`;
  if (sessionKey !== lastSessionKey) {
    lastSessionKey = sessionKey;
    unitLookupCache.clear();
    blockLookupCache.clear();
    partRegistry.clear();
    lastSectionLookups = [];
    activatedWindows = [];
  }
  if (props.section.id !== lastSectionId) {
    lastSectionId = props.section.id;
    blockLookupCache.clear();
    partRegistry.clear();
    activeHoverPartEl = null;
    lastSectionLookups = [];
    activatedWindows = [];
  }
  if (props.rubyMode !== lastRubyMode) {
    lastRubyMode = props.rubyMode;
    blockLookupCache.clear();
    activatedWindows = [];
  }
  activatedWindows = mergeActivatedRanges(activatedWindows, targetLookupWindow.value);
  return activatedWindows;
});

const sectionLookups = computed<SectionUnitLookup[]>(() => {
  const windows = sectionWindows.value;
  const next = collectSectionUnitLookupsForWindows(props.session, windows, unitLookupCache);
  while (unitLookupCache.size > MAX_UNIT_LOOKUP_CACHE) {
    const oldest = unitLookupCache.keys().next().value;
    if (oldest === undefined) break;
    unitLookupCache.delete(oldest);
  }
  if (
    next.length === lastSectionLookups.length
    && next.every((item, idx) => item === lastSectionLookups[idx])
  ) {
    return lastSectionLookups;
  }
  lastSectionLookups = next;
  return next;
});

const EMPTY_ACTIVE_RANGES: CapsuleActiveRange[] = Object.freeze([]) as unknown as CapsuleActiveRange[];

function blockRangeOf(block: RichBlockNode): [number, number] {
  return "charRange" in block ? block.charRange : [block.charOffset, block.charOffset];
}

// 按块裁剪查词高亮与选区区间，未命中的块保持冻结空数组/null引用，避免点词或开关侧栏触发整章块重渲染
function activeRangesForBlock(block: RichBlockNode): CapsuleActiveRange[] {
  const ranges = props.activeRanges;
  if (!ranges?.length) return EMPTY_ACTIVE_RANGES;
  const [bStart, bEnd] = blockRangeOf(block);
  let matched: CapsuleActiveRange[] | null = null;
  for (const item of ranges) {
    if (item.range[0] < bEnd && item.range[1] > bStart) {
      if (!matched) matched = [];
      matched.push(item);
    }
  }
  return matched ?? EMPTY_ACTIVE_RANGES;
}

function rangeOverlapsBlock(range: [number, number] | null | undefined, block: RichBlockNode): [number, number] | null {
  if (!range || range[1] <= range[0]) return null;
  const [bStart, bEnd] = blockRangeOf(block);
  return range[0] < bEnd && range[1] > bStart ? range : null;
}

// 按块裁剪并保持未变更块的引用稳定，避免后台单单元推进时整节数百个块全量重投影
function lookupsForBlock(block: RichBlockNode): SectionUnitLookup[] {
  const [bStart, bEnd] = blockRangeOf(block);
  if (!rangesOverlapSpan(sectionWindows.value, [bStart, bEnd])) {
    const prev = blockLookupCache.get(block.id);
    if (prev && prev.length === 0) return prev;
    blockLookupCache.set(block.id, EMPTY_LOOKUPS);
    return EMPTY_LOOKUPS;
  }
  const relevant: SectionUnitLookup[] = [];
  for (const l of sectionLookups.value) {
    if (l.range[1] > bStart && l.range[0] < bEnd) {
      relevant.push(l);
    }
  }
  if (relevant.length === 0) {
    const prev = blockLookupCache.get(block.id);
    if (prev && prev.length === 0) return prev;
    blockLookupCache.set(block.id, EMPTY_LOOKUPS);
    return EMPTY_LOOKUPS;
  }
  const prev = blockLookupCache.get(block.id);
  if (
    prev
    && prev.length === relevant.length
    && prev.every((item, idx) => item === relevant[idx])
  ) {
    return prev;
  }
  blockLookupCache.set(block.id, relevant);
  return relevant;
}

function blockRangeForElement(el: HTMLElement, fallback: [number, number]): [number, number] {
  const blockEl = el.closest<HTMLElement>(
    "td[data-char-start][data-char-end], th[data-char-start][data-char-end], figcaption.paged-figure__caption[data-char-start][data-char-end], [data-block-id][data-char-start][data-char-end]",
  );
  if (blockEl) {
    const s = Number(blockEl.dataset.charStart);
    const e = Number(blockEl.dataset.charEnd);
    if (Number.isFinite(s) && Number.isFinite(e)) return [s, e];
  }
  return fallback;
}

function handleSectionClick(event: MouseEvent) {
  if (window.getSelection?.()?.isCollapsed === false) return;
  const partEl = (event.target as Element | null)?.closest<HTMLElement>("[data-part-key]");
  const key = partEl?.dataset.partKey;
  if (!partEl || !key) return;
  const part = partRegistry.get(key);
  if (!part) return;
  if (part.hit && (part.hit.target.decision !== "grammar" || part.detail)) {
    event.stopPropagation();
    emit("lookupPart", {
      part,
      element: partEl,
      event,
      blockRange: blockRangeForElement(partEl, part.range),
    });
    return;
  }
  const sel = props.selections.find((s) => s.start < part.range[1] && s.end > part.range[0]);
  if (sel) {
    event.stopPropagation();
    emit("selectHighlight", { selection: sel, rect: partEl.getBoundingClientRect() });
  }
}

function handleSectionPointerOver(event: PointerEvent) {
  const partEl = (event.target as Element | null)?.closest<HTMLElement>("[data-part-key]");
  if (!partEl || partEl === activeHoverPartEl) return;
  const key = partEl.dataset.partKey;
  if (!key) return;
  const part = partRegistry.get(key);
  if (!part) return;
  activeHoverPartEl = partEl;
  emit("partEnter", {
    part,
    element: partEl,
    event,
    blockRange: blockRangeForElement(partEl, part.range),
  });
}

function handleSectionPointerOut(event: PointerEvent) {
  if (!activeHoverPartEl) return;
  const related = event.relatedTarget as Element | null;
  const nextPartEl = related?.closest<HTMLElement>("[data-part-key]") ?? null;
  if (nextPartEl === activeHoverPartEl) return;
  activeHoverPartEl = null;
  emit("partLeave", event);
}

function resolveImageUrl(src: string): string {
  const res = resLookup.value.get(resourceKey(src));
  if (!res) return src;
  if (
    isStaticTestMode
    || isWebWasmMode
    || res.path.startsWith("http")
    || res.path.startsWith("blob:")
    || res.path.startsWith("data:")
    || res.path.startsWith("/")
  ) {
    return res.path;
  }
  try {
    return convertFileSrc(res.path);
  } catch {
    return res.path;
  }
}

function handleDblclickBlock(payload: { range: [number, number]; event: MouseEvent }) {
  const sel = window.getSelection?.();
  if (sel && !sel.isCollapsed) sel.removeAllRanges();
  const target = (payload.event.target as HTMLElement | null)?.closest<HTMLElement>("[data-char-start]");
  const charStart = target?.dataset.charStart !== undefined ? Number(target.dataset.charStart) : NaN;
  const charOffset = Number.isFinite(charStart) ? charStart : payload.range[0];
  emit("dblclickSentence", { charOffset, event: payload.event });
}

interface HighlightLike {
  priority?: number;
}

const highlightOwner = Symbol("paged-section-highlights");

function createHighlight(HighlightCtor: new (...ranges: Range[]) => unknown, ranges: Range[], priority: number) {
  const hl = new HighlightCtor(...ranges) as HighlightLike;
  if (typeof hl.priority === "number") {
    hl.priority = priority;
  }
  return hl;
}

watchEffect(
  () => {
    const active = props.highlightsActive !== false;
    const container = rootRef.value;
    void props.section.id;
    const [secStart, secEnd] = props.section.charRange;
    // 追踪投影重建相关依赖，确保胶囊切分或窗口扩展替换 DOM 后及时重绑 Range
    void sectionLookups.value;
    void props.visibleCharRange;
    void props.deferProjection;
    void props.rubyMode;
    void props.activeRanges;
    void props.mergedRange;

    const sectionSelections = props.selections.filter((sel) => sel.end > secStart && sel.start < secEnd);
    const searchHit = props.searchHighlightRange;
    const hasSearchHit = Boolean(searchHit && searchHit[1] > searchHit[0] && searchHit[1] > secStart && searchHit[0] < secEnd);
    const crossSel = props.crossSelectionRange;
    const hasCrossSel = Boolean(crossSel && crossSel[1] > crossSel[0] && crossSel[1] > secStart && crossSel[0] < secEnd);
    const registry = (globalThis as unknown as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights;
    const HighlightCtor = (globalThis as unknown as { Highlight?: new (...ranges: Range[]) => unknown }).Highlight;

    if (!active) {
      clearCustomHighlightsForOwner(highlightOwner, registry);
      return;
    }

    if (!container || !registry || !HighlightCtor) return;

    claimCustomHighlightsOwner(highlightOwner, registry);
    if (sectionSelections.length === 0 && !hasSearchHit && !hasCrossSel) return;

    const spans = Array.from(
      container.querySelectorAll<HTMLElement>(
        "[data-part-key][data-char-start][data-char-end], pre.paged-block--pre[data-char-start][data-char-end]",
      ),
    );
    if (spans.length === 0) return;

    const byColor = new Map<string, Range[]>();
    const hitRanges: Range[] = [];
    const crossRanges: Range[] = [];
    for (const el of spans) {
      const s = Number(el.dataset.charStart);
      const e = Number(el.dataset.charEnd);
      if (!Number.isFinite(s) || !Number.isFinite(e) || e <= s) continue;
      for (const sel of sectionSelections) {
        if (s < sel.end && e > sel.start) {
          const r = createScalarSubRange(el, s, e, sel.start, sel.end);
          if (!r) continue;
          const key = `readux-hl-${sel.color || "yellow"}`;
          const list = byColor.get(key) ?? [];
          list.push(r);
          byColor.set(key, list);
        }
      }
      if (hasSearchHit && searchHit && s < searchHit[1] && e > searchHit[0]) {
        const r = createScalarSubRange(el, s, e, searchHit[0], searchHit[1]);
        if (r) hitRanges.push(r);
      }
      if (hasCrossSel && crossSel && s < crossSel[1] && e > crossSel[0]) {
        const r = createScalarSubRange(el, s, e, crossSel[0], crossSel[1]);
        if (r) crossRanges.push(r);
      }
    }
    for (const [key, ranges] of byColor) {
      if (ranges.length > 0) registry.set(key, createHighlight(HighlightCtor, ranges, 0));
    }
    if (crossRanges.length > 0) {
      registry.set("readux-cross-select", createHighlight(HighlightCtor, crossRanges, 5));
    }
    if (hitRanges.length > 0) {
      registry.set("readux-search-hit", createHighlight(HighlightCtor, hitRanges, 10));
    }
  },
  { flush: "post" },
);

onBeforeUnmount(() => {
  clearCustomHighlightsForOwner(highlightOwner);
});
</script>

<template>
  <section
    ref="rootRef"
    class="paged-section"
    :class="{
      'ruby-mode--author-only': rubyMode === 'author',
      'ruby-mode--hidden': rubyMode === 'none',
    }"
    :data-section-id="section.id"
    @click="handleSectionClick"
    @pointerover="handleSectionPointerOver"
    @pointerout="handleSectionPointerOut"
  >
    <PagedBlockNode
      v-for="block in section.blocks"
      :key="block.id"
      :block="block"
      :lookups="lookupsForBlock(block)"
      :writing-mode="writingMode"
      :ruby-mode="rubyMode"
      :active-ranges="activeRangesForBlock(block)"
      :active-lookup-key="activeLookupKey"
      :merged-range="rangeOverlapsBlock(mergedRange, block)"
      :selections="selections"
      :search-highlight-range="rangeOverlapsBlock(searchHighlightRange, block)"
      :resolve-image-url="resolveImageUrl"
      :auto-tcy="autoTcy"
      :line-struts="lineStruts"
      @lookup-part="emit('lookupPart', $event)"
      @part-enter="emit('partEnter', $event)"
      @part-leave="emit('partLeave', $event)"
      @dblclick-block="handleDblclickBlock"
      @open-image="emit('openImage', $event)"
      @open-footnote="emit('openFootnote', $event)"
      @navigate-link="emit('navigateLink', $event)"
      @select-highlight="emit('selectHighlight', $event)"
    />
  </section>
</template>

<style scoped>
.paged-section { display: contents; }
.ruby-mode--author-only :deep(rt:not([data-ruby-source="author"])) { visibility: hidden; }
.ruby-mode--hidden :deep(rt) { visibility: hidden; }
</style>
