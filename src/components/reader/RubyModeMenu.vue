<script setup lang="ts">
import type { ReaderRubyMode } from "../../reader/reading";
import ReaderSurface from "./ReaderSurface.vue";

defineProps<{
  show: boolean;
  rubyMode: ReaderRubyMode;
}>();

const emit = defineEmits<{
  close: [];
  update: [mode: ReaderRubyMode];
}>();

const RUBY_OPTIONS: Array<{ value: ReaderRubyMode; label: string; desc: string }> = [
  {
    value: "author",
    label: "仅作者注音",
    desc: "仅显示原书自带振り仮名，保持原有字距与行高节奏。",
  },
  {
    value: "all",
    label: "自动 + 作者",
    desc: "为未标注汉字补充假名读音，并自动去除词尾送假名重复部分。",
  },
  {
    value: "none",
    label: "隐藏全部",
    desc: "隐藏正文中的所有振り仮名，专注纯文本阅读。",
  },
];

function selectMode(mode: ReaderRubyMode) {
  emit("update", mode);
}
</script>

<template>
  <ReaderSurface :show="show" variant="modal" title="注音显示" label="注音显示策略" @close="emit('close')">
    <div class="ruby-menu" role="radiogroup" aria-label="注音显示策略">
      <button
        v-for="item in RUBY_OPTIONS"
        :key="item.value"
        type="button"
        role="radio"
        class="ruby-menu__option"
        :class="{ active: rubyMode === item.value }"
        :aria-checked="rubyMode === item.value"
        @click="selectMode(item.value)"
      >
        <div class="ruby-menu__head">
          <span class="ruby-menu__title">{{ item.label }}</span>
          <span class="ruby-menu__state">{{ rubyMode === item.value ? "当前" : "" }}</span>
        </div>
        <p class="ruby-menu__desc">{{ item.desc }}</p>
      </button>
    </div>
  </ReaderSurface>
</template>

<style scoped>
.ruby-menu {
  display: grid;
  gap: 8px;
  padding: 6px 18px 20px;
}

.ruby-menu__option {
  display: grid;
  gap: 4px;
  width: 100%;
  padding: 10px 12px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-primary);
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}

.ruby-menu__option:hover {
  border-color: var(--accent-color);
}

.ruby-menu__option.active {
  border-color: var(--accent-color);
  background: var(--accent-light);
}

.ruby-menu__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.ruby-menu__title {
  font: 600 0.84rem/1.35 var(--font-ui);
}

.ruby-menu__option.active .ruby-menu__title {
  color: var(--accent-color);
}

.ruby-menu__state {
  color: var(--accent-color);
  font: 600 0.72rem/1 var(--font-ui);
}

.ruby-menu__desc {
  margin: 0;
  color: var(--text-muted);
  font: 400 0.75rem/1.45 var(--font-ui);
}
</style>
