<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { LibraryBookSummary } from "../../reader/library";
import { getConstructionEntry } from "../../reader/construction/config";
import { categoryName } from "./useAnnotation";
import type { AnnotationRow, OverviewBook, AnnotationDetail, Status } from "./model";

interface Count { category: string; sense: string; kind: string; status: string; channel: string; n: number }
interface Batch { id: number; category: string; model: string; remaining: number; revision: number }
interface Item { id: number; number: number; choices: Record<string, string[]>; prev: string; text: string; next: string; head: string }
interface Stats { counts: Count[]; batches: Batch[] }
const props = defineProps<{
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

const weights: Record<string, number> = { passive_potential: 700 };
function group(prefix: string, values: Record<string, number>) {
  for (const [name, weight] of Object.entries(values)) weights[prefix + "." + name] = weight;
}
group("relation.case", { ni: 1100, de: 800, kara: 600, ha: 800, to: 650, mo: 550, ga: 500, yori: 250 });
group("relation.stack", { de_mo: 350, ni_ha: 350, ni_mo: 350, to_ha: 300, toka: 250 });
group("relation.mod", { no_attributive: 550, te_clause: 550, kedo_ga_clause: 350, to_tara_clause: 350,
  continuative_mod: 350, adnominal_clause: 250, nagara_clause: 250, noni_clause: 250, shi_clause: 250, tte_quote: 250 });
group("mgroup", { explanatory_nda: 450, te_ita: 400, te_shimatta: 300, copula_past: 250 });
group("construction", { tame: 350, toiu_adnominal: 350, you_to_suru: 250, tsumori_da: 250 });

const voice = Object.entries({ passive: "被动", potential: "可能", honorific: "尊敬", spontaneous: "自发" })
  .map(([id, title]) => ({ id, title }));
const total = ref(Number(localStorage.getItem("readux.training.total")) || 4000);
const stats = ref<Stats>({ counts: [], batches: [] });
const genres = ref<string[]>([]);
const periods = ref<string[]>([]);
const selectedBooks = ref<string[]>([]);
const genreOf = (b: OverviewBook) => b.genre.replace(/\d{4}-\d{4}$/, "");
const periodOf = (b: OverviewBook) => b.period ?? b.genre.match(/\d{4}-\d{4}$/)?.[0] ?? "";
const pool = computed(() => props.registry.filter(b =>
  (!genres.value.length || genres.value.includes(genreOf(b))) &&
  (!periods.value.length || periods.value.includes(periodOf(b))) &&
  (!selectedBooks.value.length || selectedBooks.value.includes(b.book))).map(b => b.book));
const split = ref("train");
const entry = ref("relation.case.de");
const sense = ref("");
const source = ref("");
const modelFilter = ref("");
const confidence = ref("");
const kind = ref("");
const quota = ref<HTMLDialogElement>();
const editor = ref<HTMLDialogElement>();
const more = ref<HTMLDialogElement>();
const history = ref<HTMLDialogElement>();
const method = ref("chat");
const filters = computed(() => ({
  books: pool.value.length ? pool.value : [""], split: split.value, focus: focus.value, rule: rule.value,
  sense: sense.value, source: source.value, modelFilter: modelFilter.value, confidence: confidence.value, kind: kind.value,
}));
function browse(id = props.category, state = props.status, index = 0) {
  emit("browse", filters.value, id, state, index);
}
function reset() {
  sense.value = source.value = modelFilter.value = confidence.value = kind.value = rule.value = focus.value = "";
  genres.value = []; periods.value = []; selectedBooks.value = [];
  emit("restore","","");
}
function select(id: string, state: Status | "" = "", group = "", option = "", channel = "") {
  quota.value?.close();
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
  emit("restore",saved.query,saved.layer);
  browse(saved.id, saved.status, saved.page);
}
watch(() => props.mode, mode => { if (mode !== "chat") active.value = undefined; });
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
defineExpose({ clearFilters, groupView });
const focus = ref("");
const rule = ref("");
const amount = ref(Number(localStorage.getItem("readux.training.amount")) || 100);
const model = ref(localStorage.getItem("readux.training.model") || "");
const message = ref("");
const working = ref(false);
const locked = computed(() => working.value || props.busy);
const active = ref<Batch>();
const task = ref("");
const answer = ref("");
const draftKey = (id: number) => "readux.training.draft." + id;
watch(answer, value => {
  if (active.value) localStorage.setItem(draftKey(active.value.id), value);
}, { flush: "sync" });
const file = ref<HTMLInputElement>();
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
    const slots = senses.map(({ id, title }, i) => {
      const goal = Math.floor(target / senses.length) + Number(i < target % senses.length);
      const human = count("human", id), chat = count("chat", id), api = count("api", id), other = count("other", id);
      const done = human + chat + api + other;
      return { id, title, goal, human, chat, api, other, done, gap: Math.max(0, goal - done) };
    });
    const done = counts.reduce((n,c) => n + (c.status === "confirmed" ? c.n : 0), 0);
    const reserved = count("reserved"), review = count("review"), available = count("available");
    const gap = Math.max(0, target - done, slots.reduce((n,s) => n + s.gap, 0));
    return { category, target, slots, done, reserved, review, available, gap,
      chatReview: counts.filter(c => c.channel === "chat" && c.status === "review").reduce((n,c)=>n+c.n,0),
      apiReview: counts.filter(c => c.channel === "api" && c.status === "review").reduce((n,c)=>n+c.n,0) };
  });
});
const current = computed(() => plans.value.find(p => p.category === entry.value)!);
const selected = computed(() => plans.value.find(p => p.category === props.category));
function showStats(dialog: HTMLDialogElement | undefined) {
  dialog?.showModal();
  void perform(refresh);
}
let serial = 0;
async function refresh() {
  const seq = ++serial;
  if (history.value?.open) {
    const batches = await props.call<Batch[]>("training_draw", { draw: { mode: "batches" } });
    if (seq === serial) stats.value.batches = batches;
    return;
  }
  const data = await props.call<Stats>("training_stats", { books: pool.value.length ? pool.value : [""] });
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
async function batchCall<T>(b: Batch, operation: string, text = "") {
  return props.call<T>("chat_batch", { id: b.id, category: b.category, operation, text });
}
let opened: Opened | undefined;
async function open(b: Batch, data?: Opened) {
  const { items, prompt, rows, details } = data ?? await batchCall<Opened>(b, "open");
  opened = { items, prompt, rows };
  remember();
  history.value?.close();
  const numbers = new Map(items.map(i => [i.id, i.number]));
  rows.forEach(r => { r.number = numbers.get(r.id); });
  emit("queue", b.category, "chat", rows, details);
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
  task.value = lines.join("\n");
  active.value = b;
  answer.value = localStorage.getItem(draftKey(b.id)) ?? "";
}
function draw(mode: string) {
  return perform(async () => {
    const n = Number(amount.value);
    if (!Number.isInteger(n) || n < 1) throw Error("请填写正整数");
    if (!props.category) throw Error("请选择条目");
    const draw = { ...filters.value, mode, amount: n, category: props.category, layer: props.layer,
      keyword: props.query.trim(), model: model.value, includeRows: true };
    const result = await props.call<(Opened & Batch) | AnnotationRow[]>("training_draw", { draw });
    const size = Array.isArray(result) ? result.length : result.remaining;
    if (Array.isArray(result)) {
      if (size) { remember(); emit("queue", draw.category, mode, result); }
    } else {
      localStorage.setItem("readux.training.model", model.value);
      await open(result, result);
    }
    message.value = size < n ? "符合条件 " + size + " 条，申请 " + n + " 条" : "";
  });
}
async function finish(b: Batch, release = false) {
  const { remaining, numbers, imported, invalid, skipped } = await batchCall<{
    remaining: number; numbers: number[]; imported: number; invalid: string[]; skipped: number;
  }>(b, release ? "release" : "import", answer.value);
  if (invalid.length) localStorage.setItem(draftKey(b.id), invalid.join("\n"));
  else localStorage.removeItem(draftKey(b.id));
  active.value = undefined;
  answer.value = "";
  if (remaining && opened) {
    const keep = new Set(numbers);
    await open({ ...b, remaining }, {
      prompt: opened.prompt, items: opened.items.filter(i => keep.has(i.number)),
      rows: opened.rows.filter(r => keep.has(r.number!)),
    });
  } else opened = undefined;
  editor.value?.close();
  if (!remaining && props.mode === "chat") back();
  if (history.value?.open) stats.value.batches = stats.value.batches.filter(item => item.id !== b.id);
  message.value = release ? "已释放未回填的样本" :
    `已导入 ${imported} 条，跳过 ${skipped} 条，剩余 ${remaining} 条` +
    (invalid.length ? `。请核对 ${invalid.length} 行的编号、义项或置信度` : "");
}
async function copy() {
  await navigator.clipboard.writeText(task.value);
  message.value = "任务已复制";
}
async function paste() { answer.value = await navigator.clipboard.readText(); }
async function readFile() {
  const input = file.value!;
  if (input.files?.length) answer.value = await input.files[0].text();
  input.value = "";
}
</script>

<template>
  <section class="training">
    <div class="tools">
      <button v-if="mode && mode !== 'browse'" @click="back">返回筛选结果</button>
      <button v-if="!mode" @click="browse(category,'')">浏览训练集</button>
      <template v-if="mode === 'browse'">
        <select v-model="split" aria-label="数据集" @change="reset(); browse('', '')">
          <option value="all">全部数据集</option><option value="train">训练集</option>
          <option value="calibration">校准集</option><option value="blind_test">盲测集</option>
        </select>
        <button @click="more?.showModal()">更多筛选 · {{ pool.length }} 本</button>
        <button v-if="kind || sense || source" @click="kind = sense = source = ''; browse()">
          {{ kind === 'available' ? '可领取' : kind === 'reserved' ? '已领取' : '' }} {{ sense }} {{ source }} ×
        </button>
        <template v-if="split === 'train'">
          <label>每批 <input type="number" min="1" v-model.number="amount" /></label>
          <select v-model="method" aria-label="领取方式">
            <option value="chat">对话标注</option><option value="pilot">人工标注</option>
            <option value="synthesis">API 生成</option><option value="uncertain">低置信复核</option>
            <option value="audit">随机抽检</option><option value="doubt">疑难复核</option><option value="exclude">规则排查</option>
          </select>
          <input v-if="method === 'chat'" v-model.trim="model" placeholder="对话模型名" />
          <button class="primary" :disabled="locked || !category || (method === 'chat' && !model)" @click="draw(method)">领取</button>
          <small v-if="!category">选择条目后领取</small>
          <small v-else-if="selected && stats.counts.length && amount > selected.gap">超过确认缺口 {{ selected.gap }}，按填写数量领取</small>
        </template>
      </template>
      <button @click="showStats(quota)">条目配额</button>
      <button v-if="!active" @click="showStats(history)">继续批次</button>
      <template v-if="active">
        <strong>#{{ active.id }} · {{ active.model }} · 剩余 {{ active.remaining }}</strong>
        <button :disabled="locked" @click="perform(copy)">复制任务</button>
        <button :disabled="locked" @click="perform(async () => { await call('save_chat', { id: active?.id, text: task }) })">导出 Markdown</button>
        <button class="primary" @click="editor?.showModal()">预览与导入</button>
        <button :disabled="locked" @click="perform(() => finish(active!, true))">释放余量</button>
      </template>
      <span role="status">{{ working ? '处理中…' : message }}</span>
    </div>
    <dialog ref="more">
      <div class="tools"><strong>筛选样本</strong>
        <select v-model="source"><option value="">全部来源</option><option value="human">人工</option><option value="chat">对话</option><option value="api">API</option></select>
        <select v-model="kind"><option value="">全部领取状态</option><option value="available">可领取</option><option value="reserved">已领取</option></select>
        <select v-model="focus"><option value="">全部规则主选</option><option v-for="s in selected?.slots" :key="s.id" :value="s.id">{{ s.title }}</option></select>
        <select v-model="sense"><option value="">全部已选义项</option><option v-for="s in selected?.slots" :key="s.id" :value="s.id">{{ s.title }}</option></select>
        <input v-model.trim="rule" placeholder="规则 ID" /><input v-model.trim="modelFilter" placeholder="模型" />
        <input v-model="confidence" placeholder="置信度上限" />
      </div>
      <strong>筛选书目（{{ pool.length }} 本）</strong>
        <div class="tools">
          <label v-for="g in new Set(registry.map(genreOf))" :key="g"><input type="checkbox" v-model="genres" :value="g" />{{ g }}</label>
        </div>
        <div class="tools">
          <label v-for="p in new Set(registry.map(periodOf).filter(Boolean))" :key="p"><input type="checkbox" v-model="periods" :value="p" />{{ p }}</label>
        </div>
        <div class="tools">
          <label v-for="b in registry" :key="b.book"><input type="checkbox" v-model="selectedBooks" :value="b.book" />{{ books.find(v => v.id === b.book)?.title ?? b.book }}</label>
        </div>
        <button @click="genres = []; periods = []; selectedBooks = []">全部书目</button>
      <div class="tools"><button @click="reset()">重置</button><button class="primary" @click="more?.close(); browse()">应用</button></div>
    </dialog>
    <dialog ref="history">
      <div class="tools"><strong>未完成批次</strong><button @click="history?.close()">关闭</button></div>
      <div v-for="b in stats.batches" :key="b.id" class="tools">
        <button :disabled="locked" @click="perform(() => open(b))">继续 #{{ b.id }} · {{ categoryName(b.category) }} · {{ b.model }} · 余 {{ b.remaining }}</button>
        <button :disabled="locked" @click="perform(() => finish(b,true))">释放余量</button>
      </div>
      {{ working ? '读取中…' : message || (!stats.batches.length ? '暂无未完成批次' : '') }}
    </dialog>
    <dialog ref="quota">
    <div class="tools">
      <strong>训练集配额</strong><label>总目标 <input type="number" min="1" v-model.number="total" /></label>
      <button @click="total = 4000">先导 4,000</button><button @click="total = 13000">正式 13,000</button>
      <button @click="quota?.close()">关闭</button>
      <small>{{ working ? '统计中…' : message || '总量和各义项均按已确认数判断达标。点击数字查看样本。' }}</small>
    </div>
    <div class="grids">
      <div class="grid-scroll">
        <table>
          <thead><tr><th>条目</th><th>目标</th><th>可用</th><th>已确认</th><th>已领</th><th>待审</th><th>确认缺口</th><th>义项达标</th></tr></thead>
          <tbody><tr v-for="p in plans" :key="p.category" :class="{ chosen: entry === p.category }">
            <td><button @click="select(p.category)">{{ categoryName(p.category) }}</button><button @click="entry = p.category">义项</button></td>
            <td>{{ p.target }}</td><td><button @click="select(p.category,'','available')">{{ p.available }}</button></td>
            <td><button @click="select(p.category,'confirmed')">{{ p.done }}</button></td>
            <td><button @click="select(p.category,'','reserved')">{{ p.reserved }}</button></td>
            <td><button @click="select(p.category,'review')">{{ p.review }}</button></td>
            <td :class="{ warn: p.available < p.gap }">{{ p.gap || '已达标' }}</td>
            <td>{{ p.slots.filter(s => s.gap === 0).length }}/{{ p.slots.length }}</td>
          </tr></tbody>
        </table>
      </div>
      <div class="grid-scroll">
        <div class="tools"><strong>{{ categoryName(entry) }} · 已确认</strong>
          <button @click="select(entry,'review','','','chat')">对话待审 {{ current.chatReview }}</button>
          <button @click="select(entry,'review','','','api')">API 待审 {{ current.apiReview }}</button></div>
        <table>
          <thead><tr><th>{{ categoryName(entry) }} · 义项</th><th>人工</th><th>对话</th><th>API</th><th>其他</th><th>目标</th><th>缺口</th></tr></thead>
          <tbody><tr v-for="s in current.slots" :key="s.id">
            <td><button @click="select(entry,'confirmed','',s.id)">{{ s.title }}</button></td>
            <td v-for="channel in (['human','chat','api','other'] as const)" :key="channel"><button @click="select(entry,'confirmed','',s.id,channel)">{{ s[channel] }}</button></td>
            <td>{{ s.goal }}</td><td>{{ s.gap }}</td>
          </tr></tbody>
        </table>
      </div>
    </div>
    </dialog>
    <dialog ref="editor">
      <div class="tools">
        <strong>批次 #{{ active?.id }}</strong><button @click="editor?.close()">关闭</button>
        <button @click="perform(paste)">粘贴结果</button>
        <input ref="file" hidden type="file" accept=".tsv,.txt" @change="perform(readFile)" />
        <button @click="file?.click()">读取文件</button>
        <button class="primary" :disabled="locked || !answer.trim()" @click="perform(() => finish(active!))">导入结果</button>
        {{ message }}
      </div>
      <textarea readonly :value="task" rows="10" aria-label="任务预览" />
      <textarea v-model="answer" rows="12" placeholder="粘贴 TSV，支持分次导入" />
    </dialog>
  </section>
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
.chosen { background: color-mix(in srgb, var(--green) 12%, transparent); }
.training input[type=number] { width: 84px; }
.training summary { cursor: pointer; }
.training button { white-space: normal; overflow-wrap: anywhere; }
.training small { color: var(--text-secondary); }
</style>
