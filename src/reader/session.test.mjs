import assert from 'node:assert/strict';
import test from 'node:test';
import { documentControlRequest, openSession, mergeSession, mergeSessionBatch, matchesSessionGeneration } from './session.ts';

const plan = { id: 'book', text_version: 'text-v1', units: [] };
const initial = { schema: 'readux.document-update.v1', session_id: 's1', text_version: 'text-v1', generation: 1,
  base_revision: null, revision: 0, snapshot: true, paused: false, progress: { total: 1 }, changes: [{ unit_id: 'u1', stage: 'pending' }] };

test('重试与取消请求遵循后端字段协议，范围与继续请求携带增量版本', () => {
  const state = openSession(plan, initial);
  assert.deepEqual(documentControlRequest(state, 'retry_document', { unit_id: null }), {
    command: 'retry_document', unit_id: null, session_id: 's1', text_version: 'text-v1', generation: 1,
  });
  assert.deepEqual(documentControlRequest(state, 'cancel_document'), {
    command: 'cancel_document', session_id: 's1', text_version: 'text-v1', generation: 1,
  });
  assert.equal(documentControlRequest(state, 'continue_document').after_revision, 0);
  assert.deepEqual(documentControlRequest(state, 'request_range', { range: [0, 10] }).range, [0, 10]);
  assert.equal(documentControlRequest(state, 'request_range', { range: [0, 10] }).after_revision, 0);
});

test('按基准版本合并结构追加并拒绝跨会话迟到结果', () => {
  const state = openSession(plan, initial);
  const update = { ...initial, base_revision: 0, revision: 1, snapshot: false, changes: [{ unit_id: 'u1', stage: 'complete', artifact_revision: 1, document: { id: 'd1' }, lookup: { outer_targets: [] } }] };
  const merged = mergeSession(state, update);
  assert.equal(merged.units.u1.stage, 'complete');
  // 重叠基准版本（如推送通道已推进到 1，控制命令携带 base_revision: 0 -> revision: 2 返回）正常合并而不退化为 null
  const overlapped = mergeSession(merged, { ...update, base_revision: 0, revision: 2 });
  assert.equal(overlapped?.revision, 2);
  // 后端滑窗释放 document: null 时保留前端已收到的同代次 document 与 lookup
  const evicted = mergeSession(overlapped, { ...initial, base_revision: 2, revision: 3, snapshot: false, changes: [{ unit_id: 'u1', stage: 'complete', artifact_revision: 1, document: null, lookup: null }] });
  assert.deepEqual(evicted?.units.u1.document, { id: 'd1' });
  assert.deepEqual(evicted?.units.u1.lookup, { outer_targets: [] });
  assert.equal(mergeSession(state, { ...update, session_id: 's2' }), state);
  assert.equal(mergeSession(state, { ...update, text_version: 'text-v2' }), state);
  assert.equal(mergeSession(state, { ...update, base_revision: 5 }), null);
});

test('取消后的新代次快照替换状态且排除旧任务', () => {
  const state = openSession(plan, initial);
  const cancelled = mergeSession(state, { ...initial, generation: 2, revision: 2, paused: true });
  assert.equal(cancelled.paused, true);
  assert.equal(mergeSession(cancelled, { ...initial, revision: 3 }), cancelled);
  assert.equal(mergeSession(cancelled, { ...initial, generation: 3, base_revision: 2, revision: 3, snapshot: false }), null);
});

test('查词目标响应核对完整会话 ID 和分析代次', () => {
  const session = { session_id: 'session:1', generation: 2 };
  assert.equal(matchesSessionGeneration(session, 'session:1', 2), true);
  assert.equal(matchesSessionGeneration(session, 'session', 2), false);
  assert.equal(matchesSessionGeneration(session, 'session:2', 2), false);
  assert.equal(matchesSessionGeneration(session, 'session:1', 1), false);
});

test('帧内多条增量更新可按序合并为单次状态提交', () => {
  const state = openSession(plan, initial);
  const u1 = { ...initial, base_revision: 0, revision: 1, snapshot: false, changes: [{ unit_id: 'u1', stage: 'complete', artifact_revision: 1, document: { id: 'd1' }, lookup: null }] };
  const u2 = { ...initial, base_revision: 1, revision: 2, snapshot: false, changes: [{ unit_id: 'u2', stage: 'complete', artifact_revision: 1, document: null, lookup: null }] };
  const merged = mergeSessionBatch(state, [u1, u2]);
  assert.equal(merged?.revision, 2);
  assert.deepEqual(merged?.units.u1.document, { id: 'd1' });
  assert.equal(merged?.units.u2.stage, 'complete');
  const gapped = mergeSessionBatch(state, [{ ...u2, base_revision: 5 }]);
  assert.equal(gapped, null);
});
