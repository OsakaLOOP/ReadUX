<script setup lang="ts">
import { useSlots } from "vue";
import type { CharRange } from "../../../reader/syntax/model";
import type { SyntaxPanelView } from "../../../reader/syntax/presentation";

defineProps<{
  view: SyntaxPanelView | null;
  /** 当未展示词典/助词卡片时，在顶部以普通格式补显焦点表层与中文语法身份。 */
  fallbackSurface?: string;
}>();

const emit = defineEmits<{
  focusRange: [range: CharRange];
  hoverRanges: [ranges: CharRange[] | null];
}>();

const slots = useSlots();
</script>

<template>
  <section
    v-if="view && (view.hasBody || (fallbackSurface && view.headerIdentity) || slots['grammar-explanation'])"
    class="reader-syntax-panel"
    aria-label="语法构成与解说"
  >
    <h2 class="dock-section-title">语法</h2>

    <!-- 无词典卡片时的极简词头与中文语法身份 -->
    <header v-if="fallbackSurface && view.headerIdentity" class="syntax-fallback-head">
      <strong class="syntax-fallback-head__surface" lang="ja">{{ fallbackSurface }}</strong>
      <div class="syntax-fallback-head__identity">
        <span>{{ view.headerIdentity.primary }}</span>
        <span v-if="view.headerIdentity.secondary.length" class="syntax-muted">
          {{ view.headerIdentity.secondary.join(" · ") }}
        </span>
      </div>
    </header>

    <!-- 文节构成 & 词组构成：结构完全统一；宽容器下自适应左右两列，窄栏下垂直堆叠 -->
    <div
      v-if="view.bunsetsu || view.phrases.length"
      class="syntax-columns"
      :class="{ 'syntax-columns--split': Boolean(view.bunsetsu && view.phrases.length) }"
    >
      <!-- 1. 文节构成 -->
      <div v-if="view.bunsetsu" class="syntax-column">
        <div class="syntax-group__label">文节构成</div>
        <div class="syntax-item">
          <div class="syntax-item__card">
            <div class="syntax-item__top">
              <span class="syntax-kind">文节</span>
              <div v-if="view.bunsetsu.actions.length" class="syntax-role-actions">
                <template v-for="(act, idx) in view.bunsetsu.actions" :key="`act:${idx}`">
                  <button
                    v-if="act.targetRange || act.highlightRanges?.length"
                    type="button"
                    class="syntax-role-link"
                    @mouseenter="emit('hoverRanges', act.targetRange ? [act.targetRange] : act.highlightRanges ?? null)"
                    @mouseleave="emit('hoverRanges', null)"
                    @click="act.targetRange && emit('focusRange', act.targetRange)"
                  >
                    作「{{ act.roleLabel }}<template v-if="act.marker">({{ act.marker }})</template>」<template v-if="act.targetSurface"> → <span lang="ja">{{ act.targetSurface }}</span></template>
                  </button>
                  <span v-else class="syntax-role-tag">{{ act.roleLabel }}</span>
                </template>
              </div>
              <span v-else class="syntax-role-tag">{{ view.bunsetsu.roleSummary }}</span>
            </div>

            <button
              type="button"
              class="syntax-surface-btn"
              @mouseenter="emit('hoverRanges', [view.bunsetsu.range])"
              @mouseleave="emit('hoverRanges', null)"
              @click="emit('focusRange', view.bunsetsu.range)"
            >
              <span class="syntax-ja" lang="ja">
                <strong class="syntax-head">{{ view.bunsetsu.headSurface }}</strong>
                <span
                  v-if="view.bunsetsu.headBaseSurface && view.bunsetsu.headBaseSurface !== view.bunsetsu.headSurface"
                  class="syntax-base"
                >（{{ view.bunsetsu.headBaseSurface }}）</span>
                <span v-if="view.bunsetsu.attachmentSurface" class="syntax-att">{{ view.bunsetsu.attachmentSurface }}</span>
              </span>
            </button>
          </div>

          <div
            v-if="
              view.bunsetsu.parts.length > 1
                || view.bunsetsu.incoming.length
                || view.bunsetsu.formations.length
                || view.bunsetsu.fixedGroups.length
                || view.bunsetsu.adjustments.length
            "
            class="syntax-item__meta"
          >
            <div v-if="view.bunsetsu.parts.length > 1" class="syntax-chips-row">
              <span class="syntax-chips-label">构成</span>
              <div class="syntax-chips">
                <button
                  v-for="(part, idx) in view.bunsetsu.parts"
                  :key="`part:${idx}:${part.range[0]}:${part.range[1]}`"
                  type="button"
                  class="syntax-chip"
                  @mouseenter="emit('hoverRanges', [part.range])"
                  @mouseleave="emit('hoverRanges', null)"
                  @click="emit('focusRange', part.range)"
                >
                  <span class="syntax-chip__role">{{ part.roleLabel }}</span>
                  <span class="syntax-chip__text" lang="ja">
                    {{ part.surface }}<template v-if="part.baseSurface">({{ part.baseSurface }})</template>
                  </span>
                </button>
              </div>
            </div>

            <div v-if="view.bunsetsu.incoming.length" class="syntax-chips-row">
              <span class="syntax-chips-label">承接</span>
              <div class="syntax-chips">
                <button
                  v-for="(inc, idx) in view.bunsetsu.incoming"
                  :key="`inc:${idx}`"
                  type="button"
                  class="syntax-chip"
                  @mouseenter="emit('hoverRanges', [inc.range])"
                  @mouseleave="emit('hoverRanges', null)"
                  @click="emit('focusRange', inc.anchorRange)"
                >
                  <span class="syntax-chip__role">{{ inc.roleLabel }}</span>
                  <span class="syntax-chip__text" lang="ja">{{ inc.surface }}<template v-if="inc.marker">({{ inc.marker }})</template></span>
                </button>
              </div>
            </div>

            <div v-if="view.bunsetsu.formations.length || view.bunsetsu.fixedGroups.length" class="syntax-chips-row">
              <span class="syntax-chips-label">构词</span>
              <div class="syntax-chips">
                <button
                  v-for="wf in view.bunsetsu.formations"
                  :key="`wf:${wf.range[0]}:${wf.range[1]}`"
                  type="button"
                  class="syntax-chip"
                  @mouseenter="emit('hoverRanges', [wf.range])"
                  @mouseleave="emit('hoverRanges', null)"
                  @click="emit('focusRange', wf.range)"
                >
                  <span
                    class="syntax-chip__role"
                    :style="wf.kindColor ? { color: wf.kindColor } : undefined"
                  >{{ wf.label }}</span>
                  <span class="syntax-chip__text" lang="ja">
                    <template v-if="wf.components.length">{{ wf.components.join(" + ") }}</template>
                    <template v-else>{{ wf.surface }}</template>
                  </span>
                  <template v-if="wf.resultLabel">
                    <span class="syntax-chip__arrow" aria-hidden="true">→</span>
                    <span
                      class="syntax-chip__identity"
                      :style="wf.resultColor ? { color: wf.resultColor, background: wf.resultBg, borderColor: wf.resultBorder } : undefined"
                    >{{ wf.resultLabel }}</span>
                  </template>
                </button>
                <button
                  v-for="fg in view.bunsetsu.fixedGroups"
                  :key="`fg:${fg.range[0]}:${fg.range[1]}`"
                  type="button"
                  class="syntax-chip"
                  @mouseenter="emit('hoverRanges', [fg.range])"
                  @mouseleave="emit('hoverRanges', null)"
                  @click="emit('focusRange', fg.range)"
                >
                  <span
                    class="syntax-chip__role"
                    :style="fg.color ? { color: fg.color } : undefined"
                  >{{ fg.label }}</span>
                  <span class="syntax-chip__text" lang="ja">{{ fg.surface }}</span>
                </button>
              </div>
            </div>

            <div v-if="view.bunsetsu.adjustments.length" class="syntax-note-inline">
              边界：{{ view.bunsetsu.adjustments.join("；") }}
            </div>
          </div>
        </div>
      </div>

      <!-- 2. 词组构成（与文节构成完全统一卡片模板与芯片排布） -->
      <div v-if="view.phrases.length" class="syntax-column">
        <div class="syntax-group__label">词组构成</div>
        <div class="syntax-list">
          <div
            v-for="ph in view.phrases"
            :key="ph.key"
            class="syntax-item"
          >
            <div class="syntax-item__card">
              <div class="syntax-item__top">
                <span class="syntax-kind">{{ ph.kindLabel }}</span>
                <button
                  v-if="ph.roleTargetRange"
                  type="button"
                  class="syntax-role-link"
                  @mouseenter="emit('hoverRanges', [ph.roleTargetRange])"
                  @mouseleave="emit('hoverRanges', null)"
                  @click="emit('focusRange', ph.roleTargetRange)"
                >
                  {{ ph.roleSummary }}
                </button>
                <span v-else class="syntax-role-tag">{{ ph.roleSummary }}</span>
              </div>

              <button
                type="button"
                class="syntax-surface-btn"
                @mouseenter="emit('hoverRanges', [ph.range])"
                @mouseleave="emit('hoverRanges', null)"
                @click="emit('focusRange', ph.range)"
              >
                <span class="syntax-ja syntax-head" lang="ja">{{ ph.surface }}</span>
              </button>
            </div>

            <div v-if="ph.parts.length" class="syntax-item__meta">
              <div class="syntax-chips-row">
                <span class="syntax-chips-label">构成</span>
                <div class="syntax-chips">
                  <button
                    v-for="(part, idx) in ph.parts"
                    :key="`php:${ph.key}:${idx}:${part.range[0]}:${part.range[1]}`"
                    type="button"
                    class="syntax-chip"
                    @mouseenter="emit('hoverRanges', [part.range])"
                    @mouseleave="emit('hoverRanges', null)"
                    @click="emit('focusRange', part.range)"
                  >
                    <span class="syntax-chip__role">{{ part.roleLabel }}</span>
                    <span class="syntax-chip__text" lang="ja">{{ part.surface }}</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- 3. 语法解说（承载当前命中规则及后续 L8/L9 语法解说） -->
    <div v-if="view.grammarNotes.length || slots['grammar-explanation']" class="syntax-group">
      <div class="syntax-group__label">语法解说</div>
      <div v-if="view.grammarNotes.length" class="syntax-notes">
        <article
          v-for="note in view.grammarNotes"
          :key="note.id"
          class="syntax-note"
          @mouseenter="note.range && emit('hoverRanges', [note.range])"
          @mouseleave="emit('hoverRanges', null)"
          @click="note.range && emit('focusRange', note.range)"
        >
          <strong class="syntax-note__title">{{ note.title }}</strong>
          <p v-if="note.summary" class="syntax-note__summary">{{ note.summary }}</p>
        </article>
      </div>
      <slot name="grammar-explanation" />
    </div>
  </section>
</template>

<style scoped>
.reader-syntax-panel {
  container-type: inline-size;
  flex: 0 0 auto;
  padding: 20px;
  border-bottom: 1px solid #dce1e8;
  background: #fff;
  color: var(--text-primary);
  font: 0.84rem/1.55 var(--font-ui);
}

.dock-section-title {
  margin: 0 0 14px;
  color: var(--text-secondary);
  font: 600 13px/1.5 var(--font-ui);
}

.syntax-fallback-head {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 0.9fr);
  gap: 10px;
  align-items: start;
  margin-bottom: 12px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--border-color);
}

.syntax-fallback-head__surface {
  color: var(--accent-color);
  font: 700 1.15rem/1.35 var(--font-ja);
  overflow-wrap: anywhere;
}

.syntax-fallback-head__identity {
  display: grid;
  gap: 2px;
  padding-left: 10px;
  border-left: 1px solid color-mix(in srgb, var(--border-color) 72%, transparent);
  color: var(--text-primary);
  font: 600 12px/1.45 var(--font-ui);
}

.syntax-muted {
  color: var(--text-muted);
  font-weight: 500;
}

.syntax-columns {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 14px;
  align-items: start;
}

@container (min-width: 540px) {
  .syntax-columns--split {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
  }
}

.syntax-column {
  min-width: 0;
}

.syntax-group {
  margin-top: 14px;
  padding-top: 12px;
  border-top: 1px solid color-mix(in srgb, var(--border-color) 68%, transparent);
}

.syntax-group__label {
  margin-bottom: 7px;
  color: var(--text-muted);
  font: 600 11.5px/1.4 var(--font-ui);
  letter-spacing: 0.02em;
}

.syntax-list,
.syntax-notes {
  display: grid;
  gap: 8px;
}

.syntax-item {
  display: grid;
  gap: 7px;
  min-width: 0;
}

.syntax-item__card {
  display: grid;
  gap: 4px;
  min-width: 0;
  padding: 8px 10px;
  border: 1px solid color-mix(in srgb, var(--border-color) 75%, transparent);
  border-radius: 6px;
  background: var(--bg-secondary);
}

.syntax-item__top {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 4px 8px;
  min-width: 0;
}

.syntax-kind {
  flex: 0 0 auto;
  color: var(--text-secondary);
  font: 600 12px/1.4 var(--font-ui);
}

.syntax-role-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 3px 8px;
  min-width: 0;
}

.syntax-role-link,
.syntax-role-tag {
  min-width: 0;
  color: var(--accent-color);
  font: 600 11.5px/1.4 var(--font-ui);
  overflow-wrap: anywhere;
  text-align: right;
}

.syntax-role-link {
  padding: 0;
  border: 0;
  background: transparent;
  cursor: pointer;
}

.syntax-role-link:hover {
  text-decoration: underline;
}

.syntax-surface-btn {
  display: block;
  width: 100%;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}

.syntax-surface-btn:hover .syntax-head {
  color: var(--accent-color);
}

.syntax-ja {
  display: inline;
  min-width: 0;
  font: 14px/1.45 var(--font-ja);
  overflow-wrap: anywhere;
}

.syntax-head {
  color: var(--text-primary);
  font-weight: 600;
  transition: color 120ms ease;
}

.syntax-base {
  color: var(--text-muted);
  font-size: 12px;
  font-weight: 400;
}

.syntax-att {
  margin-left: 2px;
  color: var(--text-secondary);
  font-weight: 500;
}

.syntax-item__meta {
  display: grid;
  gap: 6px;
  min-width: 0;
  padding-left: 9px;
  border-left: 2px solid color-mix(in srgb, var(--border-color) 85%, transparent);
}

.syntax-chips-row {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  align-items: start;
  gap: 6px;
  min-width: 0;
}

.syntax-chips-label {
  padding-top: 3px;
  color: var(--text-muted);
  font: 600 11px/1.4 var(--font-ui);
  white-space: nowrap;
}

.syntax-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  min-width: 0;
}

.syntax-chip {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px 4px;
  max-width: 100%;
  min-width: 0;
  padding: 2px 7px;
  border: 1px solid color-mix(in srgb, var(--border-color) 80%, transparent);
  border-radius: 5px;
  background: var(--bg-primary);
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
  transition: border-color 120ms ease, background 120ms ease;
}

.syntax-chip:hover {
  border-color: var(--accent-color);
  background: var(--accent-light);
}

.syntax-chip__role {
  flex: 0 0 auto;
  color: var(--text-muted);
  font: 600 10.5px/1.35 var(--font-ui);
}

.syntax-chip__text {
  min-width: 0;
  color: var(--text-primary);
  font: 12.5px/1.4 var(--font-ja);
  overflow-wrap: anywhere;
}

.syntax-chip__arrow {
  flex: 0 0 auto;
  color: var(--text-muted);
  font: 600 10.5px/1.35 var(--font-ui);
}

.syntax-chip__identity {
  flex: 0 0 auto;
  padding: 0 5px;
  border: 1px solid color-mix(in srgb, var(--border-color) 80%, transparent);
  border-radius: 4px;
  font: 600 10.5px/1.45 var(--font-ui);
  white-space: nowrap;
}

.syntax-note-inline {
  color: var(--text-muted);
  font: 500 11.5px/1.4 var(--font-ui);
  overflow-wrap: anywhere;
}

.syntax-note {
  display: grid;
  gap: 3px;
  padding: 8px 10px;
  border-left: 2px solid var(--accent-color);
  border-radius: 0 6px 6px 0;
  background: color-mix(in srgb, var(--accent-color) 4%, var(--bg-primary));
  cursor: pointer;
}

.syntax-note__title {
  color: var(--text-primary);
  font: 600 13px/1.45 var(--font-ui);
}

.syntax-note__summary {
  margin: 0;
  color: var(--text-secondary);
  font: 12.5px/1.55 var(--font-ui);
  overflow-wrap: anywhere;
}
</style>
