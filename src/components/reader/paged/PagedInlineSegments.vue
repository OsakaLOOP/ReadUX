<script setup lang="ts">
import { inject, watch } from "vue";
import type { BookWritingMode } from "../../../reader/ast/types";
import type { CapsuleActiveRange } from "../../../reader/capsuleRuns";
import {
  splitTextForAutoTcy,
  type PagedCapsule,
  type PagedCapsulePart,
  type ProjectedInlineSegment,
} from "../../../reader/paged/sectionProjection";
import type { LineStrutSpec } from "../../../reader/syntax/options";
import type { SavedSelection } from "../../../types/reader";
import ReaderCapsule from "../ReaderCapsule.vue";

defineOptions({ name: "PagedInlineSegments" });

const PAGED_PART_REGISTER_SYMBOL = Symbol.for("readux.pagedPartRegister");

const props = defineProps<{
  segments: ProjectedInlineSegment[];
  writingMode: BookWritingMode;
  activeRanges?: CapsuleActiveRange[];
  activeLookupKey?: string | null;
  selections: SavedSelection[];
  searchHighlightRange?: [number, number] | null;
  resolveImageUrl: (src: string) => string;
  autoTcy?: boolean;
  lineStruts?: Record<string, LineStrutSpec>;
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

const registerParts = inject<((segments: ProjectedInlineSegment[]) => void) | null>(
  PAGED_PART_REGISTER_SYMBOL,
  null,
);

if (registerParts) {
  watch(
    () => props.segments,
    (segs) => {
      registerParts(segs);
    },
    { immediate: true },
  );
}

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

function capsuleStrutStyle(cap: PagedCapsule): { blockSize: string; verticalAlign: string } | undefined {
  const struts = props.lineStruts;
  if (!struts) return undefined;
  const lastKey = cap.parts[cap.parts.length - 1]?.key;
  const spec = (lastKey ? struts[lastKey] : undefined)
    ?? cap.parts.map((p) => struts[p.key]).find(Boolean);
  if (!spec) return undefined;
  return {
    blockSize: `${spec.heightPx}px`,
    verticalAlign: `${spec.verticalAlignPx}px`,
  };
}
</script>

<template>
  <template v-for="seg in segments" :key="seg.key">
    <template v-if="seg.kind === 'capsules'">
      <template v-for="cap in seg.capsules" :key="cap.key">
        <ReaderCapsule
          v-if="capsuleActiveRanges(cap)"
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
              @pointerenter="registerParts ? undefined : emit('partEnter', { part, element: $event.currentTarget as HTMLElement, event: $event })"
              @pointerleave="registerParts ? undefined : emit('partLeave', $event)"
              @click="registerParts ? undefined : handlePartClick($event, part)"
            >
              <template v-if="!autoTcy || writingMode !== 'vertical-rl'">{{ part.text }}</template>
              <template v-else v-for="(chunk, cIdx) in textRunsForPart(part.text)" :key="cIdx">
                <span v-if="chunk.tcy" class="rich-mark--tcy">{{ chunk.text }}</span>
                <template v-else>{{ chunk.text }}</template>
              </template>
            </span>
          </template>
        </ReaderCapsule><span
          v-else
          class="reader-capsule"
          :class="{
            'reader-capsule--group': cap.grouped,
            'reader-capsule--merged': cap.merged,
            'reader-capsule--vertical': writingMode === 'vertical-rl',
          }"
        >
          <template v-for="run in cap.runs" :key="run.key">
            <component :is="run.reading ? 'ruby' : 'span'">
              <span
                v-for="part in run.parts"
                :key="part.key"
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
                @pointerenter="registerParts ? undefined : emit('partEnter', { part, element: $event.currentTarget as HTMLElement, event: $event })"
                @pointerleave="registerParts ? undefined : emit('partLeave', $event)"
                @click="registerParts ? undefined : handlePartClick($event, part)"
              >
                <template v-if="!autoTcy || writingMode !== 'vertical-rl'">{{ part.text }}</template>
                <template v-else v-for="(chunk, cIdx) in textRunsForPart(part.text)" :key="cIdx">
                  <span v-if="chunk.tcy" class="rich-mark--tcy">{{ chunk.text }}</span>
                  <template v-else>{{ chunk.text }}</template>
                </template>
              </span>
              <rt v-if="run.reading" :data-ruby-source="run.rubySource || 'analysis'">{{ run.reading }}</rt>
            </component>
          </template>
        </span><span
          v-if="capsuleStrutStyle(cap)"
          class="paged-line-strut"
          aria-hidden="true"
          :style="capsuleStrutStyle(cap)"
        />
      </template>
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
        :line-struts="lineStruts"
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
        :line-struts="lineStruts"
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
.reader-capsule {
  display: inline;
}

.reader-capsule--group {
  border-radius: var(--radius-sm);
  box-decoration-break: clone;
  -webkit-box-decoration-break: clone;
}

.reader-capsule--group:hover {
  outline: 1px solid var(--border-color);
}

.reader-capsule--merged {
  outline: 1.5px solid var(--accent-color);
}

rt {
  user-select: none;
  line-height: 1;
}

.paged-part--interactive {
  cursor: pointer;
}

.paged-line-strut {
  display: inline-block;
  inline-size: 0;
  overflow: hidden;
  font-size: 0;
  line-height: 0;
  pointer-events: none;
  user-select: none;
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
