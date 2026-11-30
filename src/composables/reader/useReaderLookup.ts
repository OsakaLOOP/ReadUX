import { ref, shallowRef } from "vue";
import { nlpRequest } from "../../services/nlp";
import type { DictionaryLookup, LookupTarget } from "../../types/nlp";

const MAX_LOOKUP_CACHE = 96;

export interface ActiveLookupState {
  target: LookupTarget;
  unitId: string;
  anchorRect: DOMRect | null;
  selectedForm?: string;
}

/**
 * 视图无关的阅读器查词状态与 LRU 缓存 + 并发去重层。
 * 供 `ReaderDocumentView` 与 `PagedReaderView` 共享调用。
 */
export function useReaderLookup() {
  const activeState = shallowRef<ActiveLookupState | null>(null);
  const activeLookup = shallowRef<DictionaryLookup | null>(null);
  const lookupLoading = ref(false);
  const lookupError = ref("");

  const cache = new Map<string, DictionaryLookup>();
  const inflight = new Map<string, Promise<DictionaryLookup>>();
  let requestSeq = 0;

  function cacheKey(sessionId: string, unitId: string, targetId: string, form?: string): string {
    return `${sessionId}::${unitId}::${targetId}::${form ?? ""}`;
  }

  function remember(key: string, value: DictionaryLookup) {
    if (cache.has(key)) cache.delete(key);
    cache.set(key, value);
    if (cache.size > MAX_LOOKUP_CACHE) {
      const oldest = cache.keys().next().value;
      if (oldest !== undefined) cache.delete(oldest);
    }
  }

  async function queryTarget(params: {
    sessionId: string;
    generation: number;
    unitId: string;
    target: LookupTarget;
    anchorRect: DOMRect | null;
    selectedForm?: string;
  }): Promise<DictionaryLookup | null> {
    const { sessionId, generation, unitId, target, anchorRect, selectedForm } = params;
    const seq = ++requestSeq;
    activeState.value = { target, unitId, anchorRect, selectedForm };
    lookupError.value = "";

    const key = cacheKey(sessionId, unitId, target.id, selectedForm);
    const hit = cache.get(key);
    if (hit) {
      activeLookup.value = hit;
      lookupLoading.value = false;
      return hit;
    }

    lookupLoading.value = true;
    let promise = inflight.get(key);
    if (!promise) {
      promise = nlpRequest<DictionaryLookup>({
        command: "lookup_target",
        session_id: sessionId,
        generation,
        unit_id: unitId,
        target_id: target.id,
        selected_form: selectedForm ?? null,
      }).finally(() => {
        inflight.delete(key);
      });
      inflight.set(key, promise);
    }

    try {
      const result = await promise;
      remember(key, result);
      if (seq === requestSeq) {
        activeLookup.value = result;
        lookupLoading.value = false;
      }
      return result;
    } catch (error) {
      if (seq === requestSeq) {
        lookupError.value = error instanceof Error ? error.message : String(error);
        lookupLoading.value = false;
      }
      return null;
    }
  }

  async function searchWord(word: string, selectedForm?: string): Promise<DictionaryLookup | null> {
    const seq = ++requestSeq;
    lookupLoading.value = true;
    lookupError.value = "";
    try {
      const result = await nlpRequest<DictionaryLookup>({
        command: "search",
        word,
        selected_form: selectedForm ?? null,
      });
      if (seq === requestSeq) {
        activeLookup.value = result;
        lookupLoading.value = false;
      }
      return result;
    } catch (error) {
      if (seq === requestSeq) {
        lookupError.value = error instanceof Error ? error.message : String(error);
        lookupLoading.value = false;
      }
      return null;
    }
  }

  function clearLookup() {
    requestSeq += 1;
    activeState.value = null;
    activeLookup.value = null;
    lookupLoading.value = false;
    lookupError.value = "";
  }

  function clearCache() {
    cache.clear();
    inflight.clear();
  }

  return {
    activeState,
    activeLookup,
    lookupLoading,
    lookupError,
    queryTarget,
    searchWord,
    clearLookup,
    clearCache,
  };
}
