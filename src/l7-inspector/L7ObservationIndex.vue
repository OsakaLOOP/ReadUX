<script setup lang="ts">
import { computed, ref } from "vue";
import { X } from "@lucide/vue";
import type { CharRange, L7CorpusIndex, PhenomenonCategory } from "./l7Model";

const props = defineProps<{
  show: boolean;
  corpus: L7CorpusIndex;
  activeUnitIndex: number;
}>();

const emit = defineEmits<{
  close: [];
  jumpUnit: [unitIndex: number];
  jumpRange: [range: CharRange];
}>();

const activeTab = ref<"units" | "phenomena">("units");
const selectedCategory = ref<PhenomenonCategory>("multi_range_clause");

const categoryTabs: { key: PhenomenonCategory; label: string }[] = [
  { key: "multi_range_clause", label: "多段小句" },
  { key: "reconstructed_sentence", label: "重整逻辑句" },
  { key: "fixed_group", label: "固定聚合" },
  { key: "word_formation", label: "词级构词" },
  { key: "compound_case", label: "复合/引用格" },
  { key: "candidate_identity", label: "多义候选" },
  { key: "bunsetsu_adjustment", label: "文节修界" },
  { key: "quote_scope", label: "引号/括号域" },
];

const items = computed(() => props.corpus.phenomena[selectedCategory.value] ?? []);
</script>

<template>
  <Transition name="index-slide">
    <aside v-if="show" class="l7-index" aria-label="单元与 L7 现象观测索引">
      <header class="l7-index__header">
        <div class="l7-index__tabs" role="tablist">
          <button
            type="button"
            :class="{ active: activeTab === 'units' }"
            @click="activeTab = 'units'"
          >
            前 10 单元
          </button>
          <button
            type="button"
            :class="{ active: activeTab === 'phenomena' }"
            @click="activeTab = 'phenomena'"
          >
            L7 现象定位
          </button>
        </div>
        <button type="button" class="l7-index__close" aria-label="关闭观测索引" @click="emit('close')">
          <X :size="16" aria-hidden="true" />
        </button>
      </header>

      <div v-if="activeTab === 'units'" class="l7-index__body">
        <div class="l7-index__summary">
          <span>{{ corpus.bunsetsu.length }} 文节</span>
          <span>{{ corpus.clauses.length }} 小句</span>
          <span>{{ corpus.phrases.length }} 词组</span>
          <span>{{ corpus.caseRelations.length }} 格</span>
          <span>{{ corpus.modifications.length }} 修饰</span>
        </div>
        <button
          v-for="u in corpus.units"
          :key="u.unitId"
          type="button"
          class="l7-unit-item"
          :class="{ active: u.index === activeUnitIndex }"
          @click="emit('jumpUnit', u.index)"
        >
          <div class="l7-unit-item__top">
            <strong>U{{ String(u.index + 1).padStart(2, "0") }}</strong>
            <span>{{ u.anchorRange[1] - u.anchorRange[0] }} 字 · {{ u.counts.bunsetsu }} 文节 · {{ u.counts.clauses }} 小句</span>
          </div>
          <p class="l7-unit-item__preview" lang="ja">{{ u.preview }}</p>
          <div class="l7-unit-item__stats">
            <span>格 {{ u.counts.caseRelations }}</span>
            <span>修 {{ u.counts.modifications }}</span>
            <span>构词 {{ u.counts.wordFormations }}</span>
            <span v-if="u.counts.reconstructedSentences" class="l7-unit-item__accent">
              重整句 {{ u.counts.reconstructedSentences }}
            </span>
          </div>
        </button>
      </div>

      <div v-else class="l7-index__body">
        <div class="l7-cat-grid">
          <button
            v-for="cat in categoryTabs"
            :key="cat.key"
            type="button"
            class="l7-cat-pill"
            :class="{ active: selectedCategory === cat.key }"
            @click="selectedCategory = cat.key"
          >
            <span>{{ cat.label }}</span>
            <span class="l7-cat-pill__count">{{ corpus.phenomena[cat.key].length }}</span>
          </button>
        </div>
        <div class="l7-phenom-list">
          <button
            v-for="item in items"
            :key="item.id"
            type="button"
            class="l7-phenom-item"
            @click="emit('jumpRange', item.globalRange)"
          >
            <div class="l7-phenom-item__top">
              <span class="l7-phenom-unit">U{{ String(item.unitIndex + 1).padStart(2, "0") }}</span>
              <span class="l7-phenom-badge">{{ item.badge }}</span>
            </div>
            <div class="l7-phenom-item__title" lang="ja">{{ item.title }}</div>
            <div class="l7-phenom-item__sub">{{ item.subtitle }}</div>
          </button>
        </div>
      </div>
    </aside>
  </Transition>
</template>

<style scoped>
.l7-index {
  position: fixed;
  top: 96px;
  left: 12px;
  bottom: 12px;
  z-index: 45;
  width: min(320px, calc(100vw - 24px));
  display: flex;
  flex-direction: column;
  border: 1px solid #dcd6cc;
  border-radius: 12px;
  background: rgba(255, 255, 255, 0.97);
  box-shadow: 0 10px 28px rgba(28, 36, 56, 0.13);
  backdrop-filter: blur(12px);
}
.l7-index__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 12px;
  border-bottom: 1px solid #ece7df;
}
.l7-index__tabs {
  display: inline-flex;
  padding: 2px;
  border: 1px solid var(--border-color);
  border-radius: 8px;
  background: var(--bg-secondary);
}
.l7-index__tabs button {
  padding: 4px 10px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 12px;
  cursor: pointer;
}
.l7-index__tabs button.active {
  background: #ffffff;
  color: var(--accent-color);
  font-weight: 600;
}
.l7-index__close {
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  border: 1px solid var(--border-color);
  border-radius: 7px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  cursor: pointer;
}
.l7-index__body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 10px 12px 14px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.l7-index__summary {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  padding: 7px 9px;
  border-radius: 8px;
  background: #f7f4ef;
  color: var(--text-secondary);
  font-size: 11.5px;
}
.l7-unit-item {
  display: grid;
  gap: 4px;
  width: 100%;
  padding: 9px 10px;
  border: 1px solid #e7e2da;
  border-radius: 8px;
  background: #fcfbfa;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}
.l7-unit-item:hover,
.l7-unit-item.active {
  border-color: var(--accent-color);
  background: var(--accent-light);
}
.l7-unit-item__top {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 6px;
  font-size: 11.5px;
  color: var(--text-muted);
}
.l7-unit-item__top strong {
  color: var(--accent-color);
  font-size: 12.5px;
}
.l7-unit-item__preview {
  margin: 0;
  font-family: var(--font-ja);
  font-size: 12.5px;
  color: var(--text-primary);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.l7-unit-item__stats {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  color: var(--text-muted);
  font-size: 11px;
}
.l7-unit-item__accent {
  color: #b45309;
  font-weight: 600;
}

.l7-cat-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
.l7-cat-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: #fcfbfa;
  color: var(--text-secondary);
  font-size: 11.5px;
  cursor: pointer;
}
.l7-cat-pill.active {
  border-color: var(--accent-color);
  background: var(--accent-color);
  color: #ffffff;
}
.l7-cat-pill__count {
  opacity: 0.78;
  font-size: 10.5px;
}

.l7-phenom-list {
  display: grid;
  gap: 6px;
}
.l7-phenom-item {
  display: grid;
  gap: 2px;
  width: 100%;
  padding: 7px 9px;
  border: 1px solid #eae6df;
  border-radius: 8px;
  background: #fcfbfa;
  text-align: left;
  cursor: pointer;
}
.l7-phenom-item:hover {
  border-color: var(--accent-color);
  background: var(--accent-light);
}
.l7-phenom-item__top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11px;
}
.l7-phenom-unit {
  color: var(--accent-color);
  font-weight: 600;
}
.l7-phenom-badge {
  padding: 0 5px;
  border-radius: 4px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 10.5px;
}
.l7-phenom-item__title {
  font-family: var(--font-ja);
  font-size: 12.5px;
  color: var(--text-primary);
  overflow-wrap: anywhere;
}
.l7-phenom-item__sub {
  color: var(--text-muted);
  font-size: 11px;
}

.index-slide-enter-active,
.index-slide-leave-active {
  transition: opacity 150ms ease, transform 150ms ease;
}
.index-slide-enter-from,
.index-slide-leave-to {
  opacity: 0;
  transform: translateX(-10px);
}
</style>
