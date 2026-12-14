<script setup lang="ts">
import { computed } from "vue";
import type { BookWritingMode, RichBlockNode, RichInlineNode } from "../../../reader/ast/types";
import type { CapsuleActiveRange } from "../../../reader/capsuleRuns";
import {
  projectBlockInlines,
  type PagedCapsulePart,
  type ProjectedInlineSegment,
  type SectionUnitLookup,
} from "../../../reader/paged/sectionProjection";
import type { ReaderRubyMode } from "../../../reader/reading";
import type { LineStrutSpec } from "../../../reader/syntax/options";
import type { SavedSelection } from "../../../types/reader";
import PagedInlineSegments from "./PagedInlineSegments.vue";

defineOptions({ name: "PagedBlockNode" });

const props = defineProps<{
  block: RichBlockNode;
  lookups: SectionUnitLookup[];
  writingMode: BookWritingMode;
  rubyMode: ReaderRubyMode;
  activeRanges?: CapsuleActiveRange[];
  activeLookupKey?: string | null;
  mergedRange?: [number, number] | null;
  selections: SavedSelection[];
  searchHighlightRange?: [number, number] | null;
  resolveImageUrl: (src: string) => string;
  autoTcy?: boolean;
  lineStruts?: Record<string, LineStrutSpec>;
}>();

const emit = defineEmits<{
  lookupPart: [payload: { part: PagedCapsulePart; element: HTMLElement; event: MouseEvent; blockRange: [number, number] }];
  partEnter: [payload: { part: PagedCapsulePart; element: HTMLElement; event: PointerEvent; blockRange: [number, number] }];
  partLeave: [event: PointerEvent];
  dblclickBlock: [payload: { range: [number, number]; event: MouseEvent }];
  openImage: [payload: { src: string; alt: string }];
  openFootnote: [payload: { targetSectionId?: string; targetAnchorId?: string; rect: DOMRect }];
  navigateLink: [payload: { targetSectionId?: string; targetAnchorId?: string }];
  selectHighlight: [payload: { selection: SavedSelection; rect: DOMRect }];
}>();

function projectInlines(inlines: RichInlineNode[], keyPrefix: string): ProjectedInlineSegment[] {
  return projectBlockInlines(inlines, props.lookups, keyPrefix, props.mergedRange, props.rubyMode);
}

const blockSegments = computed<ProjectedInlineSegment[]>(() => {
  if (props.block.kind === "heading" || props.block.kind === "paragraph") {
    return projectInlines(props.block.inlines, props.block.id);
  }
  return [];
});

const captionSegments = computed<ProjectedInlineSegment[]>(() => {
  if (props.block.kind === "figure" && props.block.caption) {
    return projectInlines(props.block.caption.inlines, `${props.block.id}:cap`);
  }
  return [];
});

const blockClasses = computed<Record<string, boolean>>(() => {
  const style = "style" in props.block ? props.block.style : undefined;
  return {
    [`paged-block--align-${style?.align}`]: Boolean(style?.align),
    [`paged-block--variant-${style?.variant}`]: Boolean(style?.variant),
    "paged-block--no-indent": style?.indent === "none",
    "paged-block--hanging": style?.indent === "hanging",
    "paged-block--break-before": Boolean(style?.pageBreakBefore),
    "paged-block--break-after": Boolean(style?.pageBreakAfter),
  };
});

const anchorIdAttr = computed(() => {
  if ("anchorIds" in props.block && props.block.anchorIds?.length) {
    return props.block.anchorIds.join(" ");
  }
  return undefined;
});
</script>

<template>
  <component
    :is="`h${block.level}`"
    v-if="block.kind === 'heading'"
    class="paged-block paged-block--heading"
    :class="blockClasses"
    :data-block-id="block.id"
    :data-anchor-ids="anchorIdAttr"
    :data-char-start="block.charRange[0]"
    :data-char-end="block.charRange[1]"
    @dblclick="emit('dblclickBlock', { range: block.charRange, event: $event })"
  >
    <PagedInlineSegments
      :segments="blockSegments"
      :writing-mode="writingMode"
      :active-ranges="activeRanges"
      :active-lookup-key="activeLookupKey"
      :selections="selections"
      :search-highlight-range="searchHighlightRange"
      :resolve-image-url="resolveImageUrl"
      :auto-tcy="autoTcy"
      :line-struts="lineStruts"
      @lookup-part="emit('lookupPart', { ...$event, blockRange: block.charRange })"
      @part-enter="emit('partEnter', { ...$event, blockRange: block.charRange })"
      @part-leave="emit('partLeave', $event)"
      @open-image="emit('openImage', $event)"
      @open-footnote="emit('openFootnote', $event)"
      @navigate-link="emit('navigateLink', $event)"
      @select-highlight="emit('selectHighlight', $event)"
    />
  </component>

  <p
    v-else-if="block.kind === 'paragraph'"
    class="paged-block paged-block--paragraph"
    :class="blockClasses"
    :data-block-id="block.id"
    :data-anchor-ids="anchorIdAttr"
    :data-char-start="block.charRange[0]"
    :data-char-end="block.charRange[1]"
    @dblclick="emit('dblclickBlock', { range: block.charRange, event: $event })"
  >
    <PagedInlineSegments
      :segments="blockSegments"
      :writing-mode="writingMode"
      :active-ranges="activeRanges"
      :active-lookup-key="activeLookupKey"
      :selections="selections"
      :search-highlight-range="searchHighlightRange"
      :resolve-image-url="resolveImageUrl"
      :auto-tcy="autoTcy"
      :line-struts="lineStruts"
      @lookup-part="emit('lookupPart', { ...$event, blockRange: block.charRange })"
      @part-enter="emit('partEnter', { ...$event, blockRange: block.charRange })"
      @part-leave="emit('partLeave', $event)"
      @open-image="emit('openImage', $event)"
      @open-footnote="emit('openFootnote', $event)"
      @navigate-link="emit('navigateLink', $event)"
      @select-highlight="emit('selectHighlight', $event)"
    />
  </p>

  <figure
    v-else-if="block.kind === 'figure'"
    class="paged-block paged-block--figure"
    :class="`paged-figure--${block.layout}`"
    :data-block-id="block.id"
    :data-char-offset="block.charOffset"
  >
    <div class="paged-figure__media">
      <img
        v-for="img in block.images"
        :key="img.id"
        :src="resolveImageUrl(img.src)"
        :alt="img.alt"
        loading="lazy"
        @click.stop="emit('openImage', { src: resolveImageUrl(img.src), alt: img.alt })"
      />
    </div>
    <figcaption
      v-if="block.caption && captionSegments.length"
      class="paged-figure__caption"
      :data-char-start="block.caption.charRange[0]"
      :data-char-end="block.caption.charRange[1]"
    >
      <PagedInlineSegments
        :segments="captionSegments"
        :writing-mode="writingMode"
        :active-ranges="activeRanges"
        :active-lookup-key="activeLookupKey"
        :selections="selections"
        :search-highlight-range="searchHighlightRange"
        :resolve-image-url="resolveImageUrl"
        :auto-tcy="autoTcy"
        :line-struts="lineStruts"
        @lookup-part="emit('lookupPart', { ...$event, blockRange: block.caption!.charRange })"
        @part-enter="emit('partEnter', { ...$event, blockRange: block.caption!.charRange })"
        @part-leave="emit('partLeave', $event)"
        @open-image="emit('openImage', $event)"
        @open-footnote="emit('openFootnote', $event)"
        @navigate-link="emit('navigateLink', $event)"
        @select-highlight="emit('selectHighlight', $event)"
      />
    </figcaption>
  </figure>

  <div
    v-else-if="block.kind === 'thematicBreak' && block.symbol"
    class="paged-block paged-block--symbol-break"
    :data-block-id="block.id"
    :data-char-offset="block.charOffset"
  >{{ block.symbol }}</div>

  <hr
    v-else-if="block.kind === 'thematicBreak' || block.kind === 'pageBreak'"
    class="paged-block"
    :class="block.kind === 'pageBreak' ? 'paged-block--page-break' : 'paged-block--hr'"
    :data-block-id="block.id"
    :data-char-offset="block.charOffset"
  />

  <pre
    v-else-if="block.kind === 'preformatted'"
    class="paged-block paged-block--pre"
    :data-block-id="block.id"
    :data-char-start="block.charRange[0]"
    :data-char-end="block.charRange[1]"
  >{{ block.text }}</pre>

  <component
    :is="block.kind === 'aside' ? 'aside' : 'blockquote'"
    v-else-if="block.kind === 'blockquote' || block.kind === 'aside'"
    class="paged-block paged-block--quote"
    :class="[blockClasses, block.kind === 'aside' ? 'paged-block--aside' : '']"
    :data-block-id="block.id"
    :data-anchor-ids="anchorIdAttr"
    :data-char-start="block.charRange[0]"
    :data-char-end="block.charRange[1]"
  >
    <PagedBlockNode
      v-for="child in block.children"
      :key="child.id"
      :block="child"
      :lookups="lookups"
      :writing-mode="writingMode"
      :ruby-mode="rubyMode"
      :active-ranges="activeRanges"
      :active-lookup-key="activeLookupKey"
      :merged-range="mergedRange"
      :selections="selections"
      :search-highlight-range="searchHighlightRange"
      :resolve-image-url="resolveImageUrl"
      :auto-tcy="autoTcy"
      :line-struts="lineStruts"
      @lookup-part="emit('lookupPart', $event)"
      @part-enter="emit('partEnter', $event)"
      @part-leave="emit('partLeave', $event)"
      @dblclick-block="emit('dblclickBlock', $event)"
      @open-image="emit('openImage', $event)"
      @open-footnote="emit('openFootnote', $event)"
      @navigate-link="emit('navigateLink', $event)"
      @select-highlight="emit('selectHighlight', $event)"
    />
  </component>

  <component
    :is="block.ordered ? 'ol' : 'ul'"
    v-else-if="block.kind === 'list'"
    class="paged-block paged-block--list"
    :start="block.ordered ? block.start : undefined"
    :data-block-id="block.id"
    :data-char-start="block.charRange[0]"
    :data-char-end="block.charRange[1]"
  >
    <li
      v-for="item in block.items"
      :key="item.id"
      :data-char-start="item.charRange[0]"
      :data-char-end="item.charRange[1]"
    >
      <PagedBlockNode
        v-for="child in item.blocks"
        :key="child.id"
        :block="child"
        :lookups="lookups"
        :writing-mode="writingMode"
        :ruby-mode="rubyMode"
        :active-ranges="activeRanges"
        :active-lookup-key="activeLookupKey"
        :merged-range="mergedRange"
        :selections="selections"
        :search-highlight-range="searchHighlightRange"
        :resolve-image-url="resolveImageUrl"
        :auto-tcy="autoTcy"
        :line-struts="lineStruts"
        @lookup-part="emit('lookupPart', $event)"
        @part-enter="emit('partEnter', $event)"
        @part-leave="emit('partLeave', $event)"
        @dblclick-block="emit('dblclickBlock', $event)"
        @open-image="emit('openImage', $event)"
        @open-footnote="emit('openFootnote', $event)"
        @navigate-link="emit('navigateLink', $event)"
        @select-highlight="emit('selectHighlight', $event)"
      />
    </li>
  </component>

  <table
    v-else-if="block.kind === 'table'"
    class="paged-block paged-block--table"
    :data-block-id="block.id"
    :data-char-start="block.charRange[0]"
    :data-char-end="block.charRange[1]"
  >
    <tbody>
      <tr v-for="(row, rIdx) in block.rows" :key="rIdx">
        <component
          :is="row.isHeader ? 'th' : 'td'"
          v-for="(cell, cIdx) in row.cells"
          :key="cIdx"
          :data-char-start="cell.charRange[0]"
          :data-char-end="cell.charRange[1]"
        >
          <PagedInlineSegments
            :segments="projectInlines(cell.inlines, `${block.id}:t${rIdx}:${cIdx}`)"
            :writing-mode="writingMode"
            :active-ranges="activeRanges"
            :active-lookup-key="activeLookupKey"
            :selections="selections"
            :search-highlight-range="searchHighlightRange"
            :resolve-image-url="resolveImageUrl"
            :auto-tcy="autoTcy"
            :line-struts="lineStruts"
            @lookup-part="emit('lookupPart', { ...$event, blockRange: cell.charRange })"
            @part-enter="emit('partEnter', { ...$event, blockRange: cell.charRange })"
            @part-leave="emit('partLeave', $event)"
            @open-image="emit('openImage', $event)"
            @open-footnote="emit('openFootnote', $event)"
            @navigate-link="emit('navigateLink', $event)"
            @select-highlight="emit('selectHighlight', $event)"
          />
        </component>
      </tr>
    </tbody>
  </table>
</template>

<style scoped>
.paged-block--heading { font-weight: 700; line-height: 1.45; margin-block: 0.6em 0.8em; break-after: avoid; }
.paged-block--paragraph { margin-block: 0 var(--paged-para-gap, 20px); text-indent: var(--paged-indent, 1em); text-align: var(--paged-text-align, justify); overflow-wrap: break-word; }
.paged-block--no-indent { text-indent: 0; }
.paged-block--hanging { text-indent: -1em; padding-inline-start: 1em; }
.paged-block--align-center { text-align: center; text-indent: 0; }
.paged-block--align-end { text-align: end; text-indent: 0; }
.paged-block--align-start { text-align: start; }
.paged-block--variant-epigraph,
.paged-block--variant-note { font-size: 0.92em; color: var(--text-secondary); }
.paged-block--variant-letter { padding-inline-start: 1em; }
.paged-block--variant-verse { text-indent: 0; white-space: pre-wrap; }
.paged-block--break-before { break-before: page; }
.paged-block--break-after { break-after: page; }
.paged-block--figure { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; margin: 0.8em auto; break-inside: avoid; }
.paged-figure__media { display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 10px; }
.paged-figure--pair .paged-figure__media img { max-width: 48%; }
.paged-block--figure img { max-width: 100%; max-height: calc(var(--page-inner-h, 72vh) - 24px); object-fit: contain; border-radius: 4px; cursor: zoom-in; }
.paged-figure__caption { font-size: 0.84em; color: var(--text-secondary); text-align: center; }
.paged-block--symbol-break { text-align: center; margin-block: 1em; color: var(--text-muted); letter-spacing: 0.35em; }
.paged-block--hr { border: 0; border-block-start: 1px solid var(--border-color); margin-block: 1.2em; }
.paged-block--page-break { border: 0; break-before: page; }
.paged-block--quote { margin-block: 0.8em; padding-inline-start: 1em; border-inline-start: 2px solid var(--border-color); color: var(--text-secondary); }
.paged-block--aside { font-size: 0.94em; }
.paged-block--list { margin-block: 0.6em; padding-inline-start: 1.5em; }
.paged-block--list :deep(.paged-block--paragraph) { text-indent: 0; margin-block-end: 0.4em; }
.paged-block--pre { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.88em; white-space: pre-wrap; break-inside: avoid; }
.paged-block--table { border-collapse: collapse; margin-block: 0.8em; font-size: 0.9em; break-inside: avoid; }
.paged-block--table th,
.paged-block--table td { padding: 4px 8px; border: 1px solid var(--border-color); }
</style>
