<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { ChevronDown, ChevronUp, GripVertical, Trash2, Upload } from "@lucide/vue";
import type { DictionarySettings } from "../../types";
import ReaderSurface from "../reader/ReaderSurface.vue";
import RuntimePacksSection from "../settings/RuntimePacksSection.vue";
import { isWebWasmMode } from "../../services/runtime";
import {
  fetchDevResourcesSummary,
  getMountedDictsSnapshot,
  mountDevKdict,
  subscribeWebDriver,
  unmountKdict,
  uploadKdictFile,
  type WebMountedDict,
} from "../../services/webWasmDriver";
import {
  dictionaryShortcutKeyOptions,
  dictionaryShortcutSettings,
  setDictionaryShortcut,
  shortcutKeyLabel,
  type DictionaryShortcutSettings,
} from "../../composables/useDictionaryShortcuts";

const props = defineProps<{
  show: boolean;
  settings: DictionarySettings;
}>();

const emit = defineEmits<{
  close: [];
  reorder: [order: string[]];
  dictionariesChanged: [];
  packsChanged: [];
}>();

const activeTab = ref<"dictionaries" | "packs">("dictionaries");

const orderedDictionaries = ref<string[]>([]);
const draggedDictionary = ref<string | null>(null);
const dragInsertIndex = ref<number | null>(null);
let dragPointerId: number | null = null;
const mountedWebDicts = ref<WebMountedDict[]>(isWebWasmMode ? getMountedDictsSnapshot() : []);
const webDictUploading = ref(false);
const webDictError = ref("");
const webDictFileInput = ref<HTMLInputElement | null>(null);
const devDictCandidates = ref<Array<{ name: string; size: number }>>([]);
const unsubscribeDriver = isWebWasmMode
  ? subscribeWebDriver(() => {
      mountedWebDicts.value = getMountedDictsSnapshot();
    })
  : null;

watch(
  () => props.show,
  (open) => {
    if (open && isWebWasmMode && devDictCandidates.value.length === 0) {
      void fetchDevResourcesSummary().then((summary) => {
        if (summary?.dicts) devDictCandidates.value = summary.dicts;
      });
    }
  },
  { immediate: true },
);

async function handleMountDevDict(name: string) {
  webDictUploading.value = true;
  webDictError.value = "";
  try {
    mountedWebDicts.value = await mountDevKdict(name);
    emit("dictionariesChanged");
  } catch (error) {
    webDictError.value = error instanceof Error ? error.message : String(error);
  } finally {
    webDictUploading.value = false;
  }
}

async function handleUploadKdict(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (!file) return;
  webDictUploading.value = true;
  webDictError.value = "";
  try {
    mountedWebDicts.value = await uploadKdictFile(file);
    emit("dictionariesChanged");
  } catch (error) {
    webDictError.value = error instanceof Error ? error.message : String(error);
  } finally {
    webDictUploading.value = false;
  }
}

async function handleRemoveWebDict(bundleId: string) {
  webDictError.value = "";
  try {
    mountedWebDicts.value = await unmountKdict(bundleId);
    emit("dictionariesChanged");
  } catch (error) {
    webDictError.value = error instanceof Error ? error.message : String(error);
  }
}

watch(
  () => props.settings,
  (settings) => {
    orderedDictionaries.value = settings.dictionary_order.length
      ? [...settings.dictionary_order]
      : [...settings.available_dictionaries];
  },
  { immediate: true },
);

const hasDictionaries = computed(() => props.settings.available_dictionaries.length > 0);

function moveDictionary(dictionary: string, target: string) {
  if (dictionary === target) return;
  const order = [...orderedDictionaries.value];
  const from = order.indexOf(dictionary);
  const to = order.indexOf(target);
  if (from < 0 || to < 0) return;
  order.splice(from, 1);
  order.splice(to, 0, dictionary);
  orderedDictionaries.value = order;
  emit("reorder", order);
}

function moveByOffset(dictionary: string, offset: number) {
  const index = orderedDictionaries.value.indexOf(dictionary);
  const target = orderedDictionaries.value[index + offset];
  if (target) moveDictionary(dictionary, target);
}

function resetDrag() {
  draggedDictionary.value = null;
  dragInsertIndex.value = null;
  dragPointerId = null;
  window.removeEventListener("pointermove", handlePointerMove);
  window.removeEventListener("pointerup", handlePointerEnd);
  window.removeEventListener("pointercancel", resetDrag);
}

function handlePointerDown(dictionary: string, index: number, event: PointerEvent) {
  if (event.button !== 0) return;
  draggedDictionary.value = dictionary;
  dragInsertIndex.value = index;
  dragPointerId = event.pointerId;
  (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  window.addEventListener("pointermove", handlePointerMove);
  window.addEventListener("pointerup", handlePointerEnd);
  window.addEventListener("pointercancel", resetDrag);
  event.preventDefault();
}

function handlePointerMove(event: PointerEvent) {
  if (!draggedDictionary.value || event.pointerId !== dragPointerId) return;
  const rows = Array.from(document.querySelectorAll<HTMLElement>(".dictionary-list [data-dictionary-index]"));
  if (!rows.length) return;
  const insertion = rows.findIndex((row) => {
    const bounds = row.getBoundingClientRect();
    return event.clientY < bounds.top + bounds.height / 2;
  });
  dragInsertIndex.value = insertion < 0 ? rows.length : insertion;
}

function handlePointerEnd(event: PointerEvent) {
  if (event.pointerId !== dragPointerId) return;
  handleDrop();
}

function handleDrop() {
  const dictionary = draggedDictionary.value;
  const insertionIndex = dragInsertIndex.value;
  if (!dictionary || insertionIndex === null) {
    resetDrag();
    return;
  }
  const order = [...orderedDictionaries.value];
  const from = order.indexOf(dictionary);
  if (from < 0) {
    resetDrag();
    return;
  }
  order.splice(from, 1);
  const adjustedIndex = Math.max(0, Math.min(order.length, insertionIndex - (insertionIndex > from ? 1 : 0)));
  order.splice(adjustedIndex, 0, dictionary);
  resetDrag();
  if (order.every((item, index) => item === orderedDictionaries.value[index])) return;
  orderedDictionaries.value = order;
  emit("reorder", order);
}

function updateShortcut(name: keyof DictionaryShortcutSettings, event: Event) {
  setDictionaryShortcut(name, (event.target as HTMLSelectElement).value);
}

onBeforeUnmount(() => {
  resetDrag();
  unsubscribeDriver?.();
});
</script>

<template>
  <ReaderSurface :show="show" variant="modal" title="词典与语言资源" @close="emit('close')">
      <div class="settings-content">
        <div class="settings-tabs" role="tablist" aria-label="设置分类">
          <button
            type="button"
            role="tab"
            :aria-selected="activeTab === 'dictionaries'"
            :class="{ 'is-active': activeTab === 'dictionaries' }"
            @click="activeTab = 'dictionaries'"
          >词典与快捷键</button>
          <button
            type="button"
            role="tab"
            :aria-selected="activeTab === 'packs'"
            :class="{ 'is-active': activeTab === 'packs' }"
            @click="activeTab = 'packs'"
          >语言规则包与模型</button>
        </div>

        <RuntimePacksSection
          v-if="activeTab === 'packs'"
          :active="show && activeTab === 'packs'"
          @packs-changed="emit('packsChanged')"
        />

        <template v-else>
        <p class="settings-intro">拖动词典调整优先级。第一个词典为默认词典，查词浮层仍可切换到其他命中项。</p>
        <p v-if="!hasDictionaries" class="empty-state">尚未加载本地词典。</p>
        <ol v-else class="dictionary-list" aria-label="词典优先级">
          <li
            v-for="(dictionary, index) in orderedDictionaries"
            :key="dictionary"
            :data-dictionary-index="index"
            :class="{
              dragging: draggedDictionary === dictionary,
              'drop-before': draggedDictionary && dragInsertIndex === index,
              'drop-after': draggedDictionary && dragInsertIndex === orderedDictionaries.length && index === orderedDictionaries.length - 1,
            }"
          >
            <span
              class="drag-handle"
              :title="`拖动 ${dictionary} 调整优先级`"
              aria-hidden="true"
              @pointerdown="handlePointerDown(dictionary, index, $event)"
            ><GripVertical :size="17" aria-hidden="true" /></span>
            <span class="priority">{{ index + 1 }}</span>
            <span class="dictionary-name">
              <strong>{{ dictionary }}</strong>
              <span v-if="index === 0" class="default-badge">默认</span>
            </span>
            <div class="move-actions">
              <button type="button" :disabled="index === 0" :aria-label="`上移 ${dictionary}`" @click="moveByOffset(dictionary, -1)"><ChevronUp :size="17" :stroke-width="2.25" aria-hidden="true" /></button>
              <button type="button" :disabled="index === orderedDictionaries.length - 1" :aria-label="`下移 ${dictionary}`" @click="moveByOffset(dictionary, 1)"><ChevronDown :size="17" :stroke-width="2.25" aria-hidden="true" /></button>
            </div>
          </li>
        </ol>
        <section v-if="isWebWasmMode" class="web-dict-section" aria-labelledby="web-dict-heading">
          <div class="section-heading web-dict-header">
            <div>
              <h3 id="web-dict-heading">浏览器本地词典 (.kdict)</h3>
              <p>个人词典保存在当前浏览器 OPFS，不上传服务器；未挂载时使用内置开源回退。</p>
            </div>
            <input
              ref="webDictFileInput"
              class="sr-only-input"
              type="file"
              accept=".kdict"
              @change="handleUploadKdict"
            />
            <button
              type="button"
              class="web-dict-upload-btn"
              :disabled="webDictUploading"
              @click="webDictFileInput?.click()"
            >
              <Upload :size="14" aria-hidden="true" />
              <span>{{ webDictUploading ? "挂载中…" : "上传 .kdict" }}</span>
            </button>
          </div>
          <p v-if="webDictError" class="web-dict-error">{{ webDictError }}</p>
          <div v-if="devDictCandidates.length" class="web-dev-dicts">
            <span class="web-dev-label">本地词典挂载：</span>
            <button
              v-for="item in devDictCandidates"
              :key="item.name"
              type="button"
              class="web-dev-chip"
              :disabled="webDictUploading || mountedWebDicts.some((d) => d.fileName === item.name)"
              @click="void handleMountDevDict(item.name)"
            >
              {{ item.name }} ({{ (item.size / 1024 / 1024).toFixed(1) }} MB)
            </button>
          </div>
          <ul v-if="mountedWebDicts.length" class="web-dict-list">
            <li v-for="dict in mountedWebDicts" :key="dict.bundle_id">
              <div class="web-dict-meta">
                <strong>{{ dict.display_name }}</strong>
                <span>{{ dict.canonical_count.toLocaleString() }} 词条{{ dict.isFallback ? " · 内置开源回退" : ` · ${dict.fileName}` }}</span>
              </div>
              <button
                v-if="!dict.isFallback"
                type="button"
                class="web-dict-remove-btn"
                title="卸载此词典"
                @click="handleRemoveWebDict(dict.bundle_id)"
              >
                <Trash2 :size="14" aria-hidden="true" />
              </button>
            </li>
          </ul>
        </section>
        <section class="shortcut-settings" aria-labelledby="dictionary-shortcut-heading">
          <div class="section-heading">
            <h3 id="dictionary-shortcut-heading">悬浮快捷键</h3>
            <p>保持鼠标位置不动时循环气泡选项；同时显示表记和读音时，表记使用 Shift 组合键。</p>
          </div>
          <label>
            <span>切换词典</span>
            <span class="shortcut-control">
              <kbd v-if="dictionaryShortcutSettings.dictionaryKey">{{ shortcutKeyLabel(dictionaryShortcutSettings.dictionaryKey) }}</kbd>
              <select :value="dictionaryShortcutSettings.dictionaryKey" @change="updateShortcut('dictionaryKey', $event)">
                <option
                  v-for="option in dictionaryShortcutKeyOptions"
                  :key="option.value"
                  :value="option.value"
                  :disabled="Boolean(option.value && option.value === dictionaryShortcutSettings.choiceKey)"
                >{{ option.label }}</option>
              </select>
            </span>
          </label>
          <label>
            <span>切换表记／读音</span>
            <span class="shortcut-control">
              <kbd v-if="dictionaryShortcutSettings.choiceKey">{{ shortcutKeyLabel(dictionaryShortcutSettings.choiceKey) }}</kbd>
              <select :value="dictionaryShortcutSettings.choiceKey" @change="updateShortcut('choiceKey', $event)">
                <option
                  v-for="option in dictionaryShortcutKeyOptions"
                  :key="option.value"
                  :value="option.value"
                  :disabled="Boolean(option.value && option.value === dictionaryShortcutSettings.dictionaryKey)"
                >{{ option.label }}</option>
              </select>
            </span>
          </label>
        </section>
        </template>
      </div>
  </ReaderSurface>
</template>

<style scoped>
.settings-content { min-height: 0; overflow-y: auto; padding: 16px 18px 20px; }
.settings-tabs { display: inline-grid; grid-template-columns: repeat(2, minmax(0, auto)); gap: 4px; margin-bottom: 14px; padding: 3px; border: 1px solid var(--border-color); border-radius: 8px; background: var(--bg-secondary); }
.settings-tabs button { height: 28px; padding: 0 12px; border: 0; border-radius: 6px; background: transparent; color: var(--text-secondary); font: 600 .78rem var(--font-ui); cursor: pointer; white-space: nowrap; }
.settings-tabs button.is-active { background: var(--bg-card); color: var(--text-primary); box-shadow: 0 1px 2px rgba(0,0,0,.06); }
.settings-intro { margin-top: 0; }
p { margin-top: 4px; color: var(--text-secondary); font-size: .82rem; }
.dictionary-list { display: grid; gap: 8px; margin-top: 10px; padding: 0; list-style: none; }
.dictionary-list li { position: relative; display: grid; grid-template-columns: 24px 24px minmax(0, 1fr) 64px; align-items: center; gap: 9px; min-height: 48px; padding: 8px 9px; border: 1px solid var(--border-color); border-radius: var(--radius-sm); background: var(--bg-card); transition: border-color .12s ease, background-color .12s ease, transform .12s ease; }
.dictionary-list li.dragging { opacity: .46; transform: scale(.985); }
.dictionary-list li.drop-before::before,
.dictionary-list li.drop-after::after { content: ""; position: absolute; z-index: 2; right: 8px; left: 8px; height: 2px; border-radius: 999px; background: var(--accent-color); box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent-light) 82%, transparent); }
.dictionary-list li.drop-before::before { top: -5px; }
.dictionary-list li.drop-after::after { bottom: -5px; }
.drag-handle { display: grid; width: 24px; height: 30px; place-items: center; border-radius: 6px; color: var(--text-muted); cursor: grab; touch-action: none; user-select: none; }
.drag-handle:hover { background: var(--bg-secondary); color: var(--accent-color); }
.drag-handle:active { cursor: grabbing; }
.priority { display: grid; width: 20px; height: 20px; place-items: center; border-radius: 50%; background: var(--bg-secondary); color: var(--text-muted); font: 700 .68rem var(--font-ui); }
.dictionary-name { display: flex; min-width: 0; align-items: center; gap: 8px; }
strong { min-width: 0; overflow: hidden; color: var(--text-primary); font-size: .85rem; text-overflow: ellipsis; white-space: nowrap; }
.default-badge { padding: 2px 7px; border-radius: 999px; background: var(--accent-light); color: var(--accent-color); font: 700 .68rem var(--font-ui); }
.move-actions { display: inline-grid; grid-template-columns: repeat(2, 30px); gap: 4px; }
.move-actions button { display: grid; width: 30px; height: 30px; place-items: center; border: 1px solid var(--border-color); border-radius: 7px; padding: 0; background: transparent; color: var(--text-secondary); line-height: 0; cursor: pointer; }
.move-actions button svg { display: block; }
.move-actions button:hover:not(:disabled) { border-color: var(--accent-color); color: var(--accent-color); }
.move-actions button:disabled { opacity: .35; cursor: not-allowed; }
.empty-state { margin-top: 10px; }
.shortcut-settings { display: grid; gap: 9px; margin-top: 18px; padding-top: 16px; border-top: 1px solid var(--border-color); }
.section-heading { margin-bottom: 2px; }
h3 { color: var(--text-primary); font-size: .9rem; }
.shortcut-settings label { display: flex; align-items: center; justify-content: space-between; gap: 14px; color: var(--text-secondary); font-size: .82rem; }
.shortcut-control { display: flex; align-items: center; gap: 7px; }
.shortcut-control select { min-width: 92px; height: 32px; border: 1px solid var(--border-color); border-radius: 6px; padding: 0 28px 0 9px; background: var(--bg-card); color: var(--text-primary); font: .78rem var(--font-ui); }
kbd { min-width: 22px; padding: 3px 6px 4px; border: 1px solid color-mix(in srgb, var(--border-color) 88%, var(--text-muted)); border-bottom-width: 2px; border-radius: 5px; background: var(--bg-card); color: var(--text-secondary); font: 700 .68rem/1 var(--font-ui); text-align: center; box-shadow: 0 1px 0 color-mix(in srgb, var(--border-color) 55%, transparent); }
.web-dict-section { display: grid; gap: 10px; margin-top: 18px; padding-top: 16px; border-top: 1px solid var(--border-color); }
.web-dict-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
.sr-only-input { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
.web-dict-upload-btn { display: inline-flex; align-items: center; gap: 6px; flex-shrink: 0; height: 32px; padding: 0 12px; border: 1px solid var(--accent-color); border-radius: 8px; background: var(--accent-light); color: var(--accent-color); font: 600 .78rem var(--font-ui); cursor: pointer; white-space: nowrap; }
.web-dict-upload-btn:disabled { opacity: .6; cursor: progress; }
.web-dict-error { margin: 0; color: #b42318; font-size: .78rem; }
.web-dict-list { display: grid; gap: 6px; margin: 0; padding: 0; list-style: none; }
.web-dict-list li { display: flex; align-items: center; justify-content: space-between; gap: 10px; min-width: 0; padding: 8px 10px; border: 1px solid var(--border-color); border-radius: var(--radius-sm); background: var(--bg-card); }
.web-dict-meta { display: grid; gap: 2px; min-width: 0; }
.web-dict-meta span { overflow: hidden; color: var(--text-secondary); font-size: .74rem; text-overflow: ellipsis; white-space: nowrap; }
.web-dict-remove-btn { display: grid; width: 28px; height: 28px; flex-shrink: 0; place-items: center; border: 1px solid var(--border-color); border-radius: 6px; background: transparent; color: var(--text-secondary); cursor: pointer; }
.web-dict-remove-btn:hover { border-color: #b42318; color: #b42318; }
.web-dev-dicts { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.web-dev-label { color: var(--text-secondary); font-size: .76rem; }
.web-dev-chip { height: 26px; padding: 0 9px; border: 1px solid var(--border-color); border-radius: 999px; background: var(--bg-secondary); color: var(--text-primary); font: 500 .73rem var(--font-ui); cursor: pointer; white-space: nowrap; }
.web-dev-chip:hover:not(:disabled) { border-color: var(--accent-color); color: var(--accent-color); }
.web-dev-chip:disabled { opacity: .5; cursor: default; }
@media (max-width: 420px) { .shortcut-settings label { align-items: flex-start; flex-direction: column; gap: 6px; } .shortcut-control { width: 100%; } .shortcut-control select { flex: 1; } .web-dict-header { flex-direction: column; } }
</style>
