<script setup lang="ts">
import { computed, shallowRef, watch } from "vue";
import type {
  CharRange,
  GrammarBriefHint,
  GrammarPanelResolution,
} from "../../../reader/construction/model";
import { splitMixedCjkSegments, type CjkSegment } from "../../../reader/construction/cjkText";
import DictionaryExamples from "../../dictionary/DictionaryExamples.vue";

const props = defineProps<{
  resolution: GrammarPanelResolution;
}>();

const emit = defineEmits<{
  focusRange: [range: CharRange];
  hoverRanges: [ranges: CharRange[] | null];
  selectGrammar: [payload: { grammarKey: string; range: CharRange }];
  clearPin: [];
}>();

const showAllHints = shallowRef(false);

watch(
  () => [props.resolution.mode, props.resolution.full?.globalKey, props.resolution.allBriefHints.length],
  () => {
    showAllHints.value = false;
  },
);

const visibleHints = computed<GrammarBriefHint[]>(() =>
  showAllHints.value ? props.resolution.allBriefHints : props.resolution.briefHints,
);

const fullJaHints = computed<string[]>(() => {
  const full = props.resolution.full;
  if (!full) return [];
  const hints: string[] = [];
  for (const tok of full.compositionTokens) {
    if (tok.kind === "slot" && tok.text) hints.push(tok.text);
  }
  for (const layer of full.particleStack) {
    if (layer.surface) hints.push(layer.surface);
  }
  if (/[\u3040-\u30ff〜～]/.test(full.canonicalForm) && !/[（(＋]/.test(full.canonicalForm)) {
    hints.push(full.canonicalForm);
  }
  return hints;
});

function segmentsForFull(text: string): CjkSegment[] {
  return splitMixedCjkSegments(text, fullJaHints.value);
}

function segmentsForHint(text: string, hint: GrammarBriefHint): CjkSegment[] {
  const hints: string[] = [];
  if (hint.kind === "construction" && /[\u3040-\u30ff〜～]/.test(hint.headline) && !/[（(＋]/.test(hint.headline)) {
    hints.push(hint.headline);
  } else if (hint.headline.startsWith("→ ")) {
    hints.push(hint.headline.slice(2));
  }
  return splitMixedCjkSegments(text, hints);
}

const escapeHtml = (text: string) =>
  text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");

const formattedExamples = computed(() =>
  (props.resolution.full?.examples ?? []).slice(0, 2).map((example) => ({
    source: { lang: "ja", html: escapeHtml(example.ja) },
    translation: example.zh ? { lang: "zh-CN", html: escapeHtml(example.zh) } : null,
  })),
);

function handleHintClick(hint: GrammarBriefHint) {
  emit("hoverRanges", null);
  emit("selectGrammar", { grammarKey: hint.globalKey, range: hint.anchorRange });
}
</script>

<template>
  <section
    v-if="resolution.mode !== 'empty'"
    id="reader-grammar-panel"
    class="reader-grammar-panel"
    lang="zh-CN"
    aria-label="句级语法解说"
  >
    <div class="grammar-panel__bar">
      <h2 class="dock-section-title">语法</h2>
      <button
        v-if="resolution.pinned"
        type="button"
        class="grammar-panel__unpin"
        @click="emit('clearPin')"
      >
        返回
      </button>
    </div>

    <!-- 态 1：完整解释态 -->
    <article v-if="resolution.mode === 'full' && resolution.full" class="grammar-full">
      <header class="grammar-full__head">
        <div class="grammar-full__primary">
          <strong class="grammar-full__title" lang="zh-CN">{{ resolution.full.functionTitle }}</strong>
          <span class="grammar-full__canonical">
            <span
              v-for="(seg, idx) in segmentsForFull(resolution.full.canonicalForm)"
              :key="`cf:${idx}`"
              :lang="seg.lang"
            >{{ seg.text }}</span>
          </span>
        </div>
        <div v-if="resolution.full.metaLine || resolution.full.morphologyLine" class="grammar-full__meta">
          <span v-if="resolution.full.metaLine" class="grammar-full__category" lang="zh-CN">{{ resolution.full.metaLine }}</span>
          <span v-if="resolution.full.morphologyLine" class="grammar-full__morph">
            <span
              v-for="(seg, idx) in segmentsForFull(resolution.full.morphologyLine)"
              :key="`ml:${idx}`"
              :lang="seg.lang"
            >{{ seg.text }}</span>
          </span>
        </div>
      </header>

      <!-- 句中构成：交互芯片 -->
      <div
        v-if="resolution.full.compositionTokens.length"
        class="grammar-full__composition"
        aria-label="句中构成"
      >
        <template v-for="(tok, idx) in resolution.full.compositionTokens" :key="`ct:${idx}:${tok.text}`">
          <button
            v-if="tok.kind === 'slot' && tok.range"
            type="button"
            class="grammar-chip"
            :class="{ 'grammar-chip--skeleton': tok.role === 'skeleton' }"
            @mouseenter="emit('hoverRanges', [tok.range])"
            @mouseleave="emit('hoverRanges', null)"
            @click="emit('focusRange', tok.range)"
          >
            <span lang="ja">{{ tok.text }}</span>
          </button>
          <span v-else-if="tok.kind === 'slot'" class="grammar-chip grammar-chip--static" lang="ja">
            {{ tok.text }}
          </span>
          <span v-else class="grammar-sep" aria-hidden="true">{{ tok.text }}</span>
        </template>
      </div>

      <!-- 当前活用形句法作用（仅在构式具备匹配活用变体说明时展示） -->
      <div
        v-if="resolution.full.inflectionDetail?.syntaxRole"
        class="grammar-inflection-role"
        aria-label="当前活用形态"
      >
        <span class="grammar-inflection-role__badge" lang="zh-CN">{{ resolution.full.inflectionDetail.formTitle }}</span>
        <span class="grammar-inflection-role__text">
          <span
            v-for="(seg, idx) in segmentsForFull(resolution.full.inflectionDetail.syntaxRole)"
            :key="`ir:${idx}`"
            :lang="seg.lang"
          >{{ seg.text }}</span>
        </span>
      </div>

      <!-- 助词叠加栈逐层分解（2 层及以上功能助词时呈现） -->
      <div
        v-if="resolution.full.particleStack.length >= 2"
        class="grammar-stack"
        aria-label="助词叠加层次"
      >
        <span class="grammar-section__label">叠加层次</span>
        <div class="grammar-stack__layers">
          <template v-for="(layer, idx) in resolution.full.particleStack" :key="`pl:${idx}:${layer.surface}`">
            <span v-if="idx > 0" class="grammar-sep" aria-hidden="true">＋</span>
            <button
              type="button"
              class="grammar-stack__chip"
              @mouseenter="emit('hoverRanges', [layer.globalRange])"
              @mouseleave="emit('hoverRanges', null)"
              @click="emit('focusRange', layer.globalRange)"
            >
              <strong lang="ja">{{ layer.surface }}</strong>
              <span lang="zh-CN">{{ layer.role_label }}</span>
            </button>
          </template>
        </div>
      </div>

      <!-- 本句语境释义 -->
      <ol v-if="resolution.full.parallelSenses.length" class="grammar-full__parallel">
        <li v-for="sense in resolution.full.parallelSenses" :key="sense.id"
          :class="{ 'is-highlighted': sense.id === resolution.full.highlightedSenseId }">
          <strong>{{ sense.title }}</strong>
          <span v-for="(seg, idx) in segmentsForFull(sense.summary)" :key="idx" :lang="seg.lang">{{ seg.text }}</span>
        </li>
      </ol>
      <p v-else-if="resolution.full.summaryText" class="grammar-full__summary">
        <span
          v-for="(seg, idx) in segmentsForFull(resolution.full.summaryText)"
          :key="`sum:${idx}`"
          :lang="seg.lang"
        >{{ seg.text }}</span>
      </p>

      <!-- 多义候选折叠区 -->
      <template v-if="resolution.full.isAmbiguous && !resolution.full.parallelSenses.length">
        <p class="grammar-full__status">候选</p>
        <details v-if="resolution.full.candidateSenses.length" class="grammar-full__candidates">
          <summary>其他可能义项</summary>
          <div v-for="cand in resolution.full.candidateSenses" :key="cand.id" class="grammar-full__cand-item">
            <strong lang="zh-CN">{{ cand.title }}</strong>
            <span>
              <span
                v-for="(seg, idx) in segmentsForFull(cand.summary)"
                :key="`csum:${cand.id}:${idx}`"
                :lang="seg.lang"
              >{{ seg.text }}</span>
            </span>
          </div>
        </details>
      </template>

      <!-- 接续 -->
      <section v-if="resolution.full.connections.length" class="grammar-section">
        <div class="grammar-section__label">接续</div>
        <ul class="grammar-conn-list">
          <li
            v-for="conn in resolution.full.connections"
            :key="conn.id"
            class="grammar-conn-item"
            :class="{ 'grammar-conn-item--matched': conn.matched }"
          >
            <span
              v-for="(seg, idx) in segmentsForFull(conn.text)"
              :key="`conn:${conn.id}:${idx}`"
              :lang="seg.lang"
            >{{ seg.text }}</span>
          </li>
        </ul>
      </section>

      <!-- 用法 -->
      <section v-if="resolution.full.contextualUsage || resolution.full.usageNotes.length" class="grammar-section">
        <div class="grammar-section__label">用法</div>
        <p v-if="resolution.full.contextualUsage" class="grammar-note grammar-note--contextual">
          <span
            v-for="(seg, sIdx) in segmentsForFull(resolution.full.contextualUsage)"
            :key="`cu:${sIdx}`"
            :lang="seg.lang"
          >{{ seg.text }}</span>
        </p>
        <p v-for="(note, idx) in resolution.full.usageNotes" :key="`u:${idx}`" class="grammar-note">
          <span
            v-for="(seg, sIdx) in segmentsForFull(note)"
            :key="`un:${idx}:${sIdx}`"
            :lang="seg.lang"
          >{{ seg.text }}</span>
        </p>
      </section>

      <!-- 辨析 -->
      <section v-if="resolution.full.contrastNotes.length" class="grammar-section">
        <div class="grammar-section__label">辨析</div>
        <p v-for="(note, idx) in resolution.full.contrastNotes" :key="`c:${idx}`" class="grammar-note">
          <span
            v-for="(seg, sIdx) in segmentsForFull(note)"
            :key="`cn:${idx}:${sIdx}`"
            :lang="seg.lang"
          >{{ seg.text }}</span>
        </p>
      </section>

      <!-- 例句 -->
      <section v-if="formattedExamples.length" class="grammar-section">
        <div class="grammar-section__label">例句</div>
        <DictionaryExamples :examples="formattedExamples" />
      </section>

      <!-- 关联语法跳转 -->
      <div v-if="resolution.full.relatedLinks.length" class="grammar-related">
        <button
          v-for="rel in resolution.full.relatedLinks"
          :key="rel.globalKey"
          type="button"
          class="grammar-hint-btn"
          @mouseenter="emit('hoverRanges', [rel.anchorRange])"
          @mouseleave="emit('hoverRanges', null)"
          @click="emit('selectGrammar', { grammarKey: rel.globalKey, range: rel.anchorRange })"
        >
          <span class="grammar-hint__role" lang="zh-CN">{{ rel.relationLabel }}</span>
          <span class="grammar-hint__headline">
            <span
              v-for="(seg, idx) in segmentsForFull(rel.canonicalForm)"
              :key="`relcf:${rel.globalKey}:${idx}`"
              :lang="seg.lang"
            >{{ seg.text }}</span>
          </span>
          <span class="grammar-hint__arrow" aria-hidden="true">→</span>
        </button>
      </div>
    </article>

    <!-- 态 2：简要提示态（独立显示，或作为完整态下方的同位关联提示） -->
    <div v-if="visibleHints.length" class="grammar-brief" :class="{ 'grammar-brief--secondary': resolution.mode === 'full' }">
      <div v-if="resolution.mode === 'full'" class="grammar-section__label">相关语法</div>
      <div class="grammar-brief__list">
        <button
          v-for="hint in visibleHints"
          :key="hint.globalKey"
          type="button"
          class="grammar-hint-btn"
          @mouseenter="emit('hoverRanges', hint.highlightRanges)"
          @mouseleave="emit('hoverRanges', null)"
          @click="handleHintClick(hint)"
        >
          <span class="grammar-hint__role">
            <span
              v-for="(seg, idx) in segmentsForHint(hint.roleLabel, hint)"
              :key="`hr:${hint.globalKey}:${idx}`"
              :lang="seg.lang"
            >{{ seg.text }}</span>
          </span>
          <span class="grammar-hint__headline">
            <span
              v-for="(seg, idx) in segmentsForHint(hint.headline, hint)"
              :key="`hh:${hint.globalKey}:${idx}`"
              :lang="seg.lang"
            >{{ seg.text }}</span>
          </span>
          <span v-if="hint.targetSummary" class="grammar-hint__sub">
            <span
              v-for="(seg, idx) in segmentsForHint(hint.targetSummary, hint)"
              :key="`hs:${hint.globalKey}:${idx}`"
              :lang="seg.lang"
            >{{ seg.text }}</span>
          </span>
          <span class="grammar-hint__arrow" aria-hidden="true">→</span>
        </button>
      </div>
      <button
        v-if="!showAllHints && resolution.overflowCount > 0"
        type="button"
        class="grammar-brief__more"
        @click="showAllHints = true"
      >
        展开其余 {{ resolution.overflowCount }} 项
      </button>
    </div>
  </section>
</template>

<style scoped>
.reader-grammar-panel {
  display: grid;
  gap: 10px;
  padding: 18px 20px 20px;
  border-top: 1px solid #dce1e8;
  font-family: var(--font-zh);
}

.reader-grammar-panel :lang(zh-CN),
.reader-grammar-panel :lang(zh) {
  font-family: var(--font-zh);
}

.reader-grammar-panel :lang(ja) {
  font-family: var(--font-ja);
}

.grammar-panel__bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.dock-section-title {
  margin: 0;
  color: var(--text-muted);
  font: 600 13px/1.4 var(--font-ui);
}

.grammar-panel__unpin {
  padding: 2px 8px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: transparent;
  color: var(--text-secondary);
  font: 500 11.5px/1.4 var(--font-ui);
  cursor: pointer;
}

.grammar-panel__unpin:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.grammar-full {
  display: grid;
  gap: 9px;
}

.grammar-full p {
  margin: 0;
}

.grammar-full__head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px 14px;
}

.grammar-full__primary {
  display: grid;
  gap: 2px;
  min-width: 0;
}

.grammar-full__title {
  color: var(--text-primary);
  font: 600 15px/1.35 var(--font-zh);
  overflow-wrap: anywhere;
}

.grammar-full__canonical {
  color: var(--text-secondary);
  font: 500 13.5px/1.4 var(--font-zh);
  overflow-wrap: anywhere;
}

.grammar-full__meta {
  display: grid;
  gap: 2px;
  padding-left: 10px;
  border-left: 1px solid var(--border-color);
  min-width: 0;
}

.grammar-full__category {
  color: var(--text-secondary);
  font: 500 12px/1.4 var(--font-ui);
}

.grammar-full__morph {
  color: var(--text-muted);
  font: 400 12px/1.4 var(--font-zh);
  overflow-wrap: anywhere;
}

.grammar-full__composition {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}

.grammar-chip {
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
  text-align: left;
  overflow-wrap: anywhere;
  transition: border-color 120ms ease, background-color 120ms ease;
}

.grammar-chip:hover {
  border-color: var(--accent-color);
  background: color-mix(in srgb, var(--accent-color) 8%, #fff);
}

.grammar-chip--skeleton {
  border-color: color-mix(in srgb, var(--accent-color) 42%, var(--border-color));
  background: color-mix(in srgb, var(--accent-color) 8%, #fff);
  color: var(--accent-color);
  font-weight: 600;
}

.grammar-chip--static {
  cursor: default;
}

.grammar-sep {
  color: var(--text-muted);
  font-size: 12px;
  user-select: none;
}

.grammar-stack {
  display: grid;
  gap: 5px;
}

.grammar-stack__layers {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}

.grammar-stack__chip {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  max-width: 100%;
  padding: 2px 7px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: var(--bg-subtle, #f7f9fc);
  color: var(--text-primary);
  font: 400 11.5px/1.4 var(--font-ui);
  cursor: pointer;
}

.grammar-stack__chip strong {
  font: 600 12.5px/1.4 var(--font-ja);
  color: var(--accent-color);
}

.grammar-stack__chip:hover {
  border-color: var(--accent-color);
}

.grammar-full__parallel {
  padding-inline-start: 1.6em;
  margin: 0;
  line-height: 1.65;
  overflow-wrap: anywhere;
}
.grammar-full__parallel li { padding: 0.3em; }
.grammar-full__parallel strong { display: block; }
.grammar-full__parallel .is-highlighted {
  background: color-mix(in srgb, currentColor 8%, transparent);
  border-radius: 4px;
}

.grammar-full__summary {
  color: var(--text-primary);
  font: 13px/1.68 var(--font-zh);
}

.grammar-full__status {
  width: fit-content;
  border: 1px solid var(--glass-border);
  border-radius: 4px;
  padding: 1px 5px;
  color: var(--text-muted);
  font-size: 11px;
}

.grammar-full__candidates {
  color: var(--text-secondary);
  font-size: 12px;
}

.grammar-full__candidates summary {
  cursor: pointer;
  color: var(--text-muted);
}

.grammar-full__cand-item {
  display: grid;
  gap: 2px;
  margin-top: 6px;
  padding-left: 8px;
  border-left: 2px solid var(--border-color);
}

.grammar-section {
  display: grid;
  gap: 4px;
  padding-top: 2px;
}

.grammar-section__label {
  color: var(--text-muted);
  font: 600 11.5px/1.4 var(--font-ui);
}

.grammar-conn-list {
  display: grid;
  gap: 4px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.grammar-conn-item {
  padding: 2px 0 2px 8px;
  border-left: 2px solid transparent;
  color: var(--text-secondary);
  font: 12.5px/1.55 var(--font-zh);
}

.grammar-conn-item--matched {
  border-left-color: var(--accent-color);
  color: var(--text-primary);
}

.grammar-note {
  color: var(--text-secondary);
  font: 12.5px/1.6 var(--font-zh);
}

.grammar-note--contextual {
  padding-left: 8px;
  border-left: 2px solid var(--accent-color);
  color: var(--text-primary);
}

.grammar-inflection-role {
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

.grammar-inflection-role__badge {
  flex: 0 0 auto;
  padding: 0 5px;
  border-radius: 4px;
  background: color-mix(in srgb, var(--accent-color) 11%, transparent);
  color: var(--accent-color);
  font: 600 11px/1.55 var(--font-ui);
  white-space: nowrap;
}

.grammar-inflection-role__text {
  min-width: 0;
  overflow-wrap: anywhere;
}

.grammar-related,
.grammar-brief,
.grammar-brief__list {
  display: grid;
  gap: 6px;
}

.grammar-brief--secondary {
  padding-top: 8px;
  border-top: 1px dashed var(--border-color);
}

.grammar-hint-btn {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 5px;
  width: 100%;
  max-width: 100%;
  padding: 6px 9px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-subtle, #f7f9fc);
  color: var(--text-primary);
  font: 400 12.5px/1.45 var(--font-zh);
  text-align: left;
  cursor: pointer;
  transition: border-color 120ms ease, background-color 120ms ease;
}

.grammar-hint-btn:hover {
  border-color: var(--accent-color);
  background: color-mix(in srgb, var(--accent-color) 6%, #fff);
}

.grammar-hint__role {
  color: var(--accent-color);
  font-weight: 600;
  white-space: nowrap;
}

.grammar-hint__headline {
  color: var(--text-primary);
  font-family: var(--font-zh);
  overflow-wrap: anywhere;
}

.grammar-hint__sub {
  color: var(--text-muted);
  font-size: 11.5px;
  overflow-wrap: anywhere;
}

.grammar-hint__arrow {
  margin-left: auto;
  color: var(--text-muted);
}

.grammar-brief__more {
  justify-self: start;
  padding: 2px 6px;
  border: none;
  background: transparent;
  color: var(--text-muted);
  font: 500 11.5px/1.4 var(--font-ui);
  cursor: pointer;
}

.grammar-brief__more:hover {
  color: var(--accent-color);
}
</style>
