import { ref, type Ref } from "vue";
import { readerRequest } from "../../services/reader";
import { isStaticTestMode, isWebWasmMode } from "../../services/runtime";
import type { ReaderBookmark } from "../../types/reader";

const STORAGE_PREFIX = "readux.bookmarks.";

function storageKey(bookId: string): string {
  return `${STORAGE_PREFIX}${bookId}`;
}

function readLocalBookmarks(bookId: string): ReaderBookmark[] {
  if (typeof localStorage === "undefined") return [];
  try {
    const raw = localStorage.getItem(storageKey(bookId));
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function writeLocalBookmarks(bookId: string, items: ReaderBookmark[]) {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(storageKey(bookId), JSON.stringify(items));
  } catch {
    // 忽略配额异常
  }
}

function useLocalBackend(): boolean {
  return isStaticTestMode || isWebWasmMode;
}

export function useReaderBookmarks(
  bookId: Ref<string>,
  textVersion: Ref<string>,
) {
  const bookmarks = ref<ReaderBookmark[]>([]);
  const loading = ref(false);

  async function loadBookmarks() {
    const bid = bookId.value;
    if (!bid) {
      bookmarks.value = [];
      return;
    }
    loading.value = true;
    try {
      if (useLocalBackend()) {
        bookmarks.value = readLocalBookmarks(bid)
          .filter((item) => !textVersion.value || item.textVersion === textVersion.value)
          .sort((a, b) => a.charOffset - b.charOffset);
      } else {
        const list = await readerRequest<ReaderBookmark[]>("reader_bookmarks_list", {
          book: bid,
          version: textVersion.value,
        });
        bookmarks.value = (list ?? []).sort((a, b) => a.charOffset - b.charOffset);
      }
    } catch {
      bookmarks.value = readLocalBookmarks(bid);
    } finally {
      loading.value = false;
    }
  }

  async function addBookmark(input: {
    charOffset: number;
    sectionId: string;
    chapterTitle: string;
    excerpt: string;
  }): Promise<ReaderBookmark | null> {
    const bid = bookId.value;
    if (!bid) return null;
    const item: ReaderBookmark = {
      id: `bm-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`,
      bookId: bid,
      textVersion: textVersion.value,
      charOffset: Math.max(0, Math.floor(input.charOffset)),
      sectionId: input.sectionId,
      chapterTitle: input.chapterTitle,
      excerpt: input.excerpt.trim().slice(0, 80),
      createdAt: new Date().toISOString(),
    };
    const next = [...bookmarks.value, item].sort((a, b) => a.charOffset - b.charOffset);
    bookmarks.value = next;
    if (useLocalBackend()) {
      writeLocalBookmarks(bid, next);
    } else {
      try {
        await readerRequest("reader_bookmark_add", { bookmark: item });
      } catch {
        writeLocalBookmarks(bid, next);
      }
    }
    return item;
  }

  async function removeBookmark(id: string) {
    const bid = bookId.value;
    const next = bookmarks.value.filter((item) => item.id !== id);
    bookmarks.value = next;
    if (useLocalBackend()) {
      if (bid) writeLocalBookmarks(bid, next);
    } else {
      try {
        await readerRequest("reader_bookmark_remove", { id });
      } catch {
        if (bid) writeLocalBookmarks(bid, next);
      }
    }
  }

  function findBookmarkInRange(range: [number, number]): ReaderBookmark | undefined {
    const [start, end] = range;
    if (end <= start) {
      return bookmarks.value.find((item) => item.charOffset === start);
    }
    return bookmarks.value.find((item) => item.charOffset >= start && item.charOffset < end);
  }

  async function toggleBookmarkForRange(
    range: [number, number],
    meta: { sectionId: string; chapterTitle: string; excerpt: string },
  ): Promise<boolean> {
    const existing = findBookmarkInRange(range);
    if (existing) {
      await removeBookmark(existing.id);
      return false;
    }
    await addBookmark({
      charOffset: range[0],
      sectionId: meta.sectionId,
      chapterTitle: meta.chapterTitle,
      excerpt: meta.excerpt,
    });
    return true;
  }

  return {
    bookmarks,
    loading,
    loadBookmarks,
    addBookmark,
    removeBookmark,
    findBookmarkInRange,
    toggleBookmarkForRange,
  };
}
