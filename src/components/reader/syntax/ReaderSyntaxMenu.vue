<script setup lang="ts">
import type { SyntaxDisplayOptions, SyntaxHighlightMode } from "../../../reader/syntax/options";
import ReaderSurface from "../ReaderSurface.vue";

const props = defineProps<{
  show: boolean;
  options: SyntaxDisplayOptions;
}>();

const emit = defineEmits<{
  close: [];
  update: [options: SyntaxDisplayOptions];
}>();

const GRAMMAR_HINT_LEGEND: Array<{ label: string; color: string; dashed?: boolean }> = [
  { label: "构式", color: "rgba(37, 99, 235, 0.78)" },
  { label: "呼应框架", color: "rgba(180, 83, 9, 0.78)", dashed: true },
  { label: "助词叠加", color: "rgba(15, 118, 110, 0.78)" },
  { label: "连续活用", color: "rgba(109, 40, 217, 0.72)", dashed: true },
];

function setHighlight(highlight: SyntaxHighlightMode) {
  emit("update", { ...props.options, highlight });
}

function toggleGrammarHints() {
  emit("update", { ...props.options, showGrammarHints: !props.options.showGrammarHints });
}

function toggleBunsetsu() {
  emit("update", { ...props.options, showBunsetsu: !props.options.showBunsetsu });
}

function toggleClauses() {
  emit("update", { ...props.options, showClauses: !props.options.showClauses });
}
</script>

<template>
  <ReaderSurface :show="show" variant="modal" title="语法显示" label="语法显示选项" @close="emit('close')">
    <div class="syntax-menu">
      <div class="syntax-menu__group">
        <div class="syntax-menu__label">语法高亮</div>
        <div class="syntax-menu__segmented" role="radiogroup" aria-label="语法高亮模式">
          <button
            type="button"
            role="radio"
            :aria-checked="options.highlight === 'off'"
            :class="{ active: options.highlight === 'off' }"
            @click="setHighlight('off')"
          >
            无
          </button>
          <button
            type="button"
            role="radio"
            :aria-checked="options.highlight === 'focus'"
            :class="{ active: options.highlight === 'focus' }"
            @click="setHighlight('focus')"
          >
            仅焦点
          </button>
        </div>
        <p class="syntax-menu__desc">选中词语后显示其句法关系与着色。</p>
      </div>

      <div class="syntax-menu__group">
        <div class="syntax-menu__label">重点表达下划线</div>
        <button
          type="button"
          class="syntax-menu__check"
          :aria-pressed="options.showGrammarHints"
          :class="{ active: options.showGrammarHints }"
          @click="toggleGrammarHints"
        >
          <span>显示细下划线</span>
          <span class="syntax-menu__state">{{ options.showGrammarHints ? "已开启" : "关闭" }}</span>
        </button>
        <div class="syntax-menu__legend" aria-label="下划线图例">
          <span v-for="item in GRAMMAR_HINT_LEGEND" :key="item.label" class="syntax-menu__legend-item">
            <span
              class="syntax-menu__legend-line"
              :class="{ 'is-dashed': item.dashed }"
              :style="{ borderTopColor: item.color }"
              aria-hidden="true"
            />
            <span>{{ item.label }}</span>
          </span>
        </div>
        <p class="syntax-menu__desc">仅在语法高亮和结构显示均关闭时生效，不改变行距。</p>
      </div>

      <div class="syntax-menu__group">
        <div class="syntax-menu__label">结构显示</div>
        <div class="syntax-menu__checks">
          <button
            type="button"
            class="syntax-menu__check"
            :aria-pressed="options.showBunsetsu"
            :class="{ active: options.showBunsetsu }"
            @click="toggleBunsetsu"
          >
            <span>文节结构</span>
            <span class="syntax-menu__state">{{ options.showBunsetsu ? "已开启" : "关闭" }}</span>
          </button>
          <button
            type="button"
            class="syntax-menu__check"
            :aria-pressed="options.showClauses"
            :class="{ active: options.showClauses }"
            @click="toggleClauses"
          >
            <span>从句结构</span>
            <span class="syntax-menu__state">{{ options.showClauses ? "已开启" : "关闭" }}</span>
          </button>
        </div>
        <p class="syntax-menu__desc">在当前选中句下方显示文节或从句范围。</p>
      </div>

      <p class="syntax-menu__hint">双击句子可展开完整语法结构图。</p>
    </div>
  </ReaderSurface>
</template>

<style scoped>
.syntax-menu {
  display: grid;
  gap: 16px;
  padding: 6px 18px 20px;
}

.syntax-menu__group {
  display: grid;
  gap: 8px;
}

.syntax-menu__label {
  color: var(--text-secondary);
  font: 600 0.78rem/1.4 var(--font-ui);
}

.syntax-menu__segmented {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 4px;
  padding: 3px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-secondary);
}

.syntax-menu__segmented button {
  padding: 6px 10px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  font: 600 0.8rem/1.4 var(--font-ui);
  cursor: pointer;
}

.syntax-menu__segmented button.active {
  background: var(--bg-primary);
  color: var(--accent-color);
  box-shadow: 0 1px 2px rgba(28, 36, 56, 0.12);
}

.syntax-menu__checks {
  display: grid;
  gap: 8px;
}

.syntax-menu__check {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
  padding: 8px 11px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-primary);
  color: var(--text-primary);
  font: 500 0.82rem/1.4 var(--font-ui);
  cursor: pointer;
}

.syntax-menu__check:hover {
  border-color: var(--accent-color);
}

.syntax-menu__check.active {
  border-color: var(--accent-color);
  background: var(--accent-light);
  color: var(--accent-color);
}

.syntax-menu__state {
  font-size: 0.74rem;
  color: inherit;
  opacity: 0.82;
}

.syntax-menu__legend {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px 12px;
  padding: 6px 10px;
  border: 1px solid color-mix(in srgb, var(--border-color) 72%, transparent);
  border-radius: 7px;
  background: var(--bg-secondary);
}

.syntax-menu__legend-item {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--text-secondary);
  font: 0.72rem/1.3 var(--font-ui);
  white-space: nowrap;
}

.syntax-menu__legend-line {
  display: inline-block;
  width: 16px;
  flex: 0 0 16px;
  border-top: 2px solid transparent;
}

.syntax-menu__legend-line.is-dashed {
  border-top-style: dashed;
}

.syntax-menu__desc,
.syntax-menu__hint {
  margin: 0;
  color: var(--text-muted);
  font: 0.74rem/1.5 var(--font-ui);
}

.syntax-menu__hint {
  padding-top: 10px;
  border-top: 1px solid color-mix(in srgb, var(--border-color) 70%, transparent);
}
</style>
