"""Phase 5 端到端云端流式推理（25,000+ tok/s）Mock SSE 压力回归测试脚本。

使用冻结的《涼宮ハルヒの憂鬱》ja_ginza_bert_large SourceArtifact 启动本地 HTTP SSE 服务，
按 25,000 tok/s（或全速突发）流式下发，验证：
1. ExternalSourceProvider (CloudSseInferenceClient) 首屏微批 + 后台大批 + SSE 流式解析；
2. /reprioritize 翻页重排控制帧通道；
3. 有界背压通道 + 多核本地后处理（UniDic + Unify + Lookup）端到端吞吐、延迟与零错误。
"""

import argparse
import gzip
import http.server
import json
import os
import socketserver
import subprocess
import threading
import time
from pathlib import Path

from cargo_target import resolve_cargo_target_dir

ROOT = Path(__file__).resolve().parents[1]
TARGET_DIR = resolve_cargo_target_dir(ROOT)
DEFAULT_BINARY = TARGET_DIR / ("release/readux-nlp.exe" if os.name == "nt" else "release/readux-nlp")
DEFAULT_BUNDLE = Path(os.environ.get("READUX_BENCH_BUNDLE") or (ROOT / "data/ginza_bert_frozen.jsonl.gz"))
BOOK_ID = "50e15d24f7d8066013aefddcdf29751c"


def load_artifacts_map(bundle_path: Path, max_records: int = 0) -> dict[str, dict]:
    artifacts: dict[str, dict] = {}
    mini = Path(
        r"C:\Users\WRH\.gemini\antigravity\brain\b687b4f5-1734-4d61-98fd-3a52e6db732d\scratch\bench_env\haruhi_first10.jsonl.gz"
    )
    src = mini if (mini.is_file() and max_records <= 10) else bundle_path
    with gzip.open(src, "rt", encoding="utf-8") as fin:
        fin.readline()
        for line in fin:
            obj = json.loads(line)
            art = obj["artifact"]
            artifacts[art["text_sha256"]] = art
            if max_records > 0 and src == mini and len(artifacts) >= max_records:
                break
    return artifacts


def start_mock_sse_server(artifacts: dict[str, dict], target_tok_per_sec: float):
    reprioritize_events: list[dict] = []

    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, fmt, *args):
            pass

        def do_POST(self):
            length = int(self.headers.get("Content-Length", "0"))
            raw = self.rfile.read(length)
            body = json.loads(raw.decode("utf-8"))

            if self.path.endswith("/reprioritize"):
                reprioritize_events.append(body)
                resp = b'{"ok":true}'
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(resp)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(resp)
                return

            units = body.get("units", [])
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream; charset=utf-8")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.end_headers()

            sent_tokens = 0
            t0 = time.perf_counter()
            for u in units:
                art = artifacts.get(u["text_sha256"])
                if not art:
                    continue
                if target_tok_per_sec > 0:
                    sent_tokens += len(art.get("nodes", []))
                    expected_sec = sent_tokens / target_tok_per_sec
                    remain = expected_sec - (time.perf_counter() - t0)
                    if remain > 0.001:
                        time.sleep(remain)
                frame = {
                    "unit_index": u["unit_index"],
                    "unit_id": u["unit_id"],
                    "text_sha256": u["text_sha256"],
                    "artifact": art,
                }
                chunk = f"data: {json.dumps(frame, ensure_ascii=False)}\n\n".encode("utf-8")
                self.wfile.write(chunk)
                self.wfile.flush()
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()

    class ThreadedTCPServer(socketserver.ThreadingMixIn, socketserver.TCPServer):
        allow_reuse_address = True
        daemon_threads = True

    server = ThreadedTCPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server, port, reprioritize_events


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--bundle", type=Path, default=DEFAULT_BUNDLE)
    parser.add_argument("--units", type=int, default=10)
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--channel-cap", type=int, default=16)
    parser.add_argument("--rate-tok-s", type=float, default=25000.0)
    args = parser.parse_args()

    artifacts = load_artifacts_map(args.bundle, max_records=args.units)
    server, port, reprioritize_events = start_mock_sse_server(artifacts, args.rate_tok_s)
    url = f"http://127.0.0.1:{port}/stream"

    bench_data = Path(
        r"C:\Users\WRH\.gemini\antigravity\brain\b687b4f5-1734-4d61-98fd-3a52e6db732d\scratch\bench_env\data"
    )
    env = os.environ.copy()
    if bench_data.is_dir():
        env["READUX_DATA_DIR"] = str(bench_data)
        env["READUX_FROZEN_STORE"] = str(bench_data / "frozen-sources.sqlite")

    try:
        res = subprocess.run(
            [
                str(args.binary),
                "bench-stream",
                "--url",
                url,
                "--book-id",
                BOOK_ID,
                "--max-units",
                str(args.units),
                "--workers",
                str(args.workers),
                "--channel-cap",
                str(args.channel_cap),
            ],
            cwd=str(ROOT),
            env=env,
            check=True,
            capture_output=True,
            text=True,
            encoding="utf-8",
        )
        result = json.loads(res.stdout)
        result["reprioritize_received"] = len(reprioritize_events)
        result["mock_sse_rate_tok_s"] = args.rate_tok_s
        print(json.dumps(result, ensure_ascii=False, indent=2))
        assert result["units_processed"] == args.units, f"预期处理 {args.units} 单元，实际 {result['units_processed']}"
        assert result["reprioritize_received"] >= 1, "翻页重排控制帧未被服务端接收"
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    main()
