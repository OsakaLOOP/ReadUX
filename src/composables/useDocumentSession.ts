import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { onUnmounted, ref, shallowRef } from 'vue';
import { nlpRequest } from '../services/nlp';
import { isStaticTestMode, isWebWasmMode } from '../services/runtime';
import { subscribeWebSessionUpdates } from '../services/webWasmDriver';
import { documentControlRequest, isSessionGenerationError, mergeSession, mergeSessionBatch, openSession, type DocumentControlCommand, type DocumentPlan, type DocumentSession, type DocumentUpdate } from '../reader/session';
import type { RegisterPolicy } from '../types/nlp';

export function useDocumentSession() {
  const state = shallowRef<DocumentSession | null>(null);
  const error = ref('');
  const opening = ref(false);
  const controlling = ref(0);
  let operation = 0;
  // 独立会话生命周期代次：仅在 open / adopt / close 时递增，避免普通 control 操作误退订 Tauri Channel。
  let sessionEpoch = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pollInFlight = false;
  let controls = Promise.resolve();
  let synchronization: { sessionId: string; promise: Promise<void> } | null = null;
  // Tauri v2 Channel 推送句柄：存在推送通道时停用 200ms/1000ms 轮询。
  let subscription: { sessionId: string; token: number } | null = null;
  let webPushUnsubscribe: (() => void) | null = null;
  let channelActive = false;
  // request_range 最新值合并（latest-only coalescing）：快速翻页时仅发送最新视口范围，覆盖过期排队项。
  let pendingRange: { sessionId: string; payload: Record<string, unknown>; resolveList: Array<() => void> } | null = null;
  let flushingRange = false;
  // Channel 帧级/后台节流合并队列：优先单元立即在下一帧提交，纯远端后台进度按 160ms 节流合并以减少主线程响应式抖动。
  const BG_CHANNEL_COALESCE_MS = 160;
  let queuedChannelSessionId = '';
  let queuedChannelUpdates: DocumentUpdate[] = [];
  let channelFlushHandle: number | null = null;
  let channelFlushKind: 'raf' | 'timeout' | null = null;
  let channelFlushUrgent = false;

  function cancelQueuedChannelUpdates() {
    if (channelFlushHandle !== null) {
      if (channelFlushKind === 'raf' && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(channelFlushHandle);
      } else {
        clearTimeout(channelFlushHandle);
      }
      channelFlushHandle = null;
      channelFlushKind = null;
    }
    channelFlushUrgent = false;
    queuedChannelSessionId = '';
    queuedChannelUpdates = [];
  }

  function flushQueuedChannelUpdates() {
    if (channelFlushHandle !== null) {
      if (channelFlushKind === 'raf' && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(channelFlushHandle);
      } else {
        clearTimeout(channelFlushHandle);
      }
      channelFlushHandle = null;
      channelFlushKind = null;
    }
    channelFlushUrgent = false;
    if (!queuedChannelUpdates.length) return;
    const expectedSessionId = queuedChannelSessionId;
    const batch = queuedChannelUpdates;
    queuedChannelSessionId = '';
    queuedChannelUpdates = [];
    const current = state.value;
    if (!current || current.session_id !== expectedSessionId) return;
    const merged = mergeSessionBatch(current, batch);
    if (merged) {
      if (merged !== current) state.value = merged;
      return;
    }
    void synchronize();
  }

  function isUrgentChannelUpdate(current: DocumentSession, update: DocumentUpdate): boolean {
    if (update.paused !== current.paused || update.progress.pending === 0) return true;
    return update.changes.some(
      (unit) => unit.document !== null || unit.lookup !== null || unit.stage === 'failed',
    );
  }

  function enqueueChannelUpdate(sessionId: string, update: DocumentUpdate) {
    const current = state.value;
    if (!current || current.session_id !== sessionId) return;
    if (update.snapshot || update.generation !== current.generation) {
      flushQueuedChannelUpdates();
      void apply(update);
      return;
    }
    if (queuedChannelSessionId !== sessionId) {
      queuedChannelUpdates = [];
      queuedChannelSessionId = sessionId;
      channelFlushUrgent = false;
    }
    queuedChannelUpdates.push(update);
    const urgent = isUrgentChannelUpdate(current, update);
    if (urgent && !channelFlushUrgent && channelFlushHandle !== null && channelFlushKind === 'timeout') {
      clearTimeout(channelFlushHandle);
      channelFlushHandle = null;
      channelFlushKind = null;
    }
    if (urgent) channelFlushUrgent = true;
    if (channelFlushHandle === null) {
      if (channelFlushUrgent) {
        if (typeof requestAnimationFrame === 'function' && typeof document !== 'undefined' && !document.hidden) {
          channelFlushKind = 'raf';
          channelFlushHandle = requestAnimationFrame(() => flushQueuedChannelUpdates());
        } else {
          channelFlushKind = 'timeout';
          channelFlushHandle = window.setTimeout(() => flushQueuedChannelUpdates(), 16);
        }
      } else {
        channelFlushKind = 'timeout';
        channelFlushHandle = window.setTimeout(() => flushQueuedChannelUpdates(), BG_CHANNEL_COALESCE_MS);
      }
    }
  }

  async function teardownSubscription() {
    cancelQueuedChannelUpdates();
    channelActive = false;
    if (webPushUnsubscribe) {
      webPushUnsubscribe();
      webPushUnsubscribe = null;
    }
    const prev = subscription;
    subscription = null;
    if (prev && isTauri() && !isStaticTestMode) {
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

  async function setupSubscription(sessionId: string, expectedEpoch: number) {
    if (isWebWasmMode && !isStaticTestMode) {
      // Web/WASM 模式直连事件驱动微批推流，停用低效轮询定时器，与桌面 Tauri Channel 对齐。
      webPushUnsubscribe = subscribeWebSessionUpdates(sessionId, (update) => {
        enqueueChannelUpdate(sessionId, update);
      });
      channelActive = true;
      return;
    }
    if (!isTauri() || isStaticTestMode) {
      void poll();
      return;
    }
    try {
      const channel = new Channel<DocumentUpdate>();
      channel.onmessage = (update) => {
        enqueueChannelUpdate(sessionId, update);
      };
      const afterRevision = state.value?.session_id === sessionId ? state.value.revision : null;
      const token = await invoke<number>('subscribe_document_session', {
        sessionId,
        afterRevision,
        onEvent: channel,
      });
      if (expectedEpoch !== sessionEpoch || state.value?.session_id !== sessionId) {
        void invoke('unsubscribe_document_session', { sessionId, token }).catch(() => undefined);
        return;
      }
      subscription = { sessionId, token };
      channelActive = true;
    } catch {
      // 回退至自适应轮询
      channelActive = false;
      if (expectedEpoch === sessionEpoch && state.value?.session_id === sessionId) {
        void poll();
      }
    }
  }

  function synchronize(): Promise<void> {
    flushQueuedChannelUpdates();
    const current = state.value;
    if (!current) return Promise.resolve();
    if (synchronization?.sessionId === current.session_id) return synchronization.promise;
    const pending = {
      sessionId: current.session_id,
      promise: nlpRequest<DocumentUpdate>({ command: 'sync_document', session_id: current.session_id }).then((snapshot) => {
        if (state.value?.session_id === current.session_id) {
          flushQueuedChannelUpdates();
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
    if (merged) {
      if (merged !== current) state.value = merged;
      return;
    }
    await synchronize();
  }

  async function poll() {
    clearTimeout(timer);
    timer = undefined;
    if (pollInFlight || isStaticTestMode || channelActive) return;
    const current = state.value;
    const expected = operation;
    if (!current) return;
    // 无待处理任务时彻底停止空轮询，消除全书完成后的 1000ms 持续无效 IPC。
    if (!current.progress.pending) return;
    pollInFlight = true;
    try {
      const update = await nlpRequest<DocumentUpdate>({ command: 'poll_document', session_id: current.session_id,
        text_version: current.text_version, generation: current.generation, after_revision: current.revision });
      if (expected === operation) await apply(update);
    } catch (e) {
      if (expected === operation && state.value?.session_id === current.session_id) {
        try { await synchronize(); }
        catch { /* 同步失败后等待下轮重试 */ }
      }
    } finally {
      pollInFlight = false;
    }
    if (expected === operation && state.value && !channelActive && state.value.progress.pending > 0) {
      const madeProgress = state.value.progress.complete > current.progress.complete;
      const delayMs = isWebWasmMode ? (madeProgress ? 40 : 200) : 200;
      timer = setTimeout(poll, delayMs);
    }
  }

  async function close() {
    operation++; sessionEpoch++; clearTimeout(timer);
    pendingRange = null;
    opening.value = false;
    const current = state.value; state.value = null;
    await teardownSubscription();
    if (current) await nlpRequest({ command: 'close_document', session_id: current.session_id });
  }

  async function open(text: string, policy: RegisterPolicy, documentId?: string, initialOffset = 0) {
    ++operation;
    const expectedEpoch = ++sessionEpoch;
    clearTimeout(timer);
    pendingRange = null;
    const previous = state.value; state.value = null;
    await teardownSubscription();
    opening.value = true; error.value = '';
    try {
      if (previous) await nlpRequest({ command: 'close_document', session_id: previous.session_id });
      if (expectedEpoch !== sessionEpoch) return;
      const value = await nlpRequest<{ plan: DocumentPlan; update: DocumentUpdate }>({ command: 'open_document', text, policy, document_id: documentId ?? null, initial_offset: initialOffset });
      if (expectedEpoch !== sessionEpoch) { await nlpRequest({ command: 'close_document', session_id: value.update.session_id }); return; }
      state.value = openSession(value.plan, value.update);
      void setupSubscription(value.update.session_id, expectedEpoch);
    } catch (e) { if (expectedEpoch === sessionEpoch) error.value = String(e); }
    finally { if (expectedEpoch === sessionEpoch) opening.value = false; }
  }

  function adopt(plan: DocumentPlan, update: DocumentUpdate) {
    ++operation;
    const expectedEpoch = ++sessionEpoch;
    clearTimeout(timer);
    pendingRange = null;
    void teardownSubscription();
    error.value = '';
    state.value = openSession(plan, update);
    opening.value = false;
    void setupSubscription(update.session_id, expectedEpoch);
  }

  async function executeControlOnce(sessionId: string, command: DocumentControlCommand, payload: Record<string, unknown>) {
    async function send() {
      flushQueuedChannelUpdates();
      const current = state.value;
      if (!current || current.session_id !== sessionId) return;
      const update = await nlpRequest<DocumentUpdate>(documentControlRequest(current, command, payload));
      if (state.value?.session_id === sessionId) {
        flushQueuedChannelUpdates();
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
