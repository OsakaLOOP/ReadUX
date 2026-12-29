<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import AppModal from "./AppModal.vue";
import type { LibraryBookSummary } from "../../reader/library";
import { getConstructionEntry } from "../../reader/construction/config";
import { categoryName, TRAINING_WEIGHTS, VOICE_SENSES } from "./constants";
import type { AnnotationRow, OverviewBook, AnnotationDetail, Status } from "./model";

interface Count { category: string; sense: string; kind: string; status: string; channel: string; n: number; synthetic: number }
interface Batch { id: number; category: string; model: string; remaining: number; revision: number }
interface Item { id: number; number: number; choices: Record<string, string[]>; prev: string; text: string; next: string; head: string }
interface SlotQuotaRow { category: string; sense: string; target: number | null; min_floor: number; synthetic_cap: number | null }
interface Stats { counts: Count[]; batches: Batch[]; slot_quotas?: SlotQuotaRow[] }
const props = defineProps<{
  apiKey: string;
  activeModelSha?: string;
  call: <T>(action: string, payload?: Record<string, unknown>) => Promise<T>;
  books: LibraryBookSummary[]; registry: OverviewBook[]; busy: boolean;
  mode: string; category: string; status: Status | ""; layer: string; query: string; page: number;
}>();
type Opened = { items: Item[]; prompt: string; rows: AnnotationRow[]; details?: AnnotationDetail[] };
const emit = defineEmits<{
  browse: [filters: Record<string,unknown>, category: string, state: Status | "", page: number];
  queue: [entry: string, mode: string, list: AnnotationRow[], details?: AnnotationDetail[]];
  restore: [query: string, layer: string];
  book: [];
}>();

const weights = TRAINING_WEIGHTS;
const paused = ref<string[]>(JSON.parse(localStorage.getItem("readux.training.paused") || "[]"));
function togglePause(id: string) {
  paused.value = paused.value.includes(id) ? paused.value.filter(x => x !== id) : [...paused.value,id];
  localStorage.setItem("readux.training.paused", JSON.stringify(paused.value));
}
const voice = VOICE_SENSES;
const total = ref(Number(localStorage.getItem("readux.training.total")) || 4000);
const stats = ref<Stats>({ counts: [], batches: [] });
const genres = ref<string[]>([]);
const periods = ref<string[]>([]);
const selectedBooks = ref<string[]>([]);
const genreOf = (b: OverviewBook) => b.genre.replace(/\d{4}-\d{4}$/, "");
const periodOf = (b: OverviewBook) => b.period ?? b.genre.match(/\d{4}-\d{4}$/)?.[0] ?? "";
const hasBookFilter = computed(() =>
  genres.value.length > 0 || periods.value.length > 0 || selectedBooks.value.length > 0,
);
const pool = computed(() => props.registry.filter(b =>
  (!genres.value.length || genres.value.includes(genreOf(b))) &&
  (!periods.value.length || periods.value.includes(periodOf(b))) &&
  (!selectedBooks.value.length || selectedBooks.value.includes(b.book))).map(b => b.book));
// 未设置书目筛选时传空数组 [] 触发后端全库短路，避免 overview 尚未就绪时传 [""] 查出 0 条。
const bookFilterPayload = computed(() =>
  !hasBookFilter.value ? [] : pool.value.length ? pool.value : [""],
);
const split = ref("train");
const entry = ref("relation.case.de");
const sense = ref("");
const source = ref("");
const textSource = ref("");
const modelFilter = ref("");
const confidence = ref("");
const kind = ref("");
type PoolModal = "" | "more" | "history" | "quota" | "examples" | "editor";
const activeModal = ref<PoolModal>("");
const targetSense = ref("");
const method = ref("chat");
const strategy = ref(localStorage.getItem("readux.training.strategy") || "weighted");
watch(() => props.activeModelSha, sha => {
  if (!sha && (strategy.value === "al_boundary" || strategy.value === "al_rare_hunt")) {
    strategy.value = "weighted";
  }
}, { immediate: true });
const filters = computed(() => ({
  textSource: textSource.value,
  books: bookFilterPayload.value, split: split.value, focus: focus.value, rule: rule.value,
  sense: sense.value, source: source.value, modelFilter: modelFilter.value, confidence: confidence.value, kind: kind.value,
}));
function browse(id = props.category, state = props.status, index = 0) {
  emit("browse", filters.value, id, state, index);
}
function reset() {
  textSource.value = "";
  sense.value = source.value = modelFilter.value = confidence.value = kind.value = rule.value = focus.value = "";
  genres.value = []; periods.value = []; selectedBooks.value = [];
  emit("restore","","");
}
function select(id: string, state: Status | "" = "", group = "", option = "", channel = "", origin = "") {
  textSource.value = origin;
  if (activeModal.value === "quota") activeModal.value = "";
  split.value = "train";
  emit("restore","","");
  focus.value = rule.value = modelFilter.value = confidence.value = "";
  kind.value = group; sense.value = option; source.value = channel;
  if (weights[id]) entry.value = id;
  browse(id, state);
}
let saved = { id: "", status: "" as Status | "", layer: "", query: "", page: 0 };
function remember() {
  if (props.mode === "browse") saved = { id: props.category, status: props.status, layer: props.layer, query: props.query, page: props.page };
}
function back() {
  active.value = undefined;
  confirmReleaseId.value = null;
  emit("restore",saved.query,saved.layer);
  browse(saved.id, saved.status, saved.page);
}
watch(() => props.mode, mode => {
  if (mode !== "chat") {
    active.value = undefined;
    confirmReleaseId.value = null;
  }
});
watch(() => props.category, id => {
  if (props.mode !== "browse") return;
  if (weights[id]) entry.value = id;
});
function clearFilters() {
  reset();
  browse("", "");
}
function groupView(id: string, genre: string, set: string, state: Status | "") {
  reset();
  split.value = set;
  selectedBooks.value = props.registry.filter(b => b.genre === genre).map(b => b.book);
  browse(id, state);
}
function openBrowse(nextSplit = split.value, cat = props.category, state: Status | "" = "") {
  if (nextSplit !== split.value) {
    reset();
    split.value = nextSplit;
  }
  browse(cat, state, 0);
}
function openMore() { openModal("more"); }
function openBatches() { openModal("history"); }
function openQuota() { openModal("quota"); }
const pendingBatchCount = computed(() => stats.value.batches.length);
defineExpose({
  clearFilters,
  groupView,
  openBrowse,
  openMore,
  openBatches,
  openQuota,
  split,
  pool,
  pendingBatchCount,
});
const focus = ref("");
const rule = ref("");
const amount = ref(Number(localStorage.getItem("readux.training.amount")) || 100);
const batchCount = ref(Math.max(1, Math.min(20, Number(localStorage.getItem("readux.training.batches")) || 1)));
const model = ref(localStorage.getItem("readux.training.model") || "");
const message = ref("");
const working = ref(false);
const locked = computed(() => working.value || props.busy);
const active = ref<Batch>();
const confirmReleaseId = ref<number | null>(null);
const task = ref("");
const answer = ref("");
const autoAnswer = ref("");
const draftKey = (id: number) => "readux.training.draft." + id;
watch(answer, value => {
  if (active.value) localStorage.setItem(draftKey(active.value.id), value);
}, { flush: "sync" });
const file = ref<HTMLInputElement>();
const autoFile = ref<HTMLInputElement>();
let statsLoaded = ref(false);
async function refreshStatsSilent() {
  const seq = ++serial;
  try {
    const data = await props.call<Stats>("training_stats", { books: bookFilterPayload.value });
    if (seq === serial) {
      stats.value = data;
      statsLoaded.value = true;
    }
  } catch { /* 初始静默加载 */ }
}
onMounted(() => { void refreshStatsSilent(); });
watch(bookFilterPayload, () => {
  if (statsLoaded.value) void refreshStatsSilent();
});
const plans = computed(() => {
  const sum = Object.values(weights).reduce((a, b) => a + b, 0);
  let prefix = 0;
  const budget = Math.max(0, Math.floor(total.value));
  return Object.entries(weights).map(([category, weight]) => {
    const before = Math.round(prefix * budget / sum);
    prefix += weight;
    const target = Math.round(prefix * budget / sum) - before;
    const counts = stats.value.counts.filter(c => c.category === category);
    const count = (kind: string, sense?: string) => counts.reduce((n, c) =>
      n + (c.kind === kind && (!sense || c.sense === sense) ? c.n : 0), 0);
    const senses = category === "passive_potential" ? voice : getConstructionEntry(category)?.senses ?? [];
    const slotMap = new Map((stats.value.slot_quotas ?? []).filter(q => q.category === category).map(q => [q.sense, q]));
    const slots = senses.map(({ id, title }, i) => {
      const evenGoal = Math.floor(target / senses.length) + Number(i < target % senses.length);
      const custom = slotMap.get(id);
      const minFloor = custom?.min_floor ?? 0;
      const goal = custom?.target != null ? Math.max(custom.target, minFloor) : Math.max(evenGoal, minFloor);
      const human = count("human", id), chat = count("chat", id), api = count("api", id), other = count("other", id);
      const done = human + chat + api + other;
      const synthetic = counts.reduce((n,c) => n + (c.sense === id && c.status === "confirmed" ? c.synthetic : 0), 0);
      return { id, title, goal, evenGoal, minFloor, isCustom: custom?.target != null || minFloor > 0, human, chat, api, other, done, synthetic, gap: Math.max(0, goal - done) };
    });
    const done = counts.reduce((n,c) => n + (c.status === "confirmed" ? c.n : 0), 0);
    const reserved = count("reserved"), available = count("available");
    const humanDone = count("human"), chatDone = count("chat"), apiDone = count("api");
    const gap = Math.max(0, target - done, slots.reduce((n,s) => n + s.gap, 0));
    const review = counts.reduce((n,c) => n + (c.status === "review" ? c.synthetic : 0), 0);
    const started = counts.some(c => c.status !== "pending" || c.kind === "reserved");
    return { category, target, slots, done, reserved, available, humanDone, chatDone, apiDone, gap, review, started };
  });
});
const current = computed(() => plans.value.find(p => p.category === entry.value) ?? plans.value[0]);
const period = computed(() => plans.value.filter(p => !paused.value.includes(p.category))
  .reduce((a,p) => ({ target:a.target+p.target, gap:a.gap+p.gap }), {target:0,gap:0}));
async function saveSlotQuota(category: string, sense: string, targetVal: number | null, minFloor = 0) {
  const rows = await props.call<SlotQuotaRow[]>("slot_quota", {
    category,
    sense,
    target: targetVal === null ? null : Math.max(0, Math.floor(targetVal)),
    min_floor: Math.max(0, Math.floor(minFloor)),
    synthetic_cap: null,
  });
  stats.value = { ...stats.value, slot_quotas: rows };
}
async function applyFloorPreset(floor: number) {
  const plan = current.value;
  if (!plan) return;
  for (const s of plan.slots) {
    await saveSlotQuota(plan.category, s.id, Math.max(floor, s.goal), floor);
  }
  message.value = `已为 ${categoryName(plan.category)} 设置各义项保底 ${floor}`;
}
async function resetEntrySlotQuotas() {
  const plan = current.value;
  if (!plan) return;
  for (const s of plan.slots) {
    await saveSlotQuota(plan.category, s.id, null, 0);
  }
  message.value = `已恢复 ${categoryName(plan.category)} 为均分目标`;
}
const sampleSense = ref("");
const sampleAmount = ref(10);
const sampleStyle = ref("叙述、说明和日常对话");
const extra = ref("");
const guide = ref({ prompt:"", version:0 });
const methodName = ref("chat");
const generator = ref("");
const draft = ref("");
const draftId = computed(() => "readux.examples." + entry.value + "." + sampleSense.value);
const targetSlot = computed(() => current.value.slots.find(s => s.id === sampleSense.value));
const prompt = computed(() => {
  const senses = getConstructionEntry(entry.value)?.senses;
  return [
    "编写 " + sampleAmount.value + " 个自然的日语例句。目标为 " + categoryName(entry.value) + " · " + targetSlot.value?.title,
    "文体：" + sampleStyle.value, extra.value,
    "分类准则（仅供判断义项）", guide.value.prompt,
    "请区分以下义项，确保上下文能明确排除其他解释。",
    ...current.value.slots.map(s => (s.id === sampleSense.value ? "目标 " : "对照 ") + s.title + " " +
      (senses?.find(o => o.id === s.id)?.generic || "")),
    "变换谓语、句式和场景，避免依赖单一词面或人物身份线索；尽量构造与对照义项形成最小对立的语境，避免仅替换名词，难以自然表达时可少写。",
    "只返回 TSV，每行四列，依次为前句、本句、后句、中文判断依据。使用制表符分隔，前后句可留空。各句带句末标点。",
    "仅在本句用【】标出目标表达的完整范围一次。省略表头、编号和代码围栏。",
  ].filter(Boolean).join("\n");
});
function saveDraft() {
  if (!sampleSense.value) return;
  localStorage.setItem(draftId.value, JSON.stringify({ text:draft.value, method:methodName.value, model:generator.value, message:message.value }));
}
async function compose(id: string) {
  sampleSense.value = id;
  const saved = JSON.parse(localStorage.getItem(draftId.value) || "{}");
  draft.value = saved.text ?? "";
  generator.value = saved.model ?? model.value;
  methodName.value = saved.method ?? "chat";
  message.value = saved.message ?? "";
  guide.value = await props.call("rubric", { category:entry.value, prompt:null });
  activeModal.value = "examples";
}
async function copyPrompt() {
  await navigator.clipboard.writeText(prompt.value);
  message.value = "已复制提示词";
}
async function pasteExamples() {
  draft.value += (draft.value ? "\n" : "") + await navigator.clipboard.readText();
  saveDraft();
}
async function generate() {
  const result = await props.call<{text:string;model:string}>("generate_examples", { prompt:prompt.value, key:props.apiKey });
  methodName.value = "api";
  generator.value = result.model || "deepseek-flash";
  draft.value = result.text;
  saveDraft();
}
async function importExamples() {
  const data = { category:entry.value, sense:sampleSense.value, method:methodName.value, revision:guide.value.version,
    model:methodName.value === "manual" ? "" : generator.value, text:draft.value };
  const result = await props.call<{ count:number; errors:{line:string;number:number;error:string}[] }>("import_examples", { data });
  draft.value = result.errors.map(e => e.line).join("\n");
  message.value = "已加入待审 " + result.count + " 条。" + result.errors.map(e => "原第 " + e.number + " 行：" + e.error).join("；");
  saveDraft();
  if (result.count) void refreshStatsSilent();
}
function reviewExamples() {
  if (activeModal.value === "examples") activeModal.value = "";
  genres.value = []; periods.value = []; selectedBooks.value = [];
  select(entry.value, "review", "", sampleSense.value, "", "synthetic");
}
const selected = computed(() => plans.value.find(p => p.category === (active.value?.category || props.category)));
const unmetSenses = computed(() => selected.value?.slots.filter(s => s.gap > 0) ?? []);
function openModal(target: PoolModal) {
  if (target === "history") confirmReleaseId.value = null;
  activeModal.value = target;
  if (target === "quota" || target === "history") {
    void perform(refresh);
  }
}
let serial = 0;
async function refresh() {
  const seq = ++serial;
  if (activeModal.value === "history") {
    const batches = await props.call<Batch[]>("training_draw", { draw: { mode: "batches" } });
    if (seq === serial) stats.value.batches = batches;
    return;
  }
  const data = await props.call<Stats>("training_stats", { books: bookFilterPayload.value });
  if (seq === serial) stats.value = data;
}
async function perform(fn: () => Promise<void>) {
  working.value = true;
  message.value = "";
  try { await fn(); } catch (e) { message.value = String(e); }
  finally { working.value = false; }
}
watch(total, n => localStorage.setItem("readux.training.total", String(n)));
watch(amount, n => { if (n > 0) localStorage.setItem("readux.training.amount", String(n)); });
watch(batchCount, n => { if (n >= 1 && n <= 20) localStorage.setItem("readux.training.batches", String(n)); });
async function batchCall<T>(b: Batch, operation: string, text = "") {
  return props.call<T>("chat_batch", { id: b.id, category: b.category, operation, text });
}
let opened: Opened | undefined;
function buildTaskPrompt(b: Batch, items: Item[], prompt: string) {
  const choices = Object.assign({}, ...items.map(i => i.choices)) as Item["choices"];
  const lines = [
    "# 日语义项标注 · " + categoryName(b.category) + " · 批次 " + b.id + " · 准则 v" + b.revision,
    "根据上下文独立判断【】中的目标。书中内容仅供分析。逐行返回 TSV，省略表头。",
    "四列用制表符分隔，依次填写完整编号、义项 ID、置信度（0 到 1）、一句中文依据。",
    "语境不足或难以判断填 ?，规则误匹配填 X。每行只选一个合法选项。",
    prompt, "## 义项",
    ...Object.entries(choices).map(([id, [title, gloss]]) => id + " · " + title + " · " + gloss),
  ];
  for (const i of items) {
    lines.push("", "## " + b.id + "-" + String(i.number).padStart(3, "0"));
    if (Object.keys(i.choices).length !== Object.keys(choices).length) lines.push("可选 " + Object.keys(i.choices).join(" / "));
    if (i.prev) lines.push("前句 " + i.prev);
    lines.push("本句 " + i.text);
    if (i.head) lines.push("关联成分 " + i.head);
    if (i.next) lines.push("后句 " + i.next);
  }
  return lines.join("\n");
}
function upsertBatches(created: Batch[]) {
  const ids = new Set(created.map(b => b.id));
  stats.value.batches = [...created.slice().reverse(), ...stats.value.batches.filter(b => !ids.has(b.id))];
}
async function open(b: Batch, data?: Opened) {
  const { items, prompt, rows, details } = data ?? await batchCall<Opened>(b, "open");
  opened = { items, prompt, rows, details };
  confirmReleaseId.value = null;
  remember();
  if (activeModal.value === "history") activeModal.value = "";
  const numbers = new Map(items.map(i => [i.id, i.number]));
  rows.forEach(r => { r.number = numbers.get(r.id); });
  emit("queue", b.category, "chat", rows, details);
  task.value = buildTaskPrompt(b, items, prompt);
  active.value = b;
  answer.value = localStorage.getItem(draftKey(b.id)) ?? "";
}
async function copyBatch(b: Batch) {
  if (active.value?.id === b.id && task.value) {
    await navigator.clipboard.writeText(task.value);
  } else {
    const data = await batchCall<Opened>(b, "open");
    await navigator.clipboard.writeText(buildTaskPrompt(b, data.items, data.prompt));
  }
  message.value = `已复制批次 #${b.id} 任务（${b.remaining} 条）`;
}
type MultiDrawResult = { batches: Batch[]; first?: Opened & Batch; total_items: number };
function draw(mode: string, opts?: { batches?: number; category?: string; model?: string; strategy?: string }) {
  return perform(async () => {
    const n = Number(amount.value);
    if (!Number.isInteger(n) || n < 1) throw Error("请填写正整数");
    const targetCategory = opts?.category ?? props.category;
    if (!targetCategory) throw Error("请选择条目");
    const targetModel = (opts?.model ?? model.value).trim();
    const usesStrategy = mode === "chat" || mode === "pilot";
    const activeStrategy = usesStrategy ? (opts?.strategy ?? strategy.value) : mode;
    const count = mode === "chat" ? Math.max(1, Math.min(20, Math.floor(Number(opts?.batches ?? batchCount.value) || 1))) : 1;
    const drawPayload = {
      ...filters.value,
      mode,
      strategy: activeStrategy,
      amount: n,
      batches: count,
      category: targetCategory,
      layer: props.layer,
      keyword: props.query.trim(),
      model: targetModel,
      modelSha: props.activeModelSha ?? "",
      targetSense: targetSense.value, senseGoals: Object.fromEntries((plans.value.find(p => p.category === targetCategory)?.slots ?? []).map(s => [s.id, s.goal])),
      includeRows: true,
    };
    const result = await props.call<(Opened & Batch) | MultiDrawResult | AnnotationRow[]>("training_draw", { draw: drawPayload });
    localStorage.setItem("readux.training.amount", String(n));
    if (usesStrategy) localStorage.setItem("readux.training.strategy", activeStrategy);
    if (Array.isArray(result)) {
      const size = result.length;
      if (size) { remember(); emit("queue", targetCategory, mode, result); }
      message.value = size < n ? "符合条件 " + size + " 条，申请 " + n + " 条" : "";
      return;
    }
    localStorage.setItem("readux.training.model", targetModel);
    localStorage.setItem("readux.training.batches", String(count));
    if ("batches" in result) {
      upsertBatches(result.batches);
      if (result.first) await open(result.first, result.first);
      const idList = result.batches.map(b => "#" + b.id).join("、");
      const wanted = n * count;
      const shortage = result.total_items < wanted ? `（申请 ${wanted} 条）` : "";
      message.value = `已并行领取 ${result.batches.length} 批（${idList}，共 ${result.total_items} 条）${shortage}`;
      return;
    }
    upsertBatches([{ id: result.id, category: result.category, model: result.model, remaining: result.remaining, revision: result.revision }]);
    await open(result, result);
    message.value = result.remaining < n ? "符合条件 " + result.remaining + " 条，申请 " + n + " 条" : `已领取批次 #${result.id}（${result.remaining} 条）`;
  });
}
function drawOneMore() {
  if (!active.value) return;
  return draw("chat", { batches: 1, category: active.value.category, model: active.value.model || model.value });
}
async function finish(b: Batch, release = false) {
  confirmReleaseId.value = null;
  const { remaining, numbers, imported, invalid, skipped } = await batchCall<{
    remaining: number; numbers: number[]; imported: number; invalid: string[]; skipped: number;
  }>(b, release ? "release" : "import", answer.value);
  if (invalid.length) localStorage.setItem(draftKey(b.id), invalid.join("\n"));
  else localStorage.removeItem(draftKey(b.id));
  const wasActive = active.value?.id === b.id;
  if (wasActive) {
    active.value = undefined;
    answer.value = "";
    if (remaining && opened) {
      const keep = new Set(numbers);
      const keptRows = opened.rows.filter(r => keep.has(r.number!));
      const keptIds = new Set(keptRows.map(r => r.id));
      await open({ ...b, remaining }, {
        prompt: opened.prompt,
        items: opened.items.filter(i => keep.has(i.number)),
        rows: keptRows,
        details: opened.details?.filter(d => keptIds.has(d.id)),
      });
    } else opened = undefined;
    if (activeModal.value === "editor") activeModal.value = "";
    if (!remaining && props.mode === "chat") back();
  }
  stats.value.batches = remaining
    ? stats.value.batches.map(item => (item.id === b.id ? { ...item, remaining } : item))
    : stats.value.batches.filter(item => item.id !== b.id);
  message.value = release ? `已释放批次 #${b.id} 未回填样本` :
    `已导入 ${imported} 条，跳过 ${skipped} 条，剩余 ${remaining} 条` +
    (invalid.length ? `。请核对 ${invalid.length} 行的编号、义项或置信度` : "");
  void refreshStatsSilent();
}
async function autoImport(source: "history" | "editor") {
  const raw = source === "history" ? autoAnswer.value : answer.value;
  if (!raw.trim()) return;
  const res = await props.call<{
    imported: number;
    skipped: number;
    invalid: string[];
    batches: { id: number; imported: number; skipped: number; remaining: number; numbers: number[] }[];
  }>("chat_batch", { id: 0, category: "", operation: "import_auto", text: raw });
  const updatedMap = new Map(res.batches.map(b => [b.id, b]));
  stats.value.batches = stats.value.batches
    .map(item => {
      const hit = updatedMap.get(item.id);
      return hit ? { ...item, remaining: hit.remaining } : item;
    })
    .filter(item => item.remaining > 0);
  if (source === "history") {
    autoAnswer.value = res.invalid.length ? res.invalid.join("\n") : "";
  } else {
    answer.value = res.invalid.length ? res.invalid.join("\n") : "";
  }
  if (active.value && updatedMap.has(active.value.id)) {
    const hit = updatedMap.get(active.value.id)!;
    if (!hit.remaining) {
      localStorage.removeItem(draftKey(active.value.id));
      active.value = undefined;
      opened = undefined;
      if (activeModal.value === "editor") activeModal.value = "";
      if (props.mode === "chat") back();
    } else if (opened) {
      const keep = new Set(hit.numbers);
      const keptRows = opened.rows.filter(r => keep.has(r.number!));
      const keptIds = new Set(keptRows.map(r => r.id));
      await open({ ...active.value, remaining: hit.remaining }, {
        prompt: opened.prompt,
        items: opened.items.filter(i => keep.has(i.number)),
        rows: keptRows,
        details: opened.details?.filter(d => keptIds.has(d.id)),
      });
    }
  }
  const summary = res.batches.map(b => `#${b.id}(+${b.imported},余${b.remaining})`).join(" ");
  message.value = `自动分流导入 ${res.imported} 条，跳过 ${res.skipped} 条` +
    (summary ? `：${summary}` : "") +
    (res.invalid.length ? `。${res.invalid.length} 行未识别` : "");
  void refreshStatsSilent();
}
async function copy() {
  await navigator.clipboard.writeText(task.value);
  message.value = active.value ? `批次 #${active.value.id} 任务已复制` : "任务已复制";
}
async function paste() { answer.value = await navigator.clipboard.readText(); }
async function pasteAuto() { autoAnswer.value = await navigator.clipboard.readText(); }
async function readFile() {
  const input = file.value!;
  if (input.files?.length) answer.value = await input.files[0].text();
  input.value = "";
}
async function readAutoFile() {
  const input = autoFile.value!;
  if (input.files?.length) autoAnswer.value = await input.files[0].text();
  input.value = "";
}
</script>

<template>
  <section v-if="mode === 'browse' || active" class="training">
    <div v-if="mode === 'browse' && split === 'train'" class="tools">
      <button v-if="kind || sense || source || textSource" @click="kind = sense = source = textSource = ''; browse()">
        {{ textSource === 'synthetic' ? '合成例句' : textSource === 'rule_addition' ? '规则新增' : '' }}
        {{ kind === 'available' ? '可领取' : kind === 'reserved' ? '已领取' : '' }} {{ sense }} {{ source }} ×
      </button>
      <label>每批 <input type="number" min="1" v-model.number="amount" /></label>
      <label v-if="method === 'chat'">× <input type="number" min="1" max="20" class="batches-input" v-model.number="batchCount" /> 批</label>
      <select v-model="method" aria-label="领取方式">
        <option value="chat">对话标注</option>
        <option value="pilot">人工标注</option>
        <option value="synthesis">API 生成</option>
        <option value="uncertain">低置信复核</option>
        <option value="audit">随机抽检</option>
        <option value="doubt">疑难复核</option>
        <option value="exclude">规则排查</option>
      </select>
      <select v-if="method === 'chat' || method === 'pilot'" v-model="strategy" aria-label="抽样策略">
        <option value="weighted">均衡随机</option>
        <option value="al_quota_draw">按缺口联合抽样</option>
        <option v-if="activeModelSha" value="al_boundary">模型最拿不准</option>
        <option v-if="activeModelSha" value="al_rare_hunt">按模型捞目标义项</option>
      </select>
      <select v-if="(method === 'chat' || method === 'pilot') && strategy === 'al_rare_hunt'" v-model="targetSense" aria-label="目标义项">
        <option value="">选目标义项</option>
        <option v-for="s in selected?.slots" :key="s.id" :value="s.id">{{ s.title }}</option>
      </select>
      <input v-if="method === 'chat'" v-model.trim="model" placeholder="对话模型名" />
      <button
        class="primary"
        :disabled="locked || !category || (method === 'chat' && !model) || ((method === 'chat' || method === 'pilot') && strategy === 'al_rare_hunt' && !targetSense)"
        @click="draw(method)"
      >
        {{ method === 'chat' && batchCount > 1 ? `并行领取 ${batchCount} 批` : '领取' }}
      </button>
      <small v-if="!category">选择词条后可领取</small>
      <small v-else-if="selected && stats.counts.length && amount * (method === 'chat' ? batchCount : 1) > selected.gap">超过缺口 {{ selected.gap }}</small>
      <span class="grow" />
      <span v-if="working || message" role="status">{{ working ? '处理中…' : message }}</span>
    </div>

    <div v-if="active" class="tools active-batch-bar">
      <button v-if="mode && mode !== 'browse'" @click="back">返回筛选结果</button>
      <strong>批次 #{{ active.id }} · {{ active.model }} · 剩余 {{ active.remaining }}</strong>
      <button :disabled="locked" @click="perform(copy)">复制任务</button>
      <button :disabled="locked" @click="drawOneMore()">再领一批</button>
      <button :disabled="locked" @click="perform(async () => { await call('save_chat', { id: active?.id, text: task }) })">导出 MD</button>
      <button class="primary" @click="openModal('editor')">预览与导入</button>
      <template v-if="confirmReleaseId === active.id">
        <button class="danger" :disabled="locked" @click="perform(() => finish(active!, true))">确认释放 #{{ active.id }}？</button>
        <button :disabled="locked" @click="confirmReleaseId = null">取消</button>
      </template>
      <button v-else :disabled="locked" @click="confirmReleaseId = active.id">释放余量</button>
      <span v-if="working || message" role="status">{{ working ? '处理中…' : message }}</span>
    </div>

    <div v-if="mode === 'browse' && selected && statsLoaded" class="summary-strip">
      <strong>{{ categoryName(selected.category) }}</strong>
      <span>已确认 <b>{{ selected.done }}</b> / {{ selected.target }}</span>
      <span :class="{ ok: !selected.gap, warn: selected.gap > 0 && selected.available < selected.gap }">
        {{ selected.gap ? `缺口 ${selected.gap}` : '已达标' }}
      </span>
      <span class="sep">·</span>
      <button class="chip" @click="select(selected.category,'confirmed','','','human')">人工 {{ selected.humanDone }}</button>
      <button class="chip" @click="select(selected.category,'confirmed','','','chat')">对话 {{ selected.chatDone }}</button>
      <button class="chip" @click="select(selected.category,'confirmed','','','api')">API {{ selected.apiDone }}</button>
      <button class="chip" @click="select(selected.category,'','available')">可用 {{ selected.available }}</button>
      <button v-if="selected.reserved" class="chip" @click="select(selected.category,'','reserved')">已领 {{ selected.reserved }}</button>
      <small v-if="unmetSenses.length" class="unmet">
        未达标：{{ unmetSenses.map(s => `${s.title}(-${s.gap})`).join('、') }}
      </small>
    </div>
  </section>

  <!-- 高级筛选弹窗 -->
  <AppModal :open="activeModal === 'more'" title="高级筛选与书目" width="min(860px, 94vw)" @close="activeModal = ''">
    <div class="modal-section">
      <div class="tools compact">
        <select v-model="textSource"><option value="">全部文本</option><option value="rule_addition">规则新增</option><option value="synthetic">合成例句</option></select>
        <select v-model="source"><option value="">全部来源</option><option value="human">人工</option><option value="chat">对话</option><option value="api">API</option></select>
        <select v-model="kind"><option value="">全部领取状态</option><option value="available">可领取</option><option value="reserved">已领取</option></select>
        <select v-model="focus"><option value="">全部规则主选</option><option v-for="s in selected?.slots" :key="s.id" :value="s.id">{{ s.title }}</option></select>
        <select v-model="sense"><option value="">全部已选义项</option><option v-for="s in selected?.slots" :key="s.id" :value="s.id">{{ s.title }}</option></select>
        <input v-model.trim="rule" placeholder="规则 ID" />
        <input v-model.trim="modelFilter" placeholder="标注模型名" />
        <input v-model="confidence" placeholder="LLM 置信度上限" />
      </div>
    </div>
    <div class="modal-section">
      <div class="tools compact">
        <strong>筛选书目（{{ pool.length }} 本）</strong>
        <button @click="genres = []; periods = []; selectedBooks = []">全部书目</button>
      </div>
      <div class="tools compact">
        <label v-for="g in new Set(registry.map(genreOf))" :key="g"><input type="checkbox" v-model="genres" :value="g" /> {{ g }}</label>
      </div>
      <div v-if="registry.some(b => periodOf(b))" class="tools compact">
        <label v-for="p in new Set(registry.map(periodOf).filter(Boolean))" :key="p"><input type="checkbox" v-model="periods" :value="p" /> {{ p }}</label>
      </div>
      <div class="tools compact book-checks">
        <label v-for="b in registry" :key="b.book"><input type="checkbox" v-model="selectedBooks" :value="b.book" /> {{ books.find(v => v.id === b.book)?.title ?? b.book }}</label>
      </div>
    </div>
    <template #footer>
      <button @click="reset()">重置条件</button>
      <span class="grow" />
      <button @click="activeModal = ''">取消</button>
      <button class="primary" @click="activeModal = ''; browse()">应用筛选</button>
    </template>
  </AppModal>

  <!-- 待完成批次弹窗 -->
  <AppModal :open="activeModal === 'history'" :title="`待完成批次（${stats.batches.length}）`" width="min(900px, 94vw)" @close="confirmReleaseId = null; activeModal = ''">
    <template #header>
      <small>可多批并行对话；释放后对应批次号作废。</small>
    </template>
    <div v-for="b in stats.batches" :key="b.id" class="tools compact batch-row" :class="{ chosen: active?.id === b.id }">
      <button :disabled="locked" @click="perform(() => open(b))">
        {{ active?.id === b.id ? '当前 ' : '打开 ' }}#{{ b.id }} · {{ categoryName(b.category) }} · {{ b.model }} · 余 {{ b.remaining }}
      </button>
      <button :disabled="locked" @click="perform(() => copyBatch(b))">复制任务</button>
      <template v-if="confirmReleaseId === b.id">
        <button class="danger" :disabled="locked" @click="perform(() => finish(b, true))">确认释放 #{{ b.id }}？</button>
        <button :disabled="locked" @click="confirmReleaseId = null">取消</button>
      </template>
      <button v-else :disabled="locked" @click="confirmReleaseId = b.id">释放余量</button>
    </div>
    <p v-if="working || message || !stats.batches.length" class="muted-msg">
      {{ working ? '读取中…' : message || '暂无未完成批次' }}
    </p>
    <div v-if="stats.batches.length" class="auto-import-box">
      <div class="tools compact">
        <strong>多批自动导入</strong>
        <small>粘贴一个或多个批次的 TSV，按「批次号-序号」自动分流写入</small>
        <button :disabled="locked" @click="perform(pasteAuto)">粘贴结果</button>
        <input ref="autoFile" hidden type="file" accept=".tsv,.txt" @change="perform(readAutoFile)" />
        <button :disabled="locked" @click="autoFile?.click()">读取文件</button>
        <button class="primary" :disabled="locked || !autoAnswer.trim()" @click="perform(() => autoImport('history'))">自动分流导入</button>
      </div>
      <textarea v-model="autoAnswer" rows="8" placeholder="粘贴一个或多个批次的 TSV（如 12-001 和 13-001 可混贴），自动按批次号导入" />
    </div>
  </AppModal>

  <!-- 条目配额与合成入口弹窗 -->
  <AppModal :open="activeModal === 'quota'" title="训练集条目配额" width="min(1160px, 95vw)" @close="activeModal = ''">
    <template #header>
      <small>本期目标 {{ period.target }} · 义项缺口 {{ period.gap }} · 暂缓 {{ paused.length }}</small>
      <label>总目标 <input type="number" min="1" v-model.number="total" /></label>
      <button @click="total = 4000">先导 4,000</button>
      <button @click="total = 13000">正式 13,000</button>
    </template>
    <div class="grids">
      <div class="grid-scroll">
        <table>
          <thead><tr><th>条目</th><th>目标</th><th>可用</th><th>已确认</th><th>人工</th><th>对话</th><th>API</th><th>已领</th><th>缺口</th><th>义项达标</th></tr></thead>
          <tbody><tr v-for="p in plans" :key="p.category" :class="{ chosen: entry === p.category }">
            <td><button @click="select(p.category)">{{ categoryName(p.category) }}</button><button @click="entry = p.category">义项</button></td>
            <td>{{ p.target }}</td><td><button @click="select(p.category,'','available')">{{ p.available }}</button></td>
            <td><button @click="select(p.category,'confirmed')">{{ p.done }}</button></td>
            <td><button @click="select(p.category,'confirmed','','','human')">{{ p.humanDone }}</button></td>
            <td><button @click="select(p.category,'confirmed','','','chat')">{{ p.chatDone }}</button></td>
            <td><button @click="select(p.category,'confirmed','','','api')">{{ p.apiDone }}</button></td>
            <td><button @click="select(p.category,'','reserved')">{{ p.reserved }}</button></td>
            <td :class="{ warn: p.available < p.gap }">{{ paused.includes(p.category) ? '暂缓' : !p.started ? '未开始' : p.gap || '已达标' }}</td>
            <td>{{ p.slots.filter(s => s.gap === 0).length }}/{{ p.slots.length }}</td>
          </tr></tbody>
        </table>
      </div>
      <div class="grid-scroll">
        <div class="tools compact">
          <strong>{{ categoryName(entry) }} · 按来源分布</strong>
          <button @click="togglePause(entry)">{{ paused.includes(entry) ? '恢复本期' : '暂缓' }}</button>
          <button :disabled="locked" @click="perform(() => applyFloorPreset(80))">各义项保底 80</button>
          <button :disabled="locked" @click="perform(resetEntrySlotQuotas)">恢复均分</button>
          <button @click="select(entry,'review','','','','synthetic')">合成待审 {{ current.review }}</button>
          <button @click="select(entry,'confirmed','','','human')">人工 {{ current.humanDone }}</button>
          <button @click="select(entry,'confirmed','','','chat')">对话 {{ current.chatDone }}</button>
          <button @click="select(entry,'confirmed','','','api')">API {{ current.apiDone }}</button>
        </div>
        <table>
          <thead><tr><th>义项</th><th>人工</th><th>对话</th><th>API</th><th>其他</th><th>其中合成</th><th>目标</th><th>缺口</th><th>操作</th></tr></thead>
          <tbody><tr v-for="s in current.slots" :key="s.id">
            <td><button @click="select(entry,'confirmed','',s.id)">{{ s.title }}</button></td>
            <td v-for="channel in (['human','chat','api','other'] as const)" :key="channel"><button @click="select(entry,'confirmed','',s.id,channel)">{{ s[channel] }}</button></td>
            <td><button @click="select(entry,'confirmed','',s.id,'','synthetic')">{{ s.synthetic }}</button></td>
            <td>
              <input
                type="number"
                min="0"
                class="slot-goal-input"
                :class="{ custom: s.isCustom }"
                :value="s.goal"
                :title="s.isCustom ? `手动目标（均分参考 ${s.evenGoal}）` : '默认均分，输入数字即可覆盖'"
                @change="perform(() => saveSlotQuota(entry, s.id, ($event.target as HTMLInputElement).value === '' ? null : Number(($event.target as HTMLInputElement).value), 0))"
              />
            </td>
            <td>{{ s.gap }}</td>
            <td><button :disabled="locked" @click="perform(() => compose(s.id))">合成</button></td>
          </tr></tbody>
        </table>
      </div>
    </div>
    <template #footer>
      <small>{{ working ? '统计中…' : message || '点击数字直接查看对应样本；点击「合成」自动切换至合成例句弹窗。' }}</small>
    </template>
  </AppModal>

  <!-- 合成例句弹窗（不再叠在配额弹窗上方） -->
  <AppModal
    :open="activeModal === 'examples'"
    :title="`${categoryName(entry)} · ${targetSlot?.title ?? ''} · 合成例句`"
    width="min(920px, 94vw)"
    :busy="working"
    @close="saveDraft(); activeModal = ''"
  >
    <fieldset :disabled="locked">
      <div class="tools compact">
        <label>数量 <input type="number" min="1" v-model.number="sampleAmount" /></label>
        <label>文体 <input v-model="sampleStyle" /></label>
        <input v-model="extra" placeholder="补充要求" />
        <button @click="perform(copyPrompt)">复制提示词</button>
        <button :disabled="!!draft.trim()" @click="perform(generate)">API 生成</button>
      </div>
      <details><summary>提示词 · 分类准则 v{{ guide.version }}</summary><textarea readonly rows="8" :value="prompt" /></details>
      <div class="tools compact">
        <label>文本来源 <select v-model="methodName"><option value="chat">对话</option><option value="api">API</option><option value="manual">手工录入</option></select></label>
        <input v-if="methodName !== 'manual'" v-model="generator" placeholder="模型名称" />
        <button @click="perform(pasteExamples)">粘贴结果</button>
      </div>
      <textarea rows="9" v-model="draft" @change="saveDraft" placeholder="每行填写前句、本句、后句、依据，以制表符分隔。也可直接输入本句，例如 大豆【から】豆腐を作る。" />
    </fieldset>
    <p v-if="working || message" class="muted-msg">{{ working ? '处理中…' : message }}</p>
    <template #footer>
      <button @click="openModal('quota')">返回配额</button>
      <button @click="reviewExamples">查看该义项合成待审</button>
      <span class="grow" />
      <button class="primary" :disabled="locked || !draft.trim()" @click="perform(importExamples)">分析并加入待审</button>
    </template>
  </AppModal>

  <!-- 批次预览与导入弹窗 -->
  <AppModal :open="activeModal === 'editor'" :title="`批次 #${active?.id ?? ''} 预览与导入`" width="min(920px, 94vw)" @close="activeModal = ''">
    <div class="tools compact">
      <button @click="perform(paste)">粘贴结果</button>
      <input ref="file" hidden type="file" accept=".tsv,.txt" @change="perform(readFile)" />
      <button @click="file?.click()">读取文件</button>
      <button class="primary" :disabled="locked || !answer.trim()" @click="perform(() => finish(active!))">导入当前批次</button>
      <button :disabled="locked || !answer.trim()" @click="perform(() => autoImport('editor'))">按批次号自动导入</button>
      <small v-if="message">{{ message }}</small>
    </div>
    <textarea readonly :value="task" rows="10" aria-label="任务预览" />
    <textarea v-model="answer" rows="12" placeholder="粘贴 TSV，支持分次导入" />
  </AppModal>
</template>

<style scoped>
.grids { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 490px), 1fr)); }
.training { flex: none; font-size: 12px; color: var(--text-primary); border-bottom: 1px solid var(--border-color); }
.tools { display:flex; flex-wrap:wrap; align-items:center; gap:8px; padding:6px 20px; }
button,input,select,textarea,dialog { font:inherit; color:inherit; border:1px solid var(--border-color); background:var(--bg-primary); border-radius:6px; padding:5px 9px; max-width:100%; }
button,select { cursor:pointer; }
button:disabled { opacity:.5; cursor:default; }
button:hover { color:var(--accent-color); background:var(--accent-light); }
button.primary { background:var(--accent-color); color:white; }
button.danger { background:#c62828; color:white; border-color:#c62828; }
.batches-input { width: 54px !important; }
.auto-import-box { margin-top: 12px; padding-top: 10px; border-top: 1px solid var(--border-color); }
.summary-strip { display:flex; flex-wrap:wrap; align-items:center; gap:8px; padding:4px 20px 6px; border-top:1px dashed var(--border-color); background:color-mix(in srgb, var(--bg-primary) 94%, var(--accent-color) 6%); }
.summary-strip .ok { color: var(--green); font-weight: 600; }
.summary-strip .warn { color: #c62828; font-weight: 600; }
.summary-strip .sep { color: var(--text-secondary); }
.summary-strip button.chip { padding: 2px 7px; font-size: 11px; }
.summary-strip .unmet { color: var(--text-secondary); }
dialog { width:min(1160px,94vw); max-height:84vh; padding:16px; margin:auto; overflow:auto; }
dialog::backdrop { background:#15243d45; }
textarea { display:block; width:100%; margin-top:12px; box-sizing:border-box; }
.grid-scroll { max-height:65vh; overflow:auto; }
table { width:100%; border-collapse:collapse; font-variant-numeric:tabular-nums; }
td,th { padding:5px; border-bottom:1px solid var(--border-color); text-align:right; white-space:nowrap; }
th { position:sticky; top:0; background:var(--bg-primary); }
td:first-child, th:first-child { text-align:left; }
td button { border:none; background:transparent; color:var(--accent-color); padding:3px; }
.grids .grid-scroll { min-width: 0; }
fieldset { min-width:0; padding:0; border:0; }
fieldset input { max-width:100%; }
.chosen { background: color-mix(in srgb, var(--green) 12%, transparent); }
.training input[type=number] { width: 84px; }
.training summary { cursor: pointer; }
.training button { white-space: normal; overflow-wrap: anywhere; }
.training small { color: var(--text-secondary); }
.tools.compact { padding: 4px 0; }
.modal-section { margin-bottom: 12px; }
.book-checks { max-height: 220px; overflow: auto; }
.muted-msg { margin: 8px 0 0; color: var(--text-secondary); }
.grow { flex: 1; }
.slot-goal-input { width: 60px; padding: 2px 5px; font-size: 12px; }
.slot-goal-input.custom { border-color: var(--accent-color); color: var(--accent-color); font-weight: 600; }
</style>
