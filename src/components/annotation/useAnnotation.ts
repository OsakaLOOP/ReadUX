import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { compileReaderDocumentAsync, type ReaderChapter } from "../../reader/document";
import type { LibraryBook, LibraryBookSummary } from "../../reader/library";
import { getConstructionEntry } from "../../reader/construction/config";

export const layers = { relation: "句法关系", construction: "固定构式", group: "连续活用", voice: "语态", attachment: "依存挂靠" };
export const states = { pending: "待标注", review: "待审批", confirmed: "已确认", skipped: "已跳过" };
const patterns: Record<string, string> = { adnominal_no: "连体修饰", cross_clause: "跨分句论元", coordination: "并列中顿", quote: "引号内外", passive_potential: "れる・られる" };
export function categoryName(id: string) {
  return patterns[id] || getConstructionEntry(id)?.canonical_form || id;
}
type Span = [number, number];
type Status = keyof typeof states;
type Layer = keyof typeof layers;
interface Row {
  id: number; offset: number; unit: number; surface: string; category: string; layer: Layer;
  excerpt: string; status: Status;
}
interface Detail {
  id: number; sentence_start: number; status: Status; selected_option_id: string | null;
  suggestion: string | null; reason: string | null; note: string;
  sentence: { sentence_text: string; prev_sentence?: string; next_sentence?: string };
  point: {
    target_char_range: Span; head_char_range: Span | null; initial_tier: string;
    options: { option_id: string; label: string; gloss: string; is_fallback: boolean }[];
    candidate_heads: { option_id: string; head_char_range: Span }[];
  };
}
export function useAnnotation(books: LibraryBookSummary[], initial: string) {
  const previous = initial || localStorage.getItem("readux.annotation.book");
  const book = ref(books.find(b => b.id === previous)?.id || books[0]?.id || "");
  const rows = shallowRef<Row[]>([]);
  const chapters = shallowRef<ReaderChapter[]>([]);
  const total = ref(0);
  const done = ref(new Set<number>());
  const busy = ref("");
  const error = ref("");
  const message = ref("");
  const stopping = ref(false);
  const status = ref<Status | "">("");
  const layer = ref<Layer | "">("");
  const category = ref("");
  const chapter = ref("");
  const query = ref("");
  const currentId = ref(0);
  const detail = shallowRef<Detail>();
  const choice = ref("");
  const note = ref("");
  const key = ref("");
  const limit = ref(10);
  const batch = ref(false);
  const dialog = ref<HTMLDialogElement>();
  let disposed = false;
  let requestId = 0;
  function call<T>(action: string, payload: Record<string, unknown> = {}) {
    return invoke<T>("annotation_request", { book: book.value, request: { action, ...payload } });
  }
  const byLayer = computed(() => rows.value.filter(r => !layer.value || r.layer === layer.value));
  const categories = computed(() => [...new Set(byLayer.value.map(r => r.category))].sort((a,b) => categoryName(a).localeCompare(categoryName(b),"ja")));
  const scope = computed(() => {
    const index = chapters.value.findIndex(c => c.id === chapter.value);
    const from = chapters.value[index]?.charOffset ?? 0;
    const end = index < 0 ? Infinity : chapters.value[index + 1]?.charOffset ?? Infinity;
    const text = query.value.trim();
    return byLayer.value.filter(r => (!category.value || r.category === category.value)
      && r.offset >= from && r.offset < end && (!text || r.excerpt.includes(text) || categoryName(r.category).includes(text)));
  });
  const counts = computed(() => {
    const values = { pending: 0, review: 0, confirmed: 0, skipped: 0 };
    for (const row of scope.value) values[row.status]++;
    return values;
  });
  const confirmed = computed(() => rows.value.filter(r => r.status === "confirmed").length);
  const filtered = computed(() => scope.value.filter(r => !status.value || r.status === status.value));
  const pending = computed(() => filtered.value.filter(r => r.status === "pending"));
  const position = computed(() => filtered.value.findIndex(r => r.id === currentId.value));
  const current = computed(() => filtered.value[position.value]);
  const currentChapter = computed(() => {
    const offset = current.value?.offset ?? 0;
    const list = chapters.value.filter(c => c.charOffset <= offset);
    return list[list.length - 1]?.title;
  });
  const pageSize = 40;
  const page = computed(() => Math.max(0, Math.floor(position.value / pageSize)));
  const visible = computed(() => filtered.value.slice(page.value * pageSize, (page.value + 1) * pageSize));
  function go(index: number) {
    const row = filtered.value[index];
    if (row) currentId.value = row.id;
  }
  function show(d: Detail) {
    detail.value = d;
    choice.value = d.selected_option_id || d.suggestion || "";
    note.value = d.note;
  }
  watch(layer, () => { category.value = ""; });
  watch(filtered, list => {
    if (!list.some(r => r.id === currentId.value)) currentId.value = list[0]?.id || 0;
  });
  watch(currentId, async id => {
    const token = ++requestId;
    detail.value = undefined;
    if (!id) return;
    try {
      const d = await call<Detail>("detail", { id });
      if (token === requestId) show(d);
    } catch (e) { if (token === requestId) error.value = String(e); }
  });
  async function run(label: string, work: () => Promise<void>) {
    if (busy.value) return;
    busy.value = label;
    error.value = message.value = "";
    stopping.value = false;
    try { await work(); }
    catch (e) { error.value = String(e); }
    finally { busy.value = ""; stopping.value = false; }
  }
  function openBook() {
    if (!book.value) return;
    void run("正在读取", async () => {
      localStorage.setItem("readux.annotation.book", book.value);
      rows.value = [];
      chapters.value = [];
      done.value.clear();
      total.value = currentId.value = 0;
      category.value = chapter.value = query.value = status.value = layer.value = "";
      const data = await call<LibraryBook>("read");
      const doc = await compileReaderDocumentAsync(data.markdown, { richAst: data.richAst, bookId: book.value });
      if (disposed) return;
      chapters.value = doc.chapters;
      const result = await call<{ total: number; rows: Row[]; done: number[] }>("open", { text: doc.analysisText });
      total.value = result.total;
      rows.value = result.rows;
      done.value = new Set(result.done);
      if (!result.total) message.value = "书中没有可分析的正文";
    });
  }
  function extract() {
    void run("正在提取", async () => {
      let syntax = true;
      for (let index = 0; index < total.value && !stopping.value && !disposed; index++) {
        if (done.value.has(index)) continue;
        const part = await call<{ rows: Row[]; syntax: boolean }>("extract", { index });
        if (disposed) return;
        syntax &&= part.syntax;
        rows.value = rows.value.concat(part.rows);
        done.value.add(index);
      }
      message.value = stopping.value ? "已暂停" : syntax ? "提取完成" : "部分段落缺少句法分析，挂靠样本可能不完整";
    });
  }
  function replace(d: Detail) {
    rows.value = rows.value.map(r => r.id === d.id ? { ...r, status: d.status } : r);
    if (d.id === currentId.value) show(d);
  }
  function save(state: Status) {
    const d = detail.value;
    if (!d || (state === "confirmed" && !choice.value)) return;
    void run("正在保存", async () => {
      const pos = position.value;
      const result = await call<Detail>("review", { id: d.id, status: state, choice: choice.value || null, note: note.value.trim() });
      replace(result);
      if (state !== "pending") {
        const index = status.value && status.value !== state ? Math.min(pos, filtered.value.length - 1) : pos + 1;
        go(index);
      }
      message.value = states[state];
    });
  }
  function ask(many: boolean) {
    batch.value = many;
    dialog.value?.showModal();
  }
  const tasks = computed(() => batch.value
    ? pending.value.slice(0, Math.max(1, Math.min(100, Math.floor(limit.value || 1))))
    : current.value ? [current.value] : []);
  function suggest() {
    dialog.value?.close();
    const targets = tasks.value;
    void run("模型标注", async () => {
      let n = 0;
      for (const target of targets) {
        if (disposed || stopping.value) break;
        message.value = `DeepSeek Flash · ${n + 1} / ${targets.length}`;
        const result = await call<Detail>("suggest", { id: target.id, key: key.value });
        replace(result);
        n++;
      }
      message.value = `已生成 ${n} 条建议`;
      if (n && batch.value) {
        status.value = "review";
        currentId.value = targets[0].id;
      }
    });
  }
  function download() {
    void run("正在导出", async () => {
      const n = await call<number | null>("export");
      if (n != null) message.value = `已导出 ${n} 条确认样本`;
    });
  }
  const segments = computed(() => {
    const d = detail.value;
    if (!d) return [];
    const text = Array.from(d.sentence.sentence_text);
    const start = d.sentence_start;
    const target = d.point.target_char_range;
    const head = d.point.candidate_heads.find(h => h.option_id === choice.value)?.head_char_range || d.point.head_char_range;
    const cuts = [...new Set([0, text.length, ...[...target, ...head || []].map(i => Math.min(text.length, Math.max(0, i - start)))])].sort((a,b) => a-b);
    return cuts.slice(0,-1).map((i,j) => ({
      text: text.slice(i, cuts[j+1]).join(""),
      kind: i + start >= target[0] && i + start < target[1] ? "target" : head && i + start >= head[0] && i + start < head[1] ? "head" : "",
    }));
  });
  function onKey(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.metaKey || e.altKey || busy.value || dialog.value?.open
      || (e.target as HTMLElement)?.closest("input,textarea,select")) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      go(position.value + (e.key === "ArrowDown" ? 1 : -1));
    } else if (/^[1-9]$/.test(e.key)) {
      const item = detail.value?.point.options[Number(e.key) - 1];
      if (item) choice.value = item.option_id;
    } else if (e.key === "Enter" && !e.repeat && !(e.target as HTMLElement)?.closest("button")) {
      e.preventDefault();
      save("confirmed");
    }
  }
  onMounted(() => { window.addEventListener("keydown", onKey); openBook(); });
  onBeforeUnmount(() => {
    disposed = true;
    window.removeEventListener("keydown", onKey);
    if (book.value) void call("close");
  });
  return { book, chapters, total, done, rows, busy, stopping, message, error, status, layer, category, chapter, query, key,
    dialog, batch, limit, tasks, pending, current, currentId, currentChapter, detail, position, page, pageSize, visible, scope, filtered,
    counts, categories, confirmed, note, choice, segments, openBook, extract, save, ask, suggest, download, go };
}
