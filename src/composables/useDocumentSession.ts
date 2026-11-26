import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { onUnmounted, ref, shallowRef } from 'vue';
import { nlpRequest } from '../services/nlp';
import { isStaticReader } from '../services/staticAnalysis';
import { documentControlRequest, isSessionGenerationError, mergeSession, openSession, type DocumentControlCommand, type DocumentPlan, type DocumentSession, type DocumentUpdate } from '../reader/session';
import type { RegisterPolicy } from '../types/nlp';

export function useDocumentSession() {
  const state = shallowRef<DocumentSession | null>(null);
  const error = ref('');
  const opening = ref(false);
  const controlling = ref(0);
  let operation = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let controls = Promise.resolve();
  let synchronization: { sessionId: string; promise: Promise<void> } | null = null;
  // Tauri v2 Channel 推送句柄：存在推送通道时停用 200ms/1000ms 轮询。
  let subscription: { sessionId: string; token: number } | null = null;
  let channelActive = false;
  // request_range 最新值合并（latest-only coalescing）：快速翻页时仅发送最新视口范围，覆盖过期排队项。
  let pendingRange: { sessionId: string; payload: Record<string, unknown>; resolveList: Array<() => void> } | null = null;
  let flushingRange = false;

  async function teardownSubscription() {
    channelActive = false;
    const prev = subscription;
    subscription = null;
    if (prev && isTauri() && !isStaticReader) {
      try {
        await invoke('unsubscribe_document_session', {
          sessionId: prev.sessionId,
          token: prev.token,
        });
      } catch {
        // 会话已关闭时忽略退订错误
      }
    }
  }

  async function setupSubscription(sessionId: string, expectedOp: number) {
    if (!isTauri() || isStaticReader) {
      void poll();
      return;
    }
    try {
      const channel = new Channel<DocumentUpdate>();
      channel.onmessage = (update) => {
        if (state.value?.session_id !== sessionId) return;
        void apply(update);
      };
      const token = await invoke<number>('subscribe_document_session', {
        sessionId,
        onEvent: channel,
      });
      if (expectedOp !== operation || state.value?.session_id !== sessionId) {
        void invoke('unsubscribe_document_session', { sessionId, token }).catch(() => undefined);
        return;
      }
      subscription = { sessionId, token };
      channelActive = true;
      // 订阅建立后补做一次增量拉取，覆盖 open 与 subscribe 之间已完成的首批单元。
      const current = state.value;
      if (current && current.session_id === sessionId && current.progress.pending > 0) {
        try {
          const update = await nlpRequest<DocumentUpdate>({
            command: 'poll_document',
            session_id: current.session_id,
            text_version: current.text_version,
            generation: current.generation,
            after_revision: current.revision,
          });
          if (state.value?.session_id === sessionId) await apply(update);
        } catch {
          // 推送通道正常运行，忽略单次补拉异常
        }
      }
    } catch {
      // 回退至自适应轮询
      channelActive = false;
      if (expectedOp === operation && state.value?.session_id === sessionId) {
        void poll();
      }
    }
  }

  function synchronize(): Promise<void> {
    const current = state.value;
    if (!current) return Promise.resolve();
    if (synchronization?.sessionId === current.session_id) return synchronization.promise;
    const pending = {
      sessionId: current.session_id,
      promise: nlpRequest<DocumentUpdate>({ command: 'sync_document', session_id: current.session_id }).then((snapshot) => {
        if (state.value?.session_id === current.session_id) {
          state.value = mergeSession(state.value, snapshot);
          error.value = '';
        }
      }).catch((cause) => {
        if (state.value?.session_id === current.session_id) error.value = String(cause);
        throw cause;
      }).finally(() => { if (synchronization === pending) synchronization = null; }),
    };
    synchronization = pending;
    return pending.promise;
  }

  async function apply(update: DocumentUpdate) {
    const current = state.value;
    if (!current) return;
    const merged = mergeSession(current, update);
    if (merged) { state.value = merged; return; }
    await synchronize();
  }

  async function poll() {
    if (isStaticReader || channelActive) return;
    const current = state.value;
    const expected = operation;
    if (!current) return;
    // 无待处理任务时彻底停止空轮询，消除全书完成后的 1000ms 持续无效 IPC。
    if (!current.progress.pending) return;
    try {
      const update = await nlpRequest<DocumentUpdate>({ command: 'poll_document', session_id: current.session_id,
        text_version: current.text_version, generation: current.generation, after_revision: current.revision });
      if (expected === operation) await apply(update);
    } catch (e) {
      if (expected === operation && state.value?.session_id === current.session_id) {
        try { await synchronize(); }
        catch { /* 同步失败后等待下轮重试 */ }
      }
    }
    if (expected === operation && state.value && !channelActive && state.value.progress.pending > 0) {
      timer = setTimeout(poll, 200);
    }
  }

  async function close() {
    operation++; clearTimeout(timer);
    pendingRange = null;
    opening.value = false;
    await teardownSubscription();
    const current = state.value; state.value = null;
    if (current) await nlpRequest({ command: 'close_document', session_id: current.session_id });
  }

  async function open(text: string, policy: RegisterPolicy, documentId?: string, initialOffset = 0) {
    const expected = ++operation;
    clearTimeout(timer);
    pendingRange = null;
    await teardownSubscription();
    const previous = state.value; state.value = null;
    opening.value = true; error.value = '';
    try {
      if (previous) await nlpRequest({ command: 'close_document', session_id: previous.session_id });
      if (expected !== operation) return;
      const value = await nlpRequest<{ plan: DocumentPlan; update: DocumentUpdate }>({ command: 'open_document', text, policy, document_id: documentId ?? null, initial_offset: initialOffset });
      if (expected !== operation) { await nlpRequest({ command: 'close_document', session_id: value.update.session_id }); return; }
      state.value = openSession(value.plan, value.update);
      void setupSubscription(value.update.session_id, expected);
    } catch (e) { if (expected === operation) error.value = String(e); }
    finally { if (expected === operation) opening.value = false; }
  }

  function adopt(plan: DocumentPlan, update: DocumentUpdate) {
    const expected = ++operation;
    clearTimeout(timer);
    pendingRange = null;
    void teardownSubscription();
    error.value = '';
    state.value = openSession(plan, update);
    opening.value = false;
    void setupSubscription(update.session_id, expected);
  }

  async function executeControlOnce(sessionId: string, command: DocumentControlCommand, payload: Record<string, unknown>) {
    async function send() {
      const current = state.value;
      if (!current || current.session_id !== sessionId) return;
      const update = await nlpRequest<DocumentUpdate>(documentControlRequest(current, command, payload));
      if (state.value?.session_id === sessionId) {
        await apply(update);
        error.value = '';
      }
    }
    try {
      try { await send(); }
      catch (cause) {
        if (!isSessionGenerationError(cause) || state.value?.session_id !== sessionId) throw cause;
        await synchronize();
        await send();
      }
    } catch (e) {
      if (state.value?.session_id === sessionId) error.value = String(e);
    }
  }

  async function flushCoalescedRanges() {
    if (flushingRange) return;
    flushingRange = true;
    try {
      while (pendingRange) {
        const next = pendingRange;
        pendingRange = null;
        controlling.value++;
        try {
          await executeControlOnce(next.sessionId, 'request_range', next.payload);
        } finally {
          controlling.value--;
          for (const done of next.resolveList) done();
        }
      }
    } finally {
      flushingRange = false;
      if (!controlling.value && state.value && !channelActive && state.value.progress.pending > 0) {
        void poll();
      }
    }
  }

  function control(command: DocumentControlCommand, payload: Record<string, unknown> = {}) {
    const sessionId = state.value?.session_id;
    if (!sessionId) return Promise.resolve();
    if (command === 'request_range') {
      return new Promise<void>((resolve) => {
        if (pendingRange && pendingRange.sessionId === sessionId) {
          pendingRange.payload = payload;
          pendingRange.resolveList.push(resolve);
        } else {
          if (pendingRange) {
            for (const done of pendingRange.resolveList) done();
          }
          pendingRange = { sessionId, payload, resolveList: [resolve] };
        }
        void flushCoalescedRanges();
      });
    }
    controlling.value++; operation++; clearTimeout(timer);
    controls = controls.then(() => executeControlOnce(sessionId, command, payload))
      .finally(() => {
        controlling.value--;
        if (!controlling.value && state.value && !channelActive && state.value.progress.pending > 0) {
          void poll();
        }
      });
    return controls;
  }

  onUnmounted(() => { void close(); });
  return { state, error, opening, controlling, open, adopt, close, control, synchronize };
}
