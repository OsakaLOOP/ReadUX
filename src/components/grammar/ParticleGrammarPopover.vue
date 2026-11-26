<script setup lang="ts">
import { computed } from "vue";
import type { DictionaryLookup } from "../../types";
import type { SyntaxHeaderIdentity } from "../../reader/syntax/options";
import { particlePopoverStyle } from "../../explanation/geometry";
import ParticleGrammarBlock from "./ParticleGrammarBlock.vue";

const props = defineProps<{
  show: boolean;
  x: number;
  y: number;
  width?: number;
  maxHeight?: number;
  lookup: DictionaryLookup | null;
  syntaxIdentity?: SyntaxHeaderIdentity | null;
  docked?: boolean;
  panelId?: string;
}>();
const emit = defineEmits<{
  enter: [event: PointerEvent];
  leave: [event: PointerEvent];
}>();
const style = computed(() => particlePopoverStyle({
  docked: props.docked,
  x: props.x,
  y: props.y,
  width: props.width,
  maxHeight: props.maxHeight,
  viewport: { width: window.innerWidth, height: window.innerHeight },
}));
const particleKind = computed(
  () =>
    (
      ({
        格助詞: "格助词",
        係助詞: "系助词",
        副助詞: "副助词",
        接続助詞: "接续助词",
        終助詞: "终助词",
        準体助詞: "准体助词",
        助動詞: "助动词",
      }) as Record<string, string>
    )[props.lookup?.pos?.sub1 ?? ""] ?? "助词",
);
</script>

<template>
  <Transition name="fade">
    <aside
      v-if="show && lookup"
      :id="panelId || undefined"
      class="particle-popover"
      :class="{ 'particle-popover--docked': docked }"
      :style="style"
      :data-explanation-panel="panelId || 'particle-grammar'"
      :role="docked ? 'region' : 'dialog'"
      aria-label="助词语法查询"
      @pointerenter="emit('enter', $event)"
      @pointerleave="emit('leave', $event)"
      @wheel.stop
    >
      <div class="particle-popover__content" :data-explanation-content="panelId || 'particle-grammar'">
      <h2 v-if="docked" class="dock-section-title">词典</h2>
      <header class="particle-popover__header" :class="{ 'particle-popover__header--triple': Boolean(syntaxIdentity?.primary) }">
        <div class="particle-popover__headword">
          <strong>{{ lookup.entries[0]?.headword ?? lookup.query }}</strong>
        </div>
        <div class="particle-popover__pos">
          <span>{{ particleKind }}</span>
          <span>无活用</span>
        </div>
        <div v-if="syntaxIdentity?.primary" class="particle-popover__syntax" aria-label="句中语法身份">
          <span class="particle-popover__syntax-primary">{{ syntaxIdentity.primary }}</span>
          <span v-if="syntaxIdentity.secondary.length" class="particle-popover__syntax-secondary">{{ syntaxIdentity.secondary.join(" · ") }}</span>
        </div>
      </header>
      <ParticleGrammarBlock :lookup="lookup" :show-header="false" />
      </div>
    </aside>
  </Transition>
</template>

<style scoped>
.particle-popover {
  position: fixed;
  z-index: 1010;
  box-sizing: border-box;
  max-height: min(72vh, 620px);
  overflow: auto;
  padding: 12px 14px;
  border: 1px solid color-mix(in srgb, #337eb7 30%, var(--border-color));
  border-radius: var(--radius-md);
  background: var(--glass-bg);
  box-shadow: var(--shadow-md);
  backdrop-filter: var(--glass-filter);
  color: var(--text-primary);
  font: 0.86rem/1.55 var(--font-ui);
}
.fade-enter-active,
.fade-leave-active {
  transition: opacity 120ms ease;
}
.fade-enter-from,
.fade-leave-to {
  opacity: 0;
}
.particle-popover--docked {
  position: relative;
  width: 100%;
  max-height: none;
  flex: 0 0 auto;
  overflow: visible;
  padding: 20px;
  border: 0;
  border-bottom: 1px solid #dce1e8;
  border-radius: 0;
  background: #fff;
  box-shadow: none;
  backdrop-filter: none;
}
.dock-section-title {
  margin: 0 0 14px;
  color: var(--text-secondary);
  font: 600 13px/1.5 var(--font-ui);
}
.particle-popover__header {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 0.85fr);
  gap: 10px;
  align-items: start;
  margin-bottom: 10px;
  padding-bottom: 9px;
  border-bottom: 1px solid var(--border-color);
}
.particle-popover__header--triple {
  grid-template-columns: minmax(0, 1fr) minmax(0, 0.8fr) minmax(0, 0.85fr);
}
.particle-popover__headword {
  min-width: 0;
}
.particle-popover__pos,
.particle-popover__syntax {
  min-width: 0;
  display: grid;
  gap: 2px;
  padding-left: 10px;
  border-left: 1px solid color-mix(in srgb, var(--border-color) 72%, transparent);
}
.particle-popover__header strong {
  color: var(--accent-color);
  font: 700 1.1rem/1.4 var(--font-ja);
}
.particle-popover__header span {
  min-width: 0;
  color: var(--text-secondary);
  font: 600 12px/1.45 var(--font-ui);
  overflow-wrap: anywhere;
}
.particle-popover__syntax-primary {
  color: var(--text-primary) !important;
}
.particle-popover__syntax-secondary {
  color: var(--text-muted) !important;
  font-size: 11.5px !important;
  font-weight: 500 !important;
}
.particle-popover__header span[lang="ja"] {
  color: var(--text-primary);
  font: 600 14px/1.4 var(--font-ja);
}
</style>
