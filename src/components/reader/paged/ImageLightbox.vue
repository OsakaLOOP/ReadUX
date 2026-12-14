<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { RotateCcw, X, ZoomIn, ZoomOut } from "@lucide/vue";

const props = defineProps<{
  show: boolean;
  src: string;
  alt?: string;
}>();

const emit = defineEmits<{
  close: [];
}>();

const scale = ref(1);
const translateX = ref(0);
const translateY = ref(0);
const dragging = ref(false);
let dragStartX = 0;
let dragStartY = 0;
let baseX = 0;
let baseY = 0;

watch(
  () => [props.show, props.src],
  () => {
    resetView();
  },
);

function resetView() {
  scale.value = 1;
  translateX.value = 0;
  translateY.value = 0;
  dragging.value = false;
}

function zoomBy(delta: number) {
  scale.value = Math.max(0.5, Math.min(4, Number((scale.value + delta).toFixed(2))));
  if (scale.value <= 1) {
    translateX.value = 0;
    translateY.value = 0;
  }
}

function onWheel(event: WheelEvent) {
  event.preventDefault();
  zoomBy(event.deltaY < 0 ? 0.25 : -0.25);
}

function onPointerDown(event: PointerEvent) {
  if (scale.value <= 1) return;
  dragging.value = true;
  dragStartX = event.clientX;
  dragStartY = event.clientY;
  baseX = translateX.value;
  baseY = translateY.value;
  (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
}

function onPointerMove(event: PointerEvent) {
  if (!dragging.value) return;
  translateX.value = baseX + (event.clientX - dragStartX);
  translateY.value = baseY + (event.clientY - dragStartY);
}

function onPointerUp() {
  dragging.value = false;
}

function onKeydown(event: KeyboardEvent) {
  if (!props.show) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    emit("close");
  } else if (event.key === "+" || event.key === "=") {
    zoomBy(0.25);
  } else if (event.key === "-") {
    zoomBy(-0.25);
  } else if (event.key === "0") {
    resetView();
  }
}

onMounted(() => window.addEventListener("keydown", onKeydown, true));
onBeforeUnmount(() => window.removeEventListener("keydown", onKeydown, true));
</script>

<template>
  <Teleport to="body">
    <div
      v-if="show"
      class="image-lightbox"
      role="dialog"
      aria-modal="true"
      aria-label="插图查看器"
      @click.self="emit('close')"
      @wheel="onWheel"
    >
      <div class="image-lightbox__toolbar">
        <button type="button" title="缩小 (-)" aria-label="缩小" @click="zoomBy(-0.25)">
          <ZoomOut :size="18" />
        </button>
        <span class="image-lightbox__scale">{{ Math.round(scale * 100) }}%</span>
        <button type="button" title="放大 (+)" aria-label="放大" @click="zoomBy(0.25)">
          <ZoomIn :size="18" />
        </button>
        <button type="button" title="重置 (0)" aria-label="重置缩放" @click="resetView">
          <RotateCcw :size="16" />
        </button>
        <button type="button" title="关闭 (Esc)" aria-label="关闭灯箱" @click="emit('close')">
          <X :size="18" />
        </button>
      </div>

      <div
        class="image-lightbox__stage"
        :class="{ 'is-draggable': scale > 1, 'is-dragging': dragging }"
        @pointerdown="onPointerDown"
        @pointermove="onPointerMove"
        @pointerup="onPointerUp"
        @pointercancel="onPointerUp"
        @dblclick="scale > 1 ? resetView() : zoomBy(1)"
      >
        <img
          :src="src"
          :alt="alt || ''"
          draggable="false"
          :style="{
            transform: `translate3d(${translateX}px, ${translateY}px, 0) scale(${scale})`,
          }"
        />
      </div>

      <p v-if="alt" class="image-lightbox__caption">{{ alt }}</p>
    </div>
  </Teleport>
</template>

<style scoped>
.image-lightbox {
  position: fixed;
  inset: 0;
  z-index: 220;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  background: rgba(12, 14, 18, 0.88);
  backdrop-filter: blur(6px);
  user-select: none;
}

.image-lightbox__toolbar {
  position: absolute;
  top: 16px;
  right: 20px;
  z-index: 2;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 10px;
  border-radius: 999px;
  background: rgba(24, 28, 34, 0.85);
  color: #f3f5f8;
}

.image-lightbox__toolbar button {
  display: grid;
  width: 30px;
  height: 30px;
  place-items: center;
  border: 0;
  border-radius: 999px;
  background: transparent;
  color: inherit;
  cursor: pointer;
}

.image-lightbox__toolbar button:hover {
  background: rgba(255, 255, 255, 0.14);
}

.image-lightbox__scale {
  min-width: 44px;
  text-align: center;
  font-size: 0.78rem;
  font-variant-numeric: tabular-nums;
}

.image-lightbox__stage {
  display: flex;
  width: 100%;
  height: 100%;
  align-items: center;
  justify-content: center;
  overflow: hidden;
  padding: 56px 32px 48px;
}

.image-lightbox__stage.is-draggable {
  cursor: grab;
}

.image-lightbox__stage.is-dragging {
  cursor: grabbing;
}

.image-lightbox__stage img {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  transition: transform 0.12s ease-out;
  will-change: transform;
}

.image-lightbox__stage.is-dragging img {
  transition: none;
}

.image-lightbox__caption {
  position: absolute;
  bottom: 14px;
  max-width: min(720px, 88vw);
  margin: 0;
  padding: 4px 12px;
  border-radius: 6px;
  background: rgba(20, 24, 30, 0.72);
  color: #e6ebf2;
  font-size: 0.82rem;
  text-align: center;
}
</style>
