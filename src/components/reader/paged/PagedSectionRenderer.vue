<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watchEffect } from "vue";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { BookWritingMode, RichSectionNode } from "../../../reader/ast/types";
import type { CapsuleActiveRange } from "../../../reader/capsuleRuns";
import type { LibraryResource } from "../../../reader/library";
import { resourceKey, resourceMap } from "../../../reader/library";
import {
  collectSectionUnitLookups,
  type PagedCapsulePart,
  type SectionUnitLookup,
} from "../../../reader/paged/sectionProjection";
import type { DocumentSession } from "../../../reader/session";
import { isStaticTestMode, isWebWasmMode } from "../../../services/runtime";
import type { SavedSelection } from "../../../types/reader";
import PagedBlockNode from "./PagedBlockNode.vue";

const props = defineProps<{
  section: RichSectionNode;
  session: DocumentSession;
  resources: LibraryResource[];
  writingMode: BookWritingMode;
  rubyMode: "all" | "author" | "none";
  activeLookupKey?: string | null;
  activeRanges?: CapsuleActiveRange[];
  mergedRange?: [number, number] | null;
  selections: SavedSelection[];
  searchHighlightRange?: [number, number] | null;
  autoTcy?: boolean;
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

const rootRef = ref<HTMLElement | null>(null);
const resLookup = computed(() => resourceMap(props.resources));
const unitLookupCache = new Map<string, SectionUnitLookup>();
let lastSectionLookups: SectionUnitLookup[] = [];

const sectionLookups = computed<SectionUnitLookup[]>(() => {
  const next = collectSectionUnitLookups(props.session, props.section.charRange, unitLookupCache);
  if (
    next.length === lastSectionLookups.length
    && next.every((item, idx) => item === lastSectionLookups[idx])
  ) {
    return lastSectionLookups;
  }
  lastSectionLookups = next;
  return next;
});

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

const HIGHLIGHT_NAMES = [
  "readux-hl-yellow",
  "readux-hl-green",
  "readux-hl-blue",
  "readux-hl-pink",
  "readux-search-hit",
];

function clearCustomHighlights() {
  const registry = (globalThis as unknown as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights;
  if (!registry) return;
  for (const name of HIGHLIGHT_NAMES) {
    registry.delete(name);
  }
}

watchEffect(() => {
  const container = rootRef.value;
  const selections = props.selections;
  const searchHit = props.searchHighlightRange;
  const registry = (globalThis as unknown as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights;
  const HighlightCtor = (globalThis as unknown as { Highlight?: new (...ranges: Range[]) => unknown }).Highlight;
  if (!container || !registry || !HighlightCtor) return;

  clearCustomHighlights();
  const spans = Array.from(container.querySelectorAll<HTMLElement>("[data-part-key][data-char-start][data-char-end]"));
  if (spans.length === 0) return;

  const byColor = new Map<string, Range[]>();
  for (const sel of selections) {
    const key = `readux-hl-${sel.color || "yellow"}`;
    for (const el of spans) {
      const s = Number(el.dataset.charStart);
      const e = Number(el.dataset.charEnd);
      if (Number.isFinite(s) && Number.isFinite(e) && s < sel.end && e > sel.start) {
        const r = document.createRange();
        r.selectNodeContents(el);
        const list = byColor.get(key) ?? [];
        list.push(r);
        byColor.set(key, list);
      }
    }
  }
  for (const [key, ranges] of byColor) {
    if (ranges.length > 0) registry.set(key, new HighlightCtor(...ranges));
  }

  if (searchHit && searchHit[1] > searchHit[0]) {
    const hitRanges: Range[] = [];
    for (const el of spans) {
      const s = Number(el.dataset.charStart);
      const e = Number(el.dataset.charEnd);
      if (Number.isFinite(s) && Number.isFinite(e) && s < searchHit[1] && e > searchHit[0]) {
        const r = document.createRange();
        r.selectNodeContents(el);
        hitRanges.push(r);
      }
    }
    if (hitRanges.length > 0) {
      registry.set("readux-search-hit", new HighlightCtor(...hitRanges));
    }
  }
});

onBeforeUnmount(() => {
  clearCustomHighlights();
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
  >
    <PagedBlockNode
      v-for="block in section.blocks"
      :key="block.id"
      :block="block"
      :lookups="sectionLookups"
      :writing-mode="writingMode"
      :active-ranges="activeRanges"
      :active-lookup-key="activeLookupKey"
      :merged-range="mergedRange"
      :selections="selections"
      :search-highlight-range="searchHighlightRange"
      :resolve-image-url="resolveImageUrl"
      :auto-tcy="autoTcy"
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
