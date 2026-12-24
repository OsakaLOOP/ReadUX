<script setup lang="ts">
import { computed, ref, watch } from "vue";
import DictionaryExamples from "./DictionaryExamples.vue";
import {
  formatConfidencePercent,
  loadGrammarSenseOrder,
  orderGrammarBlockSenses,
  saveGrammarSenseOrder,
  type DictionaryGrammarBlockModel,
  type GrammarBlockSenseItem,
  type GrammarSenseOrder,
} from "../../reader/dictionaryGrammarBlock";
import "../../styles/dictionaries/generic.css";

const props = defineProps<{
  block: DictionaryGrammarBlockModel;
}>();

const senseOrder = ref<GrammarSenseOrder>(loadGrammarSenseOrder());
const expandedExampleIds = ref<Set<string>>(new Set());
const othersOpen = ref(false);

watch(
  () => props.block.key,
  () => {
    expandedExampleIds.value = new Set();
    othersOpen.value = false;
  },
);

function setOrder(next: GrammarSenseOrder) {
  senseOrder.value = next;
  saveGrammarSenseOrder(next);
}

function toggleSenseExample(senseId: string) {
  const next = new Set(expandedExampleIds.value);
  if (next.has(senseId)) {
    next.delete(senseId);
  } else {
    next.add(senseId);
  }
  expandedExampleIds.value = next;
}

const escapeHtml = (text: string) =>
  text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");

function toDictionaryExamples(items: { ja: string; zh: string }[]) {
  return items.map((ex) => ({
    source: { lang: "ja", html: escapeHtml(ex.ja) },
    translation: ex.zh ? { lang: "zh-CN", html: escapeHtml(ex.zh) } : null,
    note: null,
  }));
}

const primarySense = computed<GrammarBlockSenseItem | null>(() => {
  if (!props.block.senses.length) return null;
  return (
    props.block.senses.find((s) => s.senseId === props.block.primarySenseId)
    ?? props.block.senses[0]
  );
});

const otherSenses = computed<GrammarBlockSenseItem[]>(() => {
  if (props.block.displayMode !== "collapsed_others" || !primarySense.value) return [];
  const rest = props.block.senses.filter((s) => s.senseId !== primarySense.value!.senseId);
  return orderGrammarBlockSenses(rest, senseOrder.value, props.block.hasModelScores);
});

const orderedAllSenses = computed<GrammarBlockSenseItem[]>(() =>
  orderGrammarBlockSenses(props.block.senses, senseOrder.value, props.block.hasModelScores),
);

/**
 * 全展开态下的例句自适应折叠：
 * - 义项数 <= 3 时首项默认展开，其余点击展开；
 * - 义项数 >= 4 时全部默认折叠，按需点击行内按钮展开，控制首屏高度。
 */
function isExpandedSenseExampleVisible(sense: GrammarBlockSenseItem, idx: number): boolean {
  if (!sense.examples.length) return false;
  if (expandedExampleIds.value.has(sense.senseId)) return true;
  return orderedAllSenses.value.length <= 3 && idx === 0;
}

const notesCount = computed(
  () => props.block.usageNotes.length + props.block.contrastNotes.length,
);

const otherPreviewSummary = computed(() => {
  const names = otherSenses.value.slice(0, 3).map((s) => s.title);
  if (!names.length) return "其他用法";
  return otherSenses.value.length > 3
    ? `其他用法（${names.join("、")}等）`
    : `其他用法（${names.join("、")}）`;
});
</script>

<template>
  <section
    class="tooltip-section dict-grammar-block"
    lang="zh-CN"
    aria-label="语境语法词条"
  >
    <div class="dictionary-content dictionary-content--grammar">
      <!-- 块表头：词头 · 动态功能标题 + 品词/语体标签 + 状态/排序切换 -->
      <header class="dict-grammar-block__head">
        <div class="dict-grammar-block__title-row">
          <strong class="dict-grammar-block__form" lang="ja">{{ block.canonicalForm }}</strong>
          <span v-if="block.reading" class="dictionary-section__reading" lang="ja">【{{ block.reading }}】</span>
          <span v-if="block.headline" class="dict-grammar-block__headline">· {{ block.headline }}</span>
        </div>
        <div class="dict-grammar-block__meta-row">
          <div class="dict-grammar-block__tags">
            <span v-if="block.categoryLabel" class="dictionary-tag" data-kind="pos">{{ block.categoryLabel }}</span>
            <span v-if="block.registerLabel" class="dictionary-tag" data-kind="register">{{ block.registerLabel }}</span>
            <span
              v-if="block.resolutionKind === 'model_high_confidence' && block.primaryScore !== null"
              class="dict-grammar-block__badge dict-grammar-block__badge--score"
              title="当前语境匹配度"
            >{{ formatConfidencePercent(block.primaryScore) }}</span>
            <span
              v-else-if="block.resolutionKind === 'rule_deterministic'"
              class="dict-grammar-block__badge"
            >句中匹配</span>
          </div>

          <div
            v-if="block.displayMode === 'expanded_all' && block.hasModelScores"
            class="dict-grammar-block__order"
            role="group"
            aria-label="义项排序方式"
          >
            <button
              type="button"
              :class="{ active: senseOrder === 'confidence' }"
              :aria-pressed="senseOrder === 'confidence'"
              @click="setOrder('confidence')"
            >置信度序</button>
            <button
              type="button"
              :class="{ active: senseOrder === 'default' }"
              :aria-pressed="senseOrder === 'default'"
              @click="setOrder('default')"
            >默认序</button>
          </div>
        </div>
      </header>

      <!-- 可选紧凑语境补充（仅助词叠加栈或当前构式活用角色） -->
      <p v-if="block.stackSummary" class="dict-grammar-block__subnote">
        <span class="dict-grammar-block__subnote-label">叠加</span>
        <span>{{ block.stackSummary }}</span>
      </p>
      <p v-if="block.inflectionNote" class="dict-grammar-block__subnote">
        <span class="dict-grammar-block__subnote-label">活用</span>
        <span>{{ block.inflectionNote }}</span>
      </p>

      <!-- 形态 1：单义词条直展 -->
      <div v-if="block.displayMode === 'monosemous'" class="dict-grammar-block__mono">
        <div class="sense-gloss-group">{{ block.monosemousSummary }}</div>
        <div v-if="block.connections.length" class="sense-note">
          接续：{{ block.connections.join(" ／ ") }}
        </div>
        <DictionaryExamples
          v-if="block.examples.length"
          :examples="toDictionaryExamples(block.examples)"
        />
      </div>

      <!-- 形态 2：高置信 / 硬判默认折叠其他 -->
      <template v-else-if="block.displayMode === 'collapsed_others' && primarySense">
        <ol class="sense-tree">
          <li class="sense-node">
            <div class="sense-main">
              <span class="sense-marker dict-grammar-block__marker--primary">{{ primarySense.senseNumber }}</span>
              <div class="sense-content">
                <div class="sense-gloss-group">{{ primarySense.gloss }}</div>
                <div v-if="primarySense.connection || block.connections.length" class="sense-note">
                  接续：{{ primarySense.connection || block.connections[0] }}
                </div>
                <DictionaryExamples
                  v-if="primarySense.examples.length"
                  :examples="toDictionaryExamples(primarySense.examples)"
                />
              </div>
            </div>
          </li>
        </ol>

        <details
          v-if="otherSenses.length"
          class="dictionary-section relation-group dict-grammar-block__others"
          :open="othersOpen"
          @toggle="othersOpen = ($event.target as HTMLDetailsElement).open"
        >
          <summary>
            <span>{{ otherPreviewSummary }}</span>
            <span>{{ otherSenses.length }} 项</span>
          </summary>

          <div
            v-if="block.hasModelScores"
            class="dict-grammar-block__others-bar"
          >
            <div class="dict-grammar-block__order" role="group" aria-label="其他义项排序方式">
              <button
                type="button"
                :class="{ active: senseOrder === 'confidence' }"
                :aria-pressed="senseOrder === 'confidence'"
                @click="setOrder('confidence')"
              >置信度序</button>
              <button
                type="button"
                :class="{ active: senseOrder === 'default' }"
                :aria-pressed="senseOrder === 'default'"
                @click="setOrder('default')"
              >默认序</button>
            </div>
          </div>

          <ol class="sense-tree dict-grammar-block__others-list">
            <li v-for="sense in otherSenses" :key="sense.senseId" class="sense-node">
              <div class="sense-main">
                <span class="sense-marker dict-grammar-block__marker--secondary">{{ sense.senseNumber }}</span>
                <div class="sense-content">
                  <div class="dict-grammar-block__sense-row">
                    <span class="dict-grammar-block__sense-title">{{ sense.title }}</span>
                    <span
                      v-if="block.hasModelScores && sense.score !== null"
                      class="dict-grammar-block__score"
                    >{{ formatConfidencePercent(sense.score) }}</span>
                    <button
                      v-if="sense.examples.length"
                      type="button"
                      class="dict-grammar-block__ex-toggle"
                      @click="toggleSenseExample(sense.senseId)"
                    >{{ expandedExampleIds.has(sense.senseId) ? "收起例句" : "例句" }}</button>
                  </div>
                  <div class="sense-definition">{{ sense.gloss }}</div>
                  <div v-if="sense.connection" class="sense-note">接续：{{ sense.connection }}</div>
                  <DictionaryExamples
                    v-if="expandedExampleIds.has(sense.senseId) && sense.examples.length"
                    :examples="toDictionaryExamples(sense.examples)"
                  />
                </div>
              </div>
            </li>
          </ol>
        </details>
      </template>

      <!-- 形态 3：中低置信 / 未评分多义默认全展开 -->
      <ol v-else class="sense-tree">
        <li
          v-for="(sense, idx) in orderedAllSenses"
          :key="sense.senseId"
          class="sense-node"
          :class="{ 'dict-grammar-block__node--primary': sense.isPrimary }"
        >
          <div class="sense-main">
            <span
              class="sense-marker"
              :class="sense.isPrimary ? 'dict-grammar-block__marker--primary' : 'dict-grammar-block__marker--secondary'"
            >{{ sense.senseNumber }}</span>
            <div class="sense-content">
              <div class="dict-grammar-block__sense-row">
                <span class="dict-grammar-block__sense-title">{{ sense.title }}</span>
                <span
                  v-if="block.hasModelScores && sense.score !== null"
                  class="dict-grammar-block__score"
                >{{ formatConfidencePercent(sense.score) }}</span>
                <button
                  v-if="sense.examples.length"
                  type="button"
                  class="dict-grammar-block__ex-toggle"
                  @click="toggleSenseExample(sense.senseId)"
                >{{ isExpandedSenseExampleVisible(sense, idx) ? "收起" : "例句" }}</button>
              </div>
              <div class="sense-definition">{{ sense.gloss }}</div>
              <div v-if="sense.connection" class="sense-note">接续：{{ sense.connection }}</div>
              <DictionaryExamples
                v-if="isExpandedSenseExampleVisible(sense, idx)"
                :examples="toDictionaryExamples(sense.examples)"
              />
            </div>
          </div>
        </li>
      </ol>

      <!-- 底部折叠：用法与近义辨析（含跨义项通用接续） -->
      <details
        v-if="notesCount > 0 || (block.displayMode === 'expanded_all' && block.connections.length > 0)"
        class="dictionary-section relation-group dict-grammar-block__notes"
      >
        <summary>
          <span>用法与辨析</span>
          <span>{{ notesCount || block.connections.length }} 项</span>
        </summary>
        <div class="dict-grammar-block__notes-body">
          <div v-if="block.displayMode === 'expanded_all' && block.connections.length" class="dict-grammar-block__note-item">
            <span class="dict-grammar-block__note-badge">接续</span>
            <span>{{ block.connections.join(" ／ ") }}</span>
          </div>
          <div
            v-for="(note, idx) in block.usageNotes"
            :key="`u:${idx}`"
            class="dict-grammar-block__note-item"
          >
            <span class="dict-grammar-block__note-badge">用法</span>
            <span>{{ note }}</span>
          </div>
          <div
            v-for="(note, idx) in block.contrastNotes"
            :key="`c:${idx}`"
            class="dict-grammar-block__note-item"
          >
            <span class="dict-grammar-block__note-badge dict-grammar-block__note-badge--contrast">辨析</span>
            <span>{{ note }}</span>
          </div>
        </div>
      </details>
    </div>
  </section>
</template>

<style scoped>
.dict-grammar-block {
  border-top: 1px solid var(--border-color);
  padding-top: 10px;
  margin-top: 6px;
}

.dict-grammar-block__head {
  display: grid;
  gap: 5px;
  margin-bottom: 8px;
}

.dict-grammar-block__title-row {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 2px 6px;
  min-width: 0;
}

.dict-grammar-block__form {
  color: var(--accent-color);
  font: 700 0.98rem/1.4 var(--font-ja);
}

.dict-grammar-block__headline {
  color: var(--text-primary);
  font: 600 0.88rem/1.45 var(--font-zh);
}

.dict-grammar-block__meta-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  min-width: 0;
}

.dict-grammar-block__tags {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
}

.dict-grammar-block__badge {
  display: inline-flex;
  align-items: center;
  border-radius: 4px;
  padding: 0 5px;
  background: var(--accent-light);
  color: var(--accent-color);
  font: 600 0.66rem/1.55 var(--font-ui);
  font-variant-numeric: tabular-nums;
}

.dict-grammar-block__order {
  display: inline-flex;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  overflow: hidden;
  flex-shrink: 0;
}

.dict-grammar-block__order button {
  border: 0;
  border-radius: 0;
  padding: 2px 8px;
  background: transparent;
  color: var(--text-muted);
  font: 600 0.68rem/1.4 var(--font-ui);
  cursor: pointer;
}

.dict-grammar-block__order button + button {
  border-left: 1px solid var(--border-color);
}

.dict-grammar-block__order button.active {
  background: var(--accent-light);
  color: var(--accent-color);
}

.dict-grammar-block__subnote {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 6px;
  margin: 0 0 7px;
  color: var(--dictionary-muted);
  font: 0.76rem/1.5 var(--font-zh);
}

.dict-grammar-block__subnote-label {
  flex: none;
  border: 1px solid var(--border-color);
  border-radius: 4px;
  padding: 0 4px;
  font: 700 0.64rem/1.45 var(--font-ui);
}

.dict-grammar-block__mono {
  display: grid;
  gap: 4px;
}

.dict-grammar-block__marker--primary {
  background: var(--accent-color);
  color: #ffffff;
}

.dict-grammar-block__marker--secondary {
  border: 1px solid var(--border-color);
  background: transparent;
  color: var(--dictionary-muted);
}

.dict-grammar-block__node--primary {
  padding-left: 6px;
  border-left: 2px solid color-mix(in srgb, var(--accent-color) 55%, transparent);
}

.dict-grammar-block__sense-row {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 4px 6px;
  min-width: 0;
}

.dict-grammar-block__sense-title {
  color: var(--text-primary);
  font: 650 0.9rem/1.45 var(--font-zh);
}

.dict-grammar-block__score {
  color: var(--accent-color);
  font: 600 0.7rem/1.3 var(--font-ui);
  font-variant-numeric: tabular-nums;
}

.dict-grammar-block__ex-toggle {
  margin-left: auto;
  border: 1px solid color-mix(in srgb, var(--border-color) 82%, transparent);
  border-radius: 999px;
  padding: 1px 7px;
  background: transparent;
  color: var(--dictionary-muted);
  font: 500 0.66rem/1.4 var(--font-ui);
  cursor: pointer;
}

.dict-grammar-block__ex-toggle:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.dict-grammar-block__others summary,
.dict-grammar-block__notes summary {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  color: var(--dictionary-muted);
  font: 700 0.72rem/1.45 var(--font-ui);
  cursor: pointer;
}

.dict-grammar-block__others-bar {
  display: flex;
  justify-content: flex-end;
  margin: 6px 0 8px;
}

.dict-grammar-block__others-list {
  margin-top: 8px;
  gap: 9px;
}

.dict-grammar-block__notes-body {
  display: grid;
  gap: 6px;
  margin-top: 7px;
}

.dict-grammar-block__note-item {
  display: flex;
  align-items: baseline;
  gap: 6px;
  color: var(--dictionary-secondary);
  font: 0.78rem/1.55 var(--font-zh);
}

.dict-grammar-block__note-badge {
  flex: none;
  border-radius: 4px;
  padding: 0 5px;
  background: var(--accent-light);
  color: var(--accent-color);
  font: 700 0.64rem/1.5 var(--font-ui);
}

.dict-grammar-block__note-badge--contrast {
  background: color-mix(in srgb, var(--bg-secondary) 88%, transparent);
  color: var(--dictionary-muted);
  border: 1px solid var(--border-color);
}
</style>
