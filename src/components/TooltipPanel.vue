<script lang="ts">
import type { DictEntry as SharedDictEntry } from "../types";

// 主弹窗与组分弹窗共享的有界词条正文 LRU（容量 256）及并发去重表，防止弹窗重建丢缓存或无限增长。
const SHARED_ENTRY_LRU_LIMIT = 256;
const sharedLoadedEntries = new Map<string, SharedDictEntry[]>();
const sharedInflightEntries = new Map<string, Promise<SharedDictEntry[]>>();

function getSharedLoadedEntry(key: string): SharedDictEntry[] | undefined {
  const existing = sharedLoadedEntries.get(key);
  if (!existing) return undefined;
  sharedLoadedEntries.delete(key);
  sharedLoadedEntries.set(key, existing);
  return existing;
}

function setSharedLoadedEntry(key: string, entries: SharedDictEntry[]) {
  if (sharedLoadedEntries.has(key)) sharedLoadedEntries.delete(key);
  sharedLoadedEntries.set(key, entries);
  while (sharedLoadedEntries.size > SHARED_ENTRY_LRU_LIMIT) {
    const oldest = sharedLoadedEntries.keys().next().value;
    if (oldest === undefined) break;
    sharedLoadedEntries.delete(oldest);
  }
}
</script>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ChevronLeft } from "@lucide/vue";
import { AnnotatedToken, DictEntry, DictionaryChoiceOption, DictionaryLink, DictionaryLookup } from "../types";
import { nlpRequest } from "../services/nlp";
import {
  dictionaryShortcutSettings,
  matchesDictionaryShortcut,
  shortcutKeyLabel,
} from "../composables/useDictionaryShortcuts";
import DictionaryContent from "./dictionary/DictionaryContent.vue";
import DictionaryChoiceBar from "./dictionary/DictionaryChoiceBar.vue";
import DictionaryFormSelector from "./dictionary/DictionaryFormSelector.vue";
import DictionaryGrammarBlock from "./dictionary/DictionaryGrammarBlock.vue";
import LoadingSkeleton from "./common/LoadingSkeleton.vue";
import type { DictionaryGrammarBlockModel } from "../reader/dictionaryGrammarBlock";
import {
  dictionaryForForm,
  dictionaryHasAnyForm,
  formForDictionary,
  formSupportsDictionary,
} from "../explanation/dictionaryMatrix";
import {
  morphologyLemma,
  posDisplayLabel,
  primaryMorphologyChain,
  readingForMorphologyLemma,
} from "../explanation/morphologyView";
import type { ReaderTargetPresentation } from "../reader/lookupPresentation";
import type { SyntaxHeaderIdentity } from "../reader/syntax/options";

const props = defineProps<{
  show: boolean;
  x: number;
  y: number;
  token: AnnotatedToken | null;
  headword?: string;
  lookup: DictionaryLookup | null;
  loading: boolean;
  canGoBack: boolean;
  width?: number;
  maxHeight?: number;
  kindLabel?: string;
  summaryVisible?: boolean;
  panelId: string;
  shortcutsEnabled?: boolean;
  presentation?: "reader" | "guide";
  sourcePresentation?: ReaderTargetPresentation | null;
  /** 来自 L7 的句中语法身份（全中文、普通格式），显示于 Header 右上第三栏。 */
  syntaxIdentity?: SyntaxHeaderIdentity | null;
  /** 融合展示于通用词典上方的语境语法/消歧内容块（助词、构式、语态等）。 */
  grammarBlock?: DictionaryGrammarBlockModel | null;
  docked?: boolean;
}>();

const emit = defineEmits<{
  enter: [event: PointerEvent];
  leave: [event: PointerEvent];
  navigate: [target: string];
  selectForm: [formId: string];
  back: [];
  close: [];
}>();

const morphologyChain = computed(() => (
  props.token ? primaryMorphologyChain(props.token) : null
));

const sourceLemma = computed(() => (
  morphologyChain.value
    ? morphologyLemma(morphologyChain.value)
    : props.sourcePresentation?.lookupForm
      ?? props.token?.bunsetsu.head_word.base_form
      ?? props.headword
      ?? ""
));

const sourceQuery = computed(() => (
  morphologyChain.value?.lookup_form
  || props.sourcePresentation?.lookupForm
  || props.token?.bunsetsu.head_word.base_form
  || props.headword
  || ""
));

const sourceConjugationType = computed(() => {
  const morphemes = props.token?.bunsetsu.morphemes ?? [];
  const anchor = morphologyChain.value?.anchor_morpheme;
  return props.sourcePresentation?.conjugationType
    || (anchor === undefined ? undefined : morphemes[anchor])?.conjugation_type
    || morphemes.find((morpheme) => morpheme.base_form === props.token?.bunsetsu.head_word.base_form)?.conjugation_type
    || "";
});

const guideTags = computed(() => props.presentation === "guide"
  ? props.token?.bunsetsu.grammar_tags.filter((tag) => tag.teaching_label || tag.description) ?? []
  : []);

const displayableEntries = computed(() => {
  return (props.lookup?.entries ?? []).filter((entry) => {
    const hasManagedRelation = entry.links.some((link) => !["candidate", "redirect"].includes(link.relation));
    return entry.entry_kind !== "navigation"
      && entry.entry_kind !== "redirect"
      && (entry.has_definition || entry.senses.length || entry.sections.length || entry.content_blocks.length || hasManagedRelation);
  });
});

const dictionaryGroups = computed(() => {
  const groupedEntries = new Map<string, NonNullable<typeof props.lookup>["entries"]>();
  for (const entry of displayableEntries.value) {
    const group = groupedEntries.get(entry.dict_name) ?? [];
    group.push(entry);
    groupedEntries.set(entry.dict_name, group);
  }
  const names = props.lookup?.dictionary_names?.length
    ? props.lookup.dictionary_names
    : [...groupedEntries.keys()];
  return names.map((name) => ({ name, entries: groupedEntries.get(name) ?? [] }));
});

const preferredDictionaryName = ref<string | null>(null);
const selectedOccurrenceByCell = ref<Record<string, string>>({});

const activeForm = computed(() => (
  props.lookup?.forms.find((form) => form.form_id === props.lookup?.selected_form_id)
  ?? props.lookup?.forms[0]
  ?? null
));

// 偏好值可以跨查询保留，但实际活动词典必须始终落在当前表记的可用单元格。
const activeDictionaryName = computed(() => dictionaryForForm(
  props.lookup,
  activeForm.value?.form_id,
  preferredDictionaryName.value,
));

function meaningfulEntries(entries: DictEntry[]) {
  const withContent = entries.filter((entry) => (
    entry.entry_kind !== "navigation"
    && entry.entry_kind !== "redirect"
    && (entry.has_definition || entry.senses.length || entry.sections.length || entry.content_blocks.length)
  ));
  return withContent.length ? withContent : entries;
}

function dictionarySupportsCurrentChoice(dictionaryName: string) {
  return formSupportsDictionary(activeForm.value, dictionaryName);
}

function defaultOccurrence(entries: DictEntry[]) {
  const candidates = meaningfulEntries(entries);
  return candidates.find((entry) => entry.is_preferred)
    ?? candidates[0]
    ?? null;
}

function cellKey(dictionaryName: string) {
  return `${activeForm.value?.form_id ?? ""}\u001f${dictionaryName}`;
}

function synchronizeSelection() {
  preferredDictionaryName.value = activeDictionaryName.value;
  const nextSelection = { ...selectedOccurrenceByCell.value };
  for (const group of dictionaryGroups.value) {
    const key = cellKey(group.name);
    const previousId = nextSelection[key];
    const entries = meaningfulEntries(group.entries);
    const selected = entries.find((entry) => entry.occurrence_id === previousId)
      ?? defaultOccurrence(entries);
    if (selected) nextSelection[key] = selected.occurrence_id;
  }
  selectedOccurrenceByCell.value = nextSelection;
}

function handleDictionarySelect(dictionaryName: string) {
  if (props.loading) return;
  const formId = formForDictionary(
    props.lookup,
    dictionaryName,
    activeForm.value?.form_id,
  );
  if (!formId) return;
  preferredDictionaryName.value = dictionaryName;
  if (formId !== activeForm.value?.form_id) emit("selectForm", formId);
}

function handleFormSelect(formId: string) {
  if (props.loading || formId === activeForm.value?.form_id) return;
  preferredDictionaryName.value = dictionaryForForm(
    props.lookup,
    formId,
    activeDictionaryName.value,
  );
  emit("selectForm", formId);
}

watch(
  () => props.lookup,
  synchronizeSelection,
  { immediate: true, flush: "sync" },
);

const dictionaryOptions = computed<DictionaryChoiceOption[]>(() =>
  dictionaryGroups.value.map((group) => ({
    key: group.name,
    label: group.name,
    active: activeDictionaryName.value === group.name,
    unavailable: !dictionarySupportsCurrentChoice(group.name),
    disabled: !dictionaryHasAnyForm(props.lookup, group.name),
    title: dictionarySupportsCurrentChoice(group.name) ? undefined : "当前表记在此词典中不可用",
  })),
);

/** 无可用词典条目时不展示词典选择条与空表记矩阵。 */
const hasAvailableDictionaries = computed(() => (
  displayableEntries.value.length > 0
  || dictionaryOptions.value.some((option) => !option.disabled)
));

const hasPosColumn = computed(() => Boolean(activePosLabel.value || dictionaryFormConjugation.value));
const hasSyntaxColumn = computed(() => Boolean(props.syntaxIdentity?.primary));
const headerGridClass = computed(() => {
  const cols = 1 + (hasPosColumn.value ? 1 : 0) + (hasSyntaxColumn.value ? 1 : 0);
  if (cols >= 3) return "header-grid--triple";
  if (cols === 2) return "header-grid--double";
  return "header-grid--single";
});

const unavailableFormIds = computed(() => (
  (props.lookup?.forms ?? [])
    .filter((form) => activeDictionaryName.value
      ? !formSupportsDictionary(form, activeDictionaryName.value)
      : !form.dictionaries.some((dictionary) => dictionary.available))
    .map((form) => form.form_id)
));

const activeDictionaryEntries = computed(() => {
  const entries = dictionaryGroups.value.find((group) => group.name === activeDictionaryName.value)?.entries ?? [];
  return meaningfulEntries(entries);
});

const activeEntry = computed(() => {
  const selectedId = activeDictionaryName.value
    ? selectedOccurrenceByCell.value[cellKey(activeDictionaryName.value)]
    : null;
  return activeDictionaryEntries.value.find((entry) => entry.occurrence_id === selectedId)
    ?? defaultOccurrence(activeDictionaryEntries.value)
    ?? undefined;
});

const loadedEntriesVersion = ref(0);
const entryLoading = ref(false);
const entryError = ref("");
const displayedEntry = computed(() => {
  void loadedEntriesVersion.value;
  const entry = activeEntry.value;
  if (!entry) return undefined;
  const loaded = getSharedLoadedEntry(entry.entry_key);
  return loaded?.find((candidate) => candidate.occurrence_id === entry.occurrence_id)
    ?? loaded?.find((candidate) => candidate.headword === entry.headword && candidate.reading === entry.reading)
    ?? loaded?.[0]
    ?? entry;
});

watch([activeEntry, () => props.show], async ([entry, show], _previous, onCleanup) => {
  if (!show || !entry || entry.content_loaded || sharedLoadedEntries.has(entry.entry_key)) {
    entryLoading.value = false;
    if (!entry || !show) entryError.value = "";
    return;
  }
  let cancelled = false;
  onCleanup(() => { cancelled = true; });
  entryLoading.value = true;
  entryError.value = "";
  try {
    let inflight = sharedInflightEntries.get(entry.entry_key);
    if (!inflight) {
      inflight = nlpRequest<DictEntry[]>({ command: "query_entry", entry_key: entry.entry_key })
        .finally(() => {
          if (sharedInflightEntries.get(entry.entry_key) === inflight) {
            sharedInflightEntries.delete(entry.entry_key);
          }
        });
      sharedInflightEntries.set(entry.entry_key, inflight);
    }
    const result = await inflight;
    setSharedLoadedEntry(entry.entry_key, result);
    if (!cancelled) {
      loadedEntriesVersion.value += 1;
    }
  } catch (error) {
    if (!cancelled) entryError.value = error instanceof Error ? error.message : String(error);
  } finally {
    if (!cancelled) entryLoading.value = false;
  }
}, { immediate: true });

function entryKindLabel(kind: string) {
  return ({ lexical: "词汇", phrase: "短语", surname: "姓氏", kanji: "汉字条", prefix: "接头成分", suffix: "接尾成分", bound_morpheme: "拘束成分", onomatopoeia: "拟声", navigation: "导航", redirect: "跳转" } as Record<string, string>)[kind] ?? "词条";
}

function occurrenceDiscriminator(entry: DictEntry) {
  const labels = [
    ...entry.header.pos_tags.map((tag) => tag.label),
    ...entry.header.usage_tags.map((tag) => tag.label),
    ...(entry.entry_kind !== "lexical" ? [entryKindLabel(entry.entry_kind)] : []),
  ].filter(Boolean);
  return labels.slice(0, 2).join(" / ");
}

function occurrenceLabel(entry: DictEntry) {
  const reading = entry.header.reading || entry.reading || "";
  const peers = activeDictionaryEntries.value.filter((candidate) => (
    (candidate.header.reading || candidate.reading || "") === reading
  ));
  if (peers.length === 1 && reading) return reading;
  const discriminator = occurrenceDiscriminator(entry);
  const discriminatorIsUnique = discriminator && peers.filter((peer) => occurrenceDiscriminator(peer) === discriminator).length === 1;
  if (discriminatorIsUnique) return [reading, discriminator].filter(Boolean).join(" · ");
  const position = peers.findIndex((peer) => peer.occurrence_id === entry.occurrence_id);
  return [reading, `条目 ${position + 1}`].filter(Boolean).join(" · ");
}

const occurrenceOptions = computed<DictionaryChoiceOption[]>(() => (
  activeDictionaryEntries.value.map((entry) => ({
    key: entry.occurrence_id,
    label: occurrenceLabel(entry),
    active: entry.occurrence_id === activeEntry.value?.occurrence_id,
    preferred: entry.is_preferred,
    title: [
      entry.header.reading ? `读音：${entry.header.reading}` : "",
      entryKindLabel(entry.entry_kind),
      entry.match_evidence?.kind ? `命中：${entry.match_evidence.kind}` : "",
    ].filter(Boolean).join("；"),
  }))
));

function handleOccurrenceSelect(occurrenceId: string) {
  if (!activeDictionaryName.value) return;
  selectedOccurrenceByCell.value = {
    ...selectedOccurrenceByCell.value,
    [cellKey(activeDictionaryName.value)]: occurrenceId,
  };
}
const definitionViewportRef = ref<HTMLElement | null>(null);
const cachedContentHeight = ref(0);

watch(
  [() => props.loading, dictionaryGroups],
  async ([loading, groups]) => {
    if (loading || !groups.length) return;
    await nextTick();
    const height = definitionViewportRef.value?.scrollHeight ?? 0;
    if (height) cachedContentHeight.value = height;
  },
  { flush: "post" },
);

const loadingContentHeight = computed(() => `${cachedContentHeight.value || 220}px`);

const isSourceQuery = computed(() =>
  !props.lookup || props.lookup.query === sourceQuery.value,
);

const showsSourceIdentity = computed(() => isSourceQuery.value && (
  !activeForm.value
  || activeForm.value.display_form === (props.lookup?.observed_form ?? props.lookup?.query)
));

const activeHeadword = computed(() => {
  return (displayedEntry.value?.header.display_form
    || displayedEntry.value?.headword)
    ?? activeForm.value?.display_form
    ?? props.lookup?.query
    ?? sourceLemma.value;
});

const activeReading = computed(() => {
  const reading = displayedEntry.value?.header.reading
    || displayedEntry.value?.reading
    || (activeForm.value?.readings.length === 1 ? activeForm.value.readings[0] : "")
    || (showsSourceIdentity.value
      ? props.token?.bunsetsu.head_word.reading
      : props.lookup?.reading);
  return showsSourceIdentity.value
    ? readingForMorphologyLemma(morphologyChain.value, reading)
    : reading;
});

const activeHeaderTags = computed(() => [
  ...(displayedEntry.value?.header.usage_tags ?? []),
]);

const activePosLabel = computed(() => {
  const sourcePos = props.sourcePresentation?.pos
    ?? props.lookup?.pos
    ?? (isSourceQuery.value ? props.token?.bunsetsu.head_word.pos : null);
  const dictionaryTags = displayedEntry.value?.header.pos_tags ?? [];
  return sourcePos || dictionaryTags.length
    ? posDisplayLabel(sourcePos, sourceConjugationType.value, dictionaryTags)
    : "";
});

const dictionaryFormConjugation = computed(() => {
  if (!isSourceQuery.value) return "";
  const major = props.sourcePresentation?.pos.major
    ?? props.token?.bunsetsu.head_word.pos.major
    ?? props.lookup?.pos?.major
    ?? "";
  if (major === "副詞" && props.sourcePresentation?.inflectionCapability) {
    return props.sourcePresentation.inflectionCapability;
  }
  if (!["動詞", "形容詞", "形状詞", "形容動詞", "形動"].includes(major)) return "";
  const observed = props.sourcePresentation?.observedForm
    ?? props.lookup?.observed_form
    ?? props.headword
    ?? "";
  const lookup = props.sourcePresentation?.lookupForm
    ?? props.lookup?.query
    ?? "";
  if (!observed || !lookup || observed !== lookup) return "";
  return "終止形・連体形";
});

const matchHint = computed(() => {
  const evidence = activeEntry.value?.match_evidence;
  if (!evidence) return "";
  if (evidence.reading_match === "conflict") {
    const match = evidence.kind === "form_fallback" ? "表记匹配" : "其他读音";
    return `${match} · 查询读音 ${props.lookup?.reading ?? ""}`;
  }
  return ({ explicit_alias: "词典别名", compatibility_alias: "兼容表记", reading_fallback: "同读音候选", fuzzy: "模糊命中" } as Record<string, string>)[evidence.kind] ?? "";
});

function relationLabel(relation: string) {
  return ({ candidate: "表记", antonym: "反义", synonym: "近义", parent: "亲项目", child: "子项目", phrase: "惯用句", reference: "参照", related: "关联", redirect: "转至" } as Record<string, string>)[relation] ?? "关联";
}

function selectNextOption(options: DictionaryChoiceOption[], select: (key: string) => void) {
  const available = options.filter((option) => !option.disabled);
  if (available.length <= 1) return false;
  const activeIndex = available.findIndex((option) => option.active);
  select(available[(activeIndex + 1 + available.length) % available.length].key);
  return true;
}

function handleShortcut(event: KeyboardEvent) {
  if (!props.shortcutsEnabled || !props.show || props.loading) return;
  if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement || event.target instanceof HTMLSelectElement) return;

  let handled = false;
  if (matchesDictionaryShortcut(event, dictionaryShortcutSettings.dictionaryKey)) {
    handled = selectNextOption(dictionaryOptions.value, handleDictionarySelect);
  } else if (matchesDictionaryShortcut(event, dictionaryShortcutSettings.choiceKey, true) && (props.lookup?.forms.length ?? 0) > 1) {
    const forms = props.lookup?.forms ?? [];
    const index = forms.findIndex((form) => form.form_id === activeForm.value?.form_id);
    handleFormSelect(forms[(index + 1 + forms.length) % forms.length].form_id);
    handled = true;
  } else if (matchesDictionaryShortcut(event, dictionaryShortcutSettings.choiceKey)) {
    handled = occurrenceOptions.value.length > 1
      ? selectNextOption(occurrenceOptions.value, handleOccurrenceSelect)
      : false;
  }

  if (handled) {
    event.preventDefault();
    event.stopPropagation();
  }
}

const dictionaryShortcutKeys = computed(() => (
  dictionaryShortcutSettings.dictionaryKey
    ? [shortcutKeyLabel(dictionaryShortcutSettings.dictionaryKey)]
    : []
));

const occurrenceShortcutKeys = computed(() => (
  dictionaryShortcutSettings.choiceKey
    ? [shortcutKeyLabel(dictionaryShortcutSettings.choiceKey)]
    : []
));

onMounted(() => window.addEventListener("keydown", handleShortcut));
onBeforeUnmount(() => window.removeEventListener("keydown", handleShortcut));

function managedLinkGroups(entry: DictEntry) {
  const groups = new Map<string, DictionaryLink[]>();
  for (const link of entry.links) {
    if (link.relation === "candidate" || link.relation === "redirect") continue;
    const group = groups.get(link.relation) ?? [];
    group.push(link);
    groups.set(link.relation, group);
  }
  return [...groups.entries()].map(([relation, links]) => ({ relation, links }));
}

function handleDefinitionClick(event: MouseEvent) {
  const anchor = (event.target as HTMLElement).closest("a") as HTMLAnchorElement | null;
  if (!anchor) return;
  const marker = "https://readux.invalid/entry/";
  if (anchor.href.startsWith(marker)) {
    event.preventDefault();
    emit("navigate", decodeURIComponent(anchor.href.slice(marker.length)));
  }
}
</script>

<template>
  <Transition name="fade">
    <section
      v-if="show && (token || headword || grammarBlock)"
      class="tooltip-panel"
      :class="{ 'tooltip-panel--docked': docked }"
      :id="panelId"
      :data-explanation-panel="panelId"
      :aria-busy="loading"
      :style="docked
        ? { position: 'relative', left: 'auto', top: 'auto', width: '100%', height: 'auto', maxHeight: 'none' }
        : { left: `${x}px`, top: `${y}px`, width: width ? `${width}px` : undefined, maxHeight: maxHeight === undefined ? undefined : `${maxHeight}px` }"
      :role="docked ? 'region' : 'dialog'"
      aria-label="词典释义"
      @pointerenter="emit('enter', $event)"
      @pointerleave="emit('leave', $event)"
      @wheel.stop
    >
      <div class="tooltip-content" :data-explanation-content="panelId" :data-presentation="presentation || 'reader'">
        <h2 v-if="docked" class="dock-section-title">{{ kindLabel ? `${kindLabel}词典` : '词典' }}</h2>
        <header class="tooltip-header">
          <button v-if="canGoBack" type="button" class="back-button" aria-label="返回上一词条" @click="emit('back')"><ChevronLeft :size="20" aria-hidden="true" /></button>
          <div class="header-grid" :class="headerGridClass">
            <div class="headword-block">
              <div class="headword-line">
                <span class="base-form">{{ activeHeadword }}</span>
                <span v-if="activeReading" class="reading">【{{ activeReading }}】</span>
              </div>
              <div class="headword-meta">
                <span v-for="tag in activeHeaderTags" :key="`${tag.kind}:${tag.label}`" class="header-tag" :data-kind="tag.kind">{{ tag.label }}</span>
                <span v-if="displayedEntry && displayedEntry.entry_kind !== 'lexical'" class="header-tag" data-kind="entry-kind">{{ entryKindLabel(displayedEntry.entry_kind) }}</span>
                <span v-if="matchHint" class="match-hint">{{ matchHint }}</span>
                <span v-if="kindLabel" class="tooltip-kind">{{ kindLabel }}</span>
              </div>
            </div>
            <div v-if="hasPosColumn" class="header-pos" aria-label="词性">
              <span v-if="activePosLabel">{{ activePosLabel }}</span>
              <span v-if="dictionaryFormConjugation" class="header-conjugation">{{ dictionaryFormConjugation }}</span>
            </div>
            <div v-if="hasSyntaxColumn && syntaxIdentity" class="header-syntax" aria-label="句中语法身份">
              <span class="header-syntax__primary">{{ syntaxIdentity.primary }}</span>
              <span v-if="syntaxIdentity.secondary.length" class="header-syntax__secondary">{{ syntaxIdentity.secondary.join(" · ") }}</span>
            </div>
          </div>
          <slot name="actions" />
        </header>

        <section v-if="guideTags.length" class="guide-tag-list" aria-label="语法标签">
          <article v-for="tag in guideTags" :key="tag.occurrence_id" class="guide-tag-item">
            <div class="guide-tag-item__heading">
              <strong>{{ tag.teaching_label || tag.name_ja }}</strong>
              <span v-if="tag.source_pos && presentation !== 'guide'">{{ tag.source_pos }}</span>
            </div>
            <p v-if="tag.learning_note || tag.description">{{ tag.learning_note || tag.description }}</p>
          </article>
        </section>

          <slot name="context" />
          <slot v-if="summaryVisible !== false" name="summary" />

          <DictionaryGrammarBlock v-if="grammarBlock" :block="grammarBlock" />

          <DictionaryFormSelector
          v-if="lookup?.forms.length && (hasAvailableDictionaries || loading)"
          :forms="lookup.forms"
          :selected-form-id="lookup.selected_form_id"
          :unavailable-form-ids="unavailableFormIds"
          :disabled="loading"
          @select="handleFormSelect"
        />

        <DictionaryChoiceBar
          v-if="!loading && hasAvailableDictionaries && dictionaryOptions.length"
          class="dictionary-switcher"
          label="词典"
          :options="dictionaryOptions"
          :shortcut-keys="dictionaryShortcutKeys"
          :disabled="loading"
          @select="handleDictionarySelect"
        />

        <DictionaryChoiceBar
          v-if="occurrenceOptions.length > 1"
          label="词条"
          :options="occurrenceOptions"
          :shortcut-keys="occurrenceShortcutKeys"
          :disabled="loading"
          @select="handleOccurrenceSelect"
        />

        <div
          v-if="loading || (lookup && (hasAvailableDictionaries || !grammarBlock))"
          class="tooltip-section definitions"
          @click="handleDefinitionClick"
        >
          <div
            ref="definitionViewportRef"
            class="definition-viewport"
            :class="{ 'is-loading': loading }"
            :style="loading ? { height: loadingContentHeight } : undefined"
          >
            <LoadingSkeleton v-if="loading || entryLoading" class="definition-skeleton" variant="dictionary" />
            <div v-else-if="entryError" class="empty-state">{{ entryError }}</div>
            <template v-else>
              <section v-if="displayedEntry" class="dictionary-group">
                <article :key="displayedEntry.occurrence_id" class="dictionary-entry">
                  <div class="entry-body">
                    <DictionaryContent :entry="displayedEntry" @navigate="emit('navigate', $event)" />
                    <div v-if="managedLinkGroups(displayedEntry).length" class="managed-relations">
                      <details v-for="relationGroup in managedLinkGroups(displayedEntry)" :key="relationGroup.relation" class="relation-group" :open="relationGroup.links.length <= 6">
                        <summary><span>{{ relationLabel(relationGroup.relation) }}</span><span>{{ relationGroup.links.length }} 项</span></summary>
                        <div class="relation-list">
                          <button v-for="link in relationGroup.links" :key="`${link.relation}:${link.target}`" type="button" :data-relation="link.relation" @click="emit('navigate', link.target)">{{ link.label || link.target }}</button>
                        </div>
                      </details>
                    </div>
                  </div>
                </article>
              </section>
              <div v-else-if="!grammarBlock" class="empty-state">未找到「{{ activeForm?.display_form || sourceQuery }}」的词条。</div>
            </template>
          </div>
        </div>
      </div>
    </section>
  </Transition>
</template>

<style scoped>
.tooltip-panel { position: fixed; z-index: 1000; box-sizing: border-box; width: min(480px, calc(100vw - 24px)); overflow: auto; overscroll-behavior: contain; padding: 14px; background: var(--glass-bg); backdrop-filter: var(--glass-filter); border: 1px solid var(--glass-border); border-radius: var(--radius-md); box-shadow: var(--shadow-md); color: var(--text-primary); font: .88rem/1.55 var(--font-ui); overflow-wrap: anywhere; pointer-events: auto; scrollbar-gutter: stable; }
.tooltip-header { position: sticky; top: -14px; z-index: 3; display: flex; gap: 8px; align-items: flex-start; margin: -14px -14px 6px; padding: 14px 14px 10px; background: linear-gradient(180deg, color-mix(in srgb, var(--bg-primary) 94%, transparent) 0%, color-mix(in srgb, var(--bg-primary) 82%, transparent) 76%, transparent 100%); border-bottom: 1px solid color-mix(in srgb, var(--border-color) 65%, transparent); backdrop-filter: blur(18px); }
.tooltip-header :deep(.morphology-layout-toggle) { margin-left: auto; }
.tooltip-panel--docked { flex: 0 0 auto; overflow: visible; padding: 20px; border: 0; border-bottom: 1px solid #dce1e8; border-radius: 0; background: #fff; backdrop-filter: none; box-shadow: none; scrollbar-gutter: auto; }
.tooltip-panel--docked .tooltip-header { position: static; margin: 0 0 12px; padding: 0 0 12px; background: transparent; backdrop-filter: none; }
.tooltip-panel--docked .header-grid { grid-template-columns: minmax(0, 1fr) minmax(0, .85fr); gap: 10px; }
.tooltip-panel--docked .header-grid--triple { grid-template-columns: minmax(0, 1.08fr) minmax(0, .78fr) minmax(0, .78fr); gap: 10px; }
.tooltip-panel--docked .header-grid--single { grid-template-columns: minmax(0, 1fr); }
.dock-section-title { margin: 0 0 14px; color: var(--text-secondary); font: 600 13px/1.5 var(--font-ui); }
.header-grid { flex: 1; min-width: 0; display: grid; grid-template-columns: minmax(0, .9fr) minmax(130px, 1fr); gap: 10px; align-items: start; }
.header-grid--triple { grid-template-columns: minmax(0, 1.05fr) minmax(0, .82fr) minmax(0, .82fr); }
.header-grid--single { grid-template-columns: minmax(0, 1fr); }
.headword-block { min-width: 0; }
.headword-line { display: flex; flex-wrap: wrap; gap: 2px 4px; align-items: baseline; }
.headword-meta { display: flex; flex-wrap: wrap; gap: 4px 8px; margin-top: 2px; }
.back-button { display: grid; place-items: center; flex: 0 0 28px; padding: 0; line-height: 26px; }
.base-form { color: var(--accent-color); font: 700 1.25rem/1.35 var(--font-ja); }
.reading { color: var(--text-muted); font: .78rem var(--font-ja); }
.tooltip-kind { color: var(--text-muted); font: 700 .68rem var(--font-ui); }
.header-tag, .match-hint { display: inline-flex; align-items: center; border: 1px solid color-mix(in srgb, var(--border-color) 82%, transparent); border-radius: 4px; padding: 0 5px; color: var(--text-secondary); font: 700 .66rem/1.55 var(--font-ui); }
.header-tag[data-kind="usage"], .header-tag[data-kind="entry-kind"], .match-hint { background: var(--accent-light); color: var(--accent-color); }
.header-pos,
.header-syntax { min-width: 0; display: grid; gap: 2px; align-content: start; padding-left: 10px; border-left: 1px solid color-mix(in srgb, var(--border-color) 72%, transparent); color: var(--text-secondary); font: 600 .75rem/1.45 var(--font-ui); overflow-wrap: anywhere; }
.header-syntax__primary { color: var(--text-primary); font-weight: 600; }
.header-syntax__secondary { color: var(--text-muted); font-size: .71rem; font-weight: 500; }
.header-conjugation { color: var(--grammar-text, #1769aa); }
.tooltip-section { border-top: 1px solid var(--border-color); padding-top: 10px; margin-top: 6px; }
.tooltip-header + :deep(.dictionary-choice-bar) { margin-top: 0; padding-top: 9px; border-top: 0; }
.tooltip-header + :deep(.form-selector) { margin-top: 0; padding-top: 9px; border-top: 0; }
.tooltip-content[data-presentation="guide"] .guide-tag-list { display: grid; gap: 8px; margin: 8px 0; }
.tooltip-content[data-presentation="guide"] .guide-tag-item { padding: 8px 9px; border-left: 2px solid var(--accent-color); background: color-mix(in srgb, var(--accent-color) 5%, var(--bg-primary)); }
.tooltip-content[data-presentation="guide"] .guide-tag-item__heading { display: flex; flex-wrap: wrap; align-items: baseline; gap: 3px 8px; }
.tooltip-content[data-presentation="guide"] .guide-tag-item__heading strong { color: var(--text-primary); font-size: .78rem; }
.tooltip-content[data-presentation="guide"] .guide-tag-item__heading span { color: var(--text-muted); font-size: .66rem; }
.tooltip-content[data-presentation="guide"] .guide-tag-item p { margin: 3px 0 0; color: var(--text-secondary); font-size: .75rem; line-height: 1.5; }
.definition-viewport.is-loading { overflow: hidden; }
.definition-skeleton { height: 100%; }
.relation-list { display: flex; flex-wrap: wrap; gap: 6px; }
button { border: 1px solid var(--border-color); border-radius: 999px; padding: 3px 9px; background: var(--bg-card); color: var(--accent-color); cursor: pointer; }
button:hover, button.active { border-color: var(--accent-color); background: var(--accent-light); }
.dictionary-entry + .dictionary-entry { border-top: 1px dashed var(--border-color); margin-top: 12px; padding-top: 12px; }
.dictionary-group + .dictionary-group { margin-top: 14px; }
.dictionary-switcher { margin-top: 7px; }
.entry-meta { display: flex; justify-content: space-between; gap: 12px; margin-bottom: 6px; }
.entry-body { padding-top: 3px; }
.entry-meta span, .empty-state { color: var(--text-muted); font: .75rem var(--font-ui); }
.entry-meta .preferred-mark { margin-right: 4px; color: var(--accent-color); }
.relation-list { margin-top: 8px; }
.managed-relations { display: grid; gap: 8px; margin-top: 10px; padding-top: 9px; border-top: 1px dotted var(--border-color); }
.relation-group summary { display: flex; justify-content: space-between; margin-bottom: 4px; color: var(--text-muted); font: 700 .7rem var(--font-ui); cursor: pointer; }
.relation-list button[data-relation="antonym"] { color: var(--novelty-high-text); }
.relation-list button[data-relation="parent"], .relation-list button[data-relation="child"] { color: var(--text-secondary); }
.fade-enter-active, .fade-leave-active { transition: opacity .12s ease; }
.fade-enter-from, .fade-leave-to { opacity: 0; }
@media (max-width: 360px) { .header-grid, .header-grid--triple { grid-template-columns: minmax(0, 1fr); } .header-pos, .header-syntax { padding: 6px 0 0; border-top: 1px solid color-mix(in srgb, var(--border-color) 72%, transparent); border-left: 0; } }
</style>
