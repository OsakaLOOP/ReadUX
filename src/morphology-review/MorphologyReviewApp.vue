<script setup lang="ts">
import {
  Check,
  CheckCheck,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  Download,
  FileDiff,
  Filter,
  MessageSquarePlus,
  RotateCcw,
  Search,
  Sparkles,
  X,
} from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import batch01Queue from "../../data/validation/morphology_review_queue.json";
import batch02Queue from "../../data/validation/morphology_review_batch_02.json";
import batch03Queue from "../../data/validation/morphology_review_batch_03.json";
import batch04Queue from "../../data/validation/morphology_review_batch_04.json";
import ReaderConnectionTree from "../components/reader/ReaderConnectionTree.vue";
import ReaderExplanationBubble from "../components/reader/ReaderExplanationBubble.vue";
import ReaderMorphologyEntry from "../components/reader/ReaderMorphologyEntry.vue";
import {
  buildBatchBeforeConfigExport,
  buildBatchPendingConfigExport,
  buildPreviewDetail,
  buildPreviewDiagram,
  diffRecord,
} from "./diffUtils";
import type { MorphologyReviewItem, MorphologyReviewQueue, ReviewStatus } from "./types";

type BatchNo = 1 | 2 | 3 | 4;

const BATCH_OPTIONS: { batch: BatchNo; label: string; shortLabel: string; data: MorphologyReviewQueue }[] = [
  { batch: 1, label: "第 1 批（50）", shortLabel: "第1批", data: batch01Queue as unknown as MorphologyReviewQueue },
  { batch: 2, label: "第 2 批（50）", shortLabel: "第2批", data: batch02Queue as unknown as MorphologyReviewQueue },
  { batch: 3, label: "第 3 批（50）", shortLabel: "第3批", data: batch03Queue as unknown as MorphologyReviewQueue },
  { batch: 4, label: "第 4 批（7）", shortLabel: "第4批", data: batch04Queue as unknown as MorphologyReviewQueue },
];

const STORAGE_KEY_BASE = "readux.morphology-review-state.v1";
const getStorageKey = (batch: BatchNo) => (batch === 1 ? STORAGE_KEY_BASE : `${STORAGE_KEY_BASE}.batch-${batch}`);

const activeBatch = ref<BatchNo>(1);
const initialQueueData = BATCH_OPTIONS[0].data;
const queueSchema = ref<string>(initialQueueData.schema ?? "readux.morphology-review-queue.v1");
const items = ref<MorphologyReviewItem[]>(
  structuredClone(initialQueueData.items),
);
const activeId = ref<string>(items.value[0]?.id ?? "");
const selectedIds = ref<Set<string>>(new Set());
const exportMenuOpen = ref(false);
const exportMenuRef = ref<HTMLElement | null>(null);

const searchQuery = ref("");
const filterGrade = ref<"ALL" | "D" | "C" | "B" | "A">("ALL");
const filterCategory = ref<string>("ALL");
const filterStatus = ref<"ALL" | ReviewStatus>("ALL");
const viewTab = ref<"rendered" | "diff" | "json">("rendered");
const showChangedOnly = ref(true);

const syncState = ref<"idle" | "saving" | "saved" | "local">("idle");
const copySuccess = ref(false);

const categoryOptions = [
  { value: "ALL", label: "全部类别" },
  { value: "verb", label: "动词循环" },
  { value: "auxiliary", label: "补助连接" },
  { value: "judgement", label: "判断情态" },
  { value: "classical", label: "文言用言" },
  { value: "conversion", label: "转换派生" },
  { value: "adverb", label: "副词述语" },
  { value: "insertion", label: "插入成分" },
];

const statusLabelMap: Record<ReviewStatus, string> = {
  pending: "待审",
  approved: "已批准",
  needs_revision: "需修订",
  rejected: "已驳回",
};

const quickNotes = [
  "同意方案",
  "例句需调整",
  "拆分规则组",
  "保留现有条件",
  "需核实分词",
];

const counts = computed(() => {
  const c = { total: items.value.length, pending: 0, approved: 0, needs_revision: 0, rejected: 0 };
  for (const item of items.value) c[item.status] += 1;
  return c;
});

const filteredItems = computed(() => {
  const q = searchQuery.value.trim().toLowerCase();
  return items.value.filter((item) => {
    if (filterGrade.value !== "ALL" && item.grade !== filterGrade.value) return false;
    if (filterCategory.value !== "ALL" && item.category !== filterCategory.value) return false;
    if (filterStatus.value !== "ALL" && item.status !== filterStatus.value) return false;
    if (!q) return true;
    const title = String(item.before.operator.definition.title ?? "").toLowerCase();
    const proto = String(item.before.operator.definition.prototype ?? "").toLowerCase();
    const issueStr = item.issues.join(" ").toLowerCase();
    return item.id.toLowerCase().includes(q)
      || title.includes(q)
      || proto.includes(q)
      || issueStr.includes(q);
  });
});

const activeItem = computed(
  () => items.value.find((item) => item.id === activeId.value) ?? filteredItems.value[0] ?? items.value[0],
);

const activeIndexInFiltered = computed(() =>
  filteredItems.value.findIndex((item) => item.id === activeItem.value?.id),
);

const allFilteredSelected = computed(() =>
  filteredItems.value.length > 0 && filteredItems.value.every((item) => selectedIds.value.has(item.id)),
);

const selectedCount = computed(() => selectedIds.value.size);

// 实际解说卡片与 D3 前接树预览数据
const beforeDetail = computed(() =>
  activeItem.value ? buildPreviewDetail(activeItem.value.id, activeItem.value.before, "before") : null,
);
const afterDetail = computed(() =>
  activeItem.value ? buildPreviewDetail(activeItem.value.id, activeItem.value.after, "after") : null,
);
const beforeDiagram = computed(() =>
  activeItem.value ? buildPreviewDiagram(activeItem.value.id, activeItem.value.before, "before") : null,
);
const afterDiagram = computed(() =>
  activeItem.value ? buildPreviewDiagram(activeItem.value.id, activeItem.value.after, "after") : null,
);

// 结构化字段 Diff
const defDiff = computed(() => {
  if (!activeItem.value) return [];
  const rows = diffRecord(activeItem.value.before.operator.definition, activeItem.value.after.operator.definition);
  return showChangedOnly.value ? rows.filter((r) => r.kind !== "same") : rows;
});
const exeDiff = computed(() => {
  if (!activeItem.value) return [];
  const rows = diffRecord(activeItem.value.before.operator.execution, activeItem.value.after.operator.execution);
  return showChangedOnly.value ? rows.filter((r) => r.kind !== "same") : rows;
});
const metaDiff = computed(() => {
  if (!activeItem.value) return [];
  const rows = diffRecord(
    {
      connection_type: activeItem.value.before.operator.connection_type,
      connection_rule: activeItem.value.before.operator.connection_rule,
      path_rule_id: activeItem.value.before.paths?.rule_id ?? null,
      path_rule_label: activeItem.value.before.paths?.label ?? null,
    },
    {
      connection_type: activeItem.value.after.operator.connection_type,
      connection_rule: activeItem.value.after.operator.connection_rule,
      path_rule_id: activeItem.value.after.paths?.rule_id ?? null,
      path_rule_label: activeItem.value.after.paths?.label ?? null,
    },
  );
  return showChangedOnly.value ? rows.filter((r) => r.kind !== "same") : rows;
});

function toggleSelectAllFiltered() {
  const next = new Set(selectedIds.value);
  if (allFilteredSelected.value) {
    for (const item of filteredItems.value) next.delete(item.id);
  } else {
    for (const item of filteredItems.value) next.add(item.id);
  }
  selectedIds.value = next;
}

function toggleSelectOne(id: string) {
  const next = new Set(selectedIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  selectedIds.value = next;
}

function saveToLocalStorage(batch: BatchNo = activeBatch.value) {
  const map: Record<string, { status: ReviewStatus; comment: string; reviewed_at: string | null }> = {};
  for (const item of items.value) {
    map[item.id] = { status: item.status, comment: item.comment, reviewed_at: item.reviewed_at };
  }
  localStorage.setItem(getStorageKey(batch), JSON.stringify(map));
}

async function persistUpdates(updates: { id: string; status: ReviewStatus; comment: string; reviewed_at: string | null }[]) {
  const batch = activeBatch.value;
  saveToLocalStorage(batch);
  syncState.value = "saving";
  try {
    const res = await fetch(`/__morphology-review/queue?batch=${batch}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ updates }),
    });
    syncState.value = res.ok ? "saved" : "local";
  } catch {
    syncState.value = "local";
  }
}

async function loadBatch(batch: BatchNo) {
  activeBatch.value = batch;
  selectedIds.value = new Set();
  exportMenuOpen.value = false;
  const fallback = BATCH_OPTIONS.find((opt) => opt.batch === batch)?.data ?? BATCH_OPTIONS[0].data;
  try {
    const res = await fetch(`/__morphology-review/queue?batch=${batch}`);
    if (res.ok) {
      const serverData = (await res.json()) as MorphologyReviewQueue;
      if (Array.isArray(serverData.items) && serverData.items.length) {
        if (serverData.schema) queueSchema.value = serverData.schema;
        items.value = serverData.items;
        activeId.value = items.value[0]?.id ?? "";
        syncState.value = "saved";
        return;
      }
    }
  } catch {
    // 静态模式下回退至静态导入与本地缓存
  }
  const cloned = structuredClone(fallback.items);
  const saved = localStorage.getItem(getStorageKey(batch));
  if (saved) {
    try {
      const map = JSON.parse(saved) as Record<string, { status: ReviewStatus; comment: string; reviewed_at: string | null }>;
      for (const item of cloned) {
        if (map[item.id]) {
          item.status = map[item.id].status;
          item.comment = map[item.id].comment;
          item.reviewed_at = map[item.id].reviewed_at;
        }
      }
      syncState.value = "local";
    } catch {
      syncState.value = "idle";
    }
  } else {
    syncState.value = "idle";
  }
  queueSchema.value = fallback.schema ?? "readux.morphology-review-queue.v1";
  items.value = cloned;
  activeId.value = cloned[0]?.id ?? "";
}

async function applyStatus(targetIds: string[], status: ReviewStatus) {
  if (!targetIds.length) return;
  const now = status === "pending" ? null : new Date().toISOString();
  const patchList: { id: string; status: ReviewStatus; comment: string; reviewed_at: string | null }[] = [];
  const idSet = new Set(targetIds);
  for (const item of items.value) {
    if (!idSet.has(item.id)) continue;
    item.status = status;
    item.reviewed_at = now;
    patchList.push({ id: item.id, status: item.status, comment: item.comment, reviewed_at: item.reviewed_at });
  }
  await persistUpdates(patchList);
}

async function approveAndNext(status: ReviewStatus) {
  if (!activeItem.value) return;
  await applyStatus([activeItem.value.id], status);
  goNextPending();
}

function goNeighbor(delta: number) {
  const list = filteredItems.value;
  if (!list.length) return;
  const idx = activeIndexInFiltered.value;
  const targetIdx = idx < 0 ? 0 : Math.min(list.length - 1, Math.max(0, idx + delta));
  activeId.value = list[targetIdx].id;
}

function goNextPending() {
  const list = filteredItems.value;
  const start = Math.max(0, activeIndexInFiltered.value);
  const next = list.slice(start + 1).find((i) => i.status === "pending")
    ?? list.find((i) => i.status === "pending");
  if (next) activeId.value = next.id;
  else goNeighbor(1);
}

function appendQuickNote(note: string) {
  if (!activeItem.value) return;
  const cur = activeItem.value.comment.trim();
  activeItem.value.comment = cur ? `${cur}；${note}` : note;
  scheduleCommentSave(activeItem.value);
}

let commentTimer: number | undefined;
function scheduleCommentSave(item: MorphologyReviewItem) {
  window.clearTimeout(commentTimer);
  commentTimer = window.setTimeout(() => {
    persistUpdates([{
      id: item.id,
      status: item.status,
      comment: item.comment,
      reviewed_at: item.reviewed_at,
    }]);
  }, 320);
}

function buildFeedbackReport() {
  const reviewed = items.value.filter((i) => i.status !== "pending" || i.comment.trim());
  const lines: string[] = [
    "# Morphology 规则清洗审批反馈纪要",
    `导出时间：${new Date().toLocaleString("zh-CN")}`,
    `进度：已批准 ${counts.value.approved} / 需修订 ${counts.value.needs_revision} / 已驳回 ${counts.value.rejected} / 待审 ${counts.value.pending}`,
    "",
  ];
  for (const item of reviewed) {
    lines.push(`- [${statusLabelMap[item.status]}] \`${item.id}\`（${item.before.operator.definition.title} / ${item.score}→${item.expected_score}）${item.comment ? `：${item.comment}` : ""}`);
  }
  return lines.join("\n");
}

async function copyReport() {
  await navigator.clipboard.writeText(buildFeedbackReport());
  copySuccess.value = true;
  window.setTimeout(() => { copySuccess.value = false; }, 1600);
}

function downloadJsonFile(filename: string, payload: unknown) {
  const blob = new Blob([`${JSON.stringify(payload, null, 2)}\n`], { type: "application/json;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
}

function exportBeforeConfigJson() {
  const batchTag = String(activeBatch.value).padStart(2, "0");
  const payload = buildBatchBeforeConfigExport(items.value, queueSchema.value, 0);
  downloadJsonFile(`morphology_batch_${batchTag}_before.json`, payload);
  exportMenuOpen.value = false;
}

function exportPendingConfigJson(scope: "pending" | "all") {
  const batchTag = String(activeBatch.value).padStart(2, "0");
  const payload = buildBatchPendingConfigExport(items.value, queueSchema.value, activeBatch.value, scope);
  const suffix = scope === "pending" ? "pending_after" : "after";
  downloadJsonFile(`morphology_batch_${batchTag}_${suffix}.json`, payload);
  exportMenuOpen.value = false;
}

async function fetchBatchSnapshot(opt: (typeof BATCH_OPTIONS)[number]): Promise<MorphologyReviewItem[]> {
  if (opt.batch === activeBatch.value) return items.value;
  try {
    const res = await fetch(`/__morphology-review/queue?batch=${opt.batch}`);
    if (res.ok) {
      const data = (await res.json()) as MorphologyReviewQueue;
      if (Array.isArray(data.items) && data.items.length) return data.items;
    }
  } catch {
    // 静态模式回退
  }
  const cloned = structuredClone(opt.data.items);
  const saved = localStorage.getItem(getStorageKey(opt.batch));
  if (saved) {
    try {
      const map = JSON.parse(saved) as Record<string, { status: ReviewStatus; comment: string; reviewed_at: string | null }>;
      for (const it of cloned) {
        if (map[it.id]) {
          it.status = map[it.id].status;
          it.comment = map[it.id].comment;
          it.reviewed_at = map[it.id].reviewed_at;
        }
      }
    } catch { /* ignore */ }
  }
  return cloned;
}

async function exportAllBatchesPendingJson() {
  const allBatches = await Promise.all(BATCH_OPTIONS.map((opt) => fetchBatchSnapshot(opt)));
  const merged = allBatches.flat();
  const payload = buildBatchPendingConfigExport(merged, queueSchema.value, 0, "pending");
  downloadJsonFile("morphology_all_pending_after.json", payload);
  exportMenuOpen.value = false;
}

function exportDecisionsJson() {
  const batchTag = String(activeBatch.value).padStart(2, "0");
  const payload = {
    schema: "readux.morphology-review-decisions.v1",
    batch: activeBatch.value,
    exported_at: new Date().toISOString(),
    summary: counts.value,
    decisions: items.value.map((i) => ({
      id: i.id,
      status: i.status,
      comment: i.comment,
      reviewed_at: i.reviewed_at,
    })),
  };
  downloadJsonFile(`morphology_batch_${batchTag}_decisions.json`, payload);
  exportMenuOpen.value = false;
}

function handleDocumentClick(e: MouseEvent) {
  if (!exportMenuOpen.value) return;
  const target = e.target as Node | null;
  if (exportMenuRef.value && target && !exportMenuRef.value.contains(target)) {
    exportMenuOpen.value = false;
  }
}

function handleKeydown(e: KeyboardEvent) {
  const target = e.target as HTMLElement | null;
  if (target && (target.tagName === "TEXTAREA" || target.tagName === "INPUT" || target.tagName === "SELECT")) return;
  if (e.key === "ArrowDown" || e.key === "j") { e.preventDefault(); goNeighbor(1); }
  else if (e.key === "ArrowUp" || e.key === "k") { e.preventDefault(); goNeighbor(-1); }
  else if (e.key.toLowerCase() === "a") { e.preventDefault(); approveAndNext("approved"); }
  else if (e.key.toLowerCase() === "r") { e.preventDefault(); approveAndNext("needs_revision"); }
  else if (e.key.toLowerCase() === "x") { e.preventDefault(); approveAndNext("rejected"); }
}

onMounted(async () => {
  window.addEventListener("keydown", handleKeydown);
  document.addEventListener("click", handleDocumentClick);
  await loadBatch(1);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeydown);
  document.removeEventListener("click", handleDocumentClick);
  window.clearTimeout(commentTimer);
});

watch(filteredItems, (list) => {
  if (list.length && !list.some((i) => i.id === activeId.value)) {
    activeId.value = list[0].id;
  }
});
</script>

<template>
  <div class="review-shell">
    <!-- 顶部总控栏 -->
    <header class="topbar">
      <div class="topbar__brand">
        <Sparkles :size="18" />
        <strong>活用规则清洗审批观察台</strong>
        <div class="tab-switch batch-switch" role="tablist" aria-label="规则批次">
          <button
            v-for="opt in BATCH_OPTIONS"
            :key="opt.batch"
            type="button"
            :class="{ active: activeBatch === opt.batch }"
            :title="opt.label"
            @click="loadBatch(opt.batch)"
          >
            {{ opt.shortLabel }} ({{ opt.data.total }})
          </button>
        </div>
      </div>

      <div class="topbar__stats" aria-label="审批统计">
        <span class="stat-pill">总计 {{ counts.total }}</span>
        <span class="stat-pill stat-pill--pending">待审 {{ counts.pending }}</span>
        <span class="stat-pill stat-pill--approved">批准 {{ counts.approved }}</span>
        <span class="stat-pill stat-pill--revision">需修订 {{ counts.needs_revision }}</span>
        <span class="stat-pill stat-pill--rejected">驳回 {{ counts.rejected }}</span>
      </div>

      <div class="topbar__actions">
        <div class="tab-switch" role="tablist" aria-label="对比视图">
          <button type="button" :class="{ active: viewTab === 'rendered' }" @click="viewTab = 'rendered'">解说效果对比</button>
          <button type="button" :class="{ active: viewTab === 'diff' }" @click="viewTab = 'diff'">规则结构 Diff</button>
          <button type="button" :class="{ active: viewTab === 'json' }" @click="viewTab = 'json'">原始 JSON</button>
        </div>

        <button type="button" class="btn-outline" @click="copyReport">
          <Copy :size="14" />
          <span>{{ copySuccess ? '已复制' : '复制反馈' }}</span>
        </button>
        <div ref="exportMenuRef" class="export-menu">
          <button
            type="button"
            class="btn-outline"
            :aria-expanded="exportMenuOpen"
            title="导出待审批新配置、原始配置或审批记录"
            @click="exportMenuOpen = !exportMenuOpen"
          >
            <Download :size="14" />
            <span>导出</span>
            <ChevronDown :size="12" />
          </button>
          <div v-if="exportMenuOpen" class="export-popover" role="menu">
            <button
              type="button"
              role="menuitem"
              :disabled="counts.pending === 0"
              title="仅导出当前批次状态为「待审」条目的修改后配置快照"
              @click="exportPendingConfigJson('pending')"
            >
              待审新配置（{{ counts.pending }}）
            </button>
            <button
              type="button"
              role="menuitem"
              title="导出当前批次全部条目的修改后配置快照"
              @click="exportPendingConfigJson('all')"
            >
              本批全部新配置（{{ counts.total }}）
            </button>
            <button
              type="button"
              role="menuitem"
              title="汇总导出第 1～4 批所有状态为「待审」条目的修改后配置"
              @click="exportAllBatchesPendingJson"
            >
              全部批次待审新配置
            </button>
            <button
              type="button"
              role="menuitem"
              title="导出当前批次清洗前原始配置快照（不含审批内容）"
              @click="exportBeforeConfigJson"
            >
              本批原始配置（{{ counts.total }}）
            </button>
            <button
              type="button"
              role="menuitem"
              title="导出当前批次审批状态与附注记录"
              @click="exportDecisionsJson"
            >
              本批审批记录
            </button>
          </div>
        </div>
        <span class="sync-tag" :class="`sync-tag--${syncState}`">
          {{ syncState === 'saved' ? '已写入队列文件' : syncState === 'saving' ? '保存中…' : '本地缓存' }}
        </span>
      </div>
    </header>

    <div class="workspace">
      <!-- 左侧：筛选与批处理待审批列表 -->
      <aside class="sidebar">
        <div class="sidebar__filters">
          <label class="search-box">
            <Search :size="14" />
            <input v-model="searchQuery" type="search" placeholder="搜索 kind / 标题 / 原型 / 问题…" />
          </label>

          <div class="filter-row">
            <select v-model="filterCategory" aria-label="按类别筛选">
              <option v-for="opt in categoryOptions" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
            </select>
            <select v-model="filterGrade" aria-label="按等级筛选">
              <option value="ALL">全部等级</option>
              <option value="D">D 级 (0-64)</option>
              <option value="C">C 级 (65-79)</option>
              <option value="B">B 级 (80-89)</option>
              <option value="A">A 级 (90+)</option>
            </select>
            <select v-model="filterStatus" aria-label="按状态筛选">
              <option value="ALL">全部状态</option>
              <option value="pending">待审</option>
              <option value="approved">已批准</option>
              <option value="needs_revision">需修订</option>
              <option value="rejected">已驳回</option>
            </select>
          </div>

          <div class="batch-bar">
            <label class="batch-bar__check">
              <input type="checkbox" :checked="allFilteredSelected" @change="toggleSelectAllFiltered" />
              <span>已选 {{ selectedCount }} / {{ filteredItems.length }}</span>
            </label>
            <div class="batch-bar__btns">
              <button type="button" class="btn-xs btn-xs--ok" :disabled="!selectedCount" @click="applyStatus([...selectedIds], 'approved')">
                <CheckCheck :size="13" />批量批准
              </button>
              <button type="button" class="btn-xs btn-xs--warn" :disabled="!selectedCount" @click="applyStatus([...selectedIds], 'needs_revision')">
                批量修订
              </button>
              <button type="button" class="btn-xs" :disabled="!selectedCount" @click="applyStatus([...selectedIds], 'pending')">
                重置
              </button>
            </div>
          </div>
        </div>

        <ul class="queue-list" role="listbox" aria-label="待审批规则队列">
          <li
            v-for="item in filteredItems"
            :key="item.id"
            class="queue-item"
            :class="{
              'queue-item--active': activeItem?.id === item.id,
              [`queue-item--${item.status}`]: true,
            }"
            @click="activeId = item.id"
          >
            <input
              type="checkbox"
              class="queue-item__check"
              :checked="selectedIds.has(item.id)"
              @click.stop
              @change="toggleSelectOne(item.id)"
            />
            <div class="queue-item__main">
              <div class="queue-item__top">
                <code class="queue-item__kind">{{ item.id }}</code>
                <span class="grade-tag" :class="`grade-tag--${item.grade}`">{{ item.grade }} {{ item.score }}→{{ item.expected_score }}</span>
              </div>
              <div class="queue-item__sub">
                <span>{{ item.before.operator.definition.title }}</span>
                <span v-if="item.before.operator.definition.prototype" lang="ja">「{{ item.before.operator.definition.prototype }}」</span>
                <span class="status-dot" :class="`status-dot--${item.status}`">{{ statusLabelMap[item.status] }}</span>
              </div>
              <div v-if="item.comment" class="queue-item__note">附注：{{ item.comment }}</div>
            </div>
          </li>
          <li v-if="!filteredItems.length" class="queue-empty">
            <Filter :size="16" />
            <span>无匹配规则条目</span>
          </li>
        </ul>
      </aside>

      <!-- 右侧：对比与审批主区 -->
      <main v-if="activeItem" class="main-pane">
        <!-- 当前条目决策与附注卡片 -->
        <section class="decision-card">
          <div class="decision-card__head">
            <div class="decision-card__title">
              <span class="order-num">#{{ activeItem.order }}</span>
              <h2>{{ activeItem.id }}</h2>
              <span class="proto-chip" lang="ja">{{ activeItem.before.operator.definition.title }} · {{ activeItem.before.operator.definition.prototype || '（词内／无固定原型）' }}</span>
              <span class="file-chip">operators/{{ activeItem.file }}</span>
              <span v-if="activeItem.after.deprecated" class="deprecated-chip">建议废弃／合并</span>
            </div>

            <div class="decision-card__controls">
              <button type="button" class="btn-nav" title="上一条 (↑)" @click="goNeighbor(-1)"><ChevronLeft :size="15" /></button>
              <button type="button" class="btn-nav" title="下一条 (↓)" @click="goNeighbor(1)"><ChevronRight :size="15" /></button>
              <button
                type="button"
                class="btn-decision btn-decision--approve"
                :class="{ active: activeItem.status === 'approved' }"
                @click="approveAndNext('approved')"
              >
                <Check :size="14" />批准并下一条 (A)
              </button>
              <button
                type="button"
                class="btn-decision btn-decision--revision"
                :class="{ active: activeItem.status === 'needs_revision' }"
                @click="approveAndNext('needs_revision')"
              >
                <FileDiff :size="14" />需修订 (R)
              </button>
              <button
                type="button"
                class="btn-decision btn-decision--reject"
                :class="{ active: activeItem.status === 'rejected' }"
                @click="approveAndNext('rejected')"
              >
                <X :size="14" />驳回 (X)
              </button>
              <button
                type="button"
                class="btn-decision"
                @click="applyStatus([activeItem.id], 'pending')"
              >
                <RotateCcw :size="14" />待审
              </button>
            </div>
          </div>

          <div class="decision-card__summary-grid">
            <div class="summary-box summary-box--issues">
              <h3>现有问题诊断（{{ activeItem.grade }} 级 · {{ activeItem.score }} 分）</h3>
              <ul>
                <li v-for="issue in activeItem.issues" :key="issue">{{ issue }}</li>
              </ul>
            </div>
            <div class="summary-box summary-box--changes">
              <h3>初步清洗方案（预期 {{ activeItem.expected_score }} 分）</h3>
              <ul>
                <li v-for="chg in activeItem.after.change_summary ?? []" :key="chg">{{ chg }}</li>
              </ul>
            </div>
          </div>

          <div class="feedback-bar">
            <div class="feedback-bar__label">
              <MessageSquarePlus :size="14" />
              <span>审批附注 / 修订要求</span>
              <div class="quick-chips">
                <button v-for="note in quickNotes" :key="note" type="button" class="quick-chip" @click="appendQuickNote(note)">+ {{ note }}</button>
              </div>
            </div>
            <textarea
              v-model="activeItem.comment"
              rows="2"
              placeholder="输入针对本条修改方案的批注、否定原因或补充规则要求（自动保存至队列 JSON）…"
              @input="scheduleCommentSave(activeItem)"
            />
          </div>
        </section>

        <!-- 视图 1：实际解说呈现对比 -->
        <section v-if="viewTab === 'rendered'" class="compare-grid">
          <!-- 修改前 -->
          <div class="compare-col compare-col--before">
            <div class="compare-col__banner">
              <strong>修改前 · 当前实际呈现</strong>
              <span>规则组：{{ activeItem.before.operator.execution.rule_group }} · 概念：<code>{{ activeItem.before.explanation.concept_id }}</code></span>
            </div>

            <div v-if="beforeDetail" class="bubble-preview-wrap">
              <ReaderExplanationBubble
                :show="true"
                :x="0"
                :y="0"
                :width="360"
                :max-height="460"
                :docked="true"
                :title="beforeDetail.title"
                :surface="beforeDetail.surface"
                :identity="beforeDetail.entry?.identity"
                :conjugation="beforeDetail.entry?.conjugation"
              >
                <ReaderMorphologyEntry :detail="beforeDetail" />
              </ReaderExplanationBubble>

              <div class="extra-meta-box">
                <div><b>概念标题：</b>{{ activeItem.before.explanation.title || '（无）' }}</div>
                <div><b>接续说明：</b>{{ activeItem.before.explanation.connection || '（空）' }}</div>
                <div><b>例句来源：</b>
                  <span v-if="activeItem.before.explanation.has_example_pair" class="ok-txt">含双语 example_pair</span>
                  <span v-else-if="activeItem.before.explanation.builtin_fallback_used" class="warn-txt">依赖内置 auxiliaries.json 兜底</span>
                  <span v-else-if="activeItem.before.explanation.examples.length" class="warn-txt">仅单语 examples（无中文译文）</span>
                  <span v-else class="err-txt">完全缺少例句</span>
                </div>
              </div>
            </div>

            <div v-if="beforeDiagram" class="tree-preview-wrap">
              <div class="tree-preview-wrap__head">
                <strong>D3 前接规则树（{{ activeItem.before.paths?.paths.length ?? 0 }} 条路径）</strong>
                <span v-if="activeItem.before.paths">规则组：{{ activeItem.before.paths.rule_id }}（{{ activeItem.before.paths.label }}）</span>
              </div>
              <ReaderConnectionTree v-if="beforeDiagram.branches.length" :diagram="beforeDiagram" :max-height="520" scroll-mode="flow" />
              <div v-else class="tree-empty">无前接路径配置</div>
            </div>
          </div>

          <!-- 修改后 -->
          <div class="compare-col compare-col--after">
            <div class="compare-col__banner">
              <strong>修改后 · 清洗方案效果</strong>
              <span>规则组：{{ activeItem.after.operator.execution.rule_group }} · 概念：<code>{{ activeItem.after.explanation.concept_id }}</code></span>
            </div>

            <div v-if="afterDetail" class="bubble-preview-wrap">
              <ReaderExplanationBubble
                :show="true"
                :x="0"
                :y="0"
                :width="360"
                :max-height="460"
                :docked="true"
                :title="afterDetail.title"
                :surface="afterDetail.surface"
                :identity="afterDetail.entry?.identity"
                :conjugation="afterDetail.entry?.conjugation"
              >
                <ReaderMorphologyEntry :detail="afterDetail" />
              </ReaderExplanationBubble>

              <div class="extra-meta-box">
                <div><b>概念标题：</b>{{ activeItem.after.explanation.title || '（无）' }}</div>
                <div><b>接续说明：</b>{{ activeItem.after.explanation.connection || '（空）' }}</div>
                <div><b>例句来源：</b>
                  <span v-if="activeItem.after.explanation.has_example_pair" class="ok-txt">含规范双语 example_pair（{{ activeItem.after.explanation.example_pairs.length }} 条）</span>
                  <span v-else class="warn-txt">待补齐</span>
                </div>
              </div>
            </div>

            <div v-if="afterDiagram" class="tree-preview-wrap">
              <div class="tree-preview-wrap__head">
                <strong>D3 前接规则树（{{ activeItem.after.paths?.paths.length ?? 0 }} 条路径）</strong>
                <span v-if="activeItem.after.paths">规则组：{{ activeItem.after.paths.rule_id }}（{{ activeItem.after.paths.label }}）</span>
              </div>
              <ReaderConnectionTree v-if="afterDiagram.branches.length" :diagram="afterDiagram" :max-height="520" scroll-mode="flow" />
              <div v-else class="tree-empty">无前接路径配置</div>
            </div>
          </div>
        </section>

        <!-- 视图 2：结构化规则集 Diff -->
        <section v-else-if="viewTab === 'diff'" class="diff-view">
          <div class="diff-toolbar">
            <label><input v-model="showChangedOnly" type="checkbox" /> 仅显示存在变更的字段</label>
          </div>

          <div class="diff-card">
            <h3>1. Operator 归属与规则组关联</h3>
            <table class="diff-table">
              <thead><tr><th>字段</th><th>修改前</th><th>修改后</th></tr></thead>
              <tbody>
                <tr v-for="row in metaDiff" :key="row.key" :class="`diff-row--${row.kind}`">
                  <td><code>{{ row.key }}</code></td>
                  <td><pre>{{ row.beforeVal }}</pre></td>
                  <td><pre>{{ row.afterVal }}</pre></td>
                </tr>
                <tr v-if="!metaDiff.length"><td colspan="3" class="diff-empty">无字段变更</td></tr>
              </tbody>
            </table>
          </div>

          <div class="diff-card">
            <h3>2. Definition（名称、原型与变体）</h3>
            <table class="diff-table">
              <thead><tr><th>字段</th><th>修改前</th><th>修改后</th></tr></thead>
              <tbody>
                <tr v-for="row in defDiff" :key="row.key" :class="`diff-row--${row.kind}`">
                  <td><code>{{ row.key }}</code></td>
                  <td><pre>{{ row.beforeVal }}</pre></td>
                  <td><pre>{{ row.afterVal }}</pre></td>
                </tr>
                <tr v-if="!defDiff.length"><td colspan="3" class="diff-empty">无字段变更</td></tr>
              </tbody>
            </table>
          </div>

          <div class="diff-card">
            <h3>3. Execution（执行器、输入许可与输出状态）</h3>
            <table class="diff-table">
              <thead><tr><th>字段</th><th>修改前</th><th>修改后</th></tr></thead>
              <tbody>
                <tr v-for="row in exeDiff" :key="row.key" :class="`diff-row--${row.kind}`">
                  <td><code>{{ row.key }}</code></td>
                  <td><pre>{{ row.beforeVal }}</pre></td>
                  <td><pre>{{ row.afterVal }}</pre></td>
                </tr>
                <tr v-if="!exeDiff.length"><td colspan="3" class="diff-empty">无字段变更</td></tr>
              </tbody>
            </table>
          </div>

          <div class="diff-card">
            <h3>4. 前接路径逐条对比（Paths）</h3>
            <div class="paths-compare">
              <div>
                <h4>修改前（{{ activeItem.before.paths?.paths.length ?? 0 }} 条）</h4>
                <div v-for="p in activeItem.before.paths?.paths ?? []" :key="p.id" class="path-pill">
                  <b>[{{ p.group }}] {{ p.label }}<template v-if="p.branch">（{{ p.branch }}）</template><span v-if="p.internal" class="path-pill__internal">内部容错</span></b>
                  <span>方式：{{ p.steps.length ? p.steps.join(' / ') : '（无变形）' }}</span>
                  <small>id={{ p.id }} · categories={{ (p.categories ?? []).join(',') || '不限' }} · forms={{ (p.forms ?? []).join(',') || '不限' }}</small>
                </div>
              </div>
              <div>
                <h4>修改后（{{ activeItem.after.paths?.paths.length ?? 0 }} 条）</h4>
                <div v-for="p in activeItem.after.paths?.paths ?? []" :key="p.id" class="path-pill path-pill--after">
                  <b>[{{ p.group }}] {{ p.label }}<template v-if="p.branch">（{{ p.branch }}）</template><span v-if="p.internal" class="path-pill__internal">内部容错</span></b>
                  <span>方式：{{ p.steps.length ? p.steps.join(' / ') : '（无变形）' }}</span>
                  <span v-if="p.examples?.length" class="path-pill__examples" lang="ja">例：{{ p.examples.join(' / ') }}</span>
                  <small>id={{ p.id }} · categories={{ (p.categories ?? []).join(',') || '不限' }} · forms={{ (p.forms ?? []).join(',') || '不限' }}</small>
                </div>
              </div>
            </div>
          </div>

          <div class="diff-card">
            <h3>5. 识别规则与连接条件（Features / Connections / Sequences / Classical）</h3>
            <div class="paths-compare">
              <div>
                <h4>修改前</h4>
                <pre class="json-block">{{ JSON.stringify(activeItem.before.rules, null, 2) }}</pre>
              </div>
              <div>
                <h4>修改后</h4>
                <pre class="json-block">{{ JSON.stringify(activeItem.after.rules, null, 2) }}</pre>
              </div>
            </div>
          </div>
        </section>

        <!-- 视图 3：原始 JSON -->
        <section v-else class="json-view">
          <div class="json-col">
            <h3>修改前完整快照（Before）</h3>
            <pre class="json-block">{{ JSON.stringify(activeItem.before, null, 2) }}</pre>
          </div>
          <div class="json-col">
            <h3>修改后完整快照（After）</h3>
            <pre class="json-block">{{ JSON.stringify(activeItem.after, null, 2) }}</pre>
          </div>
        </section>
      </main>
    </div>
  </div>
</template>

<style scoped>
.review-shell {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  width: 100vw;
  height: 100vh;
  overflow: hidden;
  background: #f5f6f8;
  color: #1c2438;
  font-family: var(--font-ui);
}

.topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 16px;
  padding: 10px 16px;
  border-bottom: 1px solid #dce1e8;
  background: #ffffff;
}
.topbar__brand { display: flex; align-items: center; gap: 8px; color: #1c2438; font-size: 15px; }
.topbar__badge { border-radius: 999px; padding: 2px 8px; background: #eef3fb; color: #2b4c7e; font-size: 12px; font-weight: 600; }

.topbar__stats { display: flex; flex-wrap: wrap; gap: 6px; }
.stat-pill { border-radius: 999px; padding: 2px 9px; background: #f1f3f6; color: #475569; font-size: 12px; font-weight: 500; }
.stat-pill--pending { background: #eef2ff; color: #3730a3; }
.stat-pill--approved { background: #ecfdf5; color: #065f46; }
.stat-pill--revision { background: #fffbeb; color: #92400e; }
.stat-pill--rejected { background: #fef2f2; color: #991b1b; }

.topbar__actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
.tab-switch { display: inline-flex; border: 1px solid #d5dbe4; border-radius: 8px; overflow: hidden; background: #f8fafc; }
.tab-switch button { border: 0; padding: 5px 11px; background: transparent; color: #475569; font-size: 12px; cursor: pointer; white-space: nowrap; }
.tab-switch button.active { background: #2b4c7e; color: #fff; font-weight: 600; }

.btn-outline {
  display: inline-flex; align-items: center; gap: 5px;
  border: 1px solid #d5dbe4; border-radius: 7px; padding: 5px 10px;
  background: #fff; color: #1c2438; font-size: 12px; cursor: pointer; white-space: nowrap;
}
.btn-outline:hover { background: #f8fafc; }
.sync-tag { font-size: 11px; color: #64748b; white-space: nowrap; }
.sync-tag--saved { color: #047857; }
.sync-tag--local { color: #b45309; }

.batch-switch button { padding: 4px 8px; font-size: 11px; }
.export-menu { position: relative; }
.export-popover {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  z-index: 40;
  min-width: 196px;
  display: flex;
  flex-direction: column;
  padding: 4px;
  border: 1px solid #d5dbe4;
  border-radius: 9px;
  background: #ffffff;
  box-shadow: 0 10px 26px rgba(15, 23, 42, 0.12);
}
.export-popover button {
  border: 0;
  border-radius: 6px;
  padding: 7px 10px;
  background: transparent;
  color: #1c2438;
  font-size: 12px;
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
}
.export-popover button:hover:not(:disabled) { background: #eef3fb; color: #2b4c7e; }
.export-popover button:disabled { color: #94a3b8; cursor: not-allowed; }

.workspace {
  display: grid;
  grid-template-columns: 336px minmax(0, 1fr);
  min-height: 0;
}

/* 左侧队列 */
.sidebar {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  min-height: 0;
  border-right: 1px solid #dce1e8;
  background: #ffffff;
}
.sidebar__filters { display: grid; gap: 8px; padding: 10px; border-bottom: 1px solid #e7ebf0; }
.search-box {
  display: flex; align-items: center; gap: 6px;
  border: 1px solid #d5dbe4; border-radius: 7px; padding: 5px 8px; background: #f9fafb;
}
.search-box input { width: 100%; border: 0; outline: none; background: transparent; font-size: 12px; color: #1c2438; }

.filter-row { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 5px; }
.filter-row select {
  min-width: 0; border: 1px solid #d5dbe4; border-radius: 6px; padding: 4px 5px;
  background: #fff; color: #334155; font-size: 11px;
}

.batch-bar {
  display: flex; align-items: center; justify-content: space-between; gap: 6px;
  padding-top: 4px; border-top: 1px dashed #e2e8f0;
}
.batch-bar__check { display: inline-flex; align-items: center; gap: 5px; font-size: 11px; color: #475569; cursor: pointer; }
.batch-bar__btns { display: flex; gap: 4px; flex-wrap: wrap; }
.btn-xs {
  display: inline-flex; align-items: center; gap: 3px;
  border: 1px solid #cbd5e1; border-radius: 5px; padding: 2px 7px;
  background: #fff; color: #334155; font-size: 11px; cursor: pointer; white-space: nowrap;
}
.btn-xs:disabled { opacity: 0.45; cursor: not-allowed; }
.btn-xs--ok:not(:disabled) { border-color: #a7f3d0; background: #ecfdf5; color: #065f46; }
.btn-xs--warn:not(:disabled) { border-color: #fde68a; background: #fffbeb; color: #92400e; }

.queue-list { list-style: none; margin: 0; padding: 6px; overflow: auto; display: grid; align-content: start; gap: 4px; }
.queue-item {
  display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 8px; align-items: start;
  padding: 8px 9px; border: 1px solid #e6eaf0; border-radius: 8px; cursor: pointer; background: #fff;
}
.queue-item:hover { background: #f8fafc; }
.queue-item--active { border-color: #2b4c7e; background: #f2f6fc; }
.queue-item--approved { border-left: 3px solid #10b981; }
.queue-item--needs_revision { border-left: 3px solid #f59e0b; }
.queue-item--rejected { border-left: 3px solid #ef4444; }

.queue-item__check { margin-top: 3px; }
.queue-item__main { min-width: 0; display: grid; gap: 3px; }
.queue-item__top { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.queue-item__kind { font-size: 12px; font-weight: 600; color: #1e293b; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.grade-tag { border-radius: 4px; padding: 1px 5px; font-size: 10px; font-weight: 600; white-space: nowrap; }
.grade-tag--A { background: #dcfce7; color: #166534; }
.grade-tag--B { background: #e0f2fe; color: #075985; }
.grade-tag--C { background: #fef3c7; color: #92400e; }
.grade-tag--D { background: #fee2e2; color: #991b1b; }

.queue-item__sub { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 6px; font-size: 11px; color: #64748b; }
.status-dot { margin-left: auto; border-radius: 4px; padding: 0 5px; font-size: 10px; }
.status-dot--pending { background: #eef2ff; color: #4338ca; }
.status-dot--approved { background: #d1fae5; color: #065f46; }
.status-dot--needs_revision { background: #fef3c7; color: #92400e; }
.status-dot--rejected { background: #fee2e2; color: #991b1b; }
.queue-item__note { font-size: 11px; color: #475569; background: #f8fafc; padding: 2px 5px; border-radius: 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.queue-empty { display: flex; align-items: center; justify-content: center; gap: 6px; padding: 28px 12px; color: #94a3b8; font-size: 12px; }

/* 右侧主区 */
.main-pane { min-width: 0; min-height: 0; overflow: auto; padding: 14px 16px 28px; display: grid; align-content: start; gap: 14px; }

.decision-card {
  display: grid; gap: 10px; padding: 12px 14px;
  border: 1px solid #dce1e8; border-radius: 10px; background: #fff; box-shadow: 0 1px 4px rgba(15, 23, 42, 0.04);
}
.decision-card__head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; }
.decision-card__title { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; min-width: 0; }
.order-num { font-size: 12px; color: #64748b; font-weight: 600; }
.decision-card__title h2 { margin: 0; font-size: 17px; font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; color: #0f172a; }
.proto-chip { font-size: 13px; font-weight: 600; color: #2b4c7e; }
.file-chip { border-radius: 4px; padding: 1px 6px; background: #f1f5f9; color: #475569; font-size: 11px; }
.deprecated-chip { border-radius: 4px; padding: 1px 6px; background: #fee2e2; color: #991b1b; font-size: 11px; font-weight: 600; }

.decision-card__controls { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.btn-nav {
  display: inline-flex; align-items: center; justify-content: center;
  border: 1px solid #cbd5e1; border-radius: 6px; width: 28px; height: 28px; background: #fff; color: #334155; cursor: pointer;
}
.btn-decision {
  display: inline-flex; align-items: center; gap: 4px;
  border: 1px solid #cbd5e1; border-radius: 7px; padding: 5px 10px;
  background: #fff; color: #334155; font-size: 12px; font-weight: 500; cursor: pointer; white-space: nowrap;
}
.btn-decision--approve:hover, .btn-decision--approve.active { border-color: #10b981; background: #10b981; color: #fff; }
.btn-decision--revision:hover, .btn-decision--revision.active { border-color: #f59e0b; background: #f59e0b; color: #fff; }
.btn-decision--reject:hover, .btn-decision--reject.active { border-color: #ef4444; background: #ef4444; color: #fff; }

.decision-card__summary-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.summary-box { padding: 8px 11px; border-radius: 8px; font-size: 12px; }
.summary-box h3 { margin: 0 0 4px; font-size: 12px; }
.summary-box ul { margin: 0; padding-left: 16px; display: grid; gap: 2px; line-height: 1.5; }
.summary-box--issues { background: #fff8f6; border: 1px solid #f7d6ce; color: #7f221b; }
.summary-box--changes { background: #f3faf6; border: 1px solid #c7ead6; color: #14532d; }

.feedback-bar { display: grid; gap: 6px; }
.feedback-bar__label { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; font-size: 12px; font-weight: 600; color: #334155; }
.quick-chips { display: flex; flex-wrap: wrap; gap: 4px; margin-left: 4px; }
.quick-chip {
  border: 1px solid #d5dbe4; border-radius: 999px; padding: 1px 8px;
  background: #f8fafc; color: #475569; font-size: 11px; cursor: pointer;
}
.quick-chip:hover { background: #eef3fb; color: #2b4c7e; }
.feedback-bar textarea {
  width: 100%; box-sizing: border-box; border: 1px solid #d5dbe4; border-radius: 7px; padding: 7px 9px;
  font: 12px/1.5 var(--font-ui); color: #1c2438; resize: vertical;
}

/* 视图 1：解说对比双栏 */
.compare-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; align-items: start; }
.compare-col {
  min-width: 0; border: 1px solid #dce1e8; border-radius: 10px; background: #fff; overflow: hidden;
  display: grid;
}
.compare-col__banner {
  display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px;
  padding: 9px 12px; border-bottom: 1px solid #e2e8f0; font-size: 12px;
}
.compare-col--before .compare-col__banner { background: #fff7ed; color: #9a3412; }
.compare-col--after .compare-col__banner { background: #ecfdf5; color: #065f46; }

.bubble-preview-wrap { border-bottom: 1px solid #e7ebf0; }
.extra-meta-box {
  display: grid; gap: 4px; padding: 9px 14px; background: #f8fafc; border-top: 1px solid #eceff4;
  font-size: 12px; color: #334155; line-height: 1.5;
}
.ok-txt { color: #047857; font-weight: 600; }
.warn-txt { color: #b45309; font-weight: 600; }
.err-txt { color: #b91c1c; font-weight: 600; }

.tree-preview-wrap { padding: 12px 14px; display: grid; gap: 8px; overflow: auto; }
.tree-preview-wrap__head { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 6px; font-size: 12px; color: #475569; }
.tree-empty { padding: 20px; text-align: center; color: #94a3b8; font-size: 12px; }

/* 视图 2：结构化 Diff */
.diff-view { display: grid; gap: 12px; }
.diff-toolbar { display: flex; justify-content: flex-end; font-size: 12px; color: #475569; }
.diff-toolbar label { display: inline-flex; align-items: center; gap: 6px; cursor: pointer; }
.diff-card { padding: 12px 14px; border: 1px solid #dce1e8; border-radius: 10px; background: #fff; display: grid; gap: 8px; }
.diff-card h3 { margin: 0; font-size: 13px; color: #0f172a; }
.diff-table { width: 100%; border-collapse: collapse; table-layout: fixed; font-size: 12px; }
.diff-table th, .diff-table td { padding: 6px 8px; border: 1px solid #e2e8f0; vertical-align: top; text-align: left; overflow-wrap: anywhere; }
.diff-table th { background: #f8fafc; color: #475569; font-weight: 600; }
.diff-table th:first-child { width: 170px; }
.diff-table pre { margin: 0; white-space: pre-wrap; font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-size: 11px; }
.diff-row--added { background: #f0fdf4; }
.diff-row--removed { background: #fef2f2; }
.diff-row--changed { background: #fffbeb; }
.diff-empty { text-align: center !important; color: #94a3b8; }

.paths-compare { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.paths-compare h4 { margin: 0 0 6px; font-size: 12px; color: #475569; }
.path-pill {
  display: grid; gap: 2px; margin-bottom: 6px; padding: 7px 9px;
  border: 1px solid #e2e8f0; border-radius: 7px; background: #f8fafc; font-size: 12px;
}
.path-pill--after { border-color: #bbf7d0; background: #f0fdf4; }
.path-pill__internal { margin-left: 6px; padding: 1px 5px; border-radius: 4px; background: #fef3c7; color: #92400e; font-size: 11px; font-weight: 500; }
.path-pill__examples { color: #166534; font-size: 12px; font-family: var(--font-ja); }
.path-pill small { color: #64748b; font-size: 11px; overflow-wrap: anywhere; }

/* 视图 3：JSON */
.json-view { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
.json-col { min-width: 0; padding: 12px; border: 1px solid #dce1e8; border-radius: 10px; background: #fff; }
.json-col h3 { margin: 0 0 8px; font-size: 13px; }
.json-block {
  margin: 0; max-height: 68vh; overflow: auto; padding: 10px; border-radius: 6px;
  background: #0f172a; color: #e2e8f0; font: 11px/1.5 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}

@media (max-width: 1120px) {
  .workspace { grid-template-columns: 1fr; }
  .sidebar { max-height: 320px; border-right: 0; border-bottom: 1px solid #dce1e8; }
  .compare-grid, .decision-card__summary-grid, .paths-compare, .json-view { grid-template-columns: 1fr; }
}
</style>
