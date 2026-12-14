<script setup lang="ts">
import { ref, watch } from "vue";
import type { ReaderDocument } from "../../reader/document";
import type { LibraryBook, LibraryResource } from "../../reader/library";
import type { BookTurnDirection } from "../../reader/markPlayback";
import type { ReaderAppearance } from "../../reader/reading";
import type { DocumentSession } from "../../reader/session";
import type { HighlightColor, SavedSelection, SelectionKind } from "../../types/reader";
import ReaderDocumentView from "./ReaderDocumentView.vue";
import PagedReaderView from "./paged/PagedReaderView.vue";

export interface SelectionDraft {
  start: number;
  end: number;
  surface: string;
  baseForm: string;
  reading: string;
  note?: string;
  color?: HighlightColor;
  kind?: SelectionKind;
  created_at?: string;
}

const props = defineProps<{
  readerDocument: ReaderDocument;
  session: DocumentSession;
  book: LibraryBook | null;
  resources: LibraryResource[];
  appearance: ReaderAppearance;
  initialOffset: number;
  selections: SavedSelection[];
  retrying: boolean;
  bookInfoTrigger?: number;
  chromeHoverTick?: { kind: "enter" | "leave"; seq: number } | null;
}>();

const emit = defineEmits<{
  back: [];
  progress: [offset: number, chapter: string | null, seconds: number];
  updateAppearance: [appearance: ReaderAppearance];
  continue: [];
  range: [range: [number, number]];
  viewportRange: [range: [number, number]];
  retry: [unitId?: string];
  sync: [];
  saveSelection: [selection: SelectionDraft];
  removeSelection: [selection: SavedSelection];
  clearSelections: [];
  updateSelection: [selection: SavedSelection, note: string];
  exportSelections: [];
  pageTurn: [direction: BookTurnDirection, durationMs?: number];
  pageTurnScrub: [direction: BookTurnDirection, progress: number];
  pageTurnSettle: [direction: BookTurnDirection, complete: boolean, durationMs?: number];
  chromeStateChange: [state: { overlayMode: boolean; visible: boolean }];
}>();

const currentAnchorOffset = ref(props.initialOffset);

watch(
  () => props.initialOffset,
  (next) => {
    currentAnchorOffset.value = next;
  },
);

function handleProgress(offset: number, chapter: string | null, seconds: number) {
  currentAnchorOffset.value = offset;
  emit("progress", offset, chapter, seconds);
}

function handleViewportRange(range: [number, number]) {
  if (Number.isFinite(range[0])) {
    currentAnchorOffset.value = range[0];
  }
  emit("viewportRange", range);
}
</script>

<template>
  <PagedReaderView
    v-if="appearance.viewMode === 'paged'"
    :reader-document="readerDocument"
    :session="session"
    :book="book"
    :resources="resources"
    :appearance="appearance"
    :initial-offset="currentAnchorOffset"
    :selections="selections"
    :retrying="retrying"
    :book-info-trigger="bookInfoTrigger"
    :chrome-hover-tick="chromeHoverTick"
    @back="emit('back')"
    @progress="handleProgress"
    @update-appearance="emit('updateAppearance', $event)"
    @continue="emit('continue')"
    @range="emit('range', $event)"
    @viewport-range="handleViewportRange"
    @retry="emit('retry', $event)"
    @sync="emit('sync')"
    @save-selection="emit('saveSelection', $event)"
    @remove-selection="emit('removeSelection', $event)"
    @clear-selections="emit('clearSelections')"
    @update-selection="(sel, note) => emit('updateSelection', sel, note)"
    @export-selections="emit('exportSelections')"
    @page-turn="(dir, dur) => emit('pageTurn', dir, dur)"
    @page-turn-scrub="(dir, p) => emit('pageTurnScrub', dir, p)"
    @page-turn-settle="(dir, ok, dur) => emit('pageTurnSettle', dir, ok, dur)"
    @chrome-state-change="emit('chromeStateChange', $event)"
  />
  <ReaderDocumentView
    v-else
    :reader-document="readerDocument"
    :session="session"
    :book="book"
    :resources="resources"
    :appearance="appearance"
    :initial-offset="currentAnchorOffset"
    :selections="selections"
    :retrying="retrying"
    @back="emit('back')"
    @progress="handleProgress"
    @update-appearance="emit('updateAppearance', $event)"
    @continue="emit('continue')"
    @range="emit('range', $event)"
    @viewport-range="handleViewportRange"
    @retry="emit('retry', $event)"
    @sync="emit('sync')"
    @save-selection="emit('saveSelection', $event)"
    @remove-selection="emit('removeSelection', $event)"
    @clear-selections="emit('clearSelections')"
    @update-selection="(sel, note) => emit('updateSelection', sel, note)"
    @export-selections="emit('exportSelections')"
  />
</template>
