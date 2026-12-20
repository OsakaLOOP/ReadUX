<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { X } from "@lucide/vue";

const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    width?: string;
    busy?: boolean;
  }>(),
  {
    width: "min(980px, 94vw)",
    busy: false,
  },
);

const emit = defineEmits<{ close: [] }>();
const el = ref<HTMLDialogElement>();

function syncOpen(next: boolean) {
  const dlg = el.value;
  if (!dlg) return;
  if (next && !dlg.open) {
    dlg.showModal();
  } else if (!next && dlg.open) {
    dlg.close();
  }
}

onMounted(() => syncOpen(props.open));
watch(() => props.open, syncOpen);
onBeforeUnmount(() => {
  if (el.value?.open) el.value.close();
});

function requestClose() {
  if (props.busy) return;
  emit("close");
}

function onCancel(e: Event) {
  e.preventDefault();
  requestClose();
}

function onBackdropClick(e: MouseEvent) {
  if (e.target === el.value) {
    requestClose();
  }
}
</script>

<template>
  <dialog
    ref="el"
    class="app-modal"
    :style="{ width }"
    :aria-label="title"
    @cancel="onCancel"
    @click="onBackdropClick"
  >
    <div class="app-modal-inner">
      <header class="app-modal-head">
        <h2>{{ title }}</h2>
        <div class="app-modal-head-extra"><slot name="header" /></div>
        <button
          type="button"
          class="app-modal-close"
          title="关闭 (Esc)"
          aria-label="关闭"
          :disabled="busy"
          @click="requestClose"
        >
          <X :size="16" />
        </button>
      </header>
      <div class="app-modal-body">
        <slot />
      </div>
      <footer v-if="$slots.footer" class="app-modal-foot">
        <slot name="footer" />
      </footer>
    </div>
  </dialog>
</template>

<style scoped>
.app-modal {
  max-width: 96vw;
  max-height: 86vh;
  padding: 0;
  margin: auto;
  border: 1px solid var(--border-color);
  border-radius: 10px;
  background: var(--bg-primary);
  color: var(--text-primary);
  box-shadow: 0 18px 48px #0b132445;
  overflow: hidden;
}
.app-modal::backdrop {
  background: #101a2b58;
}
.app-modal-inner {
  display: flex;
  flex-direction: column;
  max-height: 86vh;
}
.app-modal-head {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--border-color);
  background: var(--bg-primary);
  flex: none;
}
.app-modal-head h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  white-space: nowrap;
}
.app-modal-head-extra {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
  min-width: 0;
  flex-wrap: wrap;
}
.app-modal-close {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  flex: none;
}
.app-modal-close:not(:disabled):hover {
  background: var(--accent-light);
  color: var(--accent-color);
}
.app-modal-body {
  padding: 14px 16px;
  overflow: auto;
  flex: 1;
  min-height: 0;
}
.app-modal-foot {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 16px;
  border-top: 1px solid var(--border-color);
  background: var(--bg-primary);
  flex: none;
  flex-wrap: wrap;
}
</style>
