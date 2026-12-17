<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { LibraryBookSummary } from "../../reader/library";
import { getConstructionEntry } from "../../reader/construction/config";
import { categoryName } from "./useAnnotation";
import type { AnnotationRow, OverviewBook } from "./model";

interface Count { category: string; sense: string; kind: string; n: number }
interface Batch { id: number; category: string; model: string; remaining: number; revision: number }
interface Item { number: number; choices: Record<string, string[]>; prev: string; text: string; next: string; head: string }
interface Stats { counts: Count[]; batches: Batch[] }
const props = defineProps<{
  call: <T>(action: string, payload?: Record<string, unknown>) => Promise<T>;
  books: LibraryBookSummary[]; registry: OverviewBook[]; busy: boolean;
}>();
const emit = defineEmits<{ changed: []; queue: [entry: string, mode: string, list: AnnotationRow[]] }>();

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
const entry = ref("relation.case.ni");
const focus = ref("");
const keyword = ref("");
const rule = ref("");
const amount = ref(25);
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
    const done = slots.reduce((n, s) => n + s.done, 0);
    const reserved = count("reserved"), review = count("review"), available = count("available");
    const gap = Math.max(0, target - done - reserved - review);
    return { category, target, slots, done, reserved, review, available, gap, ready: Math.min(gap, available) };
  });
});
const current = computed(() => plans.value.find(p => p.category === entry.value)!);
const directed = computed(() => !!(focus.value || keyword.value || rule.value));
let serial = 0;
async function refresh() {
  const seq = ++serial;
  const data = await props.call<Stats>("training_stats", { books: pool.value.length ? pool.value : [""] });
  if (seq === serial) stats.value = data;
}
async function perform(fn: () => Promise<void>) {
  working.value = true;
  message.value = "";
  try { await fn(); } catch (e) { message.value = String(e); }
  finally { working.value = false; }
}
watch(pool, () => void refresh().catch(e => message.value = String(e)), { immediate: true });
watch(total, n => localStorage.setItem("readux.training.total", String(n)));
watch(entry, () => {
  focus.value = keyword.value = rule.value = "";
  amount.value = current.value.slots.length > 4 ? 25 : current.value.slots.length === 2 ? 50 : 35;
});
async function batchCall<T>(b: Batch, operation: string, text = "") {
  return props.call<T>("chat_batch", { id: b.id, category: b.category, operation, text });
}
async function open(b: Batch) {
  const { items, prompt } = await batchCall<{ items: Item[]; prompt: string }>(b, "open");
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
    const review = ["uncertain", "audit", "doubt", "exclude"].includes(mode);
    const n = Math.floor(review || directed.value ? amount.value : Math.min(amount.value, current.value.ready));
    if (!n || !pool.value.length) throw Error("请选择有余量的书目和条目");
    const draw = { mode, amount: n, books: pool.value, category: entry.value, focus: focus.value,
      keyword: keyword.value, rule: rule.value, model: model.value };
    const result = await props.call<number | AnnotationRow[]>("training_draw", { draw });
    await refresh();
    emit("changed");
    if (typeof result === "number") {
      localStorage.setItem("readux.training.model", model.value);
      await open(stats.value.batches.find(b => b.id === result)!);
    } else if (result.length) emit("queue", entry.value, mode, result);
    else message.value = "没有符合筛选条件的样本";
  });
}
async function finish(b: Batch, release = false) {
  const { remaining, imported, invalid, skipped } = await batchCall<{
    remaining: number; imported: number; invalid: string[]; skipped: number;
  }>(b, release ? "release" : "import", answer.value);
  if (invalid.length) localStorage.setItem(draftKey(b.id), invalid.join("\n"));
  else localStorage.removeItem(draftKey(b.id));
  active.value = undefined;
  answer.value = "";
  if (remaining) await open({ ...b, remaining });
  await refresh();
  emit("changed");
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
      <button @click="total = 4000">先导 4,000</button>
      <button @click="total = 13000">正式 13,000</button>
      <label>总目标 <input type="number" min="1" v-model.number="total" /></label>
      <details>
        <summary>筛选书目（{{ pool.length }} 本）</summary>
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
      </details>
      <button :disabled="locked" @click="perform(refresh)">刷新</button>
      <span>已确认 {{ plans.reduce((n,p) => n + p.done, 0) }} · 可领取 {{ plans.reduce((n,p) => n + p.ready, 0) }}</span>
    </div>
    <div class="grids">
      <div class="grid-scroll">
        <table>
          <thead><tr><th>条目</th><th>目标</th><th>可用</th><th>已确认</th><th>已领</th><th>待审</th><th>待补</th><th>覆盖</th></tr></thead>
          <tbody><tr v-for="p in plans" :key="p.category" :class="{ chosen: entry === p.category }">
            <td><button :title="p.category" @click="entry = p.category">{{ categoryName(p.category) }}</button></td>
            <td>{{ p.target }}</td><td>{{ p.available }}</td><td>{{ p.done }}</td><td>{{ p.reserved }}</td><td>{{ p.review }}</td>
            <td :class="{ warn: p.available < p.gap }">{{ p.gap }}</td>
            <td>{{ p.slots.filter(s => s.done).length }}/{{ p.slots.length }}</td>
          </tr></tbody>
        </table>
      </div>
      <div class="grid-scroll">
        <table>
          <thead><tr><th>{{ categoryName(entry) }} · 义项</th><th>人工</th><th>对话</th><th>API</th><th>其他</th><th>参考量</th><th>缺口</th></tr></thead>
          <tbody><tr v-for="s in current.slots" :key="s.id">
            <td :title="s.id">{{ s.title }}</td><td>{{ s.human }}</td><td>{{ s.chat }}</td><td>{{ s.api }}</td><td>{{ s.other }}</td><td>{{ s.goal }}</td><td>{{ s.gap }}</td>
          </tr></tbody>
        </table>
      </div>
    </div>
    <div class="tools">
      <strong>{{ categoryName(entry) }}</strong>
      <label>每批 <input type="number" min="1" v-model.number="amount" /></label>
      <select v-model="focus" aria-label="规则主选"><option value="">全部规则主选</option>
        <option v-for="s in current.slots" :key="s.id" :value="s.id">{{ s.title }}</option>
      </select>
      <input v-model.trim="keyword" placeholder="上下文关键词" />
      <input v-model.trim="rule" placeholder="规则 ID" />
      <input v-model.trim="model" placeholder="对话模型名" />
      <button :disabled="locked || !model || !!active" @click="draw('chat')">领取对话任务</button>
      <button :disabled="locked" @click="draw('pilot')">人工标注</button>
      <button :disabled="locked" @click="draw('synthesis')">API 生成</button>
      <small>{{ directed ? '定向补样按批量领取，允许超过条目配额' : '按体裁和书目轮流抽样，待补量已扣除待审和已领取数' }}</small>
    </div>
    <div class="tools">
      <button :disabled="locked" @click="draw('uncertain')">低置信复核</button>
      <button :disabled="locked" @click="draw('audit')">随机抽检</button>
      <button :disabled="locked" @click="draw('doubt')">疑难复核</button>
      <button :disabled="locked" @click="draw('exclude')">规则排查</button>
      <small>义项参考量按条目配额均分。各渠道仅统计已确认项。</small>
    </div>
    <div v-if="!active && stats.batches.length" class="tools">
      <span v-for="b in stats.batches" :key="b.id">
        <button :disabled="locked" @click="perform(() => open(b))">继续 #{{ b.id }} · {{ categoryName(b.category) }} · {{ b.model }} · 余 {{ b.remaining }}</button>
        <button :disabled="locked" @click="perform(() => finish(b, true))">释放余量</button>
      </span>
    </div>
    <template v-if="active">
      <div class="tools">
        <strong>#{{ active.id }} · {{ categoryName(active.category) }} · {{ active.model }} · 剩余 {{ active.remaining }}</strong>
        <button :disabled="locked" @click="perform(copy)">复制标注任务</button>
        <button :disabled="locked" @click="perform(async () => { await call('save_chat', { id: active?.id, text: task }) })">导出 Markdown</button>
        <button :disabled="locked" @click="perform(paste)">粘贴结果</button>
        <input ref="file" hidden type="file" accept=".tsv,.txt" @change="perform(readFile)" />
        <button :disabled="locked" @click="file?.click()">读取文件</button>
        <button :disabled="locked || !answer.trim()" @click="perform(() => finish(active!))">导入结果</button>
        <button :disabled="locked" @click="active = undefined">稍后继续</button>
      </div>
      <textarea readonly :value="task" rows="4" aria-label="对话标注任务" />
      <textarea v-model="answer" :readonly="working" rows="5" placeholder="粘贴 TSV，填写编号和义项 ID，置信度和依据可留空。支持分次导入。" />
    </template>
    <div v-if="message" class="tools" role="status">{{ message }}</div>
  </section>
</template>

<style scoped>
.grids { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 490px), 1fr)); }
.grids .grid-scroll { min-width: 0; }
.chosen { background: color-mix(in srgb, var(--green) 12%, transparent); }
.training input[type=number] { width: 84px; }
.training summary { cursor: pointer; }
.training button { white-space: normal; overflow-wrap: anywhere; }
.training small { color: var(--text-secondary); }
</style>
