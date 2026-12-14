<script setup lang="ts">
import { computed, ref } from "vue";
import { ArrowUpRight, Check, Copy, X } from "@lucide/vue";
import { convertFileSrc } from "@tauri-apps/api/core";
import type { RichBlockNode } from "../../../reader/ast/types";
import type { CapsuleActiveRange } from "../../../reader/capsuleRuns";
import { copyTextToClipboard } from "../../../reader/exportNotes";
import type { LibraryResource } from "../../../reader/library";
import { resourceKey, resourceMap } from "../../../reader/library";
import { extractBlocksPlainText } from "../../../reader/paged/footnote";
import {
  collectSectionUnitLookups,
  type PagedCapsulePart,
} from "../../../reader/paged/sectionProjection";
import type { ReaderRubyMode } from "../../../reader/reading";
import type { DocumentSession } from "../../../reader/session";
import { isStaticTestMode, isWebWasmMode } from "../../../services/runtime";
import type { SavedSelection } from "../../../types/reader";
import PagedBlockNode from "./PagedBlockNode.vue";

const props = defineProps<{
  show: boolean;
  blocks: RichBlockNode[];
  sectionCharRange: [number, number];
  targetCharOffset: number;
  pageNumber?: number;
  left: number;
  top: number;
  session: DocumentSession;
  resources: LibraryResource[];
  rubyMode: ReaderRubyMode;
  activeLookupKey?: string | null;
  activeRanges?: CapsuleActiveRange[];
  selections: SavedSelection[];
}>();

const emit = defineEmits<{
  close: [];
  jumpToSource: [offset: number];
  lookupPart: [payload: { part: PagedCapsulePart; element: HTMLElement; event: MouseEvent; blockRange: [number, number] }];
  openImage: [payload: { src: string; alt: string }];
  openFootnote: [payload: { targetSectionId?: string; targetAnchorId?: string; rect: DOMRect }];
  navigateLink: [payload: { targetSectionId?: string; targetAnchorId?: string }];
}>();

const copied = ref(false);
const resLookup = computed(() => resourceMap(props.resources));

const footnoteLookups = computed(() => {
  if (!props.show || props.blocks.length === 0) return [];
  return collectSectionUnitLookups(props.session, props.sectionCharRange);
});

const plainText = computed(() => extractBlocksPlainText(props.blocks));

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

async function copyFootnote() {
  const ok = await copyTextToClipboard(plainText.value);
  if (!ok) return;
  copied.value = true;
  window.setTimeout(() => {
    copied.value = false;
  }, 1200);
}

const popoverStyle = computed(() => {
  const vw = typeof window !== "undefined" ? window.innerWidth : 1024;
  const vh = typeof window !== "undefined" ? window.innerHeight : 768;
  const width = Math.min(380, vw - 24);
  const clampedLeft = Math.max(12, Math.min(vw - width - 12, props.left));
  const clampedTop = Math.max(54, Math.min(vh - 220, props.top));
  return {
    left: `${Math.round(clampedLeft)}px`,
    top: `${Math.round(clampedTop)}px`,
  };
});
</script>

<template>
  <section
    v-if="show"
    class="paged-footnote-popover"
    :style="popoverStyle"
    role="dialog"
    aria-label="脚注详情"
    @pointerdown.stop
    @wheel.stop
  >
    <header class="paged-footnote-popover__head">
      <div class="paged-footnote-popover__title">
        <span>脚注</span>
        <span v-if="pageNumber !== undefined" class="paged-footnote-popover__page">P.{{ pageNumber }}</span>
      </div>
      <div class="paged-footnote-popover__actions">
        <button
          type="button"
          class="fn-action-btn"
          title="跳转到原脚注所在页（可按返回原处回到正文）"
          @click="emit('jumpToSource', targetCharOffset)"
        >
          <ArrowUpRight :size="13" />
          <span>前往原处</span>
        </button>
        <button
          v-if="plainText"
          type="button"
          class="fn-icon-btn"
          :title="copied ? '已复制' : '复制脚注'"
          aria-label="复制脚注"
          @click="void copyFootnote()"
        >
          <Check v-if="copied" :size="13" />
          <Copy v-else :size="13" />
        </button>
        <button type="button" class="fn-icon-btn" title="关闭 (Esc)" aria-label="关闭脚注" @click="emit('close')">
          <X :size="14" />
        </button>
      </div>
    </header>

    <div
      class="paged-footnote-popover__body"
      :class="{
        'ruby-mode--author-only': rubyMode === 'author',
        'ruby-mode--hidden': rubyMode === 'none',
      }"
    >
      <template v-if="blocks.length > 0">
        <PagedBlockNode
          v-for="block in blocks"
          :key="block.id"
          :block="block"
          :lookups="footnoteLookups"
          writing-mode="horizontal-tb"
          :ruby-mode="rubyMode"
          :active-ranges="activeRanges"
          :active-lookup-key="activeLookupKey"
          :selections="selections"
          :resolve-image-url="resolveImageUrl"
          @lookup-part="emit('lookupPart', $event)"
          @open-image="emit('openImage', $event)"
          @open-footnote="emit('openFootnote', $event)"
          @navigate-link="emit('navigateLink', $event)"
        />
      </template>
      <p v-else class="paged-footnote-popover__empty">未找到对应脚注内容。</p>
    </div>
  </section>
</template>

<style scoped>
.paged-footnote-popover {
  position: fixed;
  z-index: 90;
  display: flex;
  width: min(380px, calc(100vw - 24px));
  flex-direction: column;
  border: 1px solid var(--border-color);
  border-radius: 10px;
  background: var(--bg-primary);
  box-shadow: var(--shadow-md);
  overflow: hidden;
}

.paged-footnote-popover__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 7px 10px;
  border-bottom: 1px solid var(--border-color);
  background: var(--bg-secondary);
}

.paged-footnote-popover__title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 0.76rem;
  font-weight: 600;
  color: var(--text-primary);
}

.paged-footnote-popover__page {
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--bg-primary);
  color: var(--text-muted);
  font-size: 0.68rem;
  font-weight: 500;
  font-variant-numeric: tabular-nums;
}

.paged-footnote-popover__actions {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}

.fn-action-btn {
  display: inline-flex;
  height: 24px;
  align-items: center;
  gap: 3px;
  padding: 0 8px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-size: 0.7rem;
  cursor: pointer;
}

.fn-action-btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.fn-icon-btn {
  display: inline-grid;
  width: 24px;
  height: 24px;
  place-items: center;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.fn-icon-btn:hover {
  background: var(--bg-primary);
  color: var(--text-primary);
}

.paged-footnote-popover__body {
  max-height: min(46vh, 340px);
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 10px 12px;
  font-size: 0.85rem;
  line-height: 1.72;
  color: var(--text-primary);
}

.paged-footnote-popover__body :deep(p) {
  margin: 0 0 8px;
  text-indent: 0;
}

.paged-footnote-popover__body :deep(p:last-child) {
  margin-bottom: 0;
}

.paged-footnote-popover__empty {
  margin: 0;
  color: var(--text-muted);
  font-size: 0.78rem;
}

.ruby-mode--author-only :deep(rt:not([data-ruby-source="author"])) { visibility: hidden; }
.ruby-mode--hidden :deep(rt) { visibility: hidden; }
</style>
