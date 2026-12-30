<script setup lang="ts">
import { RotateCcw } from "@lucide/vue";
import {
  DEFAULT_READER_APPEARANCE,
  normalizeAppearance,
  type PageTurnAnimation,
  type ReaderAppearance,
  type ReaderColumnMode,
  type ReaderFontFamily,
  type ReaderStatusBarMode,
  type ReaderTextAlign,
  type ReaderTheme,
  type ReaderViewMode,
  type ReaderWritingModeSetting,
} from "../../reader/reading";
import ReaderSurface from "./ReaderSurface.vue";

const props = defineProps<{ show: boolean; appearance: ReaderAppearance }>();
const emit = defineEmits<{
  close: [];
  update: [value: ReaderAppearance];
}>();

function patchNumber(key: keyof ReaderAppearance, value: string) {
  emit("update", normalizeAppearance({ ...props.appearance, [key]: Number(value) }));
}

function patchField<K extends keyof ReaderAppearance>(key: K, value: ReaderAppearance[K]) {
  emit("update", normalizeAppearance({ ...props.appearance, [key]: value }));
}

/** 仅恢复文字与版式默认值，保留阅读模式、主题配色、注音策略与交互偏好。 */
function resetTypography() {
  emit(
    "update",
    normalizeAppearance({
      ...props.appearance,
      fontFamily: DEFAULT_READER_APPEARANCE.fontFamily,
      fontSize: DEFAULT_READER_APPEARANCE.fontSize,
      lineHeight: DEFAULT_READER_APPEARANCE.lineHeight,
      letterSpacing: DEFAULT_READER_APPEARANCE.letterSpacing,
      paragraphGap: DEFAULT_READER_APPEARANCE.paragraphGap,
      contentWidth: DEFAULT_READER_APPEARANCE.contentWidth,
      pageMarginX: DEFAULT_READER_APPEARANCE.pageMarginX,
      pageMarginY: DEFAULT_READER_APPEARANCE.pageMarginY,
      textAlign: DEFAULT_READER_APPEARANCE.textAlign,
      paragraphIndent: DEFAULT_READER_APPEARANCE.paragraphIndent,
    }),
  );
}

const VIEW_MODES: Array<{ value: ReaderViewMode; label: string }> = [
  { value: "paged", label: "分页" },
  { value: "scroll", label: "滚动" },
];

const WRITING_MODES: Array<{ value: ReaderWritingModeSetting; label: string }> = [
  { value: "auto", label: "自动" },
  { value: "horizontal-tb", label: "横排" },
  { value: "vertical-rl", label: "竖排" },
];

const COLUMN_MODES: Array<{ value: ReaderColumnMode; label: string }> = [
  { value: "auto", label: "自动" },
  { value: "single", label: "单栏" },
  { value: "double", label: "双栏" },
];

const FONT_FAMILIES: Array<{ value: ReaderFontFamily; label: string }> = [
  { value: "gothic", label: "黑体" },
  { value: "mincho", label: "明朝" },
  { value: "maru", label: "圆体" },
  { value: "system", label: "系统" },
];

const THEMES: Array<{ value: ReaderTheme; label: string }> = [
  { value: "paper", label: "纸白" },
  { value: "sepia", label: "米黄" },
  { value: "dark", label: "深色" },
  { value: "oled", label: "纯黑" },
  { value: "eink", label: "墨水屏" },
];

const ANIMATIONS: Array<{ value: PageTurnAnimation; label: string }> = [
  { value: "slide", label: "滑动" },
  { value: "fade", label: "淡入" },
  { value: "none", label: "无动画" },
];

const TEXT_ALIGNS: Array<{ value: ReaderTextAlign; label: string }> = [
  { value: "justify", label: "两端对齐" },
  { value: "start", label: "左对齐" },
];

const STATUS_BAR_MODES: Array<{ value: ReaderStatusBarMode; label: string }> = [
  { value: "full", label: "完整" },
  { value: "minimal", label: "精简" },
  { value: "off", label: "隐藏" },
];
</script>

<template>
  <ReaderSurface :show="show" variant="modal" title="阅读排版" @close="emit('close')">
    <template #actions>
      <button
        class="reset-button"
        type="button"
        title="恢复默认版式"
        aria-label="恢复默认版式"
        @click="resetTypography"
      >
        <RotateCcw :size="16" aria-hidden="true" />
      </button>
    </template>
    <div class="appearance-settings">
      <section class="setting-section" aria-label="阅读与视图">
        <h3 class="section-title">阅读与视图</h3>
        <div class="setting-group">
          <span class="setting-label">阅读模式</span>
          <div class="segmented">
            <button
              v-for="item in VIEW_MODES"
              :key="item.value"
              type="button"
              :class="{ active: appearance.viewMode === item.value }"
              @click="patchField('viewMode', item.value)"
            >{{ item.label }}</button>
          </div>
        </div>

        <div v-if="appearance.viewMode === 'paged'" class="setting-group">
          <span class="setting-label">排版方向</span>
          <div class="segmented">
            <button
              v-for="item in WRITING_MODES"
              :key="item.value"
              type="button"
              :class="{ active: appearance.writingMode === item.value }"
              @click="patchField('writingMode', item.value)"
            >{{ item.label }}</button>
          </div>
        </div>

        <div v-if="appearance.viewMode === 'paged'" class="setting-group">
          <span class="setting-label">分栏模式</span>
          <div class="segmented">
            <button
              v-for="item in COLUMN_MODES"
              :key="item.value"
              type="button"
              :class="{ active: appearance.columnMode === item.value }"
              @click="patchField('columnMode', item.value)"
            >{{ item.label }}</button>
          </div>
        </div>

        <div class="setting-group">
          <span class="setting-label">主题配色</span>
          <div class="segmented">
            <button
              v-for="item in THEMES"
              :key="item.value"
              type="button"
              :class="{ active: appearance.theme === item.value }"
              @click="patchField('theme', item.value)"
            >{{ item.label }}</button>
          </div>
        </div>
      </section>

      <section class="setting-section" aria-label="文字与版式">
        <h3 class="section-title">文字与版式</h3>
        <div class="setting-group">
          <span class="setting-label">字体</span>
          <div class="segmented">
            <button
              v-for="item in FONT_FAMILIES"
              :key="item.value"
              type="button"
              :class="{ active: appearance.fontFamily === item.value }"
              @click="patchField('fontFamily', item.value)"
            >{{ item.label }}</button>
          </div>
        </div>

        <label>
          <span>字号 <output>{{ appearance.fontSize }} px</output></span>
          <input type="range" min="14" max="32" step="1" :value="appearance.fontSize" @input="patchNumber('fontSize', ($event.target as HTMLInputElement).value)" />
        </label>
        <label>
          <span>行距 <output>{{ appearance.lineHeight.toFixed(2) }}</output></span>
          <input type="range" min="1.5" max="2.8" step="0.05" :value="appearance.lineHeight" @input="patchNumber('lineHeight', ($event.target as HTMLInputElement).value)" />
        </label>
        <label>
          <span>字距 <output>{{ appearance.letterSpacing.toFixed(2) }} em</output></span>
          <input type="range" min="-0.02" max="0.12" step="0.01" :value="appearance.letterSpacing" @input="patchNumber('letterSpacing', ($event.target as HTMLInputElement).value)" />
        </label>
        <label>
          <span>段距 <output>{{ appearance.paragraphGap }} px</output></span>
          <input type="range" min="8" max="40" step="2" :value="appearance.paragraphGap" @input="patchNumber('paragraphGap', ($event.target as HTMLInputElement).value)" />
        </label>
        <label v-if="appearance.viewMode === 'scroll'">
          <span>版心宽度 <output>{{ appearance.contentWidth }} px</output></span>
          <input type="range" min="520" max="1040" step="20" :value="appearance.contentWidth" @input="patchNumber('contentWidth', ($event.target as HTMLInputElement).value)" />
        </label>
        <template v-else>
          <label>
            <span>左右页边距 <output>{{ appearance.pageMarginX }} px</output></span>
            <input type="range" min="24" max="120" step="4" :value="appearance.pageMarginX" @input="patchNumber('pageMarginX', ($event.target as HTMLInputElement).value)" />
          </label>
          <label>
            <span>上下页边距 <output>{{ appearance.pageMarginY }} px</output></span>
            <input type="range" min="24" max="88" step="4" :value="appearance.pageMarginY" @input="patchNumber('pageMarginY', ($event.target as HTMLInputElement).value)" />
          </label>

          <div class="setting-group">
            <span class="setting-label">对齐方式</span>
            <div class="segmented">
              <button
                v-for="item in TEXT_ALIGNS"
                :key="item.value"
                type="button"
                :class="{ active: appearance.textAlign === item.value }"
                @click="patchField('textAlign', item.value)"
              >{{ item.label }}</button>
            </div>
          </div>

          <label class="toggle-row toggle-row--standalone">
            <input type="checkbox" :checked="appearance.paragraphIndent" @change="patchField('paragraphIndent', ($event.target as HTMLInputElement).checked)" />
            <span>首行缩进</span>
          </label>
        </template>
      </section>

      <section v-if="appearance.viewMode === 'paged'" class="setting-section" aria-label="翻页与界面">
        <h3 class="section-title">翻页与界面</h3>
        <div class="setting-group">
          <span class="setting-label">翻页动效</span>
          <div class="segmented">
            <button
              v-for="item in ANIMATIONS"
              :key="item.value"
              type="button"
              :disabled="appearance.theme === 'eink' && item.value !== 'none'"
              :class="{ active: appearance.pageAnimation === item.value }"
              @click="patchField('pageAnimation', item.value)"
            >{{ item.label }}</button>
          </div>
        </div>

        <div class="setting-group">
          <span class="setting-label">页脚状态栏</span>
          <div class="segmented">
            <button
              v-for="item in STATUS_BAR_MODES"
              :key="item.value"
              type="button"
              :class="{ active: appearance.statusBarMode === item.value }"
              @click="patchField('statusBarMode', item.value)"
            >{{ item.label }}</button>
          </div>
        </div>

        <div class="toggle-grid">
          <label class="toggle-row">
            <input type="checkbox" :checked="appearance.tapZoneTurnPage" @change="patchField('tapZoneTurnPage', ($event.target as HTMLInputElement).checked)" />
            <span>触摸边缘翻页</span>
          </label>
          <label class="toggle-row">
            <input type="checkbox" :checked="appearance.wheelTurnPage" @change="patchField('wheelTurnPage', ($event.target as HTMLInputElement).checked)" />
            <span>滚轮翻页</span>
          </label>
          <label class="toggle-row">
            <input type="checkbox" :checked="appearance.immersiveChrome" @change="patchField('immersiveChrome', ($event.target as HTMLInputElement).checked)" />
            <span>沉浸模式</span>
          </label>
          <label class="toggle-row">
            <input type="checkbox" :checked="appearance.showRunningHeader" @change="patchField('showRunningHeader', ($event.target as HTMLInputElement).checked)" />
            <span>常态页眉</span>
          </label>
          <label class="toggle-row">
            <input type="checkbox" :checked="appearance.showClockInStatusBar" @change="patchField('showClockInStatusBar', ($event.target as HTMLInputElement).checked)" />
            <span>页脚时间</span>
          </label>
        </div>
      </section>
    </div>
  </ReaderSurface>
</template>

<style scoped>
.appearance-settings {
  display: grid;
  gap: 16px;
  padding: 6px 18px 20px;
  max-height: min(74vh, 640px);
  overflow-y: auto;
}

.setting-section + .setting-section {
  padding-top: 14px;
  border-top: 1px solid color-mix(in srgb, var(--border-color) 75%, transparent);
}

.section-title {
  margin: 0 0 8px;
  color: var(--text-muted);
  font: 600 0.72rem/1.3 var(--font-ui);
  letter-spacing: 0.02em;
}

.setting-group {
  margin-top: 12px;
}

.section-title + .setting-group {
  margin-top: 0;
}

.setting-label {
  display: block;
  margin-bottom: 6px;
  color: var(--text-secondary);
  font-size: 0.78rem;
}

.segmented {
  display: flex;
  gap: 4px;
  padding: 3px;
  border-radius: 7px;
  background: var(--bg-secondary);
}

.segmented button {
  flex: 1;
  padding: 5px 6px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 0.75rem;
  cursor: pointer;
}

.segmented button.active {
  background: var(--bg-primary);
  color: var(--accent-color);
  font-weight: 600;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);
}

.segmented button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.reset-button {
  display: grid;
  width: 29px;
  height: 29px;
  place-items: center;
  border: 0;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

label {
  display: block;
  margin-top: 12px;
}

label span {
  display: flex;
  align-items: center;
  justify-content: space-between;
  color: var(--text-secondary);
  font-size: 0.78rem;
}

output {
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

input[type="range"] {
  width: 100%;
  margin-top: 6px;
  accent-color: var(--accent-color);
}

.toggle-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px 12px;
  margin-top: 12px;
}

.toggle-row {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 0;
  cursor: pointer;
}

.toggle-row--standalone {
  margin-top: 12px;
}

.toggle-row input {
  width: auto;
  margin: 0;
}
</style>
