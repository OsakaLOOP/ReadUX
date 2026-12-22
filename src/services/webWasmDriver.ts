/**
 * Web WASM 驱动层统一导出门面（拆分实现位于 `src/services/webWasm/`）。
 */

export type {
  DevResourcesSummary,
  ParagraphFingerprintDto,
  SimhashAdvisoryReport,
  WebMountedDict,
} from "./webWasm/types";

export {
  getMountedDictsSnapshot,
  getWasmStatusSnapshot,
  subscribeWebDriver,
  subscribeWebSessionUpdates,
} from "./webWasm/stateStore";

export {
  ensureDevUnidicLoaded,
  ensureWasmReady,
  fetchDevResourcesSummary,
  installWebKnowledgePackBytes,
  loadDevUnidic,
  mountDevKdict,
  resetWebKnowledgePack,
  unmountKdict,
  uploadKdictFile,
} from "./webWasm/workerPool";

export {
  getBookAdvisory,
  submitBookMissingToColabQueue,
} from "./webWasm/frozenStore";

export {
  importBookBytes,
  importBookFile,
  importDevEpubBook,
  syncWebStateWithBackend,
  webNlpRequest,
  webReaderRequest,
} from "./webWasm/router";
