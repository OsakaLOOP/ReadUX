import { createBackendApp } from "./app.mjs";
import { checkAndMaybeDispatchColab } from "./colab_dispatcher.mjs";

const port = Number(process.env.PORT ?? process.env.READUX_API_PORT ?? 8787);
const host = process.env.HOST ?? "127.0.0.1";
const cronIntervalMs = Number(process.env.COLAB_CRON_INTERVAL_MS ?? 15 * 60 * 1000);

const config = {
  dbPath: process.env.READUX_SERVER_DB ?? "data/server-control.sqlite",
  colabBatchDir: process.env.COLAB_BATCH_DIR ?? "data/colab-batches",
  staticFrozenDir: process.env.STATIC_FROZEN_DIR ?? "public/frozen-v1",
};

const { server, db } = createBackendApp(config);

server.listen(port, host, () => {
  console.log(`[ReadUX Control Plane] listening on http://${host}:${port} (admin: /admin)`);
});

// 定时检查并切分 Colab 队列（即使未满阈值，到点也汇总入库以保证 SLA）
const cronTimer = setInterval(() => {
  checkAndMaybeDispatchColab(db, config, "cron").catch((err) => {
    console.error("[ReadUX Control Plane] Colab cron error:", err);
  });
}, cronIntervalMs);
cronTimer.unref();

process.on("SIGINT", () => {
  clearInterval(cronTimer);
  server.close(() => {
    db.close();
    process.exit(0);
  });
});
