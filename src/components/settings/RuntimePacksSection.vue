<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  ChevronDown,
  ChevronRight,
  Cpu,
  Download,
  FolderOpen,
  Package,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Upload,
} from "@lucide/vue";
import { isTauriRuntime, isWebWasmMode } from "../../services/runtime";
import {
  fetchRemotePackCatalog,
  getBackendApiBase,
  getRuntimePacksStatus,
  importKnowledgePackDesktopPath,
  importKnowledgePackWebFile,
  importModelPackDesktopPath,
  installRemotePackEntry,
  loginBackendWithGatewayToken,
  resetKnowledgePackRuntime,
  resetModelPackDesktop,
  setBackendApiBase,
  type RemoteCatalogSnapshot,
  type RuntimePacksStatus,
} from "../../services/runtimePacks";
import { getAuthToken, setAuthToken, type PackCatalogEntry } from "../../services/webBackend";

const props = withDefaults(
  defineProps<{
    active?: boolean;
  }>(),
  { active: true },
);

const emit = defineEmits<{
  packsChanged: [];
}>();

const status = ref<RuntimePacksStatus | null>(null);
const loading = ref(false);
const busy = ref(false);
const errorMsg = ref("");
const noticeMsg = ref("");
const digestsOpen = ref(false);
const remoteOpen = ref(false);
const remoteCatalog = ref<RemoteCatalogSnapshot | null>(null);
const apiBaseInput = ref(getBackendApiBase());
const gatewayTokenInput = ref("");
const hasAuthToken = ref(Boolean(getAuthToken()));
const webPackInput = ref<HTMLInputElement | null>(null);

const knowledgePack = computed(() => status.value?.knowledge.active_pack ?? null);
const knowledgeDigests = computed(() => status.value?.knowledge.section_digests ?? null);
const system1Status = computed(() => status.value?.system1 ?? null);

const tierLabel = computed(() => {
  const tier = knowledgePack.value?.tier;
  if (tier === "full") return "Full";
  if (tier === "free") return "Free";
  if (tier === "custom") return "Custom";
  return "未加载";
});

const originLabel = computed(() => {
  const origin = status.value?.knowledge.origin;
  switch (origin) {
    case "env_override":
      return "环境变量覆盖";
    case "user_active":
    case "user_selected":
    case "wasm_loaded":
      return "本地导入";
    case "online_update":
      return "在线更新";
    case "bundled_official":
      return "发行随附";
    case "embedded_baseline":
      return "内嵌基线";
    default:
      return origin || "默认";
  }
});

function signatureLabel(sigStatus: string | undefined): string {
  switch (sigStatus) {
    case "verified_official":
      return "官方签名已验证";
    case "verified_custom_key":
      return "自定义公钥已验证";
    case "skipped":
      return "已附带签名（未内置官方公钥）";
    case "unsigned_allowed":
      return "未签名（已按策略放行）";
    default:
      return sigStatus || "未知";
  }
}

function shortDigest(hex: string | undefined): string {
  if (!hex) return "—";
  return `${hex.slice(0, 12)}…`;
}

const digestRows = computed(() => {
  const d = knowledgeDigests.value;
  if (!d) return [];
  return [
    { key: "L4 活用", value: d.l4_morphology },
    { key: "L7 词表", value: d.l7_lexicon },
    { key: "L9 匹配", value: d.l9_matcher },
    { key: "L9 词条", value: d.l9_entries },
    { key: "语法目录", value: d.grammar_catalog },
  ].filter((row) => Boolean(row.value));
});

async function refreshStatus() {
  loading.value = true;
  errorMsg.value = "";
  hasAuthToken.value = Boolean(getAuthToken());
  try {
    status.value = await getRuntimePacksStatus();
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    loading.value = false;
  }
}

watch(
  () => props.active,
  (isActive) => {
    if (isActive) {
      hasAuthToken.value = Boolean(getAuthToken());
      void refreshStatus();
    }
  },
  { immediate: true },
);

async function handleImportKnowledgePackDesktop() {
  errorMsg.value = "";
  noticeMsg.value = "";
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      multiple: false,
      filters: [{ name: "ReadUX 语言知识包", extensions: ["rkpack"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    busy.value = true;
    status.value = await importKnowledgePackDesktopPath(selected);
    noticeMsg.value = "已加载语言规则包，新分析任务将立即生效。";
    emit("packsChanged");
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleWebPackSelected(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (!file) return;
  busy.value = true;
  errorMsg.value = "";
  noticeMsg.value = "";
  try {
    status.value = await importKnowledgePackWebFile(file);
    noticeMsg.value = `已装载 ${file.name} 并持久化至浏览器 OPFS。`;
    emit("packsChanged");
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleResetKnowledgePack() {
  busy.value = true;
  errorMsg.value = "";
  noticeMsg.value = "";
  try {
    status.value = await resetKnowledgePackRuntime();
    noticeMsg.value = "已恢复默认语言规则包。";
    emit("packsChanged");
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleImportModelPack(pickDirectory: boolean) {
  errorMsg.value = "";
  noticeMsg.value = "";
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const selected = await open({
      directory: pickDirectory,
      multiple: false,
      filters: pickDirectory
        ? undefined
        : [{ name: "System 1 模型包", extensions: ["rmpack"] }],
    });
    if (!selected || Array.isArray(selected)) return;
    busy.value = true;
    status.value = await importModelPackDesktopPath(selected);
    noticeMsg.value = "已加载 System 1 消歧模型。";
    emit("packsChanged");
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleResetModelPack() {
  busy.value = true;
  errorMsg.value = "";
  noticeMsg.value = "";
  try {
    status.value = await resetModelPackDesktop();
    noticeMsg.value = "已恢复默认模型配置。";
    emit("packsChanged");
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleCheckUpdates() {
  remoteOpen.value = true;
  busy.value = true;
  errorMsg.value = "";
  hasAuthToken.value = Boolean(getAuthToken());
  try {
    setBackendApiBase(apiBaseInput.value);
    remoteCatalog.value = await fetchRemotePackCatalog(apiBaseInput.value);
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

async function handleBackendLogin() {
  if (!gatewayTokenInput.value.trim()) return;
  busy.value = true;
  errorMsg.value = "";
  noticeMsg.value = "";
  try {
    setBackendApiBase(apiBaseInput.value);
    const res = await loginBackendWithGatewayToken(
      gatewayTokenInput.value.trim(),
      apiBaseInput.value,
    );
    gatewayTokenInput.value = "";
    hasAuthToken.value = true;
    noticeMsg.value = `已登录：${res.user.emailMasked}（${res.user.tier.toUpperCase()}）`;
    remoteCatalog.value = await fetchRemotePackCatalog(apiBaseInput.value);
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}

function handleBackendLogout() {
  setAuthToken(null);
  hasAuthToken.value = false;
  if (remoteOpen.value) {
    void handleCheckUpdates();
  }
}

async function handleInstallRemote(entry: PackCatalogEntry) {
  busy.value = true;
  errorMsg.value = "";
  noticeMsg.value = "";
  try {
    setBackendApiBase(apiBaseInput.value);
    status.value = await installRemotePackEntry(entry, apiBaseInput.value);
    noticeMsg.value = `已完成下载并安装 ${entry.packId} (${entry.version})。`;
    emit("packsChanged");
  } catch (err) {
    errorMsg.value = err instanceof Error ? err.message : String(err);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="packs-section">
    <section class="pack-card" aria-labelledby="rkpack-heading">
      <div class="pack-card__head">
        <div class="pack-card__title">
          <Package :size="16" aria-hidden="true" />
          <h3 id="rkpack-heading">语言规则包 (.rkpack)</h3>
        </div>
        <div class="pack-badges">
          <span class="badge" :class="`badge--${knowledgePack?.tier || 'custom'}`">{{ tierLabel }}</span>
          <span class="badge badge--neutral" :title="status?.knowledge.source_path || ''">{{ originLabel }}</span>
        </div>
      </div>

      <p v-if="loading && !knowledgePack" class="hint">正在读取当前语言规则包状态…</p>
      <template v-else>
        <dl class="meta-grid">
          <div>
            <dt>标识与版本</dt>
            <dd class="mono">{{ knowledgePack?.pack_id || "—" }} · v{{ knowledgePack?.pack_version || "—" }}</dd>
          </div>
          <div>
            <dt>签名状态</dt>
            <dd class="sig-line">
              <ShieldCheck :size="14" aria-hidden="true" />
              <span>{{ signatureLabel(knowledgePack?.signature_status) }}</span>
            </dd>
          </div>
        </dl>

        <button
          v-if="digestRows.length"
          type="button"
          class="digests-toggle"
          @click="digestsOpen = !digestsOpen"
        >
          <ChevronDown v-if="digestsOpen" :size="14" aria-hidden="true" />
          <ChevronRight v-else :size="14" aria-hidden="true" />
          <span>分段摘要（用于缓存精确失效）</span>
        </button>
        <ul v-if="digestsOpen && digestRows.length" class="digest-list">
          <li v-for="row in digestRows" :key="row.key">
            <span>{{ row.key }}</span>
            <code :title="row.value">{{ shortDigest(row.value) }}</code>
          </li>
        </ul>
      </template>

      <div class="action-row">
        <input
          v-if="!isTauriRuntime"
          ref="webPackInput"
          class="sr-only-input"
          type="file"
          accept=".rkpack"
          @change="void handleWebPackSelected($event)"
        />
        <button
          type="button"
          class="btn-primary"
          :disabled="busy || (!isTauriRuntime && !isWebWasmMode)"
          @click="isTauriRuntime ? void handleImportKnowledgePackDesktop() : webPackInput?.click()"
        >
          <Upload :size="14" aria-hidden="true" />
          <span>导入 .rkpack</span>
        </button>
        <button
          type="button"
          class="btn-secondary"
          :disabled="busy"
          @click="void handleResetKnowledgePack()"
        >
          <RotateCcw :size="14" aria-hidden="true" />
          <span>恢复默认</span>
        </button>
      </div>
    </section>

    <section class="pack-card" aria-labelledby="rmpack-heading">
      <div class="pack-card__head">
        <div class="pack-card__title">
          <Cpu :size="16" aria-hidden="true" />
          <h3 id="rmpack-heading">System 1 消歧模型 (.rmpack)</h3>
        </div>
        <span
          v-if="isTauriRuntime"
          class="badge"
          :class="system1Status?.active ? 'badge--full' : 'badge--neutral'"
        >{{ system1Status?.active ? "已启用" : "规则回退" }}</span>
        <span v-else class="badge badge--neutral">仅桌面端</span>
      </div>

      <template v-if="isTauriRuntime">
        <dl class="meta-grid">
          <div>
            <dt>解析器</dt>
            <dd class="mono">{{ system1Status?.resolver || "未装载" }}</dd>
          </div>
          <div>
            <dt>模型摘要</dt>
            <dd class="mono" :title="system1Status?.model_sha256 || ''">
              {{ system1Status?.model_sha256 ? shortDigest(system1Status.model_sha256) : "—" }}
            </dd>
          </div>
          <div>
            <dt>消歧修复</dt>
            <dd>{{ system1Status?.repair ? "已开启" : "已关闭" }}</dd>
          </div>
          <div v-if="system1Status?.pack_summary">
            <dt>模型包版本与签名</dt>
            <dd>
              v{{ system1Status.pack_summary.pack_version }} ·
              {{ signatureLabel(system1Status.pack_summary.signature_status) }}
            </dd>
          </div>
        </dl>
        <p v-if="system1Status?.error" class="err-line">{{ system1Status.error }}</p>
        <div class="action-row">
          <button
            type="button"
            class="btn-primary"
            :disabled="busy"
            @click="void handleImportModelPack(false)"
          >
            <Upload :size="14" aria-hidden="true" />
            <span>导入 .rmpack</span>
          </button>
          <button
            type="button"
            class="btn-secondary"
            :disabled="busy"
            @click="void handleImportModelPack(true)"
          >
            <FolderOpen :size="14" aria-hidden="true" />
            <span>选择模型目录</span>
          </button>
          <button
            type="button"
            class="btn-secondary"
            :disabled="busy"
            @click="void handleResetModelPack()"
          >
            <RotateCcw :size="14" aria-hidden="true" />
            <span>恢复默认</span>
          </button>
        </div>
      </template>
      <p v-else class="hint">本地 ONNX 消歧推理仅支持桌面端；浏览器端自动消费预推理或规则主选结果。</p>
    </section>

    <section class="pack-card" aria-labelledby="online-pack-heading">
      <div class="pack-card__head">
        <div class="pack-card__title">
          <Download :size="16" aria-hidden="true" />
          <h3 id="online-pack-heading">在线更新与快照获取</h3>
        </div>
        <button
          type="button"
          class="btn-secondary btn-compact"
          :disabled="busy"
          @click="void handleCheckUpdates()"
        >
          <RefreshCw :size="13" aria-hidden="true" />
          <span>检查可用包</span>
        </button>
      </div>
      <p class="hint">依据订阅档位或买断快照版本号签发短期预签名下载链接。</p>

      <div v-if="remoteOpen" class="remote-panel">
        <div class="remote-config">
          <input
            v-model="apiBaseInput"
            type="url"
            placeholder="控制面地址（默认 http://127.0.0.1:8787）"
            aria-label="控制面服务地址"
          />
          <template v-if="!hasAuthToken">
            <input
              v-model="gatewayTokenInput"
              type="password"
              placeholder="网关凭据（测试可用 dev:plus@example.com:plus）"
              aria-label="网关凭据"
            />
            <button
              type="button"
              class="btn-secondary btn-compact"
              :disabled="busy || !gatewayTokenInput.trim()"
              @click="void handleBackendLogin()"
            >登录</button>
          </template>
          <button
            v-else
            type="button"
            class="btn-secondary btn-compact"
            :disabled="busy"
            @click="handleBackendLogout"
          >退出凭据</button>
        </div>

        <p v-if="remoteCatalog" class="hint">
          当前权益：{{ remoteCatalog.userTier.toUpperCase() }}
          <template v-if="remoteCatalog.buyoutSnapshot"> · 买断快照 {{ remoteCatalog.buyoutSnapshot }}</template>
        </p>

        <ul v-if="remoteCatalog?.packs.length" class="remote-list">
          <li v-for="item in remoteCatalog.packs" :key="`${item.packId}-${item.version}-${item.snapshotVersion || ''}`">
            <div class="remote-item-info">
              <strong>{{ item.packId }} · v{{ item.version }}</strong>
              <span>
                {{ item.kind.toUpperCase() }} · {{ item.tier.toUpperCase() }}
                <template v-if="item.snapshotVersion"> · 快照 {{ item.snapshotVersion }}</template>
              </span>
            </div>
            <button
              type="button"
              class="btn-primary btn-compact"
              :disabled="busy || !item.entitled || (!isTauriRuntime && item.kind !== 'knowledge')"
              :title="item.entitled ? '获取预签名链接并安装' : '当前订阅档位或买断快照版本不足'"
              @click="void handleInstallRemote(item)"
            >
              <Download :size="13" aria-hidden="true" />
              <span>{{ item.entitled ? "安装" : "未授权" }}</span>
            </button>
          </li>
        </ul>
      </div>
    </section>

    <p v-if="noticeMsg" class="ok-line" role="status">{{ noticeMsg }}</p>
    <p v-if="errorMsg" class="err-line" role="alert">{{ errorMsg }}</p>
  </div>
</template>

<style scoped>
.packs-section { display: grid; gap: 12px; }
.pack-card { display: grid; gap: 10px; padding: 12px; border: 1px solid var(--border-color); border-radius: var(--radius-sm); background: var(--bg-card); min-width: 0; }
.pack-card__head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; }
.pack-card__title { display: inline-flex; align-items: center; gap: 7px; min-width: 0; color: var(--text-primary); }
.pack-card__title h3 { margin: 0; font-size: .88rem; }
.pack-badges { display: inline-flex; flex-wrap: wrap; gap: 6px; }
.badge { padding: 2px 8px; border-radius: 999px; font: 600 .7rem var(--font-ui); white-space: nowrap; }
.badge--free { background: color-mix(in srgb, #027a48 12%, transparent); color: #027a48; }
.badge--full { background: var(--accent-light); color: var(--accent-color); }
.badge--custom, .badge--neutral { background: var(--bg-secondary); color: var(--text-secondary); }
.meta-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 8px 14px; margin: 0; }
.meta-grid dt { color: var(--text-muted); font-size: .72rem; }
.meta-grid dd { margin: 2px 0 0; color: var(--text-primary); font-size: .8rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.mono { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-size: .76rem; }
.sig-line { display: inline-flex; align-items: center; gap: 5px; }
.digests-toggle { display: inline-flex; align-items: center; gap: 5px; justify-self: start; padding: 2px 0; border: 0; background: transparent; color: var(--text-secondary); font-size: .76rem; cursor: pointer; }
.digests-toggle:hover { color: var(--accent-color); }
.digest-list { display: grid; gap: 4px; margin: 0; padding: 8px 10px; border-radius: 6px; background: var(--bg-secondary); list-style: none; font-size: .74rem; }
.digest-list li { display: flex; align-items: center; justify-content: space-between; gap: 10px; color: var(--text-secondary); }
.digest-list code { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; color: var(--text-primary); }
.action-row { display: flex; flex-wrap: wrap; gap: 8px; }
.sr-only-input { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
.btn-primary, .btn-secondary { display: inline-flex; align-items: center; gap: 6px; height: 32px; padding: 0 11px; border-radius: 7px; font: 600 .78rem var(--font-ui); cursor: pointer; white-space: nowrap; }
.btn-primary { border: 1px solid var(--accent-color); background: var(--accent-light); color: var(--accent-color); }
.btn-secondary { border: 1px solid var(--border-color); background: var(--bg-secondary); color: var(--text-primary); }
.btn-compact { height: 28px; padding: 0 9px; font-size: .74rem; }
.btn-primary:disabled, .btn-secondary:disabled { opacity: .52; cursor: not-allowed; }
.hint { margin: 0; color: var(--text-secondary); font-size: .78rem; line-height: 1.45; }
.remote-panel { display: grid; gap: 8px; padding-top: 6px; border-top: 1px solid var(--border-color); }
.remote-config { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
.remote-config input { flex: 1 1 160px; min-width: 0; height: 30px; padding: 0 9px; border: 1px solid var(--border-color); border-radius: 6px; background: var(--bg-secondary); color: var(--text-primary); font-size: .76rem; }
.remote-list { display: grid; gap: 6px; margin: 0; padding: 0; list-style: none; }
.remote-list li { display: flex; align-items: center; justify-content: space-between; gap: 10px; min-width: 0; padding: 8px 10px; border: 1px solid var(--border-color); border-radius: 6px; background: var(--bg-secondary); }
.remote-item-info { display: grid; gap: 2px; min-width: 0; }
.remote-item-info strong { font-size: .8rem; color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.remote-item-info span { font-size: .72rem; color: var(--text-secondary); }
.ok-line { margin: 0; color: var(--accent-color); font-size: .78rem; }
.err-line { margin: 0; color: #b42318; font-size: .78rem; }
</style>
