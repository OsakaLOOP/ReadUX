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

function setHighlight(highlight: SyntaxHighlightMode) {
  emit("update", { ...props.options, highlight });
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
        <p class="syntax-menu__desc">开启后随当前焦点显示成分着色、句法弧线与范围高亮。</p>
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
      </div>

      <p class="syntax-menu__hint">双击正文句子中的任意元素，可在句后下方断行展开全宽语法结构图。</p>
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
  background: #fff;
  color: var(--accent-color);
  box-shadow: 0 1px 2px rgba(28, 36, 56, 0.08);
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
