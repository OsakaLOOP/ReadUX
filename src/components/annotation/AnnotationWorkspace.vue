<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  BookMarked,
  BookOpen,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CircleCheck,
  CircleHelp,
  Copy,
  Cpu,
  Database,
  Download,
  FileText,
  LayoutList,
  ListChecks,
  Minus,
  MoreHorizontal,
  Pause,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  Shuffle,
  SkipForward,
  SlidersHorizontal,
  Sparkles,
  Table2,
  Trash2,
  Undo2,
  X,
} from "@lucide/vue";
import AppModal from "./AppModal.vue";
import TrainingPool from "./TrainingPool.vue";
import type { LibraryBookSummary } from "../../reader/library";
import {
  pilotTargets,
  RATIO_PRESETS,
  type AuditVerdict,
  type Group,
  type ModelFilterMode,
} from "./model";
import { provenanceLabels, splitDescriptions } from "./constants";
import { categoryName, layers, splitNames, states, useAnnotation } from "./useAnnotation";

const props = defineProps<{ books: LibraryBookSummary[]; initialBook: string }>();
const {
  browsing, showDataset, queueMode, queueTitle, runQueue, busy, registry, overview, call, sync, refreshUnit, refreshTargeted, refreshStaleUnits, reanchorBook, bookVersionStatus, envInfo, writeProtection, isReadOnlyProtected, readOnlyReason, backgroundTask, cancelBackgroundTask, keepUnmatched, staleUnitCount, archiveSample, exportSets, setSampleSplit, evaluation,
  book, viewMode, sortMode, autoConfirm, showTableGloss, chapters, total, done, rows,
  opening, extracting, syncing, suggesting, exporting, savingIds, stoppingSuggest, loadingDetails,
  statusText, message, error, status, layer, category, chapter, query, key,
  llmTargetStatus, llmScope, llmStatus, llmStatusCounts, llmTargetCount, batch, limit, taskCount, pendingCount, doubtCount, hasAnySamples, bookTotalSamples, current, currentId, currentChapter, detail, detailsMap,
  position, page, pageSize, visible, columnSummary, scopeTotal, filteredTotal, counts, categories, categoryCounts,
  note, noteFor, choice, segments, expandedIds, hoveredOption, undoStack,
  openBook, extract, save, pickDetailOption, pickRowOption, rowChoice, rowSegments,
  isDistributionOpen, rowPercents, toggleDistributionMode, closeDistribution,
  applyPresetToRow, applyEqualToRow, adjustRowOptionPercent, nudgeRowOptionPercent,
  setSortMode, reshuffle, undoLast, toggleExpand, saveExpandedNote, ask, suggest, openLlmDialog, copyLlmExport, saveLlmExport, go,
  onnxModels, onnxRuntime, activeModelSha, compareModelSha, modelFilter, modelThreshold, onnxPreds, onnxSummary, onnxSummarySplit, loadingOnnxSummary, auditingIds,
  loadOnnxRuntime, pickOnnxRuntime, clearOnnxRuntime, importOnnxModel, deleteOnnxModel, renameOnnxModel, scanOnnxModel, loadOnnxSummary, auditOnnxSample,
} = useAnnotation(props.books, props.initialBook);

// 统一弹窗与抽屉状态（杜绝伪弹窗与弹窗套弹窗）
const manageOpen = ref(false);
const manageTab = ref<"model" | "books" | "groups" | "export">("model");
const guideOpen = ref(false);
const moreMenuOpen = ref(false);
const assistModalOpen = ref(false);
const exportTextModalOpen = ref(false);
const showAuditContext = ref(false);

const training = ref<InstanceType<typeof TrainingPool>>();
const datasetEntries = computed(() =>
  [...new Set(overview.value.groups.map((g) => g.category))].sort((a, b) =>
    categoryName(a).localeCompare(categoryName(b), "ja"),
  ),
);
const period = ref("");
const genre = ref("");
const author = ref("");
const split = ref("train");
const trainPct = ref(80);
const calPct = ref(10);
const blindPct = ref(10);
const includeManualEval = ref(false);
const trainingMode = ref("pilot");
const labels = provenanceLabels;
const entryFilter = ref("");
const splitFilter = ref("");
const targets = computed(() => pilotTargets(overview.value.groups));
const manual = ref(true);
const unverified = ref(false);
const entries = computed(() => [...new Set(overview.value.groups.map((g) => g.category))]);
const groups = computed(() =>
  overview.value.groups.filter(
    (g) =>
      (!entryFilter.value || entryFilter.value === g.category) &&
      (!splitFilter.value || splitFilter.value === g.split),
  ),
);
const keyFor = (g: Group) => JSON.stringify([g.category, g.genre, g.split]);
const target = (g: Group) => targets.value.get(g) ?? 0;
const ready = (g: Group) => Math.min(g.todo, Math.max(0, target(g) - g.pilot));
const remaining = computed(() => groups.value.reduce((n, g) => n + ready(g), 0));

const activeModelInfo = computed(() =>
  onnxModels.value.find((m) => m.model_sha256 === activeModelSha.value) ?? null,
);
const renamingModel = ref(false);
const renameModelDraft = ref("");
function startRenameModel() {
  if (!activeModelInfo.value) return;
  renameModelDraft.value = activeModelInfo.value.name;
  renamingModel.value = true;
}
async function submitRenameModel() {
  if (!activeModelSha.value) return;
  const ok = await renameOnnxModel(activeModelSha.value, renameModelDraft.value);
  if (ok) renamingModel.value = false;
}
function formatModelOption(m: { name: string; model_sha256: string; registered_at: number; pred_count: number }) {
  const shortSha = m.model_sha256.slice(0, 6);
  const dt = m.registered_at ? new Date(m.registered_at * 1000) : null;
  const dateStr = dt ? `${String(dt.getMonth() + 1).padStart(2, "0")}-${String(dt.getDate()).padStart(2, "0")}` : "";
  const tag = m.name.includes(shortSha) ? dateStr : [shortSha, dateStr].filter(Boolean).join(" · ");
  return `${m.name}${tag ? ` [${tag}]` : ""}（已扫 ${m.pred_count}）`;
}
const compareModelOptions = computed(() =>
  onnxModels.value.filter((m) => m.model_sha256 !== activeModelSha.value),
);

const scopeSelectValue = computed({
  get() {
    if (!queueMode.value) return "book";
    if (browsing.value) return training.value?.split ?? "train";
    return "book";
  },
  set(val: string) {
    if (val === "book") {
      if (queueMode.value) void openBook();
    } else {
      training.value?.openBrowse(val, category.value, status.value);
    }
  },
});

function openManage(tab: "model" | "books" | "groups" | "export") {
  moreMenuOpen.value = false;
  manageTab.value = tab;
  manageOpen.value = true;
  if (tab === "model") {
    void loadOnnxRuntime();
    if (activeModelSha.value) void loadOnnxSummary();
  }
}

function openAssistDialog(isBatch: boolean) {
  moreMenuOpen.value = false;
  ask(isBatch);
  assistModalOpen.value = true;
}

async function submitAssist() {
  assistModalOpen.value = false;
  await suggest();
}

function openExportTextDialog() {
  moreMenuOpen.value = false;
  openLlmDialog();
  exportTextModalOpen.value = true;
}

async function doCopyLlmExport() {
  await copyLlmExport();
  exportTextModalOpen.value = false;
}

async function doSaveLlmExport() {
  await saveLlmExport();
  exportTextModalOpen.value = false;
}

function jumpToModelFilter(cat: string, mode: ModelFilterMode, splitScope?: string) {
  manageOpen.value = false;
  modelFilter.value = mode;
  viewMode.value = "audit";
  const targetSplit = splitScope && splitScope !== "all" ? splitScope : "all";
  training.value?.openBrowse(targetSplit, cat, mode === "disagree_rule" ? "" : "confirmed");
}

watch(modelFilter, (mode) => {
  if (mode && activeModelSha.value && viewMode.value === "questionnaire") {
    viewMode.value = "audit";
  }
});

function optionLabelFor(sampleId: number, optionId: string | null | undefined): string {
  if (!optionId) return "—";
  const d = detailsMap.value.get(sampleId) ?? (detail.value?.id === sampleId ? detail.value : undefined);
  return d?.point.options.find((o) => o.option_id === optionId)?.label ?? optionId;
}

const VERDICT_LABELS: Record<AuditVerdict, string> = {
  model_error: "模型错",
  label_error: "标错已修",
  ambiguous: "语境模糊",
  rule_issue: "规则问题",
};

function fmtPct(v: number | null | undefined): string {
  if (v == null || !Number.isFinite(v)) return "—";
  return `${(v * 100).toFixed(1)}%`;
}

function closeMoreMenuOnOutside(e: MouseEvent) {
  if (!moreMenuOpen.value) return;
  if (!(e.target as HTMLElement)?.closest(".more-menu-wrap")) {
    moreMenuOpen.value = false;
  }
}
function closeOverlayOnEsc(e: KeyboardEvent) {
  if (e.key === "Escape") {
    if (moreMenuOpen.value) moreMenuOpen.value = false;
    else if (guideOpen.value) guideOpen.value = false;
  }
}
onMounted(() => {
  window.addEventListener("click", closeMoreMenuOnOutside);
  window.addEventListener("keydown", closeOverlayOnEsc);
});
onBeforeUnmount(() => {
  window.removeEventListener("click", closeMoreMenuOnOutside);
  window.removeEventListener("keydown", closeOverlayOnEsc);
});

watch([activeModelSha, compareModelSha, onnxSummarySplit, modelThreshold], () => {
  if (manageOpen.value && manageTab.value === "model" && activeModelSha.value) {
    void loadOnnxSummary();
  }
});

async function setQuota(g: Group, n: number | null) {
  const value = n === null ? null : Math.max(0, Math.floor(n));
  const previous = g.target;
  const change = (targetVal: number | null) => {
    overview.value = {
      ...overview.value,
      groups: overview.value.groups.map((item) =>
        keyFor(item) === keyFor(g) ? { ...item, target: targetVal } : item,
      ),
    };
  };
  change(value);
  try {
    await call("quota", { category: g.category, split: g.split, genre: g.genre, target: value });
  } catch (e) {
    change(previous);
    error.value = String(e);
  }
}

watch(
  [book, registry],
  ([id, reg]) => {
    if (reg) {
      author.value = reg.author;
      const legacy = reg.genre.match(/^(.+?)(\d{4}-\d{4})$/);
      genre.value = legacy?.[1] ?? reg.genre;
      period.value = reg.period ?? legacy?.[2] ?? "";
      split.value = reg.split;
    } else {
      author.value = props.books.find((b) => b.id === id)?.author || "";
      genre.value = "";
      period.value = "";
      split.value = "train";
    }
  },
  { immediate: true },
);

async function register() {
  try {
    error.value = "";
    const hadReg = Boolean(registry.value);
    const resetSamples = Boolean(registry.value?.split === "mixed" && split.value !== "mixed");
    overview.value = await call<typeof overview.value>("register", {
      genre: genre.value,
      period: period.value,
      author: author.value,
      split: split.value,
      reset_samples: resetSamples,
    });
    message.value = hadReg ? "已更新书籍分组" : "已加入数据集";
  } catch (e) {
    error.value = String(e);
  }
}

async function unregisterBook() {
  try {
    error.value = "";
    overview.value = await call<typeof overview.value>("unregister");
    message.value = "已移出数据集（已提取样本与标注保留）";
  } catch (e) {
    error.value = String(e);
  }
}

async function splitBookByRatio() {
  if (trainPct.value + calPct.value + blindPct.value !== 100) {
    error.value = "训练、校准与盲测比例之和必须等于 100%";
    return;
  }
  try {
    error.value = "";
    if (
      !registry.value ||
      registry.value.author !== author.value.trim() ||
      registry.value.genre !== genre.value.trim() ||
      registry.value.period !== period.value
    ) {
      await call("register", {
        genre: genre.value,
        period: period.value,
        author: author.value,
        split: "mixed",
        reset_samples: false,
      });
    }
    const res = await call<{
      counts: { train: number; calibration: number; blind_test: number; sentences: number };
      overview: typeof overview.value;
    }>("split_book", {
      train_pct: Math.max(0, Math.floor(trainPct.value || 0)),
      cal_pct: Math.max(0, Math.floor(calPct.value || 0)),
      blind_pct: Math.max(0, Math.floor(blindPct.value || 0)),
    });
    overview.value = res.overview;
    split.value = "mixed";
    message.value = `已按 ${res.counts.sentences} 个逻辑句切分：训练 ${res.counts.train} · 校准 ${res.counts.calibration} · 盲测 ${res.counts.blind_test} 条`;
  } catch (e) {
    error.value = String(e);
  }
}

async function start(g: Group, mode: string) {
  if (mode === "pilot" || mode === "stale") {
    if (await runQueue(g, mode, mode === "pilot" ? target(g) : g.stale)) manageOpen.value = false;
  } else {
    manageOpen.value = false;
    training.value?.groupView(g.category, g.genre, g.split, mode === "doubt" ? "doubt" : "");
  }
}

const guide = ref({ prompt: "", version: 0, tier: "" });
const editing = ref("");
const draft = ref("");
const tier = ref("");
const drafts = new Map<string, string>();
const savingGuide = ref(false);
async function rubric(saveFlag = false, selectedCat?: string, showDrawer = true) {
  const cat = selectedCat ?? (saveFlag ? editing.value : current.value?.category || category.value);
  if (!cat || savingGuide.value) return;
  if (editing.value) {
    if (draft.value === guide.value.prompt) drafts.delete(editing.value);
    else drafts.set(editing.value, draft.value);
  }
  savingGuide.value = true;
  try {
    const result = await call<typeof guide.value>("rubric", { category: cat, prompt: saveFlag ? draft.value : null });
    if (saveFlag) drafts.delete(cat);
    guide.value = result;
    editing.value = cat;
    draft.value = drafts.get(cat) ?? result.prompt;
    tier.value = result.tier;
    if (showDrawer) guideOpen.value = true;
    if (saveFlag) message.value = "已保存分类准则";
    return result;
  } catch (e) {
    error.value = String(e);
  } finally {
    savingGuide.value = false;
  }
}

const list = ref<HTMLElement>();
const content = ref<HTMLElement>();
const tableWrap = ref<HTMLElement>();

watch(
  currentId,
  () => {
    if (viewMode.value === "detail") {
      list.value?.querySelector("[aria-current=true]")?.scrollIntoView({ block: "nearest" });
      content.value?.scrollTo(0, 0);
    } else {
      tableWrap.value?.querySelector("tr.active")?.scrollIntoView({ block: "nearest" });
    }
  },
  { flush: "post" },
);

watch(
  page,
  () => {
    tableWrap.value?.scrollTo(0, 0);
  },
  { flush: "post" },
);

function onOptionWheel(rowId: number, optionId: string, e: WheelEvent) {
  if (!isDistributionOpen(rowId) || opening.value || savingIds.value.has(rowId)) return;
  e.preventDefault();
  nudgeRowOptionPercent(rowId, optionId, e.deltaY < 0 ? 10 : -10);
}
</script>

<template>
  <main class="annotation" aria-label="消歧标注">
    <!-- 第 1 层：精简主操作栏 -->
    <div class="bar">
      <h1><ListChecks :size="18" />消歧标注</h1>
      <template v-if="queueMode">
        <button :disabled="opening || Boolean(backgroundTask)" @click="openBook">
          <BookOpen :size="14" />返回单书
        </button>
        <span class="queue-pill">{{ queueTitle }}</span>
      </template>
      <template v-else>
        <select
          v-model="book"
          class="books"
          aria-label="标注书籍"
          :disabled="opening || Boolean(backgroundTask) || suggesting"
          :title="backgroundTask || suggesting ? '请先停止当前后台任务再切换书籍' : ''"
          @change="openBook"
        >
          <option v-for="b in books" :key="b.id" :value="b.id">{{ b.title }}</option>
        </select>
        <template v-if="!backgroundTask && total > done.size">
          <button
            :disabled="opening || Boolean(bookVersionStatus?.stale)"
            class="primary"
            :title="bookVersionStatus?.stale ? '请先重锚坐标至新版正文' : '并行抽取最多 10 个未处理文本段'"
            @click="extract(10)"
          >
            <Shuffle :size="14" />抽取 10 段
          </button>
          <button
            :disabled="opening || Boolean(bookVersionStatus?.stale)"
            :title="bookVersionStatus?.stale ? '请先重锚坐标至新版正文' : '并行提取当前书籍全部剩余文本段'"
            @click="extract()"
          >
            <Play :size="14" />{{ done.size ? '继续提取' : '提取全书' }}
          </button>
        </template>
        <div v-if="total && !backgroundTask" class="progress" :title="`已提取 ${done.size} / ${total} 个文本段`">
          <progress :max="total" :value="done.size" />{{ done.size }}/{{ total }}
        </div>
      </template>

      <div v-if="backgroundTask" class="progress bg-progress">
        <span>
          {{ backgroundTask.kind === 'extract' ? '抽取中' : backgroundTask.kind === 'scan' ? '模型扫描' : '刷新中' }}
          {{ backgroundTask.doneUnits }}/{{ backgroundTask.totalUnits || '…' }}
        </span>
        <button type="button" :disabled="backgroundTask.cancelling" @click="cancelBackgroundTask">
          <Pause :size="13" />{{ backgroundTask.cancelling ? '停止中' : '停止' }}
        </button>
      </div>
      <button v-if="suggesting" :disabled="stoppingSuggest" @click="stoppingSuggest = true">
        <Pause :size="14" />{{ stoppingSuggest ? '暂停中' : '暂停辅助' }}
      </button>

      <span class="grow" />

      <div class="mode-switch" role="group" aria-label="视图模式">
        <button type="button" :class="{ active: viewMode === 'detail' }" @click="viewMode = 'detail'">
          <LayoutList :size="14" />详情
        </button>
        <button type="button" :class="{ active: viewMode === 'questionnaire' }" @click="viewMode = 'questionnaire'">
          <Table2 :size="14" />问卷
        </button>
        <button
          v-if="activeModelSha"
          type="button"
          :class="{ active: viewMode === 'audit' }"
          title="模型错题核查与改标模式"
          @click="viewMode = 'audit'"
        >
          <ListChecks :size="14" />核查
        </button>
      </div>
      <label class="toggle" title="点选义项或归类后自动跳至下一条">
        <input v-model="autoConfirm" type="checkbox" />
        <span>自动下一条</span>
      </label>
      <button type="button" :disabled="!undoStack.length || opening" title="撤销 (Ctrl+Z)" @click="undoLast">
        <Undo2 :size="14" />撤销
      </button>

      <!-- 本地 ONNX 模型入口 -->
      <button
        type="button"
        :class="{ active: Boolean(activeModelInfo) }"
        :title="activeModelInfo ? `当前模型：${activeModelInfo.name}（高置信错 ${activeModelInfo.hce_count}）` : '导入或选择本地 ONNX 模型'"
        @click="openManage('model')"
      >
        <Cpu :size="14" />
        {{ activeModelInfo ? activeModelInfo.name : '本地模型' }}
        <span v-if="activeModelInfo?.hce_count" class="count-dot warn">{{ activeModelInfo.hce_count }}</span>
      </button>

      <button type="button" @click="openManage('books')">
        <Database :size="14" />数据集 · {{ overview.books.length }}本
      </button>
      <button type="button" @click="training?.openQuota()">配额</button>
      <button type="button" @click="training?.openBatches()">
        批次<span v-if="training?.pendingBatchCount" class="count-dot">{{ training.pendingBatchCount }}</span>
      </button>

      <!-- 收口所有低频工程工具与设置 -->
      <div class="more-menu-wrap">
        <button type="button" :class="{ active: moreMenuOpen }" title="更多工具与工程维护" @click.stop="moreMenuOpen = !moreMenuOpen">
          <MoreHorizontal :size="15" />更多
        </button>
        <div v-if="moreMenuOpen" class="more-menu-panel" @click.stop>
          <div class="menu-group">
            <span class="menu-title">标注工具</span>
            <button type="button" :disabled="!current && !category" @click="moreMenuOpen = false; rubric()">
              <BookMarked :size="14" />分类准则（右侧抽屉）
            </button>
            <button
              type="button"
              :disabled="evaluation || opening || suggesting || (!pendingCount && !doubtCount)"
              @click="openAssistDialog(true)"
            >
              <Sparkles :size="14" />API 批量预标（DeepSeek）
            </button>
            <button type="button" :disabled="evaluation || opening || exporting || !hasAnySamples" @click="openExportTextDialog">
              <FileText :size="14" />简版文本导出
            </button>
            <button type="button" @click="openManage('export')">
              <Download :size="14" />数据集与训练包导出
            </button>
          </div>
          <div class="menu-group">
            <span class="menu-title">规则与刷新</span>
            <button
              type="button"
              :disabled="!current || opening || isReadOnlyProtected || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
              @click="moreMenuOpen = false; refreshUnit()"
            >
              <RefreshCw :size="14" />刷新本段
            </button>
            <button
              v-if="!queueMode && (category || current)"
              type="button"
              :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
              @click="moreMenuOpen = false; refreshTargeted('category')"
            >
              <RefreshCw :size="14" />刷新本词条
            </button>
            <button
              v-if="!queueMode && visible.length"
              type="button"
              :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
              @click="moreMenuOpen = false; refreshTargeted('page')"
            >
              <RefreshCw :size="14" />刷新本页
            </button>
            <button
              v-if="!queueMode && total"
              type="button"
              :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
              @click="moreMenuOpen = false; refreshTargeted('all')"
            >
              <RefreshCw :size="14" />刷新全书
            </button>
            <button
              v-if="staleUnitCount"
              type="button"
              :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask)"
              @click="moreMenuOpen = false; refreshStaleUnits()"
            >
              <RefreshCw :size="14" />刷新未命中段 ({{ staleUnitCount }})
            </button>
            <button type="button" :disabled="opening || syncing || Boolean(backgroundTask) || !book" @click="moreMenuOpen = false; sync()">
              <RefreshCw :size="14" />重载规则目录
            </button>
          </div>
          <div class="menu-group">
            <span class="menu-title">全局 API Key（合成与批量预标共用）</span>
            <input v-model="key" type="password" autocomplete="off" placeholder="留空读 DEEPSEEK_API_KEY" />
          </div>
          <div v-if="envInfo" class="menu-meta">
            <span>规则：{{ envInfo.catalog_source === 'live_file' ? '源码热载' : '内置' }}</span>
            <span v-if="envInfo.worktree_global_db" class="warn">worktree · 全局库</span>
            <small :title="envInfo.db_path">修订：{{ envInfo.catalog_revision }}</small>
          </div>
        </div>
      </div>
    </div>

    <!-- 仅在异常/告警时显示的提示条 -->
    <div v-if="isReadOnlyProtected" class="notice version-banner" role="status">
      <span>
        只读保护：{{ readOnlyReason }}
        <template v-if="writeProtection.mode === 'read_only_protected'">
          （库 v{{ writeProtection.db_catalog_generated_at }} &gt; 当前 v{{ writeProtection.current_catalog_generated_at }}）
        </template>
      </span>
    </div>
    <div v-if="bookVersionStatus?.stale && !queueMode" class="notice version-banner" role="status">
      <span>正文已更新，当前显示历史版本标注（共 {{ bookVersionStatus.legacy_samples ?? 0 }} 条，已标注 {{ bookVersionStatus.legacy_edited ?? 0 }} 条）。</span>
      <span class="grow" />
      <button type="button" class="primary" :disabled="opening || Boolean(backgroundTask)" @click="reanchorBook">
        <RefreshCw :size="14" />重锚坐标至新版正文
      </button>
    </div>
    <div v-if="error" role="alert" class="notice">
      <span>{{ error }}</span>
      <button title="关闭" @click="error = ''"><X :size="15" /></button>
    </div>

    <!-- 仅在浏览训练集领取或存在激活对话批次时显示（平时零占高） -->
    <TrainingPool
      ref="training"
      :call="call"
      :registry="overview.books"
      :books="books"
      :api-key="key"
      :active-model-sha="activeModelSha"
      :busy="busy || isReadOnlyProtected"
      :category="category"
      :mode="queueMode"
      :status="status"
      :layer="layer"
      :query="query"
      :page="page"
      @browse="showDataset"
      @restore="(text, type) => { query = text; layer = type as typeof layer }"
      @queue="(entry, mode, list, details) => runQueue({ category: entry, genre: '跨书', split: 'train' }, mode, list.length, undefined, list, details)"
    />

    <div v-if="!hasAnySamples && !queueMode" class="empty">
      <BookOpen :size="34" :stroke-width="1.4" />
      <strong>
        {{ !books.length ? '书架中暂无书籍' : opening ? '正在读取书籍…' : extracting ? '正在提取首个文本段…' : (total > done.size ? '尚未提取消歧样本' : '本书暂无可标注的消歧样本') }}
      </strong>
      <span v-if="!extracting && !opening && total > done.size">
        {{ registry ? '请点击上方「抽取 10 段」或「提取全书」生成待标注样本。' : '请先在「数据集」中将本书加入数据集，再点击上方「抽取 10 段」或「提取全书」。' }}
      </span>
      <span v-if="statusText || message">{{ statusText || message }}</span>
      <button v-if="book && !total && !opening && !extracting" @click="openBook"><RotateCcw :size="14" />重新读取</button>
    </div>

    <template v-else>
      <!-- 第 2 层：唯一核心筛选条 -->
      <div class="filters">
        <select v-model="scopeSelectValue" aria-label="范围" class="scope-select">
          <option value="book">当前书籍</option>
          <option value="train">训练集</option>
          <option value="calibration">校准集</option>
          <option value="blind_test">盲测集</option>
          <option value="all">全部数据集</option>
        </select>
        <select v-model="layer" aria-label="对象类型">
          <option value="">全部类型</option>
          <option v-for="(name, id) in layers" :key="id" :value="id">{{ name }}</option>
        </select>
        <select v-model="category" aria-label="词条">
          <option value="">全部词条</option>
          <option v-for="id in (browsing ? datasetEntries : categories)" :key="id" :value="id">
            {{ categoryName(id) }} {{ browsing ? '' : '(' + (categoryCounts.get(id) ?? 0) + ')' }}
          </option>
        </select>
        <select v-if="!queueMode" v-model="chapter" aria-label="章节">
          <option value="">全部章节</option>
          <option v-for="c in chapters" :key="c.id" :value="c.id">{{ c.title }}</option>
        </select>
        <select v-if="activeModelSha" v-model="modelFilter" aria-label="模型筛选" class="model-filter-select">
          <option value="">全部模型结果</option>
          <option value="unaudited_err">未核查高置信错 (≥{{ Math.round(modelThreshold * 100) }}%)</option>
          <option value="high_conf_err">高置信错误 (≥{{ Math.round(modelThreshold * 100) }}%)</option>
          <option value="disagree_rule">模型 ≠ 规则</option>
          <option value="low_margin">低置信间隔 (≤25%)</option>
          <option v-if="compareModelSha" value="regression">新旧回退（旧对新错）</option>
          <option v-if="compareModelSha" value="fixed">新旧修复（旧错新对）</option>
          <option value="prev_model_err">{{ compareModelSha ? '上轮「模型错」' : '已标「模型错」' }}</option>
          <option value="audited">已核查</option>
        </select>
        <label class="search"><Search :size="14" /><input v-model="query" type="search" placeholder="搜索原文或词条" /></label>
        <button v-if="browsing" type="button" @click="training?.openMore()">高级筛选</button>
        <button
          class="icon"
          title="清除筛选"
          @click="layer = category = chapter = status = query = ''; modelFilter = ''; if (browsing) { training?.clearFilters() }"
        >
          <RotateCcw :size="14" />
        </button>
        <div v-if="!queueMode" class="mode-switch sort-switch" role="group" aria-label="排序方式">
          <button type="button" :class="{ active: sortMode === 'normal' }" @click="setSortMode('normal')">正常</button>
          <button type="button" :class="{ active: sortMode === 'random' }" @click="setSortMode('random')">随机</button>
        </div>
        <button v-if="!queueMode && sortMode === 'random'" type="button" class="icon" title="重新随机" @click="reshuffle">
          <Shuffle :size="14" />
        </button>
        <label v-if="viewMode === 'questionnaire'" class="toggle">
          <input v-model="showTableGloss" type="checkbox" />
          <span>释义</span>
        </label>
        <label v-if="viewMode === 'audit'" class="toggle">
          <input v-model="showAuditContext" type="checkbox" />
          <span>前后句</span>
        </label>
        <span class="grow" />
        <span v-if="statusText || message" role="status">{{ statusText || message }}</span>
      </div>

      <nav class="tabs" aria-label="标注状态">
        <button :class="{ active: !status }" @click="status = ''">全部 <b>{{ scopeTotal }}</b></button>
        <button v-for="(name, id) in states" :key="id" :class="{ active: status === id }" @click="status = id">
          {{ name }} <b>{{ counts[id] }}</b>
        </button>
      </nav>

      <!-- 详情模式 -->
      <div v-if="viewMode === 'detail'" class="workspace">
        <aside>
          <div ref="list" class="items">
            <button v-for="r in visible" :key="r.id" :aria-current="r.id === currentId" @click="currentId = r.id">
              <span class="row">
                <strong lang="ja">{{ r.surface || categoryName(r.category) }}</strong>
                <small>{{ layers[r.layer] }}</small>
                <small v-if="r.has_scores" class="dist-tag">分布</small>
                <small v-if="onnxPreds[String(r.id)]?.disagree_label" class="onnx-err-dot" title="模型预测与当前标注不一致">
                  {{ Math.round(onnxPreds[String(r.id)].confidence * 100) }}%
                </small>
                <small v-if="onnxPreds[String(r.id)]?.audit" class="audit-tag">
                  {{ VERDICT_LABELS[onnxPreds[String(r.id)].audit!.verdict] }}
                </small>
                <small v-if="r.option_missing" class="warn">待改选</small>
                <small v-else-if="r.stale === 2" class="warn">未命中</small>
                <span class="grow" />
                <small :class="r.status">{{ states[r.status] }}</small>
              </span>
              <span class="excerpt" lang="ja">{{ r.excerpt }}</span>
            </button>
            <div v-if="!filteredTotal" class="empty">没有符合条件的样本</div>
          </div>
          <div class="foot">
            <button title="上一页" :disabled="!page" @click="go((page - 1) * pageSize)"><ChevronLeft :size="16" /></button>
            {{ filteredTotal ? page + 1 : 0 }} / {{ Math.ceil(filteredTotal / pageSize) }}
            <button title="下一页" :disabled="(page + 1) * pageSize >= filteredTotal" @click="go((page + 1) * pageSize)"><ChevronRight :size="16" /></button>
          </div>
        </aside>

        <section v-if="current && detail" class="editor">
          <div class="title">
            <strong>{{ layers[current.layer] }} · {{ categoryName(current.category) }}</strong>
            <small class="chapter">
              {{ current.text_source === 'synthetic' ? '合成例句' : (books.find(b => b.id === current?.book_id)?.title ?? currentChapter) }}
              <template v-if="current.provenance"> · {{ labels[current.provenance] }}</template>
            </small>
            <span v-if="detail.branch_id" class="env-badge ellipsis-badge" :title="`命中分支: ${detail.branch_id}`">
              分支: {{ detail.branch_id }}
            </span>
            <span v-if="detail.stale === 2 && detail.suppressed_by" class="env-badge warn ellipsis-badge" :title="`拦截归因: ${detail.suppressed_by}`">
              拦截: {{ detail.suppressed_by }}
            </span>
            <template v-if="detail.stale === 2">
              <button :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)" @click="archiveSample(detail.id)">归档</button>
              <button :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)" @click="keepUnmatched(detail.id)">保留</button>
            </template>
            <select
              v-if="registry"
              class="sample-split-select"
              aria-label="样本所属数据集"
              :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)"
              :value="detail.split === detail.book_split ? '' : (detail.split ?? '')"
              @change="setSampleSplit(detail.id, ($event.target as HTMLSelectElement).value || null)"
            >
              <option value="">{{ detail.book_split && detail.book_split !== 'mixed' ? `随书籍（${splitNames[detail.book_split]}）` : '未指定分组' }}</option>
              <option value="train">归入训练集</option>
              <option value="calibration">归入校准集</option>
              <option value="blind_test">归入盲测集</option>
            </select>
            <button type="button" class="icon" title="查看/编辑分类准则" @click="rubric()"><BookMarked :size="14" /></button>
            <span class="grow" />
            <button title="上一条 (↑/K)" :disabled="!position" @click="go(position - 1)"><ChevronLeft :size="16" /></button>
            {{ filteredTotal ? position + 1 : 0 }} / {{ filteredTotal }}
            <button title="下一条 (↓/J)" :disabled="position + 1 >= filteredTotal" @click="go(position + 1)"><ChevronRight :size="16" /></button>
          </div>

          <div ref="content" class="content">
            <div lang="ja" class="context">
              <p v-if="detail.sentence.prev_sentence">{{ detail.sentence.prev_sentence }}</p>
              <p class="sentence"><span v-for="(s, i) in segments" :key="i" :class="s.kind">{{ s.text }}</span></p>
              <p v-if="detail.sentence.next_sentence">{{ detail.sentence.next_sentence }}</p>
            </div>

            <!-- 本地 ONNX 模型输出与核查栏 -->
            <div
              v-if="onnxPreds[String(detail.id)]"
              class="onnx-strip"
              :class="{ mismatch: onnxPreds[String(detail.id)].disagree_label }"
            >
              <div class="onnx-strip-head">
                <Cpu :size="14" />
                <span>
                  模型预测：<b>{{ optionLabelFor(detail.id, onnxPreds[String(detail.id)].pred_option) }}</b>
                  （{{ (onnxPreds[String(detail.id)].confidence * 100).toFixed(1) }}%）
                </span>
                <span v-if="onnxPreds[String(detail.id)].disagree_label" class="onnx-pill err">与当前标注不一致</span>
                <span v-else-if="detail.status === 'confirmed'" class="onnx-pill ok">与标注一致</span>
                <span v-if="onnxPreds[String(detail.id)].disagree_rule" class="onnx-pill warn">推翻规则</span>
                <span v-if="onnxPreds[String(detail.id)].compare" class="onnx-cmp">
                  旧版：{{ optionLabelFor(detail.id, onnxPreds[String(detail.id)].compare!.pred_option) }}
                  ({{ (onnxPreds[String(detail.id)].compare!.confidence * 100).toFixed(1) }}%)
                </span>
                <span v-if="onnxPreds[String(detail.id)].audit" class="audit-tag">
                  已核查：{{ VERDICT_LABELS[onnxPreds[String(detail.id)].audit!.verdict] }}
                </span>
              </div>
              <div class="onnx-probs">
                <span
                  v-for="(prob, optId) in onnxPreds[String(detail.id)].scores"
                  :key="optId"
                  class="onnx-prob-pill"
                  :class="{
                    pred: optId === onnxPreds[String(detail.id)].pred_option,
                    gold: optId === detail.selected_option_id,
                  }"
                >
                  {{ optionLabelFor(detail.id, String(optId)) }} <b>{{ Math.round(prob * 100) }}%</b>
                </span>
              </div>
              <div class="onnx-actions">
                <button
                  type="button"
                  :disabled="isReadOnlyProtected || auditingIds.has(detail.id)"
                  title="确认原标注无误，确实是模型预测错了"
                  @click="auditOnnxSample(detail.id, 'model_error', null, note)"
                >
                  模型错
                </button>
                <button
                  type="button"
                  class="primary"
                  :disabled="isReadOnlyProtected || auditingIds.has(detail.id)"
                  :title="`将当前标注修正为「${optionLabelFor(detail.id, choice && choice !== detail.selected_option_id ? choice : onnxPreds[String(detail.id)].pred_option)}」并记为标错已修`"
                  @click="auditOnnxSample(detail.id, 'label_error', (choice && choice !== detail.selected_option_id) ? choice : onnxPreds[String(detail.id)].pred_option, note)"
                >
                  {{ choice && choice !== detail.selected_option_id ? `按所选改标（${optionLabelFor(detail.id, choice)}）` : `采纳模型改标（${optionLabelFor(detail.id, onnxPreds[String(detail.id)].pred_option)}）` }}
                </button>
                <button
                  type="button"
                  :disabled="isReadOnlyProtected || auditingIds.has(detail.id)"
                  @click="auditOnnxSample(detail.id, 'ambiguous', null, note)"
                >
                  语境模糊
                </button>
                <button
                  type="button"
                  :disabled="isReadOnlyProtected || auditingIds.has(detail.id)"
                  @click="auditOnnxSample(detail.id, 'rule_issue', null, note)"
                >
                  规则/准则问题
                </button>
              </div>
            </div>

            <div class="row subhead">
              <strong>{{ current.layer === 'attachment' ? '依存目标' : '候选义项' }}</strong>
              <small>{{ detail.point.options.length }} 项</small>
              <div v-if="detail.point.options.length >= 2" class="preset-strip" aria-label="快捷置信度档位">
                <button v-for="p in RATIO_PRESETS" :key="p.label" type="button" class="preset-chip" @click="applyPresetToRow(detail.id, p.primary)">
                  {{ p.label }}
                </button>
                <button type="button" class="preset-chip" @click="applyEqualToRow(detail.id)">均分</button>
              </div>
              <span class="grow" />
              <button v-if="detail.point.options.length >= 2" type="button" :class="{ active: isDistributionOpen(detail.id) }" @click="toggleDistributionMode(detail.id)">
                <SlidersHorizontal :size="14" />{{ isDistributionOpen(detail.id) ? '切回单选' : '概率配比' }}
              </button>
              <button
                v-if="!evaluation && detail.stale !== 2 && (detail.status === 'pending' || detail.status === 'review' || detail.status === 'doubt')"
                :disabled="opening || suggesting || savingIds.has(detail.id)"
                @click="openAssistDialog(false)"
              >
                <Sparkles :size="14" />{{ detail.suggestion ? '重新获取建议' : '获取建议' }}
              </button>
            </div>

            <div v-if="isDistributionOpen(detail.id) || detail.confidence_scores" class="dist-summary" :class="{ editing: isDistributionOpen(detail.id) }">
              <span class="dist-summary-label">{{ isDistributionOpen(detail.id) ? '当前配比' : '已保存分布' }}：</span>
              <div class="dist-pills">
                <template v-for="o in detail.point.options" :key="o.option_id">
                  <span v-if="(rowPercents(detail.id)[o.option_id] ?? 0) > 0" class="dist-pill">
                    {{ o.label }} <b>{{ rowPercents(detail.id)[o.option_id] }}%</b>
                  </span>
                </template>
              </div>
              <button v-if="!isDistributionOpen(detail.id)" type="button" class="preset-chip" @click="toggleDistributionMode(detail.id)">调整</button>
              <button v-else type="button" class="preset-chip" @click="closeDistribution(detail.id)">取消</button>
            </div>

            <div v-if="detail.suggestion" class="reason">
              <strong>{{ detail.model || '模型' }} · 准则 v{{ detail.rubric_version ?? '—' }} · {{ detail.confidence ?? '—' }} · {{ detail.point.options.find(o => o.option_id === detail?.suggestion)?.label }}</strong>
              {{ detail.reason }}
            </div>

            <div class="choices">
              <div
                v-for="(o, i) in detail.point.options"
                :key="o.option_id"
                class="choice-card"
                :class="{
                  chosen: choice === o.option_id,
                  weighted: (rowPercents(detail.id)[o.option_id] ?? 0) > 0,
                  'split-opt': o.option_id === 'literal_split',
                }"
                :style="(rowPercents(detail.id)[o.option_id] ?? 0) > 0 ? { '--pct': rowPercents(detail.id)[o.option_id] + '%' } : undefined"
              >
                <label class="choice-main" @click.prevent="pickDetailOption(o.option_id, $event.shiftKey)">
                  <input type="radio" :checked="choice === o.option_id" name="choice" @keydown.space.prevent="pickDetailOption(o.option_id, $event.shiftKey)" />
                  <span class="option">
                    <span class="row">
                      <kbd v-if="i < 9" class="keycap">{{ i + 1 }}</kbd>
                      <strong>{{ o.label }}</strong>
                      <small v-if="o.is_fallback">{{ current.layer === 'attachment' ? '原挂靠' : '规则主选' }}</small>
                      <small v-if="o.option_id === 'literal_split'" class="split-tag">字面拆分回退</small>
                      <small v-if="detail.suggestion === o.option_id" class="review">LLM建议</small>
                      <small v-if="onnxPreds[String(detail.id)]?.pred_option === o.option_id" class="onnx-tag">
                        ONNX {{ Math.round(onnxPreds[String(detail.id)].confidence * 100) }}%
                      </small>
                      <CircleCheck v-if="detail.selected_option_id === o.option_id" :size="15" class="confirmed" />
                      <span class="grow" />
                      <small v-if="(rowPercents(detail.id)[o.option_id] ?? 0) > 0" class="pct-tag">
                        {{ rowPercents(detail.id)[o.option_id] }}%
                      </small>
                    </span>
                    <span v-if="o.gloss">{{ o.gloss }}</span>
                    <span v-else-if="detail.point.candidate_heads[i]">
                      句中第 {{ detail.point.candidate_heads[i].head_char_range[0] - detail.sentence_start + 1 }} 字
                    </span>
                  </span>
                </label>
                <div v-if="isDistributionOpen(detail.id)" class="choice-slider-row" @click.stop>
                  <button type="button" class="step-btn" :disabled="(rowPercents(detail.id)[o.option_id] ?? 0) <= 0" @click="nudgeRowOptionPercent(detail.id, o.option_id, -10)">
                    <Minus :size="12" />
                  </button>
                  <input type="range" min="0" max="100" step="5" :value="rowPercents(detail.id)[o.option_id] ?? 0" @input="adjustRowOptionPercent(detail.id, o.option_id, Number(($event.target as HTMLInputElement).value))" />
                  <button type="button" class="step-btn" :disabled="(rowPercents(detail.id)[o.option_id] ?? 0) >= 100" @click="nudgeRowOptionPercent(detail.id, o.option_id, 10)">
                    <Plus :size="12" />
                  </button>
                  <span class="pct-readout">{{ rowPercents(detail.id)[o.option_id] ?? 0 }}%</span>
                </div>
              </div>
            </div>
            <input :value="note" class="note" placeholder="备注（自动保存）" aria-label="标注备注" @input="saveExpandedNote(detail.id, ($event.target as HTMLInputElement).value)" />
          </div>

          <div class="foot actions">
            <small :class="detail.status">{{ states[detail.status] }}</small>
            <button v-if="detail.status !== 'pending'" :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)" @click="save('pending')">
              <RotateCcw :size="14" />{{ detail.status === 'review' ? '清除建议并重置' : '重置为待标注' }}
            </button>
            <span class="grow" />
            <button :class="{ active: detail.status === 'doubt' }" :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)" @click="save('doubt')">
              <CircleHelp :size="15" />存疑 (Q)
            </button>
            <button :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)" @click="save('skipped')">
              <SkipForward :size="15" />跳过 (S)
            </button>
            <button
              class="primary"
              :disabled="(isDistributionOpen(detail.id) ? !Object.keys(rowPercents(detail.id)).length : !choice) || opening || isReadOnlyProtected || savingIds.has(detail.id)"
              @click="save('confirmed')"
            >
              <Check :size="16" />
              {{ isDistributionOpen(detail.id) ? '确认概率分布' : '确认选择' }}
            </button>
          </div>
        </section>
        <div v-else class="empty">{{ current ? '读取中…' : '暂无样本' }}</div>
      </div>

      <!-- 模型核查模式（独立于普通标注，免折叠一键归类与改标） -->
      <div v-else-if="viewMode === 'audit'" class="questionnaire audit-view">
        <div class="questionnaire-wrap">
          <div v-if="!visible.length" class="empty">
            <strong>没有符合条件的样本</strong>
            <p>可切换模型筛选条件或清空搜索重试</p>
          </div>
          <table v-else class="q-table audit-table">
            <thead>
              <tr>
                <th class="audit-sentence-col">句子与语境</th>
                <th class="audit-compare-col">当前标 / 模型输出</th>
                <th class="audit-act-col">一键核查</th>
              </tr>
            </thead>
            <tbody>
              <template v-for="(r, rowIdx) in visible" :key="r.id">
                <tr
                  class="q-row audit-row"
                  :class="[
                    `status-${r.status}`,
                    {
                      active: r.id === currentId,
                      saving: savingIds.has(r.id) || auditingIds.has(r.id),
                      audited: Boolean(onnxPreds[String(r.id)]?.audit),
                    },
                  ]"
                  @click="go(page * pageSize + rowIdx)"
                >
                  <td class="q-sentence-cell audit-sentence-cell">
                    <div class="audit-sentence-main" lang="ja">
                      <template v-if="detailsMap.get(r.id)">
                        <template v-for="(s, idx) in rowSegments(detailsMap.get(r.id)!)" :key="idx">
                          <mark v-if="s.kind" :class="s.kind">{{ s.text }}</mark>
                          <template v-else>{{ s.text }}</template>
                        </template>
                      </template>
                      <template v-else>{{ r.excerpt }}</template>
                    </div>
                    <div class="audit-meta-line">
                      <small>{{ categoryName(r.category) }}</small>
                      <small :class="r.status">{{ states[r.status] }}</small>
                      <span v-if="onnxPreds[String(r.id)]?.audit" class="audit-tag">
                        已核查：{{ VERDICT_LABELS[onnxPreds[String(r.id)].audit!.verdict] }}
                      </span>
                      <span v-if="onnxPreds[String(r.id)]?.compare" class="muted-note">
                        旧版 {{ optionLabelFor(r.id, onnxPreds[String(r.id)].compare!.pred_option) }} {{ Math.round(onnxPreds[String(r.id)].compare!.confidence * 100) }}%
                      </span>
                    </div>
                    <div v-if="showAuditContext && detailsMap.get(r.id)" class="audit-context-inline" lang="ja">
                      <div v-if="detailsMap.get(r.id)?.sentence.prev_sentence">前：{{ detailsMap.get(r.id)?.sentence.prev_sentence }}</div>
                      <div v-if="detailsMap.get(r.id)?.sentence.next_sentence">后：{{ detailsMap.get(r.id)?.sentence.next_sentence }}</div>
                    </div>
                  </td>

                  <td class="audit-compare-cell" @click.stop="go(page * pageSize + rowIdx)">
                    <template v-if="onnxPreds[String(r.id)]">
                      <div class="audit-pair">
                        <span class="audit-pill gold" title="当前标注">
                          标：<b>{{ optionLabelFor(r.id, detailsMap.get(r.id)?.selected_option_id) }}</b>
                        </span>
                        <span class="audit-arrow">→</span>
                        <span
                          class="audit-pill"
                          :class="onnxPreds[String(r.id)].disagree_label ? 'err' : 'ok'"
                          title="当前 ONNX 模型预测"
                        >
                          模：<b>{{ optionLabelFor(r.id, onnxPreds[String(r.id)].pred_option) }}</b>
                          {{ Math.round(onnxPreds[String(r.id)].confidence * 100) }}%
                        </span>
                      </div>
                      <div v-if="detailsMap.get(r.id)?.point.options.length" class="audit-opts">
                        <button
                          v-for="(opt, optIdx) in detailsMap.get(r.id)!.point.options"
                          :key="opt.option_id"
                          type="button"
                          class="audit-opt-chip"
                          :class="{
                            gold: detailsMap.get(r.id)?.selected_option_id === opt.option_id,
                            pred: onnxPreds[String(r.id)].pred_option === opt.option_id,
                          }"
                          :title="`点击改标为「${opt.label}」并记为标错已修 (快捷键 ${optIdx + 1})`"
                          :disabled="isReadOnlyProtected || auditingIds.has(r.id)"
                          @click="auditOnnxSample(r.id, 'label_error', opt.option_id, noteFor(detailsMap.get(r.id)))"
                        >
                          <span>{{ opt.label }}</span>
                          <small v-if="onnxPreds[String(r.id)].scores[opt.option_id] != null">
                            {{ Math.round(onnxPreds[String(r.id)].scores[opt.option_id] * 100) }}%
                          </small>
                        </button>
                      </div>
                    </template>
                    <span v-else class="muted-note">尚未扫描该句</span>
                  </td>

                  <td class="audit-act-cell" @click.stop="go(page * pageSize + rowIdx)">
                    <div class="audit-btns">
                      <template v-if="onnxPreds[String(r.id)]">
                        <button
                          type="button"
                          class="audit-btn"
                          :class="{ chosen: onnxPreds[String(r.id)].audit?.verdict === 'model_error' }"
                          title="标注正确，模型判错 (M)"
                          :disabled="isReadOnlyProtected || auditingIds.has(r.id)"
                          @click="auditOnnxSample(r.id, 'model_error', null, noteFor(detailsMap.get(r.id)))"
                        >
                          <kbd v-if="r.id === currentId" class="keycap">M</kbd>模型错
                        </button>
                        <button
                          v-if="onnxPreds[String(r.id)].disagree_label"
                          type="button"
                          class="audit-btn primary"
                          :class="{ chosen: onnxPreds[String(r.id)].audit?.verdict === 'label_error' }"
                          :title="`改标为「${optionLabelFor(r.id, onnxPreds[String(r.id)].pred_option)}」并记为标错 (L)`"
                          :disabled="isReadOnlyProtected || auditingIds.has(r.id)"
                          @click="auditOnnxSample(r.id, 'label_error', onnxPreds[String(r.id)].pred_option, noteFor(detailsMap.get(r.id)))"
                        >
                          <kbd v-if="r.id === currentId" class="keycap">L</kbd>采纳改标
                        </button>
                        <button
                          type="button"
                          class="audit-btn"
                          :class="{ chosen: onnxPreds[String(r.id)].audit?.verdict === 'ambiguous' }"
                          title="语境本身两可或信息不足 (A)"
                          :disabled="isReadOnlyProtected || auditingIds.has(r.id)"
                          @click="auditOnnxSample(r.id, 'ambiguous', null, noteFor(detailsMap.get(r.id)))"
                        >
                          <kbd v-if="r.id === currentId" class="keycap">A</kbd>模糊
                        </button>
                        <button
                          type="button"
                          class="audit-btn"
                          :class="{ chosen: onnxPreds[String(r.id)].audit?.verdict === 'rule_issue' }"
                          title="分类准则边界未写明或规则提取有误 (R)"
                          :disabled="isReadOnlyProtected || auditingIds.has(r.id)"
                          @click="auditOnnxSample(r.id, 'rule_issue', null, noteFor(detailsMap.get(r.id)))"
                        >
                          <kbd v-if="r.id === currentId" class="keycap">R</kbd>准则
                        </button>
                      </template>
                      <button
                        type="button"
                        class="icon"
                        :class="{ active: expandedIds.has(r.id) }"
                        title="展开前后句、原理由与备注 (V)"
                        @click="toggleExpand(r.id)"
                      >
                        <ChevronDown :size="14" />
                      </button>
                    </div>
                  </td>
                </tr>

                <tr v-if="expandedIds.has(r.id) && detailsMap.get(r.id)" class="q-expand-row">
                  <td colspan="3">
                    <div class="q-expand-box">
                      <p v-if="detailsMap.get(r.id)?.sentence.prev_sentence" lang="ja" class="q-neighbor">前句：{{ detailsMap.get(r.id)?.sentence.prev_sentence }}</p>
                      <p v-if="detailsMap.get(r.id)?.sentence.next_sentence" lang="ja" class="q-neighbor">后句：{{ detailsMap.get(r.id)?.sentence.next_sentence }}</p>
                      <p v-if="detailsMap.get(r.id)?.reason" class="q-reason"><strong>{{ detailsMap.get(r.id)?.model || '标注理由' }} · </strong>{{ detailsMap.get(r.id)?.reason }}</p>
                      <input
                        class="q-note"
                        :value="noteFor(detailsMap.get(r.id))"
                        placeholder="核查备注（自动保存）"
                        @keydown.enter="($event.target as HTMLInputElement).blur()"
                        @input="saveExpandedNote(r.id, ($event.target as HTMLInputElement).value)"
                      />
                    </div>
                  </td>
                </tr>
              </template>
            </tbody>
          </table>
        </div>
        <div class="foot">
          <button title="上一页" :disabled="!page" @click="go((page - 1) * pageSize)"><ChevronLeft :size="16" /></button>
          第 {{ filteredTotal ? page + 1 : 0 }} / {{ Math.ceil(filteredTotal / pageSize) }} 页 · 共 {{ filteredTotal }} 条
          <button title="下一页" :disabled="(page + 1) * pageSize >= filteredTotal" @click="go((page + 1) * pageSize)"><ChevronRight :size="16" /></button>
          <span class="q-hints">快捷键：M 模型错 · L 采纳改标 · A 模糊 · R 准则 · 1–9 改标义项 · J/K 换行 · V 展开前后句</span>
        </div>
      </div>

      <!-- 问卷模式 -->
      <div v-else class="questionnaire">
        <div ref="tableWrap" class="questionnaire-wrap">
          <div v-if="!filteredTotal" class="empty">没有符合条件的样本</div>
          <table v-else class="q-table">
            <thead>
              <tr>
                <th class="q-sentence-col">
                  句子
                  <small v-if="loadingDetails">（加载中…）</small>
                </th>
                <template v-if="columnSummary.sharedHeaders">
                  <th v-for="(hdr, idx) in columnSummary.sharedHeaders" :key="hdr.option_id" class="q-opt-col" :title="hdr.gloss || hdr.label">
                    <kbd v-if="idx < 9" class="keycap">{{ idx + 1 }}</kbd>{{ hdr.label }}
                    <small v-if="hdr.option_id === 'literal_split'" class="q-badge split">拆分</small>
                  </th>
                </template>
                <template v-else>
                  <th v-for="idx in columnSummary.maxOptions" :key="idx" class="q-opt-col">选项 {{ idx }}</th>
                </template>
                <th class="q-act-col" aria-label="行操作">操作</th>
              </tr>
            </thead>
            <tbody>
              <template v-for="r in visible" :key="r.id">
                <tr
                  :class="['q-row', 'status-' + r.status, { active: r.id === currentId, saving: savingIds.has(r.id), distributing: isDistributionOpen(r.id) }]"
                  @click="currentId = r.id"
                >
                  <td class="q-sentence-cell" lang="ja" :title="layers[r.layer] + ' · ' + categoryName(r.category) + ' · ' + states[r.status]">
                    <small v-if="r.text_source === 'synthetic'">合成 · </small>
                    <template v-if="detailsMap.get(r.id)">
                      <small v-if="r.number">#{{ String(r.number).padStart(3, '0') }} · </small>
                      <span v-for="(seg, idx) in rowSegments(detailsMap.get(r.id)!)" :key="idx" :class="seg.kind">{{ seg.text }}</span>
                    </template>
                    <span v-else>{{ r.excerpt }}</span>
                    <span
                      v-if="onnxPreds[String(r.id)]"
                      class="q-onnx-badge"
                      :class="{ err: onnxPreds[String(r.id)].disagree_label }"
                    >
                      模型 {{ optionLabelFor(r.id, onnxPreds[String(r.id)].pred_option) }} {{ Math.round(onnxPreds[String(r.id)].confidence * 100) }}%
                    </span>
                    <span v-if="onnxPreds[String(r.id)]?.audit" class="audit-tag">
                      {{ VERDICT_LABELS[onnxPreds[String(r.id)].audit!.verdict] }}
                    </span>
                  </td>

                  <template v-for="colIdx in columnSummary.maxOptions" :key="colIdx">
                    <td class="q-opt-cell">
                      <template v-for="opt in (detailsMap.get(r.id)?.point.options.slice(colIdx - 1, colIdx) ?? [])" :key="opt.option_id">
                        <div
                          class="q-opt-wrap"
                          :class="{
                            distributing: isDistributionOpen(r.id),
                            weighted: (rowPercents(r.id)[opt.option_id] ?? 0) > 0,
                          }"
                          :style="(rowPercents(r.id)[opt.option_id] ?? 0) > 0 ? { '--pct': rowPercents(r.id)[opt.option_id] + '%' } : undefined"
                          @wheel="onOptionWheel(r.id, opt.option_id, $event)"
                        >
                          <button
                            type="button"
                            class="q-opt"
                            :class="{
                              chosen: rowChoice(r.id) === opt.option_id,
                              confirmed: detailsMap.get(r.id)?.selected_option_id === opt.option_id,
                              suggested: detailsMap.get(r.id)?.suggestion === opt.option_id,
                              fallback: opt.is_fallback,
                              split: opt.option_id === 'literal_split',
                              weighted: (rowPercents(r.id)[opt.option_id] ?? 0) > 0,
                            }"
                            :disabled="opening || savingIds.has(r.id)"
                            @click.stop="pickRowOption(r.id, opt.option_id, $event.shiftKey)"
                            @mouseenter="hoveredOption = { id: r.id, optionId: opt.option_id }"
                            @mouseleave="hoveredOption = null"
                          >
                            <span class="q-opt-head">
                              <span class="q-dot" />
                              <span class="q-opt-label">{{ opt.label }}</span>
                              <small v-if="(rowPercents(r.id)[opt.option_id] ?? 0) > 0" class="q-pct">{{ rowPercents(r.id)[opt.option_id] }}%</small>
                              <CircleCheck v-else-if="detailsMap.get(r.id)?.selected_option_id === opt.option_id" :size="13" class="confirmed" />
                              <small v-else-if="onnxPreds[String(r.id)]?.pred_option === opt.option_id" class="q-badge onnx">
                                {{ Math.round(onnxPreds[String(r.id)].confidence * 100) }}%
                              </small>
                              <small v-else-if="detailsMap.get(r.id)?.suggestion === opt.option_id" class="q-badge review">建议</small>
                              <small v-else-if="opt.is_fallback" class="q-badge">默认</small>
                            </span>
                            <span v-if="showTableGloss && opt.gloss" class="q-opt-gloss">{{ opt.gloss }}</span>
                          </button>
                          <div v-if="isDistributionOpen(r.id)" class="q-step-bar" @click.stop>
                            <button type="button" class="q-step" :disabled="opening || savingIds.has(r.id) || (rowPercents(r.id)[opt.option_id] ?? 0) <= 0" @click="nudgeRowOptionPercent(r.id, opt.option_id, -10)">
                              <Minus :size="11" />
                            </button>
                            <span class="q-step-val">{{ rowPercents(r.id)[opt.option_id] ?? 0 }}%</span>
                            <button type="button" class="q-step" :disabled="opening || savingIds.has(r.id) || (rowPercents(r.id)[opt.option_id] ?? 0) >= 100" @click="nudgeRowOptionPercent(r.id, opt.option_id, 10)">
                              <Plus :size="11" />
                            </button>
                          </div>
                        </div>
                      </template>
                    </td>
                  </template>

                  <td class="q-act-cell" @click.stop>
                    <div class="q-acts">
                      <button
                        v-if="isDistributionOpen(r.id)"
                        type="button"
                        class="icon primary-icon"
                        title="确认分布 (Enter)"
                        :disabled="opening || isReadOnlyProtected || savingIds.has(r.id) || !Object.keys(rowPercents(r.id)).length"
                        @click="save('confirmed', r.id)"
                      >
                        <Check :size="14" />
                      </button>
                      <button
                        v-else-if="!autoConfirm && rowChoice(r.id) && r.status !== 'confirmed'"
                        type="button"
                        class="icon primary-icon"
                        title="确认当前选择 (Enter)"
                        :disabled="opening || isReadOnlyProtected || savingIds.has(r.id)"
                        @click="save('confirmed', r.id, rowChoice(r.id), undefined, true, null)"
                      >
                        <Check :size="14" />
                      </button>
                      <button
                        v-if="(detailsMap.get(r.id)?.point.options.length ?? 0) >= 2"
                        type="button"
                        class="icon"
                        :class="{ active: isDistributionOpen(r.id) }"
                        title="概率配比 (D)"
                        @click="toggleDistributionMode(r.id)"
                      >
                        <SlidersHorizontal :size="13" />
                      </button>
                      <button type="button" class="icon doubt-icon" :class="{ active: r.status === 'doubt' }" title="存疑 (Q)" :disabled="opening || isReadOnlyProtected || savingIds.has(r.id)" @click="save('doubt', r.id)">
                        <CircleHelp :size="14" />
                      </button>
                      <button type="button" class="icon" title="跳过 (S)" :disabled="opening || isReadOnlyProtected || savingIds.has(r.id)" @click="save('skipped', r.id)">
                        <SkipForward :size="14" />
                      </button>
                      <button type="button" class="icon" :class="{ active: expandedIds.has(r.id) }" title="展开上下文与核查 (V)" @click="toggleExpand(r.id)">
                        <ChevronDown :size="14" />
                      </button>
                    </div>
                  </td>
                </tr>

                <tr v-if="isDistributionOpen(r.id) && detailsMap.get(r.id)" class="q-dist-row">
                  <td :colspan="columnSummary.maxOptions + 2">
                    <div class="q-dist-bar">
                      <span class="q-dist-title">档位</span>
                      <button v-for="p in RATIO_PRESETS" :key="p.label" type="button" class="preset-chip" @click="applyPresetToRow(r.id, p.primary)">{{ p.label }}</button>
                      <button type="button" class="preset-chip" @click="applyEqualToRow(r.id)">均分</button>
                      <span class="grow" />
                      <button type="button" class="preset-chip" @click="closeDistribution(r.id)">切回单选</button>
                      <button type="button" class="primary q-dist-save" :disabled="opening || savingIds.has(r.id) || !Object.keys(rowPercents(r.id)).length" @click="save('confirmed', r.id)">
                        <Check :size="13" />确认分布
                      </button>
                    </div>
                  </td>
                </tr>

                <tr v-if="expandedIds.has(r.id) && detailsMap.get(r.id)" class="q-expand-row">
                  <td :colspan="columnSummary.maxOptions + 2">
                    <div class="q-expand-box">
                      <div class="q-expand-meta">
                        <strong>{{ layers[r.layer] }} · {{ categoryName(r.category) }}</strong>
                        <small :class="r.status">{{ states[r.status] }}</small>
                        <button v-if="onnxPreds[String(r.id)]" type="button" class="preset-chip" @click="viewMode = 'audit'">切到核查模式</button>
                        <span class="grow" />
                        <button v-if="r.status !== 'pending'" type="button" class="preset-chip" @click="save('pending', r.id)">重置</button>
                      </div>
                      <p v-if="detailsMap.get(r.id)?.sentence.prev_sentence" lang="ja" class="q-neighbor">前句：{{ detailsMap.get(r.id)?.sentence.prev_sentence }}</p>
                      <p v-if="detailsMap.get(r.id)?.sentence.next_sentence" lang="ja" class="q-neighbor">后句：{{ detailsMap.get(r.id)?.sentence.next_sentence }}</p>
                      <p v-if="detailsMap.get(r.id)?.reason" class="q-reason"><strong>{{ detailsMap.get(r.id)?.model || '模型' }} · </strong>{{ detailsMap.get(r.id)?.reason }}</p>
                      <input
                        class="q-note"
                        :value="noteFor(detailsMap.get(r.id))"
                        placeholder="备注（自动保存）"
                        @keydown.enter="($event.target as HTMLInputElement).blur()"
                        @input="saveExpandedNote(r.id, ($event.target as HTMLInputElement).value)"
                      />
                    </div>
                  </td>
                </tr>
              </template>
            </tbody>
          </table>
        </div>
        <div class="foot">
          <button title="上一页" :disabled="!page" @click="go((page - 1) * pageSize)"><ChevronLeft :size="16" /></button>
          第 {{ filteredTotal ? page + 1 : 0 }} / {{ Math.ceil(filteredTotal / pageSize) }} 页 · 共 {{ filteredTotal }} 条
          <button title="下一页" :disabled="(page + 1) * pageSize >= filteredTotal" @click="go((page + 1) * pageSize)"><ChevronRight :size="16" /></button>
          <span class="q-hints">快捷键：1–9 选义项 · D 概率配比 · Q 存疑 · S 跳过 · J/K 换行 · V 展开 · Ctrl+Z 撤销</span>
        </div>
      </div>
    </template>

    <!-- 右侧分类准则抽屉（不挤压主工作区） -->
    <aside v-if="guideOpen" class="side-drawer open" aria-label="分类准则">
      <div class="drawer-head">
        <strong>{{ categoryName(editing) }} · v{{ guide.version }}</strong>
        <button type="button" class="icon" title="关闭 (Esc)" @click="guideOpen = false"><X :size="16" /></button>
      </div>
      <div class="drawer-body">
        <div class="row">
          <button v-if="current && editing !== current.category" type="button" @click="rubric()">切至当前词条</button>
          <template v-if="guide.tier">
            <select v-model="tier" aria-label="消歧分档">
              <option value="static_parallel">静态并列展示</option>
              <option value="fast_local">本地模型</option>
              <option value="deep_reasoning">深度推理</option>
              <option value="deterministic">规则判定</option>
            </select>
            <button type="button" :disabled="opening || syncing || Boolean(backgroundTask) || tier === guide.tier" @click="sync(editing, tier).then(() => { if (!error) guide.tier = tier })">
              更新分档
            </button>
          </template>
        </div>
        <textarea
          v-model="draft"
          :disabled="savingGuide"
          rows="14"
          placeholder="输入该条目的判定依据、边界用例与例外说明（Ctrl+Enter 保存）"
          @keydown.ctrl.enter.prevent="rubric(true)"
        />
      </div>
      <div class="drawer-foot">
        <small>{{ editing }}</small>
        <span class="grow" />
        <button class="primary" :disabled="opening || savingGuide || draft === guide.prompt" @click="rubric(true)">
          <Save :size="14" />保存准则
        </button>
      </div>
    </aside>

    <!-- 统一管理弹窗（模型与对比 / 书籍与切分 / 分组配额 / 导出） -->
    <AppModal :open="manageOpen" title="数据与模型管理" width="min(1120px, 95vw)" @close="manageOpen = false">
      <template #header>
        <div class="mode-switch" role="tablist">
          <button type="button" :class="{ active: manageTab === 'model' }" @click="manageTab = 'model'; if (activeModelSha) loadOnnxSummary()">模型与对比</button>
          <button type="button" :class="{ active: manageTab === 'books' }" @click="manageTab = 'books'">书籍与切分 ({{ overview.books.length }})</button>
          <button type="button" :class="{ active: manageTab === 'groups' }" @click="manageTab = 'groups'">分组配额</button>
          <button type="button" :class="{ active: manageTab === 'export' }" @click="manageTab = 'export'">导出</button>
        </div>
      </template>

      <!-- 页签 1：本地 ONNX 模型与两轮效果对比 -->
      <div v-if="manageTab === 'model'" class="manage-pane">
        <div class="row wrap muted-note">
          <span>
            ONNX 运行时：
            <b v-if="onnxRuntime?.resolved_path" class="confirmed" :title="onnxRuntime.resolved_path">已就绪</b>
            <b v-else class="warn">未检测到（{{ onnxRuntime?.lib_name || 'onnxruntime' }}）</b>
            <span v-if="onnxRuntime?.resolved_path" class="ellipsis-badge" :title="onnxRuntime.resolved_path">
              {{ onnxRuntime.resolved_path }}
            </span>
          </span>
          <button @click="pickOnnxRuntime()">选择动态库</button>
          <button v-if="onnxRuntime?.saved_path" @click="clearOnnxRuntime()">清除</button>
        </div>
        <div class="row wrap">
          <button type="button" class="primary" :disabled="isReadOnlyProtected" @click="importOnnxModel">
            <Plus :size="14" />导入本地 ONNX 目录
          </button>
          <select v-model="activeModelSha" aria-label="当前模型">
            <option value="">未选择模型</option>
            <option v-for="m in onnxModels" :key="m.model_sha256" :value="m.model_sha256">
              {{ formatModelOption(m) }}
            </option>
          </select>
          <template v-if="activeModelSha">
            <button type="button" :disabled="Boolean(backgroundTask) || isReadOnlyProtected" @click="scanOnnxModel({ scope: 'confirmed' })">
              <Play :size="13" />扫描已标样本
            </button>
            <button type="button" :disabled="Boolean(backgroundTask) || isReadOnlyProtected" @click="scanOnnxModel({ scope: 'all' })">
              扫描全池
            </button>
            <template v-if="renamingModel">
              <input
                v-model="renameModelDraft"
                type="text"
                placeholder="输入模型名称"
                style="width: 150px"
                @keyup.enter="submitRenameModel"
                @keyup.esc="renamingModel = false"
              />
              <button type="button" class="primary" :disabled="!renameModelDraft.trim()" @click="submitRenameModel">保存</button>
              <button type="button" @click="renamingModel = false">取消</button>
            </template>
            <button v-else type="button" :disabled="Boolean(backgroundTask) || isReadOnlyProtected" @click="startRenameModel">
              改名
            </button>
            <button type="button" class="icon" title="移除该模型缓存" :disabled="Boolean(backgroundTask) || isReadOnlyProtected" @click="deleteOnnxModel(activeModelSha)">
              <Trash2 :size="14" />
            </button>
          </template>
          <span class="grow" />
          <template v-if="activeModelSha">
            <label class="inline-field">
              对比旧模型
              <select v-model="compareModelSha" aria-label="对比旧模型">
                <option value="">不对比</option>
                <option v-for="m in compareModelOptions" :key="m.model_sha256" :value="m.model_sha256">
                  {{ formatModelOption(m) }}
                </option>
              </select>
            </label>
            <select v-model="onnxSummarySplit" aria-label="统计范围">
              <option value="all">全部已标</option>
              <option value="eval">校准 + 盲测</option>
              <option value="calibration">仅校准集</option>
              <option value="blind_test">仅盲测集</option>
              <option value="train">仅训练集</option>
            </select>
            <label class="inline-field">
              阈值
              <input v-model.number="modelThreshold" type="number" step="0.05" min="0.5" max="0.99" style="width: 66px" />
            </label>
            <button type="button" :disabled="loadingOnnxSummary" @click="loadOnnxSummary()">
              <RefreshCw :size="13" />刷新
            </button>
          </template>
        </div>

        <div v-if="!onnxModels.length" class="empty-inline">
          尚未导入本地 ONNX 模型。点击「导入本地 ONNX 目录」选择包含 manifest.json、encoder.onnx、sense.onnx 的目录即可开始核查与对比。
        </div>
        <template v-else-if="onnxSummary">
          <div class="metric-strip">
            <span>已评样本 <b>{{ onnxSummary.overall.total }}</b></span>
            <span>准确率 <b>{{ fmtPct(onnxSummary.overall.acc) }}</b></span>
            <span>高置信覆盖 <b>{{ fmtPct(onnxSummary.overall.high_conf_cov) }}</b></span>
            <span>高置信精准 <b>{{ fmtPct(onnxSummary.overall.high_conf_prec) }}</b></span>
            <button type="button" class="link-btn warn" @click="jumpToModelFilter('', 'unaudited_err', onnxSummarySplit)">
              高置信错 <b>{{ onnxSummary.overall.hce_count }}</b>（未核查 {{ onnxSummary.overall.unaudited_hce }}）
            </button>
            <span>相对规则净修 <b>{{ onnxSummary.overall.rule_net >= 0 ? '+' : '' }}{{ onnxSummary.overall.rule_net }}</b>（修 {{ onnxSummary.overall.rule_fixes }} / 错 {{ onnxSummary.overall.rule_errs }}）</span>
          </div>

          <div v-if="onnxSummary.overall.compare" class="metric-strip compare-strip">
            <span>固定旧样本 <b>{{ onnxSummary.overall.compare.shared }}</b> 条：准确率 <b>{{ fmtPct(onnxSummary.overall.compare.old_acc) }} → {{ fmtPct(onnxSummary.overall.compare.new_acc) }}</b></span>
            <span>高置信错 <b>{{ onnxSummary.overall.compare.old_hce }} → {{ onnxSummary.overall.compare.new_hce }}</b></span>
            <button type="button" class="link-btn confirmed" @click="jumpToModelFilter('', 'fixed', onnxSummarySplit)">
              修复 +{{ onnxSummary.overall.compare.fixed }}
            </button>
            <button type="button" class="link-btn warn" @click="jumpToModelFilter('', 'regression', onnxSummarySplit)">
              回退 -{{ onnxSummary.overall.compare.regression }}
            </button>
            <button type="button" class="link-btn" @click="jumpToModelFilter('', 'prev_model_err', onnxSummarySplit)">
              上轮「模型错」已解决 <b>{{ onnxSummary.overall.compare.prev_model_err_fixed }}/{{ onnxSummary.overall.compare.prev_model_err_total }}</b>
            </button>
            <span>改动/新增样本 <b>{{ onnxSummary.overall.compare.changed_or_new_total }}</b> 条（准确率 {{ fmtPct(onnxSummary.overall.compare.changed_or_new_acc) }}）</span>
          </div>

          <div class="modal-table-wrap">
            <table>
              <thead>
                <tr>
                  <th>词条</th>
                  <th>样本</th>
                  <th>准确率</th>
                  <th>高置信精准</th>
                  <th>高置信错</th>
                  <th>规则净修</th>
                  <template v-if="onnxSummary.compare_sha256">
                    <th>固定集 A→B</th>
                    <th>修复</th>
                    <th>回退</th>
                    <th>上轮模型错解决</th>
                    <th>改动/新增</th>
                  </template>
                </tr>
              </thead>
              <tbody>
                <tr v-for="c in onnxSummary.categories" :key="c.category">
                  <td>{{ categoryName(c.category || '') }}</td>
                  <td>{{ c.total }}</td>
                  <td>{{ fmtPct(c.acc) }}</td>
                  <td>{{ fmtPct(c.high_conf_prec) }}</td>
                  <td>
                    <button type="button" class="link-btn warn" :disabled="!c.hce_count" @click="jumpToModelFilter(c.category || '', 'high_conf_err', onnxSummarySplit)">
                      {{ c.hce_count }}
                    </button>
                  </td>
                  <td>{{ c.rule_net >= 0 ? '+' : '' }}{{ c.rule_net }}</td>
                  <template v-if="onnxSummary.compare_sha256 && c.compare">
                    <td>{{ fmtPct(c.compare.old_acc) }} → {{ fmtPct(c.compare.new_acc) }}</td>
                    <td>
                      <button type="button" class="link-btn confirmed" :disabled="!c.compare.fixed" @click="jumpToModelFilter(c.category || '', 'fixed', onnxSummarySplit)">
                        {{ c.compare.fixed }}
                      </button>
                    </td>
                    <td>
                      <button type="button" class="link-btn warn" :disabled="!c.compare.regression" @click="jumpToModelFilter(c.category || '', 'regression', onnxSummarySplit)">
                        {{ c.compare.regression }}
                      </button>
                    </td>
                    <td>
                      <button type="button" class="link-btn" :disabled="!c.compare.prev_model_err_total" @click="jumpToModelFilter(c.category || '', 'prev_model_err', onnxSummarySplit)">
                        {{ c.compare.prev_model_err_fixed }}/{{ c.compare.prev_model_err_total }}
                      </button>
                    </td>
                    <td>{{ c.compare.changed_or_new_total }} ({{ fmtPct(c.compare.changed_or_new_acc) }})</td>
                  </template>
                </tr>
              </tbody>
            </table>
          </div>
        </template>
      </div>

      <!-- 页签 2：书籍与切分 -->
      <div v-else-if="manageTab === 'books'" class="manage-pane">
        <form v-if="book && !queueMode" class="row wrap" @submit.prevent="register">
          <input required v-model.trim="author" placeholder="作者 / 来源组" />
          <input required v-model.trim="genre" placeholder="体裁（如：现代小说）" list="genres" />
          <input v-model.trim="period" placeholder="年代（1900-1910）" />
          <datalist id="genres">
            <option v-for="g in new Set(['现代小说','轻小说','推理小说','散文','随笔','说明文','戏剧','法律条文',...overview.books.map(b => b.genre)])" :key="g">{{ g }}</option>
          </datalist>
          <select v-model="split">
            <option v-for="(name, id) in splitDescriptions" :value="id" :key="id">{{ name }}</option>
          </select>
          <button class="primary" :disabled="busy"><Database :size="14" />{{ registry ? '保存设置' : '加入数据集' }}</button>
          <button v-if="registry" type="button" :disabled="busy" @click="unregisterBook">移出</button>
          <span class="split-ratio-box">
            <label>按句切分：训 <input v-model.number="trainPct" type="number" min="0" max="100" />%</label>
            <label>校 <input v-model.number="calPct" type="number" min="0" max="100" />%</label>
            <label>盲 <input v-model.number="blindPct" type="number" min="0" max="100" />%</label>
            <button type="button" :disabled="busy || !author.trim() || !genre.trim()" @click="splitBookByRatio">
              <Shuffle :size="13" />切分本书
            </button>
          </span>
        </form>
        <div v-if="overview.summary" class="metric-strip">
          <span>训练集 <b>{{ overview.summary.splits.train.confirmed }}</b>（人工 {{ overview.summary.splits.train.human }} · {{ overview.summary.splits.train.sentences }} 句）</span>
          <span>校准集 <b>{{ overview.summary.splits.calibration.confirmed }}</b>（跨作者 {{ overview.summary.eval_breakdown.calibration.cross_author }}）</span>
          <span>盲测集 <b>{{ overview.summary.splits.blind_test.confirmed }}</b>（跨作者 {{ overview.summary.eval_breakdown.blind_test.cross_author }}）</span>
          <strong v-if="overview.summary.overlap_sentences" class="warn">跨集重复句 {{ overview.summary.overlap_sentences }}</strong>
        </div>
        <div class="modal-table-wrap">
          <table>
            <thead><tr><th>书名</th><th>作者</th><th>体裁</th><th>分组</th><th>已提取</th><th>已确认</th><th>人工</th><th>存疑</th><th>训 / 校 / 盲</th></tr></thead>
            <tbody>
              <tr v-for="b in overview.books" :key="b.book">
                <td>{{ books.find(item => item.id === b.book)?.title || b.book }}</td>
                <td>{{ b.author }}</td>
                <td>{{ b.genre }} {{ b.period }}</td>
                <td>{{ splitNames[b.split] ?? b.split }}</td>
                <td>{{ b.total ?? 0 }}</td>
                <td>{{ b.confirmed ?? 0 }}</td>
                <td>{{ b.human ?? 0 }}</td>
                <td>{{ b.doubt ?? 0 }}</td>
                <td>{{ b.train_count ?? 0 }} / {{ b.cal_count ?? 0 }} / {{ b.blind_count ?? 0 }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>

      <!-- 页签 3：分组配额 -->
      <div v-else-if="manageTab === 'groups'" class="manage-pane">
        <div class="row wrap">
          <select v-model="entryFilter"><option value="">全部词条</option><option v-for="id in entries" :key="id" :value="id">{{ categoryName(id) }}</option></select>
          <select v-model="splitFilter"><option value="">全部数据集</option><option v-for="id in ['train', 'calibration', 'blind_test']" :value="id" :key="id">{{ splitNames[id] }}</option></select>
          <small>待抽剩余 {{ remaining }} 条</small>
        </div>
        <div class="modal-table-wrap">
          <table>
            <thead><tr><th>词条</th><th>体裁</th><th>数据集</th><th>已确认/总量</th><th>待抽</th><th>抽样/配额</th><th>操作</th></tr></thead>
            <tbody>
              <tr v-for="g in groups" :key="keyFor(g)">
                <td>{{ categoryName(g.category) }}</td>
                <td>{{ g.genre }}</td>
                <td>{{ splitNames[g.split] }}</td>
                <td>{{ g.confirmed }} / {{ g.total }}</td>
                <td>{{ g.todo }}</td>
                <td>
                  {{ g.pilot }} /
                  <input type="number" min="0" style="width: 58px" :value="target(g)" @change="setQuota(g, ($event.target as HTMLInputElement).valueAsNumber || 0)" />
                  <button v-if="g.target != null" class="icon" title="恢复自动" @click="setQuota(g, null)"><RotateCcw :size="12" /></button>
                </td>
                <td>
                  <button :disabled="busy || !ready(g)" @click="start(g, 'pilot')">{{ g.reserved ? '继续' : '领取' }} {{ ready(g) }}</button>
                  <button :disabled="busy" @click="start(g, 'browse')">浏览</button>
                  <button v-if="g.doubt" :disabled="busy" @click="start(g, 'doubt')">存疑 {{ g.doubt }}</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>

      <!-- 页签 4：导出 -->
      <div v-else class="manage-pane">
        <div class="export-card">
          <label><input type="checkbox" v-model="manual" /> 训练集含单书自选与旧版迁移</label>
          <label><input type="checkbox" v-model="unverified" /> 训练集含未审校模型生成</label>
          <label><input type="checkbox" v-model="includeManualEval" /> 评估集含已审阅的单书自选</label>
          <div class="row wrap">
            <button :disabled="busy || !overview.books.length" @click="exportSets(unverified, manual, includeManualEval)">
              <Download :size="14" />导出数据集目录
            </button>
            <select v-model="trainingMode">
              <option value="pilot">先导验证（已审阅训练样本）</option>
              <option value="formal">正式训练（随机校准与盲测）</option>
            </select>
            <button class="primary" :disabled="busy || !overview.books.length" @click="exportSets(unverified, manual, false, trainingMode)">
              <Download :size="14" />导出 Colab 训练包
            </button>
          </div>
        </div>
      </div>
    </AppModal>

    <!-- API 批量预标弹窗 -->
    <AppModal :open="assistModalOpen" title="API 预标（DeepSeek）" width="min(440px, 94vw)" @close="assistModalOpen = false">
      <form class="modal-form" @submit.prevent="submitAssist">
        <label v-if="batch">
          目标队列
          <select v-model="llmTargetStatus">
            <option value="pending">待标注样本（{{ pendingCount }} 条）</option>
            <option value="doubt">存疑样本（{{ doubtCount }} 条）</option>
          </select>
        </label>
        <label v-if="batch">本次请求数量<input v-model.number="limit" type="number" min="1" required /></label>
        <label>API Key<input v-model="key" type="password" autocomplete="off" placeholder="留空则读取环境变量 DEEPSEEK_API_KEY" /></label>
        <p class="muted-note">
          将发送 {{ taskCount }} 条样本的上下文与候选项。{{ batch && llmTargetStatus === 'doubt' ? '结果将附在存疑样本上供复核。' : '注意：返回结果会直接写入「已确认」并标记模型来源，后续可在本地模型核查中复核。' }}
        </p>
        <div class="row">
          <span class="grow" />
          <button type="button" @click="assistModalOpen = false">取消</button>
          <button type="submit" class="primary" :disabled="!taskCount">发送 {{ taskCount }} 条</button>
        </div>
      </form>
    </AppModal>

    <!-- 简版文本导出弹窗 -->
    <AppModal :open="exportTextModalOpen" title="简版导出（纯文本）" width="min(440px, 94vw)" @close="exportTextModalOpen = false">
      <form class="modal-form" @submit.prevent="doCopyLlmExport">
        <label>
          样本范围
          <select v-model="llmScope">
            <option v-if="current" value="current">当前样本（1 条）</option>
            <option v-if="visible.length" value="page">当前页（{{ visible.length }} 条）</option>
            <option v-if="scopeTotal" value="scope">当前筛选条件（{{ scopeTotal }} 条）</option>
            <option value="all">全部样本（{{ queueMode ? (browsing ? scopeTotal : rows.length) : bookTotalSamples }} 条）</option>
          </select>
        </label>
        <label v-if="llmScope !== 'current'">
          状态筛选
          <select v-model="llmStatus">
            <option value="all">全部状态（{{ llmStatusCounts.all }}）</option>
            <option value="annotated">已标注：已确认 + 存疑（{{ llmStatusCounts.annotated }}）</option>
            <option value="confirmed">已确认（{{ llmStatusCounts.confirmed }}）</option>
            <option value="doubt">存疑（{{ llmStatusCounts.doubt }}）</option>
            <option value="pending">待标注（{{ llmStatusCounts.pending }}）</option>
            <option value="skipped">已跳过（{{ llmStatusCounts.skipped }}）</option>
          </select>
        </label>
        <p class="muted-note">仅导出上下文、目标位置、候选项与标注状态。</p>
        <div class="row">
          <button type="button" @click="exportTextModalOpen = false">关闭</button>
          <span class="grow" />
          <button type="button" :disabled="exporting || !llmTargetCount" @click="doSaveLlmExport">
            <Download :size="14" />保存 TXT
          </button>
          <button type="submit" class="primary" :disabled="exporting || !llmTargetCount">
            <Copy :size="14" />复制 {{ llmTargetCount }} 条
          </button>
        </div>
      </form>
    </AppModal>
  </main>
</template>

<style scoped src="./workspace.css"></style>
