<script setup lang="ts">
import { computed } from "vue";
import type { CharRange, ConstructionPresentationView } from "../../reader/construction/model";
import { splitMixedCjkSegments, type CjkSegment } from "../../reader/construction/cjkText";
import DictionaryExamples from "../dictionary/DictionaryExamples.vue";

const props = withDefaults(
  defineProps<{
    view: ConstructionPresentationView;
    mode?: "panel" | "modal";
  }>(),
  { mode: "panel" },
);

const emit = defineEmits<{
  focusRange: [range: CharRange];
  hoverRanges: [ranges: CharRange[] | null];
}>();

const jaHints = computed<string[]>(() => {
  const hints: string[] = [];
  for (const tok of props.view.compositionTokens) {
    if (tok.kind === "slot" && tok.text) hints.push(tok.text);
  }
  if (/[\u3040-\u30ff〜～]/.test(props.view.canonicalForm) && !/[（(＋]/.test(props.view.canonicalForm)) {
    hints.push(props.view.canonicalForm);
  }
  return hints;
});

function segmentsFor(text: string): CjkSegment[] {
  return splitMixedCjkSegments(text, jaHints.value);
}

const escapeHtml = (text: string) =>
  text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");

const formattedExamples = computed(() =>
  props.view.examples.slice(0, 2).map((example) => ({
    source: { lang: "ja", html: escapeHtml(example.ja) },
    translation: example.zh ? { lang: "zh-CN", html: escapeHtml(example.zh) } : null,
  })),
);
</script>

<template>
  <article class="construction-entry" :class="{ 'construction-entry--modal': mode === 'modal' }" lang="zh-CN">
    <!-- 句中构成：单行交互片段，悬停联动高亮正文对应区间，点击切至该成分查询 -->
    <div v-if="view.compositionTokens.length" class="construction-entry__composition" aria-label="句中构成">
      <template v-for="(tok, idx) in view.compositionTokens" :key="`ct:${idx}:${tok.text}`">
        <button
          v-if="tok.kind === 'slot' && tok.range"
          type="button"
          class="construction-chip"
          :class="{ 'construction-chip--skeleton': tok.role === 'skeleton' }"
          @mouseenter="emit('hoverRanges', [tok.range])"
          @mouseleave="emit('hoverRanges', null)"
          @click="emit('focusRange', tok.range)"
        >
          <span lang="ja">{{ tok.text }}</span>
        </button>
        <span v-else-if="tok.kind === 'slot'" class="construction-chip construction-chip--static" lang="ja">
          {{ tok.text }}
        </span>
        <span v-else class="construction-sep" aria-hidden="true">{{ tok.text }}</span>
      </template>
    </div>

    <!-- 当前活用形句法作用（仅在构式具备匹配活用变体说明时展示） -->
    <div
      v-if="view.inflectionDetail?.syntaxRole"
      class="construction-inflection-role"
      aria-label="当前活用形态"
    >
      <span class="construction-inflection-role__badge" lang="zh-CN">{{ view.inflectionDetail.formTitle }}</span>
      <span class="construction-inflection-role__text">
        <span v-for="(seg, idx) in segmentsFor(view.inflectionDetail.syntaxRole)" :key="`cir:${idx}`" :lang="seg.lang">{{ seg.text }}</span>
      </span>
    </div>

    <!-- 本句释义 -->
    <p v-if="view.summaryText" class="construction-entry__summary">
      <span v-for="(seg, idx) in segmentsFor(view.summaryText)" :key="`sum:${idx}`" :lang="seg.lang">{{ seg.text }}</span>
    </p>

    <!-- 多义未消歧时才附单字「候选」标签与折叠备选义项 -->
    <template v-if="view.isAmbiguous">
      <p class="construction-entry__status">候选</p>
      <details v-if="mode === 'panel' && view.candidateSenses.length" class="construction-entry__candidates">
        <summary>其他可能义项</summary>
        <div v-for="cand in view.candidateSenses" :key="cand.id" class="construction-entry__cand-item">
          <strong lang="zh-CN">{{ cand.title }}</strong>
          <span>
            <span v-for="(seg, idx) in segmentsFor(cand.summary)" :key="`csum:${cand.id}:${idx}`" :lang="seg.lang">{{ seg.text }}</span>
          </span>
        </div>
      </details>
    </template>

    <!-- 以下明细仅在固定侧栏/抽屉（panel）展示，悬浮气泡（modal）省略 -->
    <template v-if="mode === 'panel'">
      <section v-if="view.connections.length" class="construction-section">
        <div class="construction-section__label">接续</div>
        <ul class="construction-conn-list">
          <li
            v-for="conn in view.connections"
            :key="conn.id"
            class="construction-conn-item"
            :class="{ 'construction-conn-item--matched': conn.matched }"
          >
            <span v-for="(seg, idx) in segmentsFor(conn.text)" :key="`conn:${conn.id}:${idx}`" :lang="seg.lang">{{ seg.text }}</span>
          </li>
        </ul>
      </section>

      <section v-if="view.contextualUsage || view.usageNotes.length" class="construction-section">
        <div class="construction-section__label">用法</div>
        <p v-if="view.contextualUsage" class="construction-note construction-note--contextual">
          <span v-for="(seg, sIdx) in segmentsFor(view.contextualUsage)" :key="`cu:${sIdx}`" :lang="seg.lang">{{ seg.text }}</span>
        </p>
        <p v-for="(note, idx) in view.usageNotes" :key="`u:${idx}`" class="construction-note">
          <span v-for="(seg, sIdx) in segmentsFor(note)" :key="`un:${idx}:${sIdx}`" :lang="seg.lang">{{ seg.text }}</span>
        </p>
      </section>

      <section v-if="view.contrastNotes.length" class="construction-section">
        <div class="construction-section__label">辨析</div>
        <p v-for="(note, idx) in view.contrastNotes" :key="`c:${idx}`" class="construction-note">
          <span v-for="(seg, sIdx) in segmentsFor(note)" :key="`cn:${idx}:${sIdx}`" :lang="seg.lang">{{ seg.text }}</span>
        </p>
      </section>

      <section v-if="formattedExamples.length" class="construction-section">
        <div class="construction-section__label">例句</div>
        <DictionaryExamples :examples="formattedExamples" />
      </section>

      <div v-if="view.relatedLinks.length" class="construction-related">
        <button
          v-for="rel in view.relatedLinks"
          :key="rel.globalKey"
          type="button"
          class="construction-related__btn"
          @mouseenter="emit('hoverRanges', [rel.anchorRange])"
          @mouseleave="emit('hoverRanges', null)"
          @click="emit('focusRange', rel.anchorRange)"
        >
          <span class="construction-related__label" lang="zh-CN">{{ rel.relationLabel }}</span>
          <span class="construction-related__form">
            <span v-for="(seg, idx) in segmentsFor(rel.canonicalForm)" :key="`relcf:${rel.globalKey}:${idx}`" :lang="seg.lang">{{ seg.text }}</span>
          </span>
          <span class="construction-related__arrow" aria-hidden="true">→</span>
        </button>
      </div>
    </template>
  </article>
</template>

<style scoped>
.construction-entry {
  display: grid;
  gap: 8px;
  font-family: var(--font-zh);
}

.construction-entry :lang(zh-CN),
.construction-entry :lang(zh) {
  font-family: var(--font-zh);
}

.construction-entry :lang(ja) {
  font-family: var(--font-ja);
}

.construction-entry--modal {
  gap: 6px;
}

.construction-entry p {
  margin: 0;
}

.construction-entry__composition {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}

.construction-chip {
  display: inline-flex;
  align-items: center;
  max-width: 100%;
  padding: 2px 7px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: var(--bg-subtle, #f7f9fc);
  color: var(--text-primary);
  font: 500 12.5px/1.4 var(--font-ja);
  cursor: pointer;
  transition: border-color 120ms ease, background-color 120ms ease;
  text-align: left;
  overflow-wrap: anywhere;
}

.construction-chip:hover {
  border-color: var(--accent-color);
  background: color-mix(in srgb, var(--accent-color) 8%, #fff);
}

.construction-chip--skeleton {
  border-color: color-mix(in srgb, var(--accent-color) 42%, var(--border-color));
  background: color-mix(in srgb, var(--accent-color) 8%, #fff);
  color: var(--accent-color);
  font-weight: 600;
}

.construction-chip--static {
  cursor: default;
}

.construction-sep {
  color: var(--text-muted);
  font-size: 12px;
  user-select: none;
}

.construction-entry__summary {
  color: var(--text-primary);
  font: 13px/1.68 var(--font-zh);
}

.construction-entry__status {
  width: fit-content;
  border: 1px solid var(--glass-border);
  border-radius: 4px;
  padding: 1px 5px;
  color: var(--text-muted);
  font-size: 11px;
}

.construction-entry__candidates {
  color: var(--text-secondary);
  font-size: 12px;
}

.construction-entry__candidates summary {
  cursor: pointer;
  color: var(--text-muted);
}

.construction-entry__cand-item {
  display: grid;
  gap: 2px;
  margin-top: 6px;
  padding-left: 8px;
  border-left: 2px solid var(--border-color);
}

.construction-entry__cand-item strong {
  color: var(--text-primary);
  font-weight: 600;
}

.construction-section {
  display: grid;
  gap: 4px;
  padding-top: 4px;
}

.construction-section__label {
  color: var(--text-muted);
  font: 600 11.5px/1.4 var(--font-ui);
}

.construction-conn-list {
  display: grid;
  gap: 4px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.construction-conn-item {
  padding: 2px 0 2px 8px;
  border-left: 2px solid transparent;
  color: var(--text-secondary);
  font: 12.5px/1.55 var(--font-zh);
}

.construction-conn-item--matched {
  border-left-color: var(--accent-color);
  color: var(--text-primary);
  font-weight: 500;
}

.construction-note {
  color: var(--text-secondary);
  font: 12.5px/1.62 var(--font-zh);
}

.construction-note--contextual {
  padding-left: 8px;
  border-left: 2px solid var(--accent-color);
  color: var(--text-primary);
}

.construction-inflection-role {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 6px;
  padding: 5px 8px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-subtle, #f7f9fc);
  font: 12px/1.55 var(--font-zh);
  color: var(--text-secondary);
}

.construction-inflection-role__badge {
  flex: 0 0 auto;
  padding: 0 5px;
  border-radius: 4px;
  background: color-mix(in srgb, var(--accent-color) 11%, transparent);
  color: var(--accent-color);
  font: 600 11px/1.55 var(--font-ui);
  white-space: nowrap;
}

.construction-inflection-role__text {
  min-width: 0;
  overflow-wrap: anywhere;
}

.construction-related {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  padding-top: 4px;
  border-top: 1px solid color-mix(in srgb, var(--border-color) 70%, transparent);
}

.construction-related__btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
  padding: 3px 8px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: transparent;
  color: var(--text-secondary);
  font: 12px/1.4 var(--font-ui);
  cursor: pointer;
  transition: border-color 120ms ease, color 120ms ease;
}

.construction-related__btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.construction-related__label {
  color: var(--text-muted);
}

.construction-related__form {
  color: var(--text-primary);
  font-family: var(--font-zh);
  font-weight: 500;
}

.construction-related__arrow {
  color: var(--accent-color);
}
</style>
