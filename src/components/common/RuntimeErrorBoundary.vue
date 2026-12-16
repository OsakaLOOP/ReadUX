<script setup lang="ts">
import { ArrowLeft, Check, ChevronDown, ChevronUp, Copy, Info, RotateCcw, X } from "@lucide/vue";
import { nextTick, onErrorCaptured, ref, watch } from "vue";
import {
  clearRuntimeError,
  latestRuntimeError,
  resolveVueComponentName,
} from "../../services/runtimeErrors";
import {
  buildRuntimeErrorReport,
  formatRuntimeErrorText,
  type RuntimeErrorReport,
} from "../../utils/runtimeErrorFormat";

const props = withDefaults(
  defineProps<{
    resetKey?: string | number;
    canReturnHome?: boolean;
  }>(),
  {
    resetKey: "",
    canReturnHome: false,
  },
);

const emit = defineEmits<{
  returnHome: [];
}>();

const capturedError = ref<RuntimeErrorReport | null>(null);
const remounting = ref(false);
const copied = ref(false);
const showBannerStack = ref(false);
let copyTimer: ReturnType<typeof setTimeout> | undefined;

watch(
  () => props.resetKey,
  () => {
    capturedError.value = null;
    clearRuntimeError();
    showBannerStack.value = false;
  },
);

onErrorCaptured((err, instance, info) => {
  const comp = resolveVueComponentName(instance);
  const detail = [comp ? `组件: ${comp}` : "", info ? `阶段: ${info}` : ""]
    .filter(Boolean)
    .join(" · ");
  const report = buildRuntimeErrorReport("vue-render", err, detail);
  capturedError.value = report;
  clearRuntimeError();
  console.error("[ReadUX:ErrorBoundary]", detail || info, err);
  return false;
});

async function copyReport(report: RuntimeErrorReport) {
  try {
    await navigator.clipboard.writeText(formatRuntimeErrorText(report));
    copied.value = true;
    clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copied.value = false;
    }, 1800);
  } catch {
    // 剪贴板不可用时保留页面内文本供手动选中复制
  }
}

async function retryView() {
  capturedError.value = null;
  clearRuntimeError();
  showBannerStack.value = false;
  remounting.value = true;
  await nextTick();
  remounting.value = false;
}

function dismissBanner() {
  clearRuntimeError();
  showBannerStack.value = false;
}
</script>

<template>
  <section v-if="capturedError" class="runtime-error-fallback" role="alert">
    <div class="runtime-error-card">
      <div class="runtime-error-card__head">
        <Info :size="18" aria-hidden="true" />
        <div class="runtime-error-card__titles">
          <h2>界面渲染异常</h2>
          <p v-if="capturedError.detail">{{ capturedError.detail }}</p>
        </div>
      </div>

      <p class="runtime-error-card__message">{{ capturedError.message }}</p>

      <pre v-if="capturedError.stack" class="runtime-error-card__stack">{{ capturedError.stack }}</pre>

      <div class="runtime-error-card__actions">
        <button type="button" class="runtime-error-btn" @click="void copyReport(capturedError)">
          <Check v-if="copied" :size="14" aria-hidden="true" />
          <Copy v-else :size="14" aria-hidden="true" />
          <span>{{ copied ? "已复制诊断信息" : "复制诊断信息" }}</span>
        </button>
        <button type="button" class="runtime-error-btn runtime-error-btn--primary" @click="void retryView()">
          <RotateCcw :size="14" aria-hidden="true" />
          <span>重试当前页面</span>
        </button>
        <button
          v-if="canReturnHome"
          type="button"
          class="runtime-error-btn"
          @click="emit('returnHome')"
        >
          <ArrowLeft :size="14" aria-hidden="true" />
          <span>返回书架</span>
        </button>
      </div>
    </div>
  </section>

  <template v-else-if="!remounting">
    <div v-if="latestRuntimeError" class="runtime-error-banner" role="alert">
      <div class="runtime-error-banner__row">
        <Info :size="15" aria-hidden="true" />
        <span class="runtime-error-banner__text">
          <strong>运行异常：</strong>{{ latestRuntimeError.message }}
          <small v-if="latestRuntimeError.detail">（{{ latestRuntimeError.detail }}）</small>
        </span>
        <div class="runtime-error-banner__actions">
          <button
            v-if="latestRuntimeError.stack"
            type="button"
            class="runtime-error-btn runtime-error-btn--sm"
            @click="showBannerStack = !showBannerStack"
          >
            <ChevronUp v-if="showBannerStack" :size="13" aria-hidden="true" />
            <ChevronDown v-else :size="13" aria-hidden="true" />
            <span>{{ showBannerStack ? "收起堆栈" : "查看堆栈" }}</span>
          </button>
          <button
            type="button"
            class="runtime-error-btn runtime-error-btn--sm"
            @click="void copyReport(latestRuntimeError)"
          >
            <Check v-if="copied" :size="13" aria-hidden="true" />
            <Copy v-else :size="13" aria-hidden="true" />
            <span>{{ copied ? "已复制" : "复制" }}</span>
          </button>
          <button
            type="button"
            class="runtime-error-btn runtime-error-btn--sm runtime-error-btn--icon"
            title="关闭提示"
            aria-label="关闭异常提示"
            @click="dismissBanner"
          >
            <X :size="14" aria-hidden="true" />
          </button>
        </div>
      </div>
      <pre v-if="showBannerStack && latestRuntimeError.stack" class="runtime-error-banner__stack">{{ latestRuntimeError.stack }}</pre>
    </div>
    <slot />
  </template>
</template>

<style scoped>
.runtime-error-fallback {
  display: flex;
  flex: 1;
  min-height: 0;
  min-width: 0;
  overflow: auto;
  align-items: center;
  justify-content: center;
  padding: 24px 16px;
  background: var(--bg-primary);
  color: var(--text-primary);
}

.runtime-error-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  width: min(720px, 100%);
  max-width: 100%;
  padding: 18px 20px;
  border: 1px solid var(--novelty-high-border);
  border-radius: var(--radius-md);
  background: var(--bg-card);
  box-shadow: var(--shadow-sm);
}

.runtime-error-card__head {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  color: var(--novelty-high-text);
}

.runtime-error-card__titles {
  min-width: 0;
}

.runtime-error-card__titles h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
}

.runtime-error-card__titles p {
  margin: 2px 0 0;
  font-size: 12px;
  color: var(--text-secondary);
  overflow-wrap: anywhere;
}

.runtime-error-card__message {
  margin: 0;
  padding: 8px 12px;
  border-radius: var(--radius-sm);
  background: var(--novelty-high-bg);
  color: var(--novelty-high-text);
  font-size: 13px;
  line-height: 1.5;
  overflow-wrap: anywhere;
  user-select: text;
}

.runtime-error-card__stack,
.runtime-error-banner__stack {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid var(--border-color);
  border-radius: var(--radius-sm);
  background: var(--bg-secondary);
  color: var(--text-primary);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 12px;
  line-height: 1.45;
  max-height: 240px;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}

.runtime-error-card__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.runtime-error-banner {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 8px 16px;
  border-bottom: 1px solid var(--novelty-high-border);
  background: var(--novelty-high-bg);
  color: var(--novelty-high-text);
  font-size: 12.5px;
}

.runtime-error-banner__row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
}

.runtime-error-banner__text {
  flex: 1 1 220px;
  min-width: 0;
  overflow-wrap: anywhere;
  user-select: text;
}

.runtime-error-banner__actions {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  max-width: 100%;
}

.runtime-error-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  max-width: 100%;
  padding: 6px 12px;
  border: 1px solid var(--border-color);
  border-radius: var(--radius-sm);
  background: var(--bg-primary);
  color: var(--text-primary);
  font-size: 13px;
  line-height: 1.3;
  cursor: pointer;
}

.runtime-error-btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}

.runtime-error-btn--primary {
  border-color: transparent;
  background: var(--accent-color);
  color: #fff;
}

.runtime-error-btn--primary:hover {
  background: var(--accent-hover);
  color: #fff;
}

.runtime-error-btn--sm {
  padding: 3px 8px;
  font-size: 12px;
}

.runtime-error-btn--icon {
  padding: 3px 5px;
}
</style>
