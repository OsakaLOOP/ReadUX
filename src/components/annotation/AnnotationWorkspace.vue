<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Database, Save, RefreshCw, BookMarked } from "@lucide/vue";
import TrainingPool from "./TrainingPool.vue";
import { pilotTargets, type Group } from "./model";
import {
  BookOpen,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CircleCheck,
  CircleHelp,
  Copy,
  Download,
  FileText,
  LayoutList,
  ListChecks,
  Minus,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Search,
  Shuffle,
  SkipForward,
  SlidersHorizontal,
  Sparkles,
  Table2,
  Undo2,
  X,
} from "@lucide/vue";
import type { LibraryBookSummary } from "../../reader/library";
import { RATIO_PRESETS } from "./model";
import { categoryName, layers, splitNames, states, useAnnotation } from "./useAnnotation";

const props = defineProps<{ books: LibraryBookSummary[]; initialBook: string }>();
const {
  queueMode, queueTitle, runQueue, updateOverview, busy, registry, synthesis, overview, call, sync, refreshUnit, refreshTargeted, refreshStaleUnits, reanchorBook, bookVersionStatus, envInfo, writeProtection, isReadOnlyProtected, readOnlyReason, backgroundTask, cancelBackgroundTask, keepUnmatched, staleUnitCount, archiveSample, exportSets, setSampleSplit, evaluation,
  book, viewMode, sortMode, autoConfirm, showTableGloss, chapters, total, done,
  opening, extracting, syncing, suggesting, exporting, savingIds, stoppingSuggest, loadingDetails,
  statusText, message, error, status, layer, category, chapter, query, key,
  dialog, llmDialog, llmTargetStatus, llmScope, llmStatus, llmStatusCounts, llmTargetCount, batch, limit, taskCount, pendingCount, doubtCount, hasAnySamples, bookTotalSamples, current, currentId, currentChapter, detail, detailsMap,
  position, page, pageSize, visible, columnSummary, scopeTotal, filteredTotal, counts, categories, categoryCounts,
  note, noteFor, choice, segments, expandedIds, hoveredOption, undoStack,
  openBook, extract, save, pickDetailOption, pickRowOption, rowChoice, rowSegments,
  isDistributionOpen, rowPercents, toggleDistributionMode, closeDistribution,
  applyPresetToRow, applyEqualToRow, adjustRowOptionPercent, nudgeRowOptionPercent,
  setSortMode, reshuffle, undoLast, toggleExpand, saveExpandedNote, ask, suggest, openLlmDialog, copyLlmExport, saveLlmExport, go,
} = useAnnotation(props.books, props.initialBook);

const panel = ref<"pool" | "guide" | "">("");
const poolTab = ref<"groups" | "books" | "training">("groups");
const period = ref("");
const genre = ref("");
const author = ref("");
const split = ref("train");
const trainPct = ref(80);
const calPct = ref(10);
const blindPct = ref(10);
const includeManualEval = ref(false);
const splitDescriptions: Record<string, string> = {
  train: "训练集（整书，支持人工标注与模型生成）",
  calibration: "校准集（整书，仅限人工标注）",
  blind_test: "盲测集（整书，仅限人工标注）",
  mixed: "书内切分（按句子划分训练/校准/盲测）",
};
const originNames: Record<string, string> = {
  manual: "单书自选",
  random: "配额抽样",
  legacy: "旧版迁移",
  synthesis: "批量生成",
  chat_reserved: "对话批次已领取",
};
const labels: Record<string, string> = {
  human: "人工标注",
  assisted: "参考过模型",
  llm_assist: "模型辅助待审",
  llm_synth: "模型生成待审",
  llm_verified: "人工已采纳",
  llm_corrected: "人工已修正",
  legacy: "旧版保留",
};
const entryFilter = ref("");
const splitFilter = ref("");
const targets = computed(() => pilotTargets(overview.value.groups));
const amount = ref(50);
const percent = ref(10);
const manual = ref(true);
const unverified = ref(false);
const entries = computed(() => [...new Set(overview.value.groups.map(g => g.category))]);
const groups = computed(() => overview.value.groups.filter(g =>
  (!entryFilter.value || entryFilter.value === g.category) && (!splitFilter.value || splitFilter.value === g.split)));
const keyFor = (g: Group) => JSON.stringify([g.category, g.genre, g.split]);
const target = (g: Group) => targets.value.get(g) ?? 0;
const ready = (g: Group) => Math.min(g.todo, Math.max(0, target(g) - g.pilot));
const remaining = computed(() => groups.value.reduce((n, g) => n + ready(g), 0));
const nextGroup = computed(() => groups.value.filter(g => ready(g)).sort((a, b) =>
  Number(b.reserved > 0) - Number(a.reserved > 0) || Number(b.split === "train") - Number(a.split === "train")
    || b.pilot - a.pilot)[0]);

async function setQuota(g: Group, n: number | null) {
  const value = n === null ? null : Math.max(0, Math.floor(n));
  const previous = g.target;
  const change = (target: number | null) => {
    overview.value = { ...overview.value, groups: overview.value.groups.map(item =>
      keyFor(item) === keyFor(g) ? { ...item, target } : item) };
  };
  change(value);
  try {
    await call("quota", { category: g.category, split: g.split, genre: g.genre, target: value });
  } catch (e) {
    change(previous);
    error.value = String(e);
  }
}

async function resumePilot() {
  const g = nextGroup.value;
  if (!g) return;
  const plan = new Map(groups.value.filter(other => other.category === g.category &&
    other.split === g.split && ready(other)).map(other => [other, target(other)]));
  if (await runQueue(g, "pilot", target(g), plan)) panel.value = "";
}

watch([book, registry], ([id, reg]) => {
  if (reg) {
    author.value = reg.author;
    const legacy = reg.genre.match(/^(.+?)(\d{4}-\d{4})$/);
    genre.value = legacy?.[1] ?? reg.genre;
    period.value = reg.period ?? legacy?.[2] ?? "";
    split.value = reg.split;
  } else {
    author.value = props.books.find(b => b.id === id)?.author || "";
    genre.value = "";
    period.value = "";
    split.value = "train";
  }
}, { immediate: true });

async function register() {
  try {
    error.value = "";
    const hadReg = Boolean(registry.value);
    const resetSamples = Boolean(registry.value?.split === "mixed" && split.value !== "mixed");
    overview.value = await call<typeof overview.value>("register", {
      genre: genre.value, period: period.value, author: author.value, split: split.value, reset_samples: resetSamples,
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
    if (!registry.value || registry.value.author !== author.value.trim() || registry.value.genre !== genre.value.trim() || registry.value.period !== period.value) {
      await call("register", { genre: genre.value, period: period.value, author: author.value, split: "mixed", reset_samples: false });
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
  const n = mode === "pilot" ? target(g) : mode === "audit" ? Math.min(100, percent.value) : amount.value;
  if (mode === "synthesis") {
    const saved = await rubric(false, g.category, false);
    if (!saved?.prompt || saved.prompt !== draft.value) {
      panel.value = "guide";
      message.value = "请先保存该条目的分类准则";
      return;
    }
  }
  if (await runQueue(g, mode, Math.max(1, Math.floor(n || 1)))) panel.value = "";
}

const guide = ref({ prompt: "", version: 0, tier: "" });
const editing = ref("");
const draft = ref("");
const tier = ref("");
const drafts = new Map<string, string>();
const savingGuide = ref(false);
async function rubric(save = false, selected?: string, show = true) {
  const category = selected ?? (save ? editing.value : current.value?.category);
  if (!category || savingGuide.value) return;
  if (editing.value) {
    if (draft.value === guide.value.prompt) drafts.delete(editing.value);
    else drafts.set(editing.value, draft.value);
  }
  savingGuide.value = true;
  try {
    const result = await call<typeof guide.value>("rubric", { category, prompt: save ? draft.value : null });
    if (save) drafts.delete(category);
    guide.value = result;
    editing.value = category;
    draft.value = drafts.get(category) ?? result.prompt;
    tier.value = result.tier;
    if (show) panel.value = "guide";
    if (save) message.value = "已保存分类准则";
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

watch(currentId, () => {
  if (viewMode.value === "detail") {
    list.value?.querySelector("[aria-current=true]")?.scrollIntoView({ block: "nearest" });
    content.value?.scrollTo(0, 0);
  } else {
    tableWrap.value?.querySelector("tr.active")?.scrollIntoView({ block: "nearest" });
  }
}, { flush: "post" });

watch(page, () => {
  tableWrap.value?.scrollTo(0, 0);
}, { flush: "post" });

function onOptionWheel(rowId: number, optionId: string, e: WheelEvent) {
  if (!isDistributionOpen(rowId) || opening.value || savingIds.value.has(rowId)) return;
  e.preventDefault();
  nudgeRowOptionPercent(rowId, optionId, e.deltaY < 0 ? 10 : -10);
}
</script>

<template>
  <main class="annotation" aria-label="消歧标注">
    <div class="bar">
      <h1><ListChecks :size="19" />消歧标注</h1>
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
      <div v-if="backgroundTask" class="progress bg-progress">
        <span>{{ backgroundTask.kind === 'extract' ? '并行抽取' : '并行刷新' }} {{ backgroundTask.doneUnits }}/{{ backgroundTask.totalUnits || '…' }} 段</span>
        <button type="button" :disabled="backgroundTask.cancelling" @click="cancelBackgroundTask">
          <Pause :size="14" />{{ backgroundTask.cancelling ? '正在停止' : '停止' }}
        </button>
      </div>
      <button v-else-if="queueMode" :disabled="opening || Boolean(backgroundTask)" @click="openBook"><BookOpen :size="14" />返回单书视图</button>
      <button
        v-else-if="total > done.size"
        :disabled="opening || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
        class="primary"
        :title="bookVersionStatus?.stale ? '请先重锚坐标至新版正文' : '并行抽取最多 10 个未处理文本段'"
        @click="extract(10)"
      >
        <Shuffle :size="14" />抽取 10 段
      </button>
      <button
        v-if="!queueMode && !backgroundTask && total > done.size"
        :disabled="opening || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
        :title="bookVersionStatus?.stale ? '请先重锚坐标至新版正文' : '并行提取当前书籍全部剩余文本段'"
        @click="extract()"
      >
        <Play :size="14" />{{ done.size ? '继续提取' : '提取全书' }}
      </button>
      <button v-if="suggesting" :disabled="stoppingSuggest" @click="stoppingSuggest = true">
        <Pause :size="15" />{{ stoppingSuggest ? '正在暂停' : '暂停模型' }}
      </button>
      <div v-if="total && !queueMode" class="progress" :title="'已提取 ' + done.size + ' / ' + total + ' 个文本段'">
        <progress :max="total" :value="done.size" />{{ done.size }} / {{ total }} 段
      </div>
      <span class="grow" />
      <div class="mode-switch" role="group" aria-label="视图模式">
        <button
          type="button"
          :class="{ active: viewMode === 'detail' }"
          title="逐条详情视图"
          @click="viewMode = 'detail'"
        >
          <LayoutList :size="14" />详情
        </button>
        <button
          type="button"
          :class="{ active: viewMode === 'questionnaire' }"
          title="紧凑表格问卷视图"
          @click="viewMode = 'questionnaire'"
        >
          <Table2 :size="14" />问卷
        </button>
      </div>
      <label class="toggle" title="单选或按数字键后立即保存并跳至下一条（Shift+点击可分配多义概率）">
        <input v-model="autoConfirm" type="checkbox" />
        <span>点选即确认</span>
      </label>
      <button
        type="button"
        :disabled="!undoStack.length || opening"
        title="撤销上一条标注操作 (Ctrl+Z)"
        @click="undoLast"
      >
        <Undo2 :size="14" />撤销
      </button>
      <button
        :disabled="evaluation || opening || suggesting || (!pendingCount && !doubtCount)"
        title="调用 DeepSeek 对待标注或存疑样本生成参考建议"
        @click="ask(true)"
      >
        <Sparkles :size="15" />模型批量辅助
      </button>
      <button
        :disabled="evaluation || opening || exporting || !hasAnySamples"
        title="按范围与状态筛选并导出简版纯文本"
        @click="openLlmDialog"
      >
        <FileText :size="15" />简版导出
      </button>
    </div>

    <section class="dataset">
      <div class="tools">
        <button
          :class="{ active: panel === 'pool' }"
          title="管理书籍分组、人工抽样配额、批量生成与数据集导出"
          @click="panel = panel === 'pool' ? '' : 'pool'"
        >
          <Database :size="15" />数据集与配额 · {{ overview.books.length }} 本 · 待标 {{ remaining }}
        </button>
        <button
          v-if="nextGroup"
          :disabled="opening || Boolean(backgroundTask)"
          class="primary"
          title="按配额跨书领取待人工标注的样本"
          @click="resumePilot"
        >
          <Play :size="14" />领取{{ splitNames[nextGroup.split] }} · {{ categoryName(nextGroup.category) }}
        </button>
        <span v-if="queueMode">{{ queueTitle }}</span>
        <span v-else>{{ registry ? '已入库：' + registry.genre + ' · ' + splitNames[registry.split] : '当前书籍未加入数据集' }}</span>
        <template v-if="current">
          <small>{{ books.find(b => b.id === current?.book_id)?.title }} · {{ current.origin ? originNames[current.origin] : synthesis ? '待模型生成' : '单书自选' }}{{ current.provenance ? ' · ' + labels[current.provenance] : '' }}</small>
          <strong v-if="current.option_missing" class="warn" title="原选择已不在当前目录候选中，点选任意新选项即可直接更新">原义项已变更</strong>
          <strong v-if="current.stale === 2" class="warn">当前规则未命中</strong>
          <span
            v-if="current.stale === 2 && (current.suppressed_by || detail?.suppressed_by)"
            class="env-badge warn ellipsis-badge"
            :title="`拦截归因: ${current.suppressed_by || detail?.suppressed_by}`"
          >
            拦截: {{ current.suppressed_by || detail?.suppressed_by }}
          </span>
          <template v-if="current.stale === 2">
            <button
              :disabled="opening || isReadOnlyProtected || savingIds.has(current.id)"
              title="将当前规则未命中的样本移入归档"
              @click="archiveSample(current.id)"
            >
              归档
            </button>
            <button
              :disabled="opening || isReadOnlyProtected || savingIds.has(current.id)"
              title="保留该人工标注并清除未命中角标"
              @click="keepUnmatched(current.id)"
            >
              保留
            </button>
          </template>
          <button
            :disabled="opening"
            title="编辑当前语法条目的分类准则与消歧分档"
            @click="panel === 'guide' ? panel = '' : rubric()"
          >
            <BookMarked :size="14" />分类准则
          </button>
          <button
            :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask) || savingIds.has(current.id) || Boolean(bookVersionStatus?.stale)"
            title="绕过缓存重新分析当前样本所在的文本段"
            @click="refreshUnit"
          >
            <RefreshCw :size="14" />刷新本段
          </button>
        </template>
        <button
          v-if="!queueMode && (category || current)"
          :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
          title="后台并行重析当前词条或类型涉及的全部文本段"
          @click="refreshTargeted('category')"
        >
          <RefreshCw :size="14" />刷新本词条
        </button>
        <button
          v-if="!queueMode && visible.length"
          :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
          title="后台并行重析当前页样本涉及的文本段"
          @click="refreshTargeted('page')"
        >
          <RefreshCw :size="14" />刷新本页
        </button>
        <button
          v-if="!queueMode && total"
          :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask) || Boolean(bookVersionStatus?.stale)"
          title="绕过缓存并行重析当前书籍全部文本段"
          @click="refreshTargeted('all')"
        >
          <RefreshCw :size="14" />刷新全书
        </button>
        <button
          v-if="staleUnitCount"
          :disabled="opening || isReadOnlyProtected || Boolean(backgroundTask) || (!queueMode && Boolean(bookVersionStatus?.stale))"
          title="后台并行重析全部含未命中样本的文本段"
          @click="refreshStaleUnits"
        >
          <RefreshCw :size="14" />刷新未命中段 ({{ staleUnitCount }})
        </button>
        <button
          :disabled="opening || syncing || Boolean(backgroundTask) || !book"
          title="编译并热重载最新构式与释义目录（免重启即刻生效）"
          @click="sync()"
        >
          <RefreshCw :size="14" />重载规则
        </button>
        <span
          v-if="envInfo"
          class="env-badge"
          :title="`数据库: ${envInfo.db_path}\n目录修订: ${envInfo.catalog_revision}`"
        >
          规则: {{ envInfo.catalog_source === 'live_file' ? '源码热载' : '内置' }}
        </span>
        <span
          v-if="envInfo?.worktree_global_db"
          class="env-badge warn"
          title="当前处于 git worktree 中，标注库位于全局应用目录"
        >
          worktree · 全局库
        </span>
        <span
          v-if="isReadOnlyProtected"
          class="env-badge lock"
          :title="readOnlyReason"
        >
          只读保护<template v-if="writeProtection.mode === 'read_only_protected'"> (库 v{{ writeProtection.db_catalog_generated_at }} &gt; 当前 v{{ writeProtection.current_catalog_generated_at }})</template>
        </span>
        <small v-if="panel || statusText" role="status">{{ statusText }}</small>
      </div>
      <div v-if="panel === 'pool'" class="pool">
        <form v-if="book && !queueMode" class="tools" @submit.prevent="register">
          <input required v-model.trim="author" aria-label="作者或来源组" placeholder="作者 / 来源组" />
          <input required v-model.trim="genre" aria-label="体裁" placeholder="体裁（如：现代小说）" list="genres" />
          <input v-model.trim="period" aria-label="年代" placeholder="年代（1900-1910）" />
          <datalist id="genres"><option v-for="g in new Set(['现代小说','轻小说','推理小说','散文','随笔','说明文','戏剧','法律条文',...overview.books.map(b => b.genre)])" :key="g">{{ g }}</option></datalist>
          <select v-model="split" aria-label="所属数据集">
            <option v-for="(name, id) in splitDescriptions" :value="id" :key="id">{{ name }}</option>
          </select>
          <button class="primary" :disabled="busy"><Database :size="14" />{{ registry ? '保存书籍设置' : '确认加入数据集' }}</button>
          <button v-if="registry" type="button" :disabled="busy" @click="unregisterBook">移出数据集</button>
          <span class="split-ratio-box">
            <label>书内按句切分：训 <input v-model.number="trainPct" type="number" min="0" max="100" />%</label>
            <label>校 <input v-model.number="calPct" type="number" min="0" max="100" />%</label>
            <label>盲 <input v-model.number="blindPct" type="number" min="0" max="100" />%</label>
            <button type="button" :disabled="busy || !author.trim() || !genre.trim()" title="按逻辑句原子性随机切分本书，同句多裁决点同组；已受模型辅助的句子固定保留在训练集" @click="splitBookByRatio">
              <Shuffle :size="13" />按句切分本书
            </button>
          </span>
        </form>
        <div v-if="overview.summary" class="tools corpus-stats">
          <span>
            训练集 <b>{{ overview.summary.splits.train.confirmed }}</b> 确认（纯人工 {{ overview.summary.splits.train.human }} · 软分布 {{ overview.summary.splits.train.soft }} · {{ overview.summary.splits.train.sentences }} 句）
          </span>
          <span>
            校准集 <b>{{ overview.summary.splits.calibration.confirmed }}</b>（书中 {{ overview.summary.eval_breakdown.calibration.in_book }} / 同作者 {{ overview.summary.eval_breakdown.calibration.same_author }} / 跨作者 {{ overview.summary.eval_breakdown.calibration.cross_author }}）
          </span>
          <span>
            盲测集 <b>{{ overview.summary.splits.blind_test.confirmed }}</b>（书中 {{ overview.summary.eval_breakdown.blind_test.in_book }} / 同作者 {{ overview.summary.eval_breakdown.blind_test.same_author }} / 跨作者 {{ overview.summary.eval_breakdown.blind_test.cross_author }}）
          </span>
          <strong v-if="overview.summary.overlap_sentences" class="warn">
            发现 {{ overview.summary.overlap_sentences }} 条跨集重复句（导出时按 盲测 &gt; 校准 &gt; 训练 自动去重）
          </strong>
          <small v-else class="confirmed">跨集句子零重叠</small>
        </div>
        <div class="tools">
          <div class="mode-switch" role="group" aria-label="统计视图">
            <button type="button" :class="{ active: poolTab === 'training' }" @click="poolTab = 'training'">训练配额与对话标注</button>
            <button type="button" :class="{ active: poolTab === 'groups' }" @click="poolTab = 'groups'">条目配额与队列</button>
            <button type="button" :class="{ active: poolTab === 'books' }" @click="poolTab = 'books'">书籍明细 ({{ overview.books.length }})</button>
          </div>
          <template v-if="poolTab === 'groups'">
            <select v-model="entryFilter" aria-label="筛选语法条目"><option value="">全部语法条目</option>
              <option v-for="id in entries" :key="id" :value="id">{{ categoryName(id) }} · {{ id }}</option>
            </select>
            <select v-model="splitFilter" aria-label="筛选数据集"><option value="">全部数据集</option>
              <option v-for="id in ['train', 'calibration', 'blind_test']" :value="id" :key="id">{{ splitNames[id] }}</option>
            </select>
            <label>单次生成 <input v-model.number="amount" type="number" min="1" /> 条</label>
            <label>抽检比例 <input v-model.number="percent" type="number" min="1" max="100" /> %</label>
          </template>
        </div>
        <TrainingPool v-if="poolTab === 'training'" :call="call" :registry="overview.books" :books="books"
          :busy="busy || isReadOnlyProtected" @changed="updateOverview()"
          @queue="async (entry, mode, list) => { if (await runQueue({ category: entry, genre: '混合池', split: 'train' }, mode, list.length, undefined, list)) panel = '' }" />
        <div v-else-if="poolTab === 'groups'" class="grid-scroll">
          <table>
            <thead><tr><th>语法条目</th><th>体裁</th><th>数据集</th><th>书数</th><th>已确认 / 总量</th><th>自选与旧版</th><th>软分布</th><th>剩余待抽</th>
              <th>抽样人工 / 配额</th><th>人工队列</th><th>训练集生成与复核</th><th>采纳 / 修正</th></tr></thead>
            <tbody><tr v-for="g in groups" :key="keyFor(g)">
              <td :title="g.category">{{ categoryName(g.category) }}</td><td>{{ g.genre }}</td><td>{{ splitNames[g.split] }}</td>
              <td>{{ g.books }}</td><td>{{ g.confirmed }} / {{ g.total }}</td><td>{{ g.manual }}</td><td>{{ g.soft ?? 0 }}</td><td>{{ g.todo }}</td>
              <td>{{ g.pilot }} / <input type="number" min="0" aria-label="人工配额" :value="target(g)"
                @change="setQuota(g, ($event.target as HTMLInputElement).valueAsNumber || 0)" />
                <button v-if="g.target != null" class="icon" title="恢复自动配额" @click="setQuota(g, null)"><RotateCcw :size="13" /></button>
              </td>
              <td>
                <button :disabled="busy || !ready(g)" @click="start(g, 'pilot')"><Shuffle :size="13" />{{ g.reserved ? '继续抽样' : '领取抽样' }} {{ ready(g) }}</button>
                <button :disabled="busy" @click="start(g, 'browse')">浏览</button>
                <button v-if="g.doubt" :disabled="busy" @click="start(g, 'doubt')">存疑 {{ g.doubt }}</button>
                <button v-if="g.stale" :disabled="busy" @click="start(g, 'stale')">复核 {{ g.stale }}</button>
              </td>
              <td><template v-if="g.split === 'train'">
                <button :disabled="busy || !g.available" title="按已保存的分类准则调用模型批量生成训练样本" @click="start(g, 'synthesis')"><Sparkles :size="13" />批量生成 {{ g.available }}</button>
                <button :disabled="busy || !g.review" title="按置信度从低到高审校模型生成样本" @click="start(g, 'uncertain')">低置信审校 {{ g.review }}</button>
                <button :disabled="busy || !g.review" title="按设定比例随机抽检模型生成样本" @click="start(g, 'audit')">随机抽检</button>
              </template></td>
              <td>{{ g.verified }} / {{ g.corrected }}</td>
            </tr></tbody>
          </table>
        </div>
        <div v-else class="grid-scroll">
          <table>
            <thead><tr><th>书名</th><th>作者 / 来源组</th><th>体裁</th><th>分组模式</th><th>已提取</th><th>已确认</th><th>纯人工</th><th>软分布</th><th>存疑</th><th>训练 / 校准 / 盲测</th></tr></thead>
            <tbody><tr v-for="b in overview.books" :key="b.book">
              <td>{{ books.find(item => item.id === b.book)?.title || b.book }}</td>
              <td>{{ b.author }}</td>
              <td>{{ b.genre }} {{ b.period }}</td>
              <td>{{ splitNames[b.split] ?? b.split }}</td>
              <td>{{ b.total ?? 0 }}</td>
              <td>{{ b.confirmed ?? 0 }}</td>
              <td>{{ b.human ?? 0 }}</td>
              <td>{{ b.soft ?? 0 }}</td>
              <td>{{ b.doubt ?? 0 }}</td>
              <td>{{ b.train_count ?? 0 }} / {{ b.cal_count ?? 0 }} / {{ b.blind_count ?? 0 }}</td>
            </tr></tbody>
          </table>
        </div>
        <div class="tools">
          <label><input type="checkbox" v-model="manual" /> 训练集含单书自选与旧版迁移</label>
          <label><input type="checkbox" v-model="unverified" /> 训练集含未审校模型生成</label>
          <label><input type="checkbox" v-model="includeManualEval" /> 评估集含单书自选（仅纯人工）</label>
          <button :disabled="busy || !overview.books.length" @click="exportSets(unverified, manual, includeManualEval)">
            <Download :size="14" />导出数据集（含书中 / 跨书评估子集）
          </button>
        </div>
      </div>
      <div v-if="panel === 'guide'" class="guide">
        <div class="tools">
          <strong>{{ categoryName(editing) }} · {{ editing }} · v{{ guide.version }}</strong>
          <button v-if="current && editing !== current.category" @click="rubric()">切换至当前样本条目</button>
          <button :disabled="opening || savingGuide || draft === guide.prompt" @click="rubric(true)"><Save :size="14" />保存准则 (Ctrl+Enter)</button>
          <template v-if="guide.tier">
            <select v-model="tier" aria-label="消歧分档">
              <option value="static_parallel">静态并列展示</option>
              <option value="fast_local">本地模型（默认推理）</option><option value="deep_reasoning">深度推理（跳过本地模型）</option>
              <option value="deterministic">规则判定（不经模型）</option>
            </select>
            <button :disabled="opening || syncing || Boolean(backgroundTask) || tier === guide.tier" @click="sync(editing, tier).then(() => { if (!error) guide.tier = tier })">更新分档</button>
          </template>
        </div>
        <textarea v-model="draft" :disabled="savingGuide" @keydown.ctrl.enter.prevent="rubric(true)" rows="4" placeholder="输入该条目的判定依据、边界用例与例外说明（供人工对照及模型生成使用，Ctrl+Enter 保存）" aria-label="条目分类准则" />
      </div>
    </section>

    <div v-if="bookVersionStatus?.stale && !queueMode" class="notice version-banner" role="status">
      <span>
        正文已更新，当前显示历史版本标注（共 {{ bookVersionStatus.legacy_samples ?? 0 }} 条，已标注 {{ bookVersionStatus.legacy_edited ?? 0 }} 条）。
      </span>
      <span class="grow" />
      <button type="button" class="primary" :disabled="opening || Boolean(backgroundTask)" @click="reanchorBook">
        <RefreshCw :size="14" />重锚坐标至新版正文
      </button>
    </div>

    <div v-if="error" role="alert" class="notice">
      {{ error }}
      <button title="关闭" @click="error = ''"><X :size="15" /></button>
    </div>

    <div v-if="!hasAnySamples" class="empty">
      <BookOpen :size="34" :stroke-width="1.4" />
      <strong>
        {{ !books.length ? '书架中暂无书籍' : opening ? '正在读取书籍…' : extracting ? '正在提取首个文本段…' : (total > done.size ? '尚未提取消歧样本' : '本书暂无可标注的消歧样本') }}
      </strong>
      <span v-if="!extracting && !opening && total > done.size">
        {{ registry ? '请点击上方「抽取 10 段」或「提取全书」生成待标注样本。' : '请先在「数据集与配额」中将本书加入数据集，再点击上方「抽取 10 段」或「提取全书」。' }}
      </span>
      <span v-if="statusText || message">{{ statusText || message }}</span>
      <button v-if="book && !total && !opening && !extracting" @click="openBook"><RotateCcw :size="14" />重新读取</button>
    </div>

    <template v-else>
      <div class="filters">
        <select v-model="layer" aria-label="对象类型">
          <option value="">全部类型</option>
          <option v-for="(name, id) in layers" :key="id" :value="id">{{ name }}</option>
        </select>
        <select v-model="category" aria-label="词条或挂靠类型">
          <option value="">全部对象</option>
          <option v-for="id in categories" :key="id" :value="id">
            {{ categoryName(id) }} ({{ categoryCounts.get(id) ?? 0 }})
          </option>
        </select>
        <select v-if="!queueMode" v-model="chapter" aria-label="章节">
          <option value="">全部章节</option>
          <option v-for="c in chapters" :key="c.id" :value="c.id">{{ c.title }}</option>
        </select>
        <label class="search"><Search :size="15" /><input v-model="query" type="search" placeholder="搜索原文或词条" /></label>
        <button class="icon" title="清除筛选" @click="layer = category = chapter = status = query = ''"><RotateCcw :size="14" /></button>
        <div v-if="!queueMode" class="mode-switch sort-switch" role="group" aria-label="排序方式">
          <button
            type="button"
            :class="{ active: sortMode === 'normal' }"
            title="按正文顺序排列"
            @click="setSortMode('normal')"
          >
            正常
          </button>
          <button
            type="button"
            :class="{ active: sortMode === 'random' }"
            title="按随机顺序排列"
            @click="setSortMode('random')"
          >
            随机
          </button>
        </div>
        <button
          v-if="!queueMode && sortMode === 'random'"
          type="button"
          class="icon"
          title="重新随机排序"
          @click="reshuffle"
        >
          <Shuffle :size="14" />
        </button>
        <label v-if="viewMode === 'questionnaire'" class="toggle" title="在问卷选项中附带简短释义">
          <input v-model="showTableGloss" type="checkbox" />
          <span>显示释义</span>
        </label>
        <span class="grow" />
        <span role="status">{{ statusText }}</span>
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
                <small v-if="r.option_missing" class="warn">待改选</small>
                <small v-else-if="r.stale === 2" class="warn" :title="r.suppressed_by ? `拦截归因: ${r.suppressed_by}` : undefined">未命中</small>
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
            <small class="chapter">{{ currentChapter }} · 第 {{ current.offset + 1 }} 字</small>
            <span
              v-if="detail.branch_id"
              class="env-badge ellipsis-badge"
              :title="`命中分支: ${detail.branch_id}`"
            >
              分支: {{ detail.branch_id }}
            </span>
            <span
              v-if="detail.stale === 2 && detail.suppressed_by"
              class="env-badge warn ellipsis-badge"
              :title="`拦截归因: ${detail.suppressed_by}`"
            >
              拦截: {{ detail.suppressed_by }}
            </span>
            <select
              v-if="registry"
              class="sample-split-select"
              aria-label="样本所属数据集"
              :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)"
              :value="detail.split === detail.book_split ? '' : (detail.split ?? '')"
              title="按句子原子性调整当前样本（含同句其他裁决点）的数据集归属"
              @change="setSampleSplit(detail.id, ($event.target as HTMLSelectElement).value || null)"
            >
              <option value="">{{ detail.book_split && detail.book_split !== 'mixed' ? `随书籍（${splitNames[detail.book_split]}）` : '未指定分组' }}</option>
              <option value="train">归入训练集</option>
              <option value="calibration">归入校准集</option>
              <option value="blind_test">归入盲测集</option>
            </select>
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
            <div class="row subhead">
              <strong>{{ current.layer === 'attachment' ? '依存目标' : '候选义项' }}</strong>
              <small>{{ detail.point.options.length }} 项</small>
              <div v-if="detail.point.options.length >= 2" class="preset-strip" aria-label="快捷置信度档位">
                <button
                  v-for="p in RATIO_PRESETS"
                  :key="p.label"
                  type="button"
                  class="preset-chip"
                  title="以当前主选与次选快速建立比例分布"
                  @click="applyPresetToRow(detail.id, p.primary)"
                >
                  {{ p.label }}
                </button>
                <button
                  type="button"
                  class="preset-chip"
                  title="均分当前参与项（未选时均分全部）"
                  @click="applyEqualToRow(detail.id)"
                >
                  均分
                </button>
              </div>
              <span class="grow" />
              <button
                v-if="detail.point.options.length >= 2"
                type="button"
                :class="{ active: isDistributionOpen(detail.id) }"
                title="开启或关闭多义概率配比 (D)，也可 Shift+点击 候选项"
                @click="toggleDistributionMode(detail.id)"
              >
                <SlidersHorizontal :size="14" />{{ isDistributionOpen(detail.id) ? '切回单选' : '概率配比' }}
              </button>
              <button
                v-if="!evaluation && detail.stale !== 2 && (detail.status === 'pending' || detail.status === 'review' || detail.status === 'doubt')"
                :disabled="opening || suggesting || savingIds.has(detail.id)"
                @click="ask(false)"
              >
                <Sparkles :size="14" />{{ detail.suggestion ? '重新获取建议' : '获取模型建议' }}
              </button>
            </div>

            <div
              v-if="isDistributionOpen(detail.id) || detail.confidence_scores"
              class="dist-summary"
              :class="{ editing: isDistributionOpen(detail.id) }"
            >
              <span class="dist-summary-label">
                {{ isDistributionOpen(detail.id) ? '当前配比' : '已保存分布' }}：
              </span>
              <div class="dist-pills">
                <template v-for="o in detail.point.options" :key="o.option_id">
                  <span v-if="(rowPercents(detail.id)[o.option_id] ?? 0) > 0" class="dist-pill">
                    {{ o.label }} <b>{{ rowPercents(detail.id)[o.option_id] }}%</b>
                  </span>
                </template>
              </div>
              <button
                v-if="!isDistributionOpen(detail.id)"
                type="button"
                class="preset-chip"
                @click="toggleDistributionMode(detail.id)"
              >
                调整配比
              </button>
              <button
                v-else
                type="button"
                class="preset-chip"
                @click="closeDistribution(detail.id)"
              >
                取消配比
              </button>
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
                <label
                  class="choice-main"
                  @click.prevent="pickDetailOption(o.option_id, $event.shiftKey)"
                >
                  <input
                    type="radio"
                    :checked="choice === o.option_id"
                    name="choice"
                    @keydown.space.prevent="pickDetailOption(o.option_id, $event.shiftKey)"
                  />
                  <span class="option">
                    <span class="row">
                      <kbd v-if="i < 9" class="keycap">{{ i + 1 }}</kbd>
                      <strong>{{ o.label }}</strong>
                      <small v-if="o.is_fallback">{{ current.layer === 'attachment' ? '原挂靠' : '规则主选' }}</small>
                      <small v-if="o.option_id === 'literal_split'" class="split-tag" title="不作固定构式，按字面义项恢复底层句法">字面拆分回退</small>
                      <small v-if="detail.suggestion === o.option_id" class="review">模型建议</small>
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
                  <button
                    type="button"
                    class="step-btn"
                    title="减少 10%"
                    :disabled="(rowPercents(detail.id)[o.option_id] ?? 0) <= 0"
                    @click="nudgeRowOptionPercent(detail.id, o.option_id, -10)"
                  >
                    <Minus :size="12" />
                  </button>
                  <input
                    type="range"
                    min="0"
                    max="100"
                    step="5"
                    :value="rowPercents(detail.id)[o.option_id] ?? 0"
                    :aria-label="o.label + ' 置信度'"
                    @input="adjustRowOptionPercent(detail.id, o.option_id, Number(($event.target as HTMLInputElement).value))"
                  />
                  <button
                    type="button"
                    class="step-btn"
                    title="增加 10%"
                    :disabled="(rowPercents(detail.id)[o.option_id] ?? 0) >= 100"
                    @click="nudgeRowOptionPercent(detail.id, o.option_id, 10)"
                  >
                    <Plus :size="12" />
                  </button>
                  <span class="pct-readout">{{ rowPercents(detail.id)[o.option_id] ?? 0 }}%</span>
                </div>
              </div>
            </div>
            <input :value="note" class="note" placeholder="备注（自动保存）" aria-label="标注备注"
              @input="saveExpandedNote(detail.id, ($event.target as HTMLInputElement).value)" />
          </div>
          <div class="foot actions">
            <small :class="detail.status">{{ states[detail.status] }}</small>
            <button
              v-if="detail.status !== 'pending'"
              :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)"
              @click="save('pending')"
            >
              <RotateCcw :size="14" />{{ detail.status === 'review' ? '清除建议并重置' : '重置为待标注' }}
            </button>
            <span class="grow" />
            <button
              :class="{ active: detail.status === 'doubt' }"
              :disabled="opening || isReadOnlyProtected || savingIds.has(detail.id)"
              @click="save('doubt')"
            >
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
              {{ isDistributionOpen(detail.id) ? '确认概率分布' : (detail.suggestion ? (choice === detail.suggestion ? '采纳建议' : '改选并确认') : '确认选择') }}
            </button>
          </div>
        </section>
        <div v-else class="empty">{{ current ? '读取中…' : '暂无样本' }}</div>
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
                  <th
                    v-for="(hdr, idx) in columnSummary.sharedHeaders"
                    :key="hdr.option_id"
                    class="q-opt-col"
                    :title="hdr.gloss || hdr.label"
                  >
                    <kbd v-if="idx < 9" class="keycap">{{ idx + 1 }}</kbd>{{ hdr.label }}
                    <small v-if="hdr.option_id === 'literal_split'" class="q-badge split">拆分</small>
                  </th>
                </template>
                <template v-else>
                  <th v-for="idx in columnSummary.maxOptions" :key="idx" class="q-opt-col">
                    选项 {{ idx }}
                  </th>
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
                  <td
                    class="q-sentence-cell"
                    lang="ja"
                    :title="layers[r.layer] + ' · ' + categoryName(r.category) + ' · ' + states[r.status]"
                  >
                    <template v-if="detailsMap.get(r.id)">
                      <span
                        v-for="(seg, idx) in rowSegments(detailsMap.get(r.id)!)"
                        :key="idx"
                        :class="seg.kind"
                      >{{ seg.text }}</span>
                    </template>
                    <span v-else>{{ r.excerpt }}</span>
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
                            :title="opt.label + (opt.gloss ? '：' + opt.gloss : '') + '（Shift+点击 进入/切换置信度配比）'"
                            @click.stop="pickRowOption(r.id, opt.option_id, $event.shiftKey)"
                            @mouseenter="hoveredOption = { id: r.id, optionId: opt.option_id }"
                            @mouseleave="hoveredOption = null"
                          >
                            <span class="q-opt-head">
                              <span class="q-dot" />
                              <span class="q-opt-label">{{ opt.label }}</span>
                              <small v-if="(rowPercents(r.id)[opt.option_id] ?? 0) > 0" class="q-pct">
                                {{ rowPercents(r.id)[opt.option_id] }}%
                              </small>
                              <CircleCheck
                                v-else-if="detailsMap.get(r.id)?.selected_option_id === opt.option_id"
                                :size="13"
                                class="confirmed"
                              />
                              <small v-else-if="detailsMap.get(r.id)?.suggestion === opt.option_id" class="q-badge review">建议</small>
                              <small v-else-if="opt.option_id === 'literal_split'" class="q-badge split">拆分</small>
                              <small v-else-if="opt.is_fallback" class="q-badge">默认</small>
                            </span>
                            <span v-if="showTableGloss && opt.gloss" class="q-opt-gloss">{{ opt.gloss }}</span>
                            <span
                              v-else-if="!opt.gloss && detailsMap.get(r.id)?.point.candidate_heads[colIdx - 1]"
                              class="q-opt-gloss"
                            >
                              第 {{ detailsMap.get(r.id)!.point.candidate_heads[colIdx - 1].head_char_range[0] - detailsMap.get(r.id)!.sentence_start + 1 }} 字
                            </span>
                          </button>

                          <div v-if="isDistributionOpen(r.id)" class="q-step-bar" @click.stop>
                            <button
                              type="button"
                              class="q-step"
                              title="减少 10%"
                              :disabled="opening || savingIds.has(r.id) || (rowPercents(r.id)[opt.option_id] ?? 0) <= 0"
                              @click="nudgeRowOptionPercent(r.id, opt.option_id, -10)"
                            >
                              <Minus :size="11" />
                            </button>
                            <span class="q-step-val">{{ rowPercents(r.id)[opt.option_id] ?? 0 }}%</span>
                            <button
                              type="button"
                              class="q-step"
                              title="增加 10%"
                              :disabled="opening || savingIds.has(r.id) || (rowPercents(r.id)[opt.option_id] ?? 0) >= 100"
                              @click="nudgeRowOptionPercent(r.id, opt.option_id, 10)"
                            >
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
                        title="确认置信度分布 (Enter)"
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
                        title="概率配比 (D) · 也可 Shift+点击 候选项"
                        @click="toggleDistributionMode(r.id)"
                      >
                        <SlidersHorizontal :size="13" />
                      </button>
                      <button
                        type="button"
                        class="icon doubt-icon"
                        :class="{ active: r.status === 'doubt' }"
                        title="标记为存疑 (Q)"
                        :disabled="opening || isReadOnlyProtected || savingIds.has(r.id)"
                        @click="save('doubt', r.id)"
                      >
                        <CircleHelp :size="14" />
                      </button>
                      <button
                        type="button"
                        class="icon"
                        title="跳过 (S)"
                        :disabled="opening || isReadOnlyProtected || savingIds.has(r.id)"
                        @click="save('skipped', r.id)"
                      >
                        <SkipForward :size="14" />
                      </button>
                      <button
                        v-if="r.status !== 'pending'"
                        type="button"
                        class="icon"
                        :title="r.status === 'review' ? '清除建议并重置' : '重置为待标注'"
                        :disabled="opening || isReadOnlyProtected || savingIds.has(r.id)"
                        @click="save('pending', r.id)"
                      >
                        <RotateCcw :size="13" />
                      </button>
                      <button
                        type="button"
                        class="icon"
                        :class="{ active: expandedIds.has(r.id) }"
                        title="展开上下文与备注 (V)"
                        @click="toggleExpand(r.id)"
                      >
                        <ChevronDown :size="14" />
                      </button>
                    </div>
                  </td>
                </tr>

                <!-- 行内紧凑档位条：仅在当前行开启置信度配比时出现 -->
                <tr v-if="isDistributionOpen(r.id) && detailsMap.get(r.id)" class="q-dist-row">
                  <td :colspan="columnSummary.maxOptions + 2">
                    <div class="q-dist-bar">
                      <span class="q-dist-title">档位</span>
                      <button
                        v-for="p in RATIO_PRESETS"
                        :key="p.label"
                        type="button"
                        class="preset-chip"
                        @click="applyPresetToRow(r.id, p.primary)"
                      >
                        {{ p.label }}
                      </button>
                      <button type="button" class="preset-chip" @click="applyEqualToRow(r.id)">均分</button>
                      <span class="q-dist-summary">
                        <template v-for="o in detailsMap.get(r.id)!.point.options" :key="o.option_id">
                          <span v-if="(rowPercents(r.id)[o.option_id] ?? 0) > 0" class="dist-pill">
                            {{ o.label }} <b>{{ rowPercents(r.id)[o.option_id] }}%</b>
                          </span>
                        </template>
                      </span>
                      <span class="grow" />
                      <span class="q-dist-tip">滚轮/点击增减可微调</span>
                      <button type="button" class="preset-chip" @click="closeDistribution(r.id)">切回单选</button>
                      <button
                        type="button"
                        class="primary q-dist-save"
                        :disabled="opening || savingIds.has(r.id) || !Object.keys(rowPercents(r.id)).length"
                        @click="save('confirmed', r.id)"
                      >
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
                        <span class="grow" />
                        <button
                          v-if="!evaluation && r.stale !== 2 && (r.status === 'pending' || r.status === 'review' || r.status === 'doubt')"
                          type="button"
                          :disabled="opening || suggesting || savingIds.has(r.id)"
                          @click="currentId = r.id; ask(false)"
                        >
                          <Sparkles :size="13" />{{ detailsMap.get(r.id)?.suggestion ? '重新获取建议' : '获取模型建议' }}
                        </button>
                      </div>
                      <p v-if="detailsMap.get(r.id)?.sentence.prev_sentence" lang="ja" class="q-neighbor">
                        前句：{{ detailsMap.get(r.id)?.sentence.prev_sentence }}
                      </p>
                      <p v-if="detailsMap.get(r.id)?.sentence.next_sentence" lang="ja" class="q-neighbor">
                        后句：{{ detailsMap.get(r.id)?.sentence.next_sentence }}
                      </p>
                      <p v-if="detailsMap.get(r.id)?.reason" class="q-reason">
                        <strong>{{ detailsMap.get(r.id)?.model || '模型' }} · </strong>{{ detailsMap.get(r.id)?.reason }}
                      </p>
                      <input
                        class="q-note"
                        :value="noteFor(detailsMap.get(r.id))"
                        placeholder="备注（自动保存）"
                        aria-label="行内标注备注"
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
          <span class="q-hints">快捷键：1–9 选义项 · Shift+点击/D 概率配比 · Q 存疑 · S 跳过 · J/K 换行 · V 展开 · Ctrl+Z 撤销</span>
        </div>
      </div>
    </template>

    <dialog ref="dialog" aria-label="模型辅助标注">
      <form @submit.prevent="suggest">
        <h2><Sparkles :size="17" />模型辅助标注（DeepSeek）</h2>
        <label v-if="batch">
          目标队列
          <select v-model="llmTargetStatus">
            <option value="pending">待标注样本（{{ pendingCount }} 条）</option>
            <option value="doubt">存疑样本（{{ doubtCount }} 条）</option>
          </select>
        </label>
        <label v-if="batch">本次请求数量<input v-model.number="limit" type="number" min="1" required /></label>
        <label>API Key<input v-model="key" type="password" autocomplete="off" placeholder="留空则读取环境变量 DEEPSEEK_API_KEY" /></label>
        <p v-if="batch && synthesis">将向模型发送 {{ taskCount }} 条训练样本的上下文、候选及已保存的分类准则，生成结果将写入「待审校」队列。</p>
        <p v-else>将向模型发送{{ batch ? (llmTargetStatus === 'doubt' ? '存疑样本中前' : '待标注样本中前') : '当前' }} {{ taskCount }} 条样本的原句、前后句及候选项。{{ batch && llmTargetStatus === 'doubt' ? '建议将附在存疑样本上供人工复核。' : '生成结果将进入「待审校」状态，需人工确认后生效。' }}</p>
        <div class="row">
          <span class="grow" />
          <button type="button" @click="dialog?.close()">取消</button>
          <button type="submit" class="primary" :disabled="!taskCount">发送 {{ taskCount }} 条</button>
        </div>
      </form>
    </dialog>

    <dialog ref="llmDialog" aria-label="简版导出">
      <form @submit.prevent="copyLlmExport">
        <h2><FileText :size="17" />简版导出（纯文本）</h2>
        <label>
          样本范围
          <select v-model="llmScope">
            <option v-if="current" value="current">当前样本（1 条）</option>
            <option v-if="visible.length" value="page">当前页（{{ visible.length }} 条）</option>
            <option v-if="scopeTotal" value="scope">当前筛选条件（{{ scopeTotal }} 条）</option>
            <option value="all">全部样本（{{ queueMode ? visible.length : bookTotalSamples }} 条）</option>
          </select>
        </label>
        <label v-if="llmScope !== 'current'">
          状态筛选
          <select v-model="llmStatus">
            <option value="all">全部状态（{{ llmStatusCounts.all }}）</option>
            <option value="annotated">已标注：已确认 + 存疑（{{ llmStatusCounts.annotated }}）</option>
            <option value="confirmed">已确认（{{ llmStatusCounts.confirmed }}）</option>
            <option value="doubt">存疑（{{ llmStatusCounts.doubt }}）</option>
            <option value="review">待审校（{{ llmStatusCounts.review }}）</option>
            <option value="pending">待标注（{{ llmStatusCounts.pending }}）</option>
            <option value="skipped">已跳过（{{ llmStatusCounts.skipped }}）</option>
          </select>
        </label>
        <p>仅导出上下文、目标/挂靠位置、候选项与当前标注状态（纯文本格式，不含分词冗余字段）。</p>
        <div class="row">
          <button type="button" @click="llmDialog?.close()">关闭</button>
          <span class="grow" />
          <button type="button" :disabled="exporting || !llmTargetCount" @click="saveLlmExport">
            <Download :size="14" />保存 TXT
          </button>
          <button type="submit" class="primary" :disabled="exporting || !llmTargetCount">
            <Copy :size="14" />复制 {{ llmTargetCount }} 条
          </button>
        </div>
      </form>
    </dialog>
  </main>
</template>

<style scoped src="./workspace.css"></style>
