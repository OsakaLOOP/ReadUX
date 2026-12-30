<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { BookPlus, Cloud, Cpu, RefreshCw, Send, ShieldCheck, X } from "@lucide/vue";
import ReaderSurface from "../reader/ReaderSurface.vue";
import RuntimePacksSection from "../settings/RuntimePacksSection.vue";
import {
  exchangeExternalOAuthToken,
  fetchCurrentUser,
  listMyInferenceTickets,
  setAuthToken,
  startExternalOAuthLogin,
  type AuthUserSession,
  type InferenceTicketRecord,
} from "../../services/webBackend";
import {
  fetchDevResourcesSummary,
  getBookAdvisory,
  getWasmStatusSnapshot,
  importDevEpubBook,
  loadDevUnidic,
  submitBookMissingToColabQueue,
  subscribeWebDriver,
  syncWebStateWithBackend,
  type DevResourcesSummary,
  type SimhashAdvisoryReport,
} from "../../services/webWasmDriver";

const props = defineProps<{
  activeBookId: string | null;
  activeBookTitle: string | null;
}>();

const emit = defineEmits<{
  importedBook: [bookId: string];
}>();

const user = ref<AuthUserSession | null>(null);
const modalOpen = ref(false);
const gatewayTokenInput = ref("");
const notifyEmail = ref("");
const syncStatus = ref("");
const actionError = ref("");
const busy = ref(false);
const tickets = ref<InferenceTicketRecord[]>([]);
const advisory = ref<SimhashAdvisoryReport | null>(null);
const advisoryDismissed = ref(false);
const devSummary = ref<DevResourcesSummary | null>(null);
const wasmStatus = ref(getWasmStatusSnapshot());

subscribeWebDriver(() => {
  wasmStatus.value = getWasmStatusSnapshot();
});

async function refreshAccount() {
  user.value = await fetchCurrentUser();
  if (user.value) {
    try {
      const res = await listMyInferenceTickets();
      tickets.value = res.tickets;
    } catch {
      /* 忽略离线或未启动后端 */
    }
  }
}

async function refreshAdvisory(bookId: string | null) {
  advisoryDismissed.value = false;
  advisory.value = bookId ? await getBookAdvisory(bookId) : null;
}

async function handleOAuthStart() {
  actionError.value = "";
  busy.value = true;
  try {
    const res = await startExternalOAuthLogin(window.location.href);
    if (res.authorizeUrl) {
      window.open(res.authorizeUrl, "_blank", "noopener");
    }
  } catch (error) {
    actionError.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

async function handleExchangeToken() {
  if (!gatewayTokenInput.value.trim()) return;
  actionError.value = "";
  busy.value = true;
  try {
    const res = await exchangeExternalOAuthToken(gatewayTokenInput.value.trim());
    user.value = res.user;
    gatewayTokenInput.value = "";
    await refreshAccount();
  } catch (error) {
    actionError.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

function handleLogout() {
  setAuthToken(null);
  user.value = null;
  tickets.value = [];
}

async function handleSync() {
  actionError.value = "";
  busy.value = true;
  try {
    const res = await syncWebStateWithBackend();
    syncStatus.value = res.message;
  } catch (error) {
    actionError.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

async function handleSubmitTicket() {
  if (!props.activeBookId) return;
  actionError.value = "";
  busy.value = true;
  try {
    const created = await submitBookMissingToColabQueue(
      props.activeBookId,
      notifyEmail.value.trim() || undefined,
    );
    tickets.value = [created, ...tickets.value];
    syncStatus.value = `工单已入队（去重新增 ${created.dedupedNewParagraphs} 段）`;
  } catch (error) {
    actionError.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

async function handleImportDevEpub(book: DevResourcesSummary["epubs"][number]) {
  actionError.value = "";
  syncStatus.value = "";
  busy.value = true;
  try {
    const res = await importDevEpubBook(book.id, `${book.title}.epub`);
    modalOpen.value = false;
    emit("importedBook", res.book.id);
  } catch (error) {
    actionError.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

async function handleLoadDevUnidic(register: "cwj" | "csj") {
  actionError.value = "";
  syncStatus.value = "";
  busy.value = true;
  try {
    await loadDevUnidic(register);
    wasmStatus.value = getWasmStatusSnapshot();
    syncStatus.value = `已加载 UniDic ${register.toUpperCase()} 至 WASM`;
  } catch (error) {
    actionError.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

onMounted(() => {
  void refreshAccount();
  void fetchDevResourcesSummary().then((res) => {
    devSummary.value = res;
  });
});

watch(
  () => props.activeBookId,
  (id) => {
    void refreshAdvisory(id);
  },
  { immediate: true },
);

defineExpose({ refreshAdvisory });
</script>

<template>
  <div class="web-controls-wrap">
    <button type="button" class="web-pill-btn" @click="modalOpen = true">
      <Cloud v-if="user" :size="15" aria-hidden="true" />
      <Cpu v-else :size="15" aria-hidden="true" />
      <span>{{ user ? `${user.tier.toUpperCase()} · ${user.emailMasked}` : "WASM / 冻结资源" }}</span>
    </button>

    <div
      v-if="advisory && !advisoryDismissed && (advisory.candidateHint || (!devSummary?.frozenStoreAvailable && advisory.unmatchedParagraphs.length > 0))"
      class="simhash-banner"
      role="status"
    >
      <div class="simhash-banner__body">
        <template v-if="advisory.candidateHint">
          <strong>检测到相似预推理版本：</strong>
          <span>
            全书 {{ advisory.totalParagraphs }} 段中精确命中 {{ advisory.exactSha256Matched }} 段，另发现约
            {{ Math.round(advisory.similarityRatio * 100) }}% 相似段落（{{ advisory.candidateHint.versionLabel }} /
            {{ advisory.candidateHint.sourceHint }}）。建议重新下载匹配版本导入以复用高精度解析，或将缺失段落提交工单。
          </span>
        </template>
        <template v-else>
          <strong>本地词法即时阅读中：</strong>
          <span>
            精确命中预推理 {{ advisory.exactSha256Matched }} / {{ advisory.totalParagraphs }} 段，剩余
            {{ advisory.unmatchedParagraphs.length }} 段可提交至 Colab 队列生成高精度句法。
          </span>
        </template>
      </div>
      <div class="simhash-banner__actions">
        <button
          v-if="advisory.unmatchedParagraphs.length > 0"
          type="button"
          class="banner-action"
          :disabled="busy"
          @click="modalOpen = true"
        >
          <Send :size="13" aria-hidden="true" />
          <span>提交推理工单</span>
        </button>
        <button type="button" class="banner-close" aria-label="关闭提示" @click="advisoryDismissed = true">
          <X :size="14" aria-hidden="true" />
        </button>
      </div>
    </div>

    <ReaderSurface :show="modalOpen" variant="modal" title="Web WASM 运行时与云端服务" @close="modalOpen = false">
      <div class="web-modal-body">
        <section v-if="devSummary" class="panel-block">
          <h4>本地开发资源（WASM 实时分析 + 冻结 GiNZA）</h4>
          <p class="hint">
            冻结 GiNZA 数据库：{{ devSummary.frozenStoreAvailable ? "已接入 (data/frozen-sources.sqlite)" : "未检测到" }}
            · CWJ：{{ wasmStatus.unidic_cwj_loaded ? "已加载" : "按需加载" }}
            · 已挂载词典：{{ wasmStatus.dicts.map((d) => d.display_name).join(" / ") || "无" }}
          </p>
          <div v-if="devSummary.unidic.length" class="oauth-row">
            <button
              v-for="u in devSummary.unidic"
              :key="u.register"
              type="button"
              class="secondary-btn"
              :disabled="busy || (u.register === 'cwj' ? wasmStatus.unidic_cwj_loaded : wasmStatus.unidic_csj_loaded)"
              @click="void handleLoadDevUnidic(u.register)"
            >
              <Cpu :size="14" aria-hidden="true" />
              <span>
                {{
                  (u.register === "cwj" ? wasmStatus.unidic_cwj_loaded : wasmStatus.unidic_csj_loaded)
                    ? `已加载 UniDic ${u.register.toUpperCase()}`
                    : `加载 UniDic ${u.register.toUpperCase()} (${Math.round(u.size / 1024 / 1024)} MB)`
                }}
              </span>
            </button>
          </div>
          <div v-if="devSummary.epubs.length" class="dev-epub-list">
            <p class="hint">选择本地原书 EPUB（由 WASM 实时解析并匹配冻结 GiNZA 句法，非加载静态预分析）：</p>
            <div class="dev-epub-grid">
              <button
                v-for="book in devSummary.epubs.slice(0, 8)"
                :key="book.id"
                type="button"
                class="dev-epub-item"
                :disabled="busy"
                @click="void handleImportDevEpub(book)"
              >
                <BookPlus :size="14" aria-hidden="true" />
                <span class="dev-epub-title">{{ book.title }}</span>
                <span class="dev-epub-meta">{{ book.frozenUnits }} 冻结单元</span>
              </button>
            </div>
          </div>
        </section>

        <section class="panel-block">
          <h4>语言规则包与在线更新</h4>
          <RuntimePacksSection :active="modalOpen" />
        </section>

        <section class="panel-block">
          <h4>外部 OAuth 网关账号</h4>
          <div v-if="user" class="account-summary">
            <div>
              <strong>{{ user.emailMasked }}</strong>
              <p>
                档位：{{ user.tier.toUpperCase() }} · 剩余额度：{{ user.quotaTokensRemaining.toLocaleString("zh-CN") }} token
              </p>
            </div>
            <div class="account-actions">
              <button type="button" class="secondary-btn" :disabled="busy" @click="void handleSync()">
                <RefreshCw :size="14" aria-hidden="true" />
                <span>同步进度与词表</span>
              </button>
              <button type="button" class="secondary-btn" @click="handleLogout">退出</button>
            </div>
          </div>
          <div v-else class="oauth-login-box">
            <p class="hint">通过外部 OAuth 网关完成登录；后端仅校验网关身份令牌（协议参数可由配置对接）。</p>
            <div class="oauth-row">
              <button type="button" class="primary-btn" :disabled="busy" @click="void handleOAuthStart()">
                <ShieldCheck :size="14" aria-hidden="true" />
                <span>跳转 OAuth 网关</span>
              </button>
              <input
                v-model="gatewayTokenInput"
                type="text"
                placeholder="或粘贴网关回调令牌（dev 测试可用 demo-pro）"
              />
              <button type="button" class="secondary-btn" :disabled="busy || !gatewayTokenInput.trim()" @click="void handleExchangeToken()">
                验证登录
              </button>
            </div>
          </div>
        </section>

        <section v-if="activeBookId && advisory?.unmatchedParagraphs.length" class="panel-block">
          <h4>提交当前书籍未命中段落（Colab 集中推理入库）</h4>
          <p class="hint">
            《{{ activeBookTitle || activeBookId }}》待推理段落：{{ advisory.unmatchedParagraphs.length }} 段。入库并触发
            EdgeOne 重新构建后将通过外部网关联动邮件通知。
          </p>
          <div class="oauth-row">
            <input v-model="notifyEmail" type="email" placeholder="完成提醒邮箱（可选，默认使用 OAuth 绑定邮箱）" />
            <button type="button" class="primary-btn" :disabled="busy || !user" @click="void handleSubmitTicket()">
              <Send :size="14" aria-hidden="true" />
              <span>提交工单</span>
            </button>
          </div>
        </section>

        <section v-if="tickets.length" class="panel-block">
          <h4>我的推理工单队列</h4>
          <ul class="ticket-list">
            <li v-for="t in tickets" :key="t.ticketId">
              <span><strong>{{ t.bookTitleHint }}</strong> · 新增 {{ t.dedupedNewParagraphs }} 段</span>
              <span class="ticket-status">{{ t.status }}</span>
            </li>
          </ul>
        </section>

        <p v-if="syncStatus" class="status-ok">{{ syncStatus }}</p>
        <p v-if="actionError" class="status-err">{{ actionError }}</p>
      </div>
    </ReaderSurface>
  </div>
</template>

<style scoped>
.web-controls-wrap { display: inline-flex; align-items: center; gap: 8px; }
.web-pill-btn { display: inline-flex; align-items: center; gap: 6px; min-height: 34px; padding: 0 11px; border: 1px solid var(--border-color); border-radius: 5px; background: var(--bg-primary); color: var(--text-secondary); font-size: 12px; cursor: pointer; white-space: nowrap; }
.web-pill-btn:hover { border-color: var(--accent-color); color: var(--accent-color); }
.simhash-banner { position: fixed; right: 16px; bottom: 16px; left: 16px; z-index: 60; display: flex; align-items: center; justify-content: space-between; gap: 12px; max-width: 920px; margin: 0 auto; padding: 10px 14px; border: 1px solid var(--accent-color); border-radius: var(--radius-md); background: var(--bg-card); box-shadow: 0 10px 28px rgba(0,0,0,.12); font-size: .82rem; }
.simhash-banner__body { min-width: 0; color: var(--text-primary); line-height: 1.45; }
.simhash-banner__actions { display: inline-flex; flex: 0 0 auto; align-items: center; gap: 8px; }
.banner-action { display: inline-flex; align-items: center; gap: 5px; padding: 6px 10px; border: 0; border-radius: 5px; background: var(--accent-color); color: #fff; font-size: .78rem; cursor: pointer; white-space: nowrap; }
.banner-close { display: grid; width: 26px; height: 26px; place-items: center; border: 1px solid var(--border-color); border-radius: 5px; background: transparent; color: var(--text-muted); cursor: pointer; }
.web-modal-body { display: grid; gap: 16px; padding: 14px 18px 20px; }
.panel-block { display: grid; gap: 8px; padding-bottom: 12px; border-bottom: 1px solid var(--border-color); }
.panel-block:last-of-type { border-bottom: 0; padding-bottom: 0; }
h4 { margin: 0; font-size: .9rem; color: var(--text-primary); }
.hint { margin: 0; color: var(--text-secondary); font-size: .8rem; line-height: 1.45; }
.account-summary { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; }
.account-summary p { margin: 2px 0 0; color: var(--text-secondary); font-size: .78rem; }
.account-actions { display: flex; gap: 8px; }
.oauth-row { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
.oauth-row input { flex: 1 1 200px; min-width: 0; height: 34px; padding: 0 10px; border: 1px solid var(--border-color); border-radius: 6px; background: var(--bg-secondary); color: var(--text-primary); font-size: .82rem; }
.primary-btn { display: inline-flex; align-items: center; gap: 6px; height: 34px; padding: 0 12px; border: 0; border-radius: 6px; background: var(--accent-color); color: #fff; font-size: .8rem; cursor: pointer; white-space: nowrap; }
.secondary-btn { display: inline-flex; align-items: center; gap: 6px; height: 34px; padding: 0 11px; border: 1px solid var(--border-color); border-radius: 6px; background: var(--bg-card); color: var(--text-primary); font-size: .8rem; cursor: pointer; white-space: nowrap; }
.primary-btn:disabled, .secondary-btn:disabled { opacity: .55; cursor: not-allowed; }
.ticket-list { display: grid; gap: 6px; margin: 0; padding: 0; list-style: none; }
.ticket-list li { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 7px 10px; border: 1px solid var(--border-color); border-radius: 6px; font-size: .8rem; }
.ticket-status { padding: 2px 7px; border-radius: 999px; background: var(--bg-secondary); color: var(--accent-color); font-size: .72rem; font-weight: 600; }
.status-ok { margin: 0; color: var(--accent-color); font-size: .8rem; }
.status-err { margin: 0; color: var(--novelty-high-text); font-size: .8rem; }
.dev-epub-list { display: grid; gap: 6px; margin-top: 4px; }
.dev-epub-grid { display: grid; gap: 6px; max-height: 200px; overflow-y: auto; }
.dev-epub-item { display: flex; align-items: center; gap: 8px; width: 100%; padding: 7px 10px; border: 1px solid var(--border-color); border-radius: 6px; background: var(--bg-secondary); color: var(--text-primary); font-size: .79rem; text-align: left; cursor: pointer; }
.dev-epub-item:hover:not(:disabled) { border-color: var(--accent-color); color: var(--accent-color); }
.dev-epub-item:disabled { opacity: .55; cursor: progress; }
.dev-epub-title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
.dev-epub-meta { flex-shrink: 0; color: var(--text-secondary); font-size: .72rem; }
</style>
