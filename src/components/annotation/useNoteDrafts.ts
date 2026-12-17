import { ref, type Ref, type ShallowRef } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { AnnotationDetail } from "./model";

export interface UseNoteDraftsDeps {
  detail: ShallowRef<AnnotationDetail | undefined>;
  note: Ref<string>;
  error: Ref<string>;
  getDetailById: (id: number) => AnnotationDetail | undefined;
}

function readStorage(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // 忽略本地存储写入异常
  }
}

function removeStorage(key: string) {
  try {
    localStorage.removeItem(key);
  } catch {
    // 忽略本地存储删除异常
  }
}

export function useNoteDrafts(deps: UseNoteDraftsDeps) {
  const noteDrafts = ref(new Map<number, string>()).value;
  const noteTimers = new Map<number, ReturnType<typeof setTimeout>>();
  const pendingTargets = new Map<number, AnnotationDetail>();
  const writingNotes = new Set<number>();

  const noteKey = (d: Pick<AnnotationDetail, "book_id" | "id">) => `readux.note.${d.book_id}.${d.id}`;

  function noteFor(d?: AnnotationDetail): string {
    if (!d) return "";
    return noteDrafts.get(d.id) ?? readStorage(noteKey(d)) ?? d.note;
  }

  function rememberDraft(id: number, text: string) {
    noteDrafts.set(id, text);
  }

  function cancelPendingNote(id: number) {
    const timer = noteTimers.get(id);
    if (timer !== undefined) {
      clearTimeout(timer);
      noteTimers.delete(id);
    }
    pendingTargets.delete(id);
  }

  function clearSavedNoteDraft(d: Pick<AnnotationDetail, "book_id" | "id" | "note">) {
    cancelPendingNote(d.id);
    if (noteDrafts.get(d.id) === d.note) {
      noteDrafts.delete(d.id);
    }
    if (readStorage(noteKey(d)) === d.note) {
      removeStorage(noteKey(d));
    }
  }

  async function flushNote(d: AnnotationDetail) {
    const id = d.id;
    cancelPendingNote(id);
    const text = noteDrafts.get(id);
    if (text === undefined || writingNotes.has(id)) return;
    writingNotes.add(id);
    try {
      const saved = await invoke<boolean>("annotation_request", {
        book: d.book_id,
        request: { action: "save_note", id, note: text },
      });
      if (saved && noteDrafts.get(id) === text) {
        const cached = deps.getDetailById(id);
        if (cached) cached.note = text;
        if (deps.detail.value?.id === id) deps.detail.value.note = text;
        noteDrafts.delete(id);
        if (readStorage(noteKey(d)) === text) removeStorage(noteKey(d));
      }
    } catch (e) {
      deps.error.value = "备注已保留在本机，写入失败 " + String(e);
    } finally {
      writingNotes.delete(id);
      if (noteDrafts.has(id) && noteDrafts.get(id) !== text && !noteTimers.has(id)) {
        void flushNote(d);
      }
    }
  }

  function saveExpandedNote(id: number, text: string) {
    const d = deps.getDetailById(id);
    if (!d) return;
    if (deps.detail.value?.id === id) deps.note.value = text;
    noteDrafts.set(id, text);
    writeStorage(noteKey(d), text);
    pendingTargets.set(id, d);
    const prev = noteTimers.get(id);
    if (prev !== undefined) clearTimeout(prev);
    noteTimers.set(
      id,
      setTimeout(() => void flushNote(d), 350),
    );
  }

  function flushAllNotes() {
    const targets = Array.from(pendingTargets.values());
    for (const d of targets) {
      void flushNote(d);
    }
  }

  return {
    noteFor,
    rememberDraft,
    cancelPendingNote,
    clearSavedNoteDraft,
    saveExpandedNote,
    flushAllNotes,
  };
}
