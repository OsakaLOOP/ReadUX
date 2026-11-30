<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watchEffect } from "vue";
import { convertFileSrc } from "@tauri-apps/api/core";
import type {
  BookWritingMode,
  RichBlockNode,
  RichInlineNode,
  RichSectionNode,
} from "../../../reader/ast/types";
import type { LibraryResource } from "../../../reader/library";
import { resourceKey, resourceMap } from "../../../reader/library";
import type { DocumentSession, UnitUpdate } from "../../../reader/session";
import type { SavedSelection } from "../../../types/reader";
import type { CapsuleActiveRange } from "../../../reader/capsuleRuns";
import { isStaticTestMode, isWebWasmMode } from "../../../services/runtime";
import ReaderCapsule from "../ReaderCapsule.vue";

interface UnitLookupTarget {
  id: string;
  char_range: [number, number];
  surface: string;
}

interface ProjectedBlockCapsule {
  key: string;
  unitId: string;
  targetId?: string;
  surface: string;
  absRange: [number, number];
  runs: Array<{ key: string; reading?: string; parts: Array<{ key: string; text: string }> }>;
}

const props = defineProps<{
  section: RichSectionNode;
  session: DocumentSession;
  resources: LibraryResource[];
  writingMode: BookWritingMode;
  rubyMode: "all" | "author" | "none";
  activeTargetId?: string | null;
  activeUnitId?: string | null;
  activeRanges?: CapsuleActiveRange[];
  selections: SavedSelection[];
  searchHighlightRange?: [number, number] | null;
}>();

const emit = defineEmits<{
  lookupTarget: [payload: { targetId: string; surface: string; range: [number, number]; unitId: string; rect: DOMRect }];
  dblclickSentence: [payload: { charOffset: number; unitId: string }];
  openImage: [payload: { src: string; alt: string }];
  openFootnote: [payload: { targetSectionId?: string; targetAnchorId?: string; rect: DOMRect }];
  navigateLink: [payload: { targetSectionId?: string; targetAnchorId?: string }];
  selectHighlight: [payload: { selection: SavedSelection; rect: DOMRect }];
}>();

const rootRef = ref<HTMLElement | null>(null);
const resLookup = computed(() => resourceMap(props.resources));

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

interface CompletedUnitEntry {
  update: UnitUpdate;
  charRange: [number, number];
}

const completedUnits = computed<CompletedUnitEntry[]>(() => {
  const [secStart, secEnd] = props.section.charRange;
  const list: CompletedUnitEntry[] = [];
  for (const planUnit of props.session.plan.units) {
    const update = props.session.units[planUnit.id];
    if (!update || update.stage !== "complete" || !update.document) continue;
    const range = planUnit.anchor.char_range;
    if (range[1] > secStart && range[0] < secEnd) {
      list.push({ update, charRange: range });
    }
  }
  return list;
});

function unitCoveringBlock(range: [number, number]): CompletedUnitEntry | null {
  if (range[1] <= range[0]) return null;
  return (
    completedUnits.value.find(
      (entry) => entry.charRange[0] <= range[0] && entry.charRange[1] >= range[1],
    ) ?? null
  );
}

function capsulesForBlock(range: [number, number]): ProjectedBlockCapsule[] | null {
  const entry = unitCoveringBlock(range);
  if (!entry || !entry.update.document) return null;
  const { update: unit, charRange: unitRange } = entry;
  const localStart = range[0] - unitRange[0];
  const localEnd = range[1] - unitRange[0];
  const morphemes = unit.document?.morphemes ?? [];
  const blockTokens = morphemes.filter(
    (t) => t.char_range[0] >= localStart && t.char_range[1] <= localEnd,
  );
  if (blockTokens.length === 0) return null;

  const rawTargets: UnitLookupTarget[] = [];
  const lookup = unit.lookup as { outer_targets?: UnitLookupTarget[]; inner_targets?: UnitLookupTarget[] } | undefined;
  if (lookup?.outer_targets) rawTargets.push(...lookup.outer_targets);
  if (lookup?.inner_targets) rawTargets.push(...lookup.inner_targets);

  return blockTokens.map((tok, idx) => {
    const absStart = unitRange[0] + tok.char_range[0];
    const absEnd = unitRange[0] + tok.char_range[1];
    const matchedTarget = rawTargets.find(
      (t) => t.char_range[0] <= tok.char_range[0] && t.char_range[1] >= tok.char_range[1],
    );
    const hasKanji = /[\u3400-\u9fff々〇]/.test(tok.surface);
    const reading = hasKanji && tok.reading && tok.reading !== tok.surface ? tok.reading : undefined;
    return {
      key: `${unit.unit_id}:${absStart}:${absEnd}:${idx}`,
      unitId: unit.unit_id,
      targetId: matchedTarget?.id ?? `${unit.unit_id}:tok:${idx}`,
      surface: matchedTarget?.surface ?? tok.surface,
      absRange: [absStart, absEnd],
      runs: [
        {
          key: `run-${idx}`,
          reading,
          parts: [{ key: `p-${idx}`, text: tok.surface }],
        },
      ],
    };
  });
}

function isCapsuleActive(unitId: string, targetId?: string): boolean {
  return Boolean(targetId && props.activeUnitId === unitId && props.activeTargetId === targetId);
}

function handleCapsuleClick(event: MouseEvent, cap: ProjectedBlockCapsule) {
  if (!cap.targetId) return;
  const el = event.currentTarget as HTMLElement | null;
  const rect = el?.getBoundingClientRect() ?? new DOMRect(event.clientX, event.clientY, 1, 1);
  emit("lookupTarget", {
    targetId: cap.targetId,
    surface: cap.surface,
    range: cap.absRange,
    unitId: cap.unitId,
    rect,
  });
}

function handleBlockDblclick(range: [number, number]) {
  const unit = unitCoveringBlock(range);
  if (!unit) return;
  const sel = window.getSelection?.();
  if (sel && !sel.isCollapsed) sel.removeAllRanges();
  emit("dblclickSentence", { charOffset: range[0], unitId: unit.update.unit_id });
}

function handleInlineLinkClick(event: MouseEvent, node: Extract<RichInlineNode, { kind: "link" }>) {
  event.preventDefault();
  event.stopPropagation();
  const rect = (event.currentTarget as HTMLElement | null)?.getBoundingClientRect()
    ?? new DOMRect(event.clientX, event.clientY, 1, 1);
  if (node.isFootnoteRef) {
    emit("openFootnote", {
      targetSectionId: node.targetSectionId,
      targetAnchorId: node.targetAnchorId,
      rect,
    });
  } else {
    emit("navigateLink", {
      targetSectionId: node.targetSectionId,
      targetAnchorId: node.targetAnchorId,
    });
  }
}

function marksClasses(marks: string[]): string[] {
  return marks.map((m) => `rich-mark--${m}`);
}

function selectionForRange(range: [number, number]): SavedSelection | undefined {
  return props.selections.find((s) => s.start < range[1] && s.end > range[0]);
}

function isSearchMatch(range: [number, number]): boolean {
  if (!props.searchHighlightRange) return false;
  return props.searchHighlightRange[0] < range[1] && props.searchHighlightRange[1] > range[0];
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
  const spans = Array.from(container.querySelectorAll<HTMLElement>("[data-char-start][data-char-end]"));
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

function blockClasses(block: RichBlockNode): Record<string, boolean> {
  const style = "style" in block ? block.style : undefined;
  return {
    [`paged-block--align-${style?.align}`]: Boolean(style?.align),
    [`paged-block--variant-${style?.variant}`]: Boolean(style?.variant),
    "paged-block--no-indent": style?.indent === "none",
    "paged-block--break-before": Boolean(style?.pageBreakBefore),
    "paged-block--break-after": Boolean(style?.pageBreakAfter),
  };
}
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
    <template v-for="block in section.blocks" :key="block.id">
      <component
        :is="`h${block.level}`"
        v-if="block.kind === 'heading'"
        class="paged-block paged-block--heading"
        :class="blockClasses(block)"
        :data-block-id="block.id"
        :data-char-start="block.charRange[0]"
        :data-char-end="block.charRange[1]"
        @dblclick="handleBlockDblclick(block.charRange)"
      >
        <template v-if="capsulesForBlock(block.charRange)">
          <span
            v-for="cap in capsulesForBlock(block.charRange)!"
            :key="cap.key"
            class="paged-capsule-host"
            :data-char-start="cap.absRange[0]"
            :data-char-end="cap.absRange[1]"
            @click.stop="handleCapsuleClick($event, cap)"
          >
            <ReaderCapsule
              :grouped="Boolean(cap.targetId)"
              :writing-mode="writingMode"
              :active-ranges="isCapsuleActive(cap.unitId, cap.targetId) ? activeRanges : undefined"
              :runs="cap.runs"
            />
          </span>
        </template>
        <template v-else>
          <template v-for="(inline, idx) in block.inlines" :key="idx">
            <span
              v-if="inline.kind === 'text'"
              :data-char-start="inline.charRange[0]"
              :data-char-end="inline.charRange[1]"
            >{{ inline.text }}</span>
            <ruby
              v-else-if="inline.kind === 'ruby'"
              :data-char-start="inline.charRange[0]"
              :data-char-end="inline.charRange[1]"
            >
              <template v-for="(run, rIdx) in inline.runs" :key="rIdx">
                <span :data-char-start="run.charRange[0]" :data-char-end="run.charRange[1]">{{ run.base }}</span>
                <rt data-ruby-source="author">{{ run.reading }}</rt>
              </template>
            </ruby>
          </template>
        </template>
      </component>

      <p
        v-else-if="block.kind === 'paragraph'"
        class="paged-block paged-block--paragraph"
        :class="[
          blockClasses(block),
          isSearchMatch(block.charRange) ? 'is-search-hit' : '',
        ]"
        :data-block-id="block.id"
        :data-char-start="block.charRange[0]"
        :data-char-end="block.charRange[1]"
        @dblclick="handleBlockDblclick(block.charRange)"
      >
        <template v-if="capsulesForBlock(block.charRange)">
          <span
            v-for="cap in capsulesForBlock(block.charRange)!"
            :key="cap.key"
            class="paged-capsule-host"
            :class="selectionForRange(cap.absRange) ? `paged-hl--${selectionForRange(cap.absRange)?.color || 'yellow'}` : ''"
            :data-char-start="cap.absRange[0]"
            :data-char-end="cap.absRange[1]"
            @click.stop="handleCapsuleClick($event, cap)"
          >
            <ReaderCapsule
              :grouped="Boolean(cap.targetId)"
              :writing-mode="writingMode"
              :active-ranges="isCapsuleActive(cap.unitId, cap.targetId) ? activeRanges : undefined"
              :runs="cap.runs"
            />
          </span>
        </template>
        <template v-else>
          <template v-for="(inline, idx) in block.inlines" :key="idx">
            <span
              v-if="inline.kind === 'text'"
              :data-char-start="inline.charRange[0]"
              :data-char-end="inline.charRange[1]"
            >{{ inline.text }}</span>
            <ruby
              v-else-if="inline.kind === 'ruby'"
              :data-char-start="inline.charRange[0]"
              :data-char-end="inline.charRange[1]"
            >
              <template v-for="(run, rIdx) in inline.runs" :key="rIdx">
                <span :data-char-start="run.charRange[0]" :data-char-end="run.charRange[1]">{{ run.base }}</span>
                <rt data-ruby-source="author">{{ run.reading }}</rt>
              </template>
            </ruby>
            <span
              v-else-if="inline.kind === 'mark'"
              :class="marksClasses(inline.marks)"
              :data-char-start="inline.charRange[0]"
              :data-char-end="inline.charRange[1]"
            >
              <template v-for="(child, cIdx) in inline.children" :key="cIdx">
                <span v-if="child.kind === 'text'" :data-char-start="child.charRange[0]" :data-char-end="child.charRange[1]">{{ child.text }}</span>
              </template>
            </span>
            <a
              v-else-if="inline.kind === 'link'"
              href="#"
              class="paged-inline-link"
              :class="{ 'is-footnote-ref': inline.isFootnoteRef }"
              :data-char-start="inline.charRange[0]"
              :data-char-end="inline.charRange[1]"
              @click="handleInlineLinkClick($event, inline)"
            >
              <template v-for="(child, cIdx) in inline.children" :key="cIdx">
                <span v-if="child.kind === 'text'">{{ child.text }}</span>
              </template>
            </a>
            <br v-else-if="inline.kind === 'lineBreak'" />
            <img
              v-else-if="inline.kind === 'inlineImage'"
              class="paged-inline-image"
              :src="resolveImageUrl(inline.src)"
              :alt="inline.alt"
              @click.stop="emit('openImage', { src: resolveImageUrl(inline.src), alt: inline.alt })"
            />
          </template>
        </template>
      </p>

      <figure
        v-else-if="block.kind === 'figure'"
        class="paged-block paged-block--figure"
        :class="`paged-figure--${block.layout}`"
        :data-block-id="block.id"
        :data-char-offset="block.charOffset"
      >
        <img
          v-for="img in block.images"
          :key="img.id"
          :src="resolveImageUrl(img.src)"
          :alt="img.alt"
          loading="lazy"
          @click.stop="emit('openImage', { src: resolveImageUrl(img.src), alt: img.alt })"
        />
      </figure>

      <hr
        v-else-if="block.kind === 'thematicBreak' || block.kind === 'pageBreak'"
        class="paged-block"
        :class="block.kind === 'pageBreak' ? 'paged-block--page-break' : 'paged-block--hr'"
        :data-block-id="block.id"
      />

      <pre
        v-else-if="block.kind === 'preformatted'"
        class="paged-block paged-block--pre"
        :data-block-id="block.id"
        :data-char-start="block.charRange[0]"
        :data-char-end="block.charRange[1]"
      >{{ block.text }}</pre>

      <blockquote
        v-else-if="block.kind === 'blockquote' || block.kind === 'aside'"
        class="paged-block paged-block--quote"
        :data-block-id="block.id"
        :data-char-start="block.charRange[0]"
        :data-char-end="block.charRange[1]"
      >
        <p v-for="child in block.children" :key="child.id">
          <template v-if="'inlines' in child">
            <template v-for="(inline, idx) in child.inlines" :key="idx">
              <span v-if="inline.kind === 'text'">{{ inline.text }}</span>
            </template>
          </template>
        </p>
      </blockquote>
    </template>
  </section>
</template>

<style scoped>
.paged-section { display: contents; }
.paged-block--heading { font-weight: 700; line-height: 1.45; margin-block: 0.6em 0.8em; break-after: avoid; }
.paged-block--paragraph { margin-block: 0 var(--paged-para-gap, 20px); text-indent: var(--paged-indent, 1em); text-align: var(--paged-text-align, justify); overflow-wrap: break-word; }
.paged-block--no-indent { text-indent: 0; }
.paged-block--align-center { text-align: center; text-indent: 0; }
.paged-block--align-end { text-align: end; text-indent: 0; }
.paged-block--figure { display: flex; align-items: center; justify-content: center; margin: 0.8em auto; break-inside: avoid; }
.paged-block--figure img { max-width: 100%; max-height: calc(var(--page-inner-h, 72vh) - 16px); object-fit: contain; border-radius: 4px; cursor: zoom-in; }
.paged-block--hr { border: 0; border-block-start: 1px solid var(--border-color); margin-block: 1.2em; }
.paged-block--page-break { border: 0; break-before: page; }
.paged-block--quote { margin-block: 0.8em; padding-inline-start: 1em; border-inline-start: 2px solid var(--border-color); color: var(--text-secondary); }
.paged-block--pre { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.88em; white-space: pre-wrap; break-inside: avoid; }
.paged-capsule-host { cursor: pointer; }
.paged-inline-link { color: var(--accent-color); text-decoration: underline; text-underline-offset: 2px; }
.paged-inline-link.is-footnote-ref { font-size: 0.78em; vertical-align: super; text-decoration: none; }
.paged-inline-image { display: inline-block; max-height: 1.4em; vertical-align: middle; cursor: zoom-in; }
.rich-mark--tcy { text-combine-upright: all; -webkit-text-combine: horizontal; }
.rich-mark--bouten { text-emphasis-style: filled sesame; -webkit-text-emphasis-style: filled sesame; }
.rich-mark--em { font-style: italic; }
.rich-mark--strong { font-weight: 700; }
.rich-mark--underline { text-decoration: underline; }
.rich-mark--sup { vertical-align: super; font-size: 0.75em; }
.rich-mark--sub { vertical-align: sub; font-size: 0.75em; }
.ruby-mode--author-only :deep(rt:not([data-ruby-source="author"])) { visibility: hidden; }
.ruby-mode--hidden :deep(rt) { visibility: hidden; }
.paged-hl--yellow { background: rgba(250, 204, 21, 0.24); border-radius: 2px; }
.paged-hl--green { background: rgba(74, 222, 128, 0.22); border-radius: 2px; }
.paged-hl--blue { background: rgba(96, 165, 250, 0.22); border-radius: 2px; }
.paged-hl--pink { background: rgba(244, 114, 182, 0.22); border-radius: 2px; }
.is-search-hit { background: color-mix(in srgb, var(--accent-color) 12%, transparent); border-radius: 4px; }
</style>
