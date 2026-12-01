<script setup lang="ts">
import type { BookWritingMode } from "../../../reader/ast/types";
import type { CapsuleActiveRange } from "../../../reader/capsuleRuns";
import {
  splitTextForAutoTcy,
  type PagedCapsule,
  type PagedCapsulePart,
  type ProjectedInlineSegment,
} from "../../../reader/paged/sectionProjection";
import type { SavedSelection } from "../../../types/reader";
import ReaderCapsule from "../ReaderCapsule.vue";

defineOptions({ name: "PagedInlineSegments" });

const props = defineProps<{
  segments: ProjectedInlineSegment[];
  writingMode: BookWritingMode;
  activeRanges?: CapsuleActiveRange[];
  activeLookupKey?: string | null;
  selections: SavedSelection[];
  searchHighlightRange?: [number, number] | null;
  resolveImageUrl: (src: string) => string;
  autoTcy?: boolean;
}>();

const emit = defineEmits<{
  lookupPart: [payload: { part: PagedCapsulePart; element: HTMLElement; event: MouseEvent }];
  partEnter: [payload: { part: PagedCapsulePart; element: HTMLElement; event: PointerEvent }];
  partLeave: [event: PointerEvent];
  openImage: [payload: { src: string; alt: string }];
  openFootnote: [payload: { targetSectionId?: string; targetAnchorId?: string; rect: DOMRect }];
  navigateLink: [payload: { targetSectionId?: string; targetAnchorId?: string }];
  selectHighlight: [payload: { selection: SavedSelection; rect: DOMRect }];
}>();

function capsuleActiveRanges(cap: PagedCapsule): CapsuleActiveRange[] | undefined {
  if (!props.activeRanges?.length) return undefined;
  const matched = props.activeRanges.filter(
    (item) => item.range[0] < cap.range[1] && item.range[1] > cap.range[0],
  );
  return matched.length ? matched : undefined;
}

function selectionForRange(range: [number, number]): SavedSelection | undefined {
  return props.selections.find((s) => s.start < range[1] && s.end > range[0]);
}

const supportsCustomHighlights = typeof globalThis !== "undefined"
  && Boolean((globalThis as unknown as { CSS?: { highlights?: unknown } }).CSS?.highlights);

function partHighlightClass(range: [number, number]): string {
  if (supportsCustomHighlights) return "";
  const sel = selectionForRange(range);
  if (!sel) return "";
  return `paged-hl--${sel.color || "yellow"}`;
}

function searchClass(range: [number, number]): string {
  if (supportsCustomHighlights) return "";
  const hit = props.searchHighlightRange;
  if (!hit || hit[1] <= hit[0]) return "";
  return hit[0] < range[1] && hit[1] > range[0] ? "is-search-hit" : "";
}

function marksClasses(marks: string[]): string[] {
  return marks.map((m) => `rich-mark--${m}`);
}

function handlePartClick(event: MouseEvent, part: PagedCapsulePart) {
  if (window.getSelection?.()?.isCollapsed === false) return;
  const sel = selectionForRange(part.range);
  if (part.hit && (part.hit.target.decision !== "grammar" || part.detail)) {
    event.stopPropagation();
    emit("lookupPart", { part, element: event.currentTarget as HTMLElement, event });
    return;
  }
  if (sel) {
    event.stopPropagation();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    emit("selectHighlight", { selection: sel, rect });
  }
}

function handleInlineLinkClick(
  event: MouseEvent,
  seg: Extract<ProjectedInlineSegment, { kind: "link" }>,
) {
  event.preventDefault();
  event.stopPropagation();
  const rect = (event.currentTarget as HTMLElement | null)?.getBoundingClientRect()
    ?? new DOMRect(event.clientX, event.clientY, 1, 1);
  if (seg.isFootnoteRef) {
    emit("openFootnote", {
      targetSectionId: seg.targetSectionId,
      targetAnchorId: seg.targetAnchorId,
      rect,
    });
  } else {
    emit("navigateLink", {
      targetSectionId: seg.targetSectionId,
      targetAnchorId: seg.targetAnchorId,
    });
  }
}

function textRunsForPart(text: string) {
  if (!props.autoTcy || props.writingMode !== "vertical-rl") {
    return [{ text, tcy: false }];
  }
  return splitTextForAutoTcy(text);
}
</script>

<template>
  <template v-for="seg in segments" :key="seg.key">
    <template v-if="seg.kind === 'capsules'">
      <ReaderCapsule
        v-for="cap in seg.capsules"
        :key="cap.key"
        :grouped="cap.grouped"
        :merged="cap.merged"
        :writing-mode="writingMode"
        :active-ranges="capsuleActiveRanges(cap)"
        :runs="cap.runs"
      >
        <template #default="{ part }">
          <span
            class="paged-part"
            :class="[
              part.hit ? 'paged-part--interactive' : '',
              partHighlightClass(part.range),
              searchClass(part.range),
            ]"
            :data-char-start="part.range[0]"
            :data-char-end="part.range[1]"
            :data-part-key="part.key"
            :data-lookup-key="part.hit?.key"
            :data-detail-role="part.detailRole"
            :data-touch-brush="part.hit ? part.key : undefined"
            @pointerenter="emit('partEnter', { part, element: $event.currentTarget as HTMLElement, event: $event })"
            @pointerleave="emit('partLeave', $event)"
            @click="handlePartClick($event, part)"
          >
            <template v-for="(chunk, cIdx) in textRunsForPart(part.text)" :key="cIdx">
              <span v-if="chunk.tcy" class="rich-mark--tcy">{{ chunk.text }}</span>
              <template v-else>{{ chunk.text }}</template>
            </template>
          </span>
        </template>
      </ReaderCapsule>
    </template>

    <span
      v-else-if="seg.kind === 'mark'"
      :class="marksClasses(seg.marks)"
      :data-char-start="seg.charRange[0]"
      :data-char-end="seg.charRange[1]"
    >
      <PagedInlineSegments
        :segments="seg.children"
        :writing-mode="writingMode"
        :active-ranges="activeRanges"
        :active-lookup-key="activeLookupKey"
        :selections="selections"
        :search-highlight-range="searchHighlightRange"
        :resolve-image-url="resolveImageUrl"
        :auto-tcy="autoTcy"
        @lookup-part="emit('lookupPart', $event)"
        @part-enter="emit('partEnter', $event)"
        @part-leave="emit('partLeave', $event)"
        @open-image="emit('openImage', $event)"
        @open-footnote="emit('openFootnote', $event)"
        @navigate-link="emit('navigateLink', $event)"
        @select-highlight="emit('selectHighlight', $event)"
      />
    </span>

    <a
      v-else-if="seg.kind === 'link'"
      href="#"
      class="paged-inline-link"
      :class="{ 'is-footnote-ref': seg.isFootnoteRef }"
      :data-char-start="seg.charRange[0]"
      :data-char-end="seg.charRange[1]"
      @click="handleInlineLinkClick($event, seg)"
    >
      <PagedInlineSegments
        :segments="seg.children"
        :writing-mode="writingMode"
        :active-ranges="activeRanges"
        :active-lookup-key="activeLookupKey"
        :selections="selections"
        :search-highlight-range="searchHighlightRange"
        :resolve-image-url="resolveImageUrl"
        :auto-tcy="autoTcy"
        @lookup-part="emit('lookupPart', $event)"
        @part-enter="emit('partEnter', $event)"
        @part-leave="emit('partLeave', $event)"
        @open-image="emit('openImage', $event)"
        @open-footnote="emit('openFootnote', $event)"
        @navigate-link="emit('navigateLink', $event)"
        @select-highlight="emit('selectHighlight', $event)"
      />
    </a>

    <br v-else-if="seg.kind === 'lineBreak'" />

    <img
      v-else-if="seg.kind === 'inlineImage'"
      class="paged-inline-image"
      :src="resolveImageUrl(seg.src)"
      :alt="seg.alt"
      :data-char-offset="seg.charOffset"
      @click.stop="emit('openImage', { src: resolveImageUrl(seg.src), alt: seg.alt })"
    />
  </template>
</template>

<style scoped>
.paged-part--interactive {
  cursor: pointer;
}

.paged-inline-link {
  color: var(--accent-color);
  text-decoration: underline;
  text-underline-offset: 2px;
}

.paged-inline-link.is-footnote-ref {
  font-size: 0.78em;
  vertical-align: super;
  text-decoration: none;
}

.paged-inline-image {
  display: inline-block;
  max-height: 1.4em;
  vertical-align: middle;
  cursor: zoom-in;
}

.rich-mark--tcy {
  text-combine-upright: all;
  -webkit-text-combine: horizontal;
}

.rich-mark--bouten {
  text-emphasis-style: filled sesame;
  -webkit-text-emphasis-style: filled sesame;
}

.rich-mark--em { font-style: italic; }
.rich-mark--strong { font-weight: 700; }
.rich-mark--underline { text-decoration: underline; }
.rich-mark--sup { vertical-align: super; font-size: 0.75em; }
.rich-mark--sub { vertical-align: sub; font-size: 0.75em; }

.paged-hl--yellow { background: rgba(250, 204, 21, 0.24); border-radius: 2px; }
.paged-hl--green { background: rgba(74, 222, 128, 0.22); border-radius: 2px; }
.paged-hl--blue { background: rgba(96, 165, 250, 0.22); border-radius: 2px; }
.paged-hl--pink { background: rgba(244, 114, 182, 0.22); border-radius: 2px; }
.is-search-hit { background: color-mix(in srgb, var(--accent-color) 16%, transparent); border-radius: 3px; }
</style>
