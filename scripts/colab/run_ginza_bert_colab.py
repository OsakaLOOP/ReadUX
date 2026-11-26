"""Google Colab (L4 / A100 / T4) 批量生成 GiNZA-BERT SourceArtifact 冻结包，含异步流水线与细粒度性能观测。"""
from __future__ import annotations

import argparse
from collections import deque
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
import gc
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import threading
import time

# 启用可扩展显存段，避免可变微桶长度导致 PyTorch CUDACachingAllocator 碎片化 OOM
os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "expandable_segments:True")

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

from nlp_adapters import build_ginza_manifest, doc_to_source_artifact

try:
    import orjson as _orjson

    def _dumps_compact(obj) -> str:
        return _orjson.dumps(obj).decode("utf-8")
except ImportError:
    def _dumps_compact(obj) -> str:
        return json.dumps(obj, ensure_ascii=False, separators=(",", ":"))


def open_text_read(path: Path):
    with path.open("rb") as f:
        magic = f.read(2)
    if magic == b"\x1f\x8b":
        return gzip.open(path, "rt", encoding="utf-8")
    return path.open("r", encoding="utf-8")


def open_text_write(path: Path, compress: bool | None = None):
    path.parent.mkdir(parents=True, exist_ok=True)
    use_gzip = path.name.endswith((".gz", ".gz.tmp")) if compress is None else compress
    if use_gzip:
        return gzip.open(path, "wt", encoding="utf-8", compresslevel=6)
    return path.open("w", encoding="utf-8")


def _probe_gpu_via_smi() -> tuple[str, float] | None:
    try:
        out = subprocess.check_output(
            ["nvidia-smi", "--query-gpu=name,memory.total", "--format=csv,noheader,nounits"],
            encoding="utf-8",
            timeout=2,
        ).strip().splitlines()[0]
        name, mem_mib = [p.strip() for p in out.split(",")]
        return name, float(mem_mib) / 1024.0
    except Exception:
        return None


def detect_hardware_preset(batch_arg: str, items_arg: str, workers_arg: str, char_budget_arg: str, inflight_arg: str):
    cpu_count = os.cpu_count() or 4
    # 优先通过 nvidia-smi 查询型号与显存，避免在 Linux fork 前提前初始化 CUDA 上下文
    smi = _probe_gpu_via_smi()
    if smi is not None:
        name, vram_gb = smi
    else:
        import torch
        if not torch.cuda.is_available():
            return {
                "device_name": "cpu",
                "vram_gb": 0.0,
                "cpu_count": cpu_count,
                "batch_size": 8 if batch_arg == "auto" else int(batch_arg),
                "max_batch_items": 4096 if items_arg == "auto" else int(items_arg),
                "char_budget": 16000 if char_budget_arg == "auto" else int(char_budget_arg),
                "workers": 1 if workers_arg == "auto" else int(workers_arg),
                "in_flight": 1 if inflight_arg == "auto" else int(inflight_arg),
            }
        props = torch.cuda.get_device_properties(0)
        vram_gb = props.total_memory / (1024**3)
        name = props.name

    if vram_gb >= 36:
        # A100 40GB / 80GB
        p_batch, p_items, p_chars, p_workers, p_flight = 128, 32768, 96000, min(12, max(2, cpu_count - 2)), 3
    elif vram_gb >= 20:
        # L4 24GB（6 物理核 12 线程：控制单批上限避免长文集中时显存碎片与拼批 OOM）
        p_batch, p_items, p_chars, p_workers, p_flight = 96, 24576, 48000, min(7, max(2, cpu_count - 2)), 2
    elif vram_gb >= 14:
        # T4 16GB
        p_batch, p_items, p_chars, p_workers, p_flight = 48, 12288, 32000, min(4, max(1, cpu_count - 1)), 2
    else:
        p_batch, p_items, p_chars, p_workers, p_flight = 16, 4096, 16000, min(2, max(1, cpu_count - 1)), 2

    return {
        "device_name": name,
        "vram_gb": round(vram_gb, 2),
        "cpu_count": cpu_count,
        "batch_size": p_batch if batch_arg == "auto" else int(batch_arg),
        "max_batch_items": p_items if items_arg == "auto" else int(items_arg),
        "char_budget": p_chars if char_budget_arg == "auto" else int(char_budget_arg),
        "workers": p_workers if workers_arg == "auto" else int(workers_arg),
        "in_flight": p_flight if inflight_arg == "auto" else int(inflight_arg),
    }


def _read_rss_mib() -> float | None:
    try:
        import resource
        rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        return round(rss / 1024.0, 2) if sys.platform != "darwin" else round(rss / (1024.0**2), 2)
    except Exception:
        return None


def _sample_nvidia_smi() -> dict | None:
    try:
        out = subprocess.check_output(
            [
                "nvidia-smi",
                "--query-gpu=utilization.gpu,utilization.memory,memory.used,memory.total,power.draw,temperature.gpu",
                "--format=csv,noheader,nounits",
            ],
            encoding="utf-8",
            timeout=2,
        ).strip().splitlines()[0]
        parts = [p.strip() for p in out.split(",")]
        return {
            "gpu_util_pct": float(parts[0]),
            "mem_util_pct": float(parts[1]),
            "vram_used_mib": float(parts[2]),
            "vram_total_mib": float(parts[3]),
            "power_w": float(parts[4]) if parts[4] != "[N/A]" else None,
            "temp_c": float(parts[5]) if parts[5] != "[N/A]" else None,
        }
    except Exception:
        return None


class GpuSampler:
    def __init__(self, interval: float = 1.0):
        self.interval = interval
        self.samples: list[dict] = []
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._run, daemon=True)

    def start(self):
        self._thread.start()

    def _run(self):
        while not self._stop.is_set():
            snap = _sample_nvidia_smi()
            if snap:
                snap["ts"] = time.perf_counter()
                self.samples.append(snap)
            self._stop.wait(self.interval)

    def stop(self) -> dict:
        self._stop.set()
        self._thread.join(timeout=2.0)
        if not self.samples:
            return {}
        return {
            "sample_count": len(self.samples),
            "gpu_util_avg_pct": round(statistics.mean(s["gpu_util_pct"] for s in self.samples), 1),
            "gpu_util_max_pct": max(s["gpu_util_pct"] for s in self.samples),
            "mem_util_avg_pct": round(statistics.mean(s["mem_util_pct"] for s in self.samples), 1),
            "vram_used_max_mib": max(s["vram_used_mib"] for s in self.samples),
            "vram_total_mib": self.samples[0]["vram_total_mib"],
        }


def load_ginza_gpu(model_name: str, precision: str, max_batch_items: int, dictionary: Path | None):
    import spacy
    import sudachipy
    import torch
    from thinc.api import set_gpu_allocator

    os.environ["TOKENIZERS_PARALLELISM"] = "false"
    if torch.cuda.is_available():
        torch.backends.cuda.matmul.allow_tf32 = True
        set_gpu_allocator("pytorch")
        spacy.require_gpu(0)
        torch.cuda.reset_peak_memory_stats()
    else:
        spacy.require_cpu()

    nlp = spacy.load(model_name)
    execution = {
        "device": torch.cuda.get_device_name(0) if torch.cuda.is_available() else "cpu",
        "precision": precision,
        "max_batch_items": max_batch_items,
    }
    manifest, dict_path = build_ginza_manifest(
        nlp, model_name, dictionary_path=dictionary, execution=execution
    )
    nlp.tokenizer.tokenizer = sudachipy.Dictionary(dict=str(dict_path)).create(
        mode=nlp.tokenizer.split_mode or "A"
    )

    if "transformer" in nlp.pipe_names and torch.cuda.is_available():
        transformer = nlp.get_pipe("transformer")
        transformer.cfg["max_batch_items"] = max_batch_items
        hf = transformer.model.transformer
        if precision in ("fp16", "bf16"):
            if precision == "fp16":
                hf.half()
            else:
                hf.bfloat16()

            def output_float32(module, inputs, output):
                output["last_hidden_state"] = output.last_hidden_state.float()
                return output

            hf.register_forward_hook(output_float32)

    return nlp, manifest


def load_input_units(input_path: Path):
    units = []
    book_units = []
    seen = set()
    with open_text_read(input_path) as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            item = json.loads(line)
            kind = item.get("kind", "unit")
            if kind == "unit":
                text = item["text"]
                sha = item.get("text_sha256") or hashlib.sha256(text.encode("utf-8")).hexdigest()
                if sha not in seen:
                    seen.add(sha)
                    units.append((sha, text))
            elif kind == "book_unit":
                book_units.append(item)
    return units, book_units


def load_completed_from_checkpoint(checkpoint_path: Path, output_path: Path):
    completed: dict[str, str] = {}
    for candidate in (output_path, checkpoint_path):
        if not candidate.is_file():
            continue
        with open_text_read(candidate) as f:
            for line in f:
                trimmed = line.strip()
                if not trimmed:
                    continue
                try:
                    record = json.loads(trimmed)
                except json.JSONDecodeError:
                    continue
                if record.get("kind") == "source_artifact":
                    art = record.get("artifact") or {}
                    sha = art.get("text_sha256")
                    if sha:
                        completed[sha] = trimmed
                elif record.get("schema") == "readux.source-analysis.v1":
                    sha = record.get("text_sha256")
                    if sha:
                        completed[sha] = json.dumps(
                            {"kind": "source_artifact", "artifact": record},
                            ensure_ascii=False,
                            separators=(",", ":"),
                        )
    return completed


def length_sorted_batches(items: list[tuple[str, str]], batch_size: int, char_budget: int):
    sorted_items = sorted(items, key=lambda x: len(x[1]))
    batch = []
    chars = 0
    for item in sorted_items:
        length = len(item[1])
        if batch and (len(batch) >= batch_size or chars + length > char_budget):
            yield batch
            batch = []
            chars = 0
        batch.append(item)
        chars += length
    if batch:
        yield batch


# --- 并行 CPU 解码辅助（每个分块仅传自身切片，避免冗余 IPC 拷贝） ---
_WORKER_NLP = None
_WORKER_MANIFEST = None
_WORKER_SHM_CACHE = {}


def _init_cpu_worker(model_name: str, manifest: dict, dict_path: str):
    global _WORKER_NLP, _WORKER_MANIFEST
    for key in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS"):
        os.environ[key] = "1"
    import spacy
    import sudachipy

    spacy.require_cpu()
    nlp = spacy.load(model_name, exclude=["transformer"])
    nlp.tokenizer.tokenizer = sudachipy.Dictionary(dict=dict_path).create(
        mode=nlp.tokenizer.split_mode or "A"
    )
    _WORKER_NLP = nlp
    _WORKER_MANIFEST = manifest


def _open_worker_shm(shm_name: str, shape: tuple[int, ...]):
    from multiprocessing import shared_memory
    import numpy as np

    cached = _WORKER_SHM_CACHE.get(shm_name)
    if cached is None:
        shm = shared_memory.SharedMemory(name=shm_name)
        arr = np.ndarray(shape, dtype="float32", buffer=shm.buf)
        _WORKER_SHM_CACHE[shm_name] = (shm, arr)
        return arr
    return cached[1]


def _decode_cpu_chunk(records, chunk_or_shm, morph, manifest_override=None):
    import numpy as np
    from spacy.tokens import Doc
    from thinc.api import Model, NumpyOps

    t_total = time.perf_counter()
    nlp = _WORKER_NLP
    manifest = manifest_override or _WORKER_MANIFEST

    t0 = time.perf_counter()
    docs = []
    for data, user_data in records:
        doc = Doc(nlp.vocab).from_bytes(data)
        doc.user_data.update(user_data)
        docs.append(doc)
    unpack_s = time.perf_counter() - t0

    count = sum(map(len, docs))
    stage_s = {"unpack_s": unpack_s}
    for name in ("parser", "ner"):
        st = time.perf_counter()
        component = nlp.get_pipe(name)
        model = component.model
        tok2vec = model.layers[0]
        lower = model.layers[1]
        flat = np.zeros((count, lower.get_dim("nI")), dtype="float32")
        model._layers[0] = Model(
            "prepared_tokens", lambda m, x, is_train: (flat, lambda d: []), ops=NumpyOps()
        )
        original_forward = lower._func
        spec = chunk_or_shm[name]
        if isinstance(spec, tuple):
            shm_name, full_shape, tok_offset, tok_count = spec
            base = _open_worker_shm(shm_name, full_shape)
            prepared = np.concatenate([base[:1], base[tok_offset + 1 : tok_offset + tok_count + 1]])
        else:
            prepared = spec
        lower._func = lambda m, x, is_train: (prepared, lambda d: [])
        try:
            component.set_annotations(docs, component.predict(docs))
        finally:
            lower._func = original_forward
            model._layers[0] = tok2vec
        stage_s[f"{name}_s"] = time.perf_counter() - st

    st = time.perf_counter()
    nlp.get_pipe("morphologizer").set_annotations(docs, morph)
    for name in ("compound_splitter", "bunsetu_recognizer"):
        component = nlp.get_pipe(name)
        docs = [component(doc) for doc in docs]
    stage_s["morph_bunsetsu_s"] = time.perf_counter() - st

    st = time.perf_counter()
    lines = []
    tokens = 0
    for doc in docs:
        tokens += len(doc)
        artifact = doc_to_source_artifact(doc, manifest, text=doc.text)
        lines.append(
            (
                artifact["text_sha256"],
                _dumps_compact({"kind": "source_artifact", "artifact": artifact}),
            )
        )
    stage_s["artifact_json_s"] = time.perf_counter() - st
    stage_s["worker_total_s"] = time.perf_counter() - t_total
    return lines, tokens, stage_s


def can_use_parallel_decode(nlp, workers: int) -> bool:
    if workers <= 1 or os.name == "nt":
        return False
    for name in ("parser", "ner"):
        if name not in nlp.pipe_names:
            return False
        comp = nlp.get_pipe(name)
        if comp.model.attrs.get("has_upper") or comp.model.attrs.get("unseen_classes"):
            return False
    return "transformer" in nlp.pipe_names


def can_use_fused_transformer(nlp) -> bool:
    """检查模型结构是否支持零切片融合前向（跳过 split_by_doc 并复用单次池化特征）。"""
    for name in ("transformer", "parser", "ner", "morphologizer"):
        if name not in nlp.pipe_names:
            return False
    trf_m = nlp.get_pipe("transformer").model
    if not getattr(trf_m, "layers", None) or "get_spans" not in getattr(trf_m, "attrs", {}):
        return False
    for name in ("parser", "ner"):
        l0 = nlp.get_pipe(name).model.layers[0]
        if len(getattr(l0, "layers", [])) != 3:
            return False
        if l0.layers[1].name != "list2array" or l0.layers[2].name != "linear":
            return False
    morph_m = nlp.get_pipe("morphologizer").model
    if (
        len(getattr(morph_m, "layers", [])) != 2
        or len(getattr(morph_m.layers[0], "layers", [])) != 2
        or len(getattr(morph_m.layers[1], "layers", [])) != 1
    ):
        return False
    pooling = morph_m.layers[0].layers[1].layers[0]
    return pooling.name == "reduce_mean" and not pooling.param_names


def _empty_metrics(mode: str, preset: dict, unit_count: int) -> dict:
    return {
        "mode": mode,
        "preset": preset,
        "units_target": unit_count,
        "units_done": 0,
        "tokens_done": 0,
        "batches": 0,
        "wall_seconds": 0.0,
        "tokenizer_seconds": 0.0,
        "gpu_bert_seconds": 0.0,
        "gpu_heads_seconds": 0.0,
        "gpu_compute_seconds": 0.0,
        "d2h_seconds": 0.0,
        "doc_serialize_seconds": 0.0,
        "ipc_submit_seconds": 0.0,
        "cpu_wait_seconds": 0.0,
        "checkpoint_io_seconds": 0.0,
        "transfer_bytes": 0,
        "worker_stage_seconds": {
            "unpack_s": 0.0,
            "parser_s": 0.0,
            "ner_s": 0.0,
            "morph_bunsetsu_s": 0.0,
            "artifact_json_s": 0.0,
            "worker_total_s": 0.0,
        },
        "batch_logs": [],
    }


def run_pipe_mode(nlp, manifest: dict, pending: list[tuple[str, str]], batch_size: int, char_budget: int, metrics: dict, on_batch):
    import torch

    use_cuda = torch.cuda.is_available()
    for batch in length_sorted_batches(pending, batch_size, char_budget):
        texts = [text for _, text in batch]
        t0 = time.perf_counter()
        if use_cuda:
            torch.cuda.synchronize()
        with torch.inference_mode():
            docs = list(nlp.pipe(texts, batch_size=len(texts)))
        if use_cuda:
            torch.cuda.synchronize()
        pipe_s = time.perf_counter() - t0
        per_doc_ms = (pipe_s * 1000.0) / max(1, len(docs))

        t_ser = time.perf_counter()
        records_out = []
        batch_tokens = 0
        for (sha, text), doc in zip(batch, docs):
            batch_tokens += len(doc)
            artifact = doc_to_source_artifact(doc, manifest, text=text, elapsed_ms=per_doc_ms)
            records_out.append(
                (
                    sha,
                    json.dumps(
                        {"kind": "source_artifact", "artifact": artifact},
                        ensure_ascii=False,
                        separators=(",", ":"),
                    ),
                )
            )
        ser_s = time.perf_counter() - t_ser
        metrics["gpu_compute_seconds"] += pipe_s
        metrics["worker_stage_seconds"]["artifact_json_s"] += ser_s
        metrics["batches"] += 1
        on_batch(records_out, batch_tokens, {"pipe_s": round(pipe_s, 4), "ser_s": round(ser_s, 4)})


class _SharedSlot:
    def __init__(self, shapes: dict[str, tuple[int, ...]], capacity: int):
        from multiprocessing import shared_memory
        import cupy as cp
        import numpy as np

        self.capacity = capacity
        self.shms = {}
        self.names = {}
        self.host = {}
        self.registered = []
        try:
            for name, dims in shapes.items():
                shape = (capacity + 1, *dims)
                nbytes = int(np.prod(shape)) * 4
                shm = shared_memory.SharedMemory(create=True, size=nbytes)
                self.shms[name] = shm
                self.names[name] = shm.name
                arr = np.ndarray(shape, dtype="float32", buffer=shm.buf)
                self.host[name] = arr
                try:
                    cp.cuda.runtime.hostRegister(arr.ctypes.data, arr.nbytes, 0)
                    self.registered.append((arr.ctypes.data,))
                except Exception:
                    pass
        except BaseException:
            self.close()
            raise

    def close(self):
        try:
            import cupy as cp
            for (ptr,) in self.registered:
                try:
                    cp.cuda.runtime.hostUnregister(ptr)
                except Exception:
                    pass
        except Exception:
            pass
        self.registered.clear()
        self.host.clear()
        for shm in self.shms.values():
            try:
                shm.close()
            except Exception:
                pass
            try:
                shm.unlink()
            except Exception:
                pass
        self.shms.clear()


def _create_shared_slots(nlp, capacity: int, slot_count: int) -> tuple[list[_SharedSlot], object | None]:
    if os.name == "nt" or not Path("/dev/shm").is_dir():
        return [], None
    try:
        import cupy as cp
        import numpy as np

        shapes = {
            name: tuple(nlp.get_pipe(name).model.layers[1].get_dim(dim) for dim in ("nF", "nO", "nP"))
            for name in ("parser", "ner")
        }
        per_slot = sum(int(np.prod((capacity + 1, *dims))) * 4 for dims in shapes.values())
        free_shm = shutil.disk_usage("/dev/shm").free
        if free_shm < per_slot * slot_count * 1.1 + 512 * 1024 * 1024:
            return [], None
        slots = []
        try:
            for _ in range(slot_count):
                slots.append(_SharedSlot(shapes, capacity))
            copy_stream = cp.cuda.Stream(non_blocking=True)
            return slots, copy_stream
        except BaseException:
            for s in slots:
                s.close()
            return [], None
    except Exception:
        return [], None


def _build_compact_buckets(wp, align):
    import numpy as np

    n_spans, l_max = wp.input_ids.shape
    span_lens = wp.attention_mask.sum(axis=1).astype(np.int64)
    nonpad_starts = np.cumsum(np.concatenate([[0], span_lens[:-1]]))
    total_nonpad = int(span_lens.sum())

    old_idx = align.data.astype(np.int64).reshape(-1)
    span_idx = old_idx // l_max
    pos_in_span = old_idx % l_max
    align_compact_data = (nonpad_starts[span_idx] + pos_in_span).astype(align.data.dtype).reshape(-1, 1)

    # 按 span 长度排序并打入紧凑微桶，消除长短句混批带来的 ~43% padding 算力浪费
    order = np.argsort(span_lens, kind="mergesort")
    buckets = []
    start = 0
    while start < len(order):
        end = min(len(order), start + 128)
        base_len = int(span_lens[order[start]])
        cur_end = start + 1
        while cur_end < end:
            cur_len = int(span_lens[order[cur_end]])
            if (cur_end - start + 1) * cur_len > 16384:
                break
            if cur_len - base_len > 24 and (cur_end - start) >= 48:
                break
            cur_end += 1
        b_idx = order[start:cur_end]
        b_len = int(span_lens[b_idx].max())
        b_ids = np.ascontiguousarray(wp.input_ids[b_idx, :b_len])
        b_mask = np.ascontiguousarray(wp.attention_mask[b_idx, :b_len])
        b_tt = np.ascontiguousarray(wp.token_type_ids[b_idx, :b_len]) if wp.token_type_ids is not None else None
        dest = np.concatenate([np.arange(nonpad_starts[i], nonpad_starts[i] + span_lens[i]) for i in b_idx])
        buckets.append((b_ids, b_mask, b_tt, dest))
        start = cur_end
    return buckets, total_nonpad, align_compact_data, align.lengths


def _tokenize_and_bucket(nlp_obj, hf_tok, get_spans, max_items: int, batch_texts: list[str], serialize_docs: bool):
    import spacy_transformers.layers.transformer_model as tm
    from spacy_transformers.pipeline_component import batch_by_length

    get_align_offsets = getattr(tm, "get_alignment_via_offset_mapping", None)
    docs = list(nlp_obj.tokenizer.pipe(batch_texts))
    subbatches = list(batch_by_length(docs, max_items))
    ordered_docs = []
    prepared_subs = []
    for indices in subbatches:
        subdocs = [docs[i] for i in indices]
        ordered_docs.extend(subdocs)
        sub_lengths = [len(d) for d in subdocs]
        if any(sub_lengths):
            nested = get_spans(subdocs)
            flat = [s for ds in nested for s in ds]
            if flat:
                enc = tm.huggingface_tokenize(hf_tok, [s.text for s in flat])
                wp = tm.WordpieceBatch.from_batch_encoding(enc)
                if "offset_mapping" in enc and get_align_offsets is not None:
                    align = get_align_offsets(flat, enc["offset_mapping"])
                else:
                    align = tm.get_alignment(flat, wp.strings, hf_tok.all_special_tokens)
                wp, align = tm.truncate_oversize_splits(wp, align, hf_tok.model_max_length)
                buckets, total_nonpad, align_data, align_lengths = _build_compact_buckets(wp, align)
                prepared_subs.append((buckets, total_nonpad, align_data, align_lengths, sub_lengths))
            else:
                prepared_subs.append((None, 0, None, None, sub_lengths))
        else:
            prepared_subs.append((None, 0, None, None, sub_lengths))
    doc_lengths = [len(d) for d in ordered_docs]
    if serialize_docs:
        out_docs = [(d.to_bytes(exclude=["user_data"]), d.user_data) for d in ordered_docs]
    else:
        out_docs = ordered_docs
    return out_docs, doc_lengths, prepared_subs


_PREP_NLP = None
_PREP_HF_TOK = None
_PREP_GET_SPANS = None
_PREP_MAX_ITEMS = 49152


def _init_prep_worker(trf_name: str, tok_cfg: dict, window: int, stride: int, max_items: int):
    global _PREP_NLP, _PREP_HF_TOK, _PREP_GET_SPANS, _PREP_MAX_ITEMS
    from functools import partial
    from spacy_transformers.span_getters import get_strided_spans
    from transformers import AutoTokenizer

    os.environ["TOKENIZERS_PARALLELISM"] = "false"
    _PREP_NLP = _WORKER_NLP
    _PREP_HF_TOK = AutoTokenizer.from_pretrained(trf_name, **tok_cfg)
    _PREP_GET_SPANS = partial(get_strided_spans, window=window, stride=stride)
    _PREP_MAX_ITEMS = max_items


def _prep_batch_worker(batch_texts: list[str]):
    return _tokenize_and_bucket(_PREP_NLP, _PREP_HF_TOK, _PREP_GET_SPANS, _PREP_MAX_ITEMS, batch_texts, serialize_docs=True)


def _create_pre_cuda_pools(model_name: str, dictionary: Path | None, workers: int, max_items: int):
    """在父进程初始化任何 CUDA 上下文之前用 fork 派生工作池，共享只读词表与权重页。"""
    global _WORKER_NLP
    if os.name == "nt" or workers <= 1:
        return None, None, None
    try:
        from multiprocessing import get_context
        import spacy
        import sudachidict_core
        import sudachipy
        from thinc.api import Config

        spacy.require_cpu()
        nlp_cpu = spacy.load(model_name, exclude=["transformer"])
        dict_path = (
            Path(dictionary).resolve()
            if dictionary
            else Path(sudachidict_core.__file__).parent / "resources/system.dic"
        )
        nlp_cpu.tokenizer.tokenizer = sudachipy.Dictionary(dict=str(dict_path)).create(
            mode=nlp_cpu.tokenizer.split_mode or "A"
        )
        pkg = spacy.util.get_package_path(model_name)
        cfg = Config().from_disk(next(pkg.rglob("config.cfg")))
        trf_m_cfg = cfg["components"]["transformer"]["model"]
        trf_name = trf_m_cfg["name"]
        tok_cfg = {k: v for k, v in dict(trf_m_cfg.get("tokenizer_config", {})).items() if k != "tokenizer_class"}
        span_cfg = dict(trf_m_cfg.get("get_spans", {}))
        if span_cfg.get("@span_getters") != "spacy-transformers.strided_spans.v1":
            return None, None, None
        window = int(span_cfg.get("window", 128))
        stride = int(span_cfg.get("stride", 96))

        for key in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS"):
            os.environ[key] = "1"
        _WORKER_NLP = nlp_cpu
        ctx = get_context("fork")
        worker_pool = ProcessPoolExecutor(max_workers=workers, mp_context=ctx)
        prep_pool = ProcessPoolExecutor(
            max_workers=2,
            mp_context=ctx,
            initializer=_init_prep_worker,
            initargs=(trf_name, tok_cfg, window, stride, max_items),
        )
        return worker_pool, prep_pool, nlp_cpu
    except Exception as exc:
        print(f"[提示] 预派生 fork 工作池回退至标准模式：{exc}", flush=True)
        _WORKER_NLP = None
        return None, None, None


def run_parallel_mode(
    nlp,
    manifest: dict,
    model_name: str,
    dict_path: Path,
    pending: list[tuple[str, str]],
    batch_size: int,
    char_budget: int,
    workers: int,
    in_flight_limit: int,
    metrics: dict,
    on_batch,
    pre_worker_pool=None,
    pre_prep_pool=None,
):
    from contextlib import nullcontext
    from multiprocessing import get_context
    import numpy as np
    import torch

    use_cuda = torch.cuda.is_available()
    transformer = nlp.get_pipe("transformer")
    morphologizer = nlp.get_pipe("morphologizer")
    fused = can_use_fused_transformer(nlp)
    batches = list(length_sorted_batches(pending, batch_size, char_budget))

    if fused:
        from thinc.api import torch2xp
        from thinc.types import Ragged
        from spacy_transformers.align import apply_alignment

        trf_model = transformer.model
        hf_tok = trf_model.tokenizer
        get_spans = trf_model.attrs["get_spans"]
        hf_model = trf_model.transformer
        hf_model.eval()
        trf_hidden = int(hf_model.config.hidden_size)
        parser_m = nlp.get_pipe("parser").model
        ner_m = nlp.get_pipe("ner").model
        morph_m = morphologizer.model
        pooling = morph_m.layers[0].layers[1].layers[0]
        ops = parser_m.ops
        max_items = transformer.cfg.get("max_batch_items", 49152)

    def prepare_batch_local(batch):
        texts = [text for _, text in batch]
        if not fused:
            docs = list(nlp.tokenizer.pipe(texts))
            return docs, [len(d) for d in docs], None
        return _tokenize_and_bucket(nlp, hf_tok, get_spans, max_items, texts, serialize_docs=False)

    slot_capacity = max(65536, int(char_budget * 0.9)) if use_cuda else 0
    all_slots, copy_stream = (
        _create_shared_slots(nlp, slot_capacity, max(2, in_flight_limit + 1))
        if use_cuda
        else ([], None)
    )
    free_slots = deque(all_slots)
    manifest_clean = json.loads(json.dumps(manifest, ensure_ascii=False))
    use_external_prep = fused and pre_prep_pool is not None
    use_external_workers = pre_worker_pool is not None

    try:
        tok_ctx = nullcontext(pre_prep_pool) if use_external_prep else ThreadPoolExecutor(max_workers=1, thread_name_prefix="sudachi-tok")
        pool_ctx = (
            nullcontext(pre_worker_pool)
            if use_external_workers
            else ProcessPoolExecutor(
                max_workers=workers,
                mp_context=get_context("spawn"),
                initializer=_init_cpu_worker,
                initargs=(model_name, manifest_clean, str(dict_path)),
            )
        )
        with (
            tok_ctx as tok_pool,
            ThreadPoolExecutor(max_workers=1, thread_name_prefix="host-handoff") as handoff_pool,
            pool_ctx as pool,
        ):
            if not use_external_workers:
                warmup_futs = [pool.submit(time.sleep, 0.05) for _ in range(workers)]
                for f in warmup_futs:
                    f.result()

            def _submit_prep(b):
                if use_external_prep:
                    return tok_pool.submit(_prep_batch_worker, [t for _, t in b])
                return tok_pool.submit(prepare_batch_local, b)

            prep_ahead = 2 if use_external_prep else 1
            prep_queue = deque()
            next_prep_idx = 0
            while next_prep_idx < len(batches) and len(prep_queue) < prep_ahead:
                prep_queue.append(_submit_prep(batches[next_prep_idx]))
                next_prep_idx += 1

            pending_handoff = None
            in_flight = deque()

            def drain_one():
                futures, b_meta, used_slot = in_flight.popleft()
                t_wait = time.perf_counter()
                batch_out = []
                batch_tokens = 0
                w_stats = {"unpack_s": 0.0, "parser_s": 0.0, "ner_s": 0.0, "morph_bunsetsu_s": 0.0, "artifact_json_s": 0.0, "worker_total_s": 0.0}
                try:
                    for fut in futures:
                        lines, t_count, st = fut.result()
                        batch_out.extend(lines)
                        batch_tokens += t_count
                        for k, v in st.items():
                            w_stats[k] = w_stats.get(k, 0.0) + v
                finally:
                    if used_slot is not None:
                        free_slots.append(used_slot)
                wait_s = time.perf_counter() - t_wait
                metrics["cpu_wait_seconds"] += wait_s
                for k, v in w_stats.items():
                    metrics["worker_stage_seconds"][k] += v
                metrics["batches"] += 1
                b_meta["cpu_wait_s"] = round(wait_s, 4)
                b_meta["worker_cpu_sum_s"] = round(w_stats["worker_total_s"], 4)
                on_batch(batch_out, batch_tokens, b_meta)

            def serialize_and_submit(
                idx_val,
                unit_cnt,
                docs_or_ser,
                doc_lengths,
                arrays_val,
                device_refs,
                used_slot,
                copy_ev,
                shape_map,
                morph_val,
                sub_m_refs,
                bert_val,
                heads_val,
                gpu_val,
                d2h_enq_s,
            ):
                t_sync = time.perf_counter()
                if copy_ev is not None:
                    copy_ev.synchronize()
                    if sub_m_refs is not None:
                        morph_val = []
                        for dev_ids, sub_lengths in sub_m_refs:
                            host_ids = np.ascontiguousarray(dev_ids.get() if hasattr(dev_ids, "get") else dev_ids)
                            offsets = np.cumsum([0] + sub_lengths)
                            morph_val.extend(host_ids[int(offsets[i]) : int(offsets[i + 1])] for i in range(len(sub_lengths)))
                        sub_m_refs.clear()
                    if device_refs is not None:
                        device_refs.clear()
                d2h_val = d2h_enq_s + (time.perf_counter() - t_sync if copy_ev is not None else 0.0)

                t_ser = time.perf_counter()
                if docs_or_ser and isinstance(docs_or_ser[0], tuple):
                    serialized = docs_or_ser
                else:
                    for doc in docs_or_ser:
                        doc._.trf_data = None
                        doc.user_data.pop(("._.", "trf_data", None, None), None)
                    serialized = [(doc.to_bytes(exclude=["user_data"]), doc.user_data) for doc in docs_or_ser]
                lengths = doc_lengths
                ser_s = time.perf_counter() - t_ser

                t_sub = time.perf_counter()
                target_tokens = max(1, sum(lengths) // workers)
                futures = []
                start = 0
                acc = 0
                tok_offset = 0
                m_arg = manifest_clean if use_external_workers else None

                def submit_slice(s_idx: int, e_idx: int, offset: int, count: int):
                    if used_slot is not None:
                        shm_desc = {
                            name: (used_slot.names[name], used_slot.host[name].shape, offset, count)
                            for name in ("parser", "ner")
                        }
                        return pool.submit(_decode_cpu_chunk, serialized[s_idx:e_idx], shm_desc, morph_val[s_idx:e_idx], m_arg)
                    chunk_arrays = {
                        name: np.concatenate([arr[:1], arr[offset + 1 : offset + count + 1]])
                        for name, arr in arrays_val.items()
                    }
                    return pool.submit(_decode_cpu_chunk, serialized[s_idx:e_idx], chunk_arrays, morph_val[s_idx:e_idx], m_arg)

                for i, length in enumerate(lengths):
                    if i > start and acc + length > target_tokens:
                        futures.append(submit_slice(start, i, tok_offset, acc))
                        tok_offset += acc
                        start = i
                        acc = 0
                    acc += length
                if start < len(lengths):
                    futures.append(submit_slice(start, len(lengths), tok_offset, acc))
                sub_s = time.perf_counter() - t_sub

                if used_slot is not None:
                    xfer_bytes = sum(int(np.prod(sp)) * 4 for sp in shape_map.values())
                else:
                    xfer_bytes = sum(arr.nbytes for arr in arrays_val.values())
                b_meta = {
                    "batch_index": idx_val,
                    "units": unit_cnt,
                    "tokens": sum(lengths),
                    "bert_s": round(bert_val, 4),
                    "heads_s": round(heads_val, 4),
                    "d2h_s": round(d2h_val, 4),
                    "ser_s": round(ser_s, 4),
                    "sub_s": round(sub_s, 4),
                    "shm": used_slot is not None,
                    "fork": use_external_workers,
                }
                return futures, b_meta, used_slot, bert_val, heads_val, gpu_val, d2h_val, ser_s, sub_s, xfer_bytes

            def collect_handoff(fut):
                futures, b_meta, used_slot, bert_v, heads_v, gpu_v, d2h_v, ser_v, sub_v, xfer_b = fut.result()
                metrics["gpu_bert_seconds"] += bert_v
                metrics["gpu_heads_seconds"] += heads_v
                metrics["gpu_compute_seconds"] += gpu_v
                metrics["d2h_seconds"] += d2h_v
                metrics["doc_serialize_seconds"] += ser_v
                metrics["ipc_submit_seconds"] += sub_v
                metrics["transfer_bytes"] += xfer_b
                in_flight.append((futures, b_meta, used_slot))
                while len(in_flight) >= max(1, in_flight_limit):
                    drain_one()

            for idx, batch in enumerate(batches):
                t_tok = time.perf_counter()
                docs_or_ser, doc_lengths, prepared_subs = prep_queue.popleft().result()
                metrics["tokenizer_seconds"] += time.perf_counter() - t_tok
                if next_prep_idx < len(batches):
                    prep_queue.append(_submit_prep(batches[next_prep_idx]))
                    next_prep_idx += 1

                if use_cuda:
                    ev_start = torch.cuda.Event(enable_timing=True)
                    ev_bert = torch.cuda.Event(enable_timing=True)
                    ev_heads = torch.cuda.Event(enable_timing=True)
                    ev_start.record()

                with torch.inference_mode():
                    if prepared_subs is not None:
                        sub_p_list = []
                        sub_n_list = []
                        sub_m_list = []
                        morph_head = morph_m.layers[1].layers[0]
                        dev = torch.device("cuda" if use_cuda else "cpu")
                        for buckets, total_nonpad, align_data, align_lengths, sub_lengths in prepared_subs:
                            if buckets is None:
                                n_zeros = sum(sub_lengths)
                                sub_p_list.append(parser_m.layers[1].predict(ops.alloc2f(n_zeros, parser_m.layers[0].layers[2].get_dim("nO"))))
                                sub_n_list.append(ner_m.layers[1].predict(ops.alloc2f(n_zeros, ner_m.layers[0].layers[2].get_dim("nO"))))
                                sub_m_list.append((ops.xp.empty((0,), dtype="int64"), sub_lengths))
                                continue
                            flat_hidden = torch.empty((total_nonpad, trf_hidden), dtype=torch.float32, device=dev)
                            for b_ids, b_mask, b_tt, dest in buckets:
                                kw = {
                                    "input_ids": torch.as_tensor(b_ids, device=dev),
                                    "attention_mask": torch.as_tensor(b_mask, device=dev),
                                }
                                if b_tt is not None:
                                    kw["token_type_ids"] = torch.as_tensor(b_tt, device=dev)
                                lhs = hf_model(**kw).last_hidden_state
                                flat_hidden[torch.as_tensor(dest, device=dev)] = lhs[torch.as_tensor(b_mask, device=dev).bool()].float()
                                del kw, lhs
                            align_compact = Ragged(align_data, align_lengths)
                            dst, _ = apply_alignment(ops, align_compact, torch2xp(flat_hidden))
                            pooled_flat = pooling.predict(dst)
                            del flat_hidden, dst
                            if len(prepared_subs) == 1 and use_cuda:
                                ev_bert.record()
                            sub_p_list.append(parser_m.layers[1].predict(parser_m.layers[0].layers[2].predict(pooled_flat)))
                            sub_n_list.append(ner_m.layers[1].predict(ner_m.layers[0].layers[2].predict(pooled_flat)))
                            sub_m_list.append((morph_head.predict(pooled_flat).argmax(axis=-1), sub_lengths))
                            del pooled_flat
                        if len(prepared_subs) > 1 and use_cuda:
                            ev_bert.record()
                        if len(sub_p_list) == 1:
                            device_arrays = {"parser": sub_p_list[0], "ner": sub_n_list[0]}
                        else:
                            xp = ops.xp
                            device_arrays = {
                                "parser": xp.concatenate([sub_p_list[0][:1]] + [a[1:] for a in sub_p_list], axis=0),
                                "ner": xp.concatenate([sub_n_list[0][:1]] + [a[1:] for a in sub_n_list], axis=0),
                            }
                        del sub_p_list, sub_n_list
                    else:
                        docs_or_ser = list(transformer.pipe(docs_or_ser, batch_size=len(docs_or_ser)))
                        if use_cuda:
                            ev_bert.record()
                        device_arrays = {}
                        for name in ("parser", "ner"):
                            model = nlp.get_pipe(name).model
                            tokens_vec = model.layers[0].predict(docs_or_ser)
                            device_arrays[name] = model.layers[1].predict(tokens_vec)
                        morph = morphologizer.predict(docs_or_ser)
                    if use_cuda:
                        ev_heads.record()

                    if pending_handoff is not None:
                        collect_handoff(pending_handoff)
                        pending_handoff = None

                    total_tok_rows = max(len(v) - 1 for v in device_arrays.values()) if device_arrays else 0
                    use_slot = None
                    if all_slots and copy_stream is not None and total_tok_rows <= slot_capacity:
                        if not free_slots:
                            drain_one()
                        use_slot = free_slots.popleft()

                    t_d2h = time.perf_counter()
                    if use_slot is not None:
                        import cupy as cp
                        cp_end = cp.cuda.Event()
                        cp_end.record()
                        copy_stream.wait_event(cp_end)
                        copy_ev = cp.cuda.Event()
                        shape_map = {}
                        with copy_stream:
                            for name, val in device_arrays.items():
                                shape_map[name] = tuple(val.shape)
                                val.get(out=use_slot.host[name][: len(val)], stream=copy_stream, blocking=False)
                            copy_ev.record(copy_stream)
                        arrays = None
                        d2h_enq_s = time.perf_counter() - t_d2h
                        if use_cuda:
                            ev_heads.synchronize()
                    else:
                        if use_cuda:
                            ev_heads.synchronize()
                        arrays = {
                            name: np.ascontiguousarray(value.get() if hasattr(value, "get") else value)
                            for name, value in device_arrays.items()
                        }
                        if prepared_subs is not None:
                            morph = []
                            for dev_ids, sub_lengths in sub_m_list:
                                host_ids = np.ascontiguousarray(dev_ids.get() if hasattr(dev_ids, "get") else dev_ids)
                                offsets = np.cumsum([0] + sub_lengths)
                                morph.extend(host_ids[int(offsets[i]) : int(offsets[i + 1])] for i in range(len(sub_lengths)))
                            sub_m_list.clear()
                        device_arrays.clear()
                        copy_ev = None
                        shape_map = None
                        d2h_enq_s = time.perf_counter() - t_d2h

                if use_cuda:
                    bert_s = ev_start.elapsed_time(ev_bert) / 1000.0
                    heads_s = ev_bert.elapsed_time(ev_heads) / 1000.0
                    gpu_s = ev_start.elapsed_time(ev_heads) / 1000.0
                else:
                    bert_s = heads_s = gpu_s = 0.0

                pending_handoff = handoff_pool.submit(
                    serialize_and_submit,
                    idx,
                    len(batch),
                    docs_or_ser,
                    doc_lengths,
                    arrays,
                    device_arrays if use_slot is not None else None,
                    use_slot,
                    copy_ev,
                    shape_map,
                    None if use_slot is not None and prepared_subs is not None else morph,
                    sub_m_list if use_slot is not None and prepared_subs is not None else None,
                    bert_s,
                    heads_s,
                    gpu_s,
                    d2h_enq_s,
                )

            if pending_handoff is not None:
                collect_handoff(pending_handoff)
            while in_flight:
                drain_one()
    finally:
        for slot in all_slots:
            slot.close()


def finalize_metrics(metrics: dict, gpu_summary: dict) -> dict:
    import torch

    wall = max(1e-6, metrics["wall_seconds"])
    toks = metrics["tokens_done"]
    out = dict(metrics)
    out["wall_tokens_per_second"] = round(toks / wall, 1)
    out["wall_units_per_second"] = round(metrics["units_done"] / wall, 2)
    out["gpu_busy_ratio"] = round(metrics["gpu_compute_seconds"] / wall, 4)
    out["cpu_wait_ratio"] = round(metrics["cpu_wait_seconds"] / wall, 4)
    out["peak_rss_mib"] = _read_rss_mib()
    if torch.cuda.is_available():
        props = torch.cuda.get_device_properties(0)
        out["vram_peak_allocated_mib"] = round(torch.cuda.max_memory_allocated() / (1024**2), 1)
        out["vram_peak_reserved_mib"] = round(torch.cuda.max_memory_reserved() / (1024**2), 1)
        out["vram_total_mib"] = round(props.total_memory / (1024**2), 1)
    out["gpu_sampler"] = gpu_summary
    return out


def run_benchmark_sweep(args, nlp, manifest: dict, dict_path: Path, units: list[tuple[str, str]], preset: dict):
    sample_units = units[: min(len(units), args.benchmark_units)]
    candidates = [
        {"batch_size": 48, "max_batch_items": 12288, "char_budget": 24000, "in_flight": 1, "workers": preset["workers"]},
        {"batch_size": 96, "max_batch_items": 24576, "char_budget": 64000, "in_flight": 2, "workers": preset["workers"]},
        {"batch_size": 128, "max_batch_items": 32768, "char_budget": 80000, "in_flight": 3, "workers": preset["workers"]},
    ]
    if preset.get("vram_gb", 0) >= 20:
        candidates.append(
            {"batch_size": 160, "max_batch_items": 49152, "char_budget": 110000, "in_flight": 3, "workers": preset["workers"]}
        )
    results = []
    for cfg in candidates:
        if "transformer" in nlp.pipe_names:
            nlp.get_pipe("transformer").cfg["max_batch_items"] = cfg["max_batch_items"]
        import torch
        if torch.cuda.is_available():
            torch.cuda.reset_peak_memory_stats()
        use_parallel = can_use_parallel_decode(nlp, cfg["workers"])
        mode = "parallel" if use_parallel else "pipe"
        m = _empty_metrics(mode, {**preset, **cfg}, len(sample_units))
        sampler = GpuSampler(0.5)
        sampler.start()
        t0 = time.perf_counter()

        def noop_cb(records_out, batch_tokens, b_meta):
            m["units_done"] += len(records_out)
            m["tokens_done"] += batch_tokens

        if use_parallel:
            run_parallel_mode(
                nlp, manifest, args.model, dict_path, sample_units,
                cfg["batch_size"], cfg["char_budget"], cfg["workers"], cfg["in_flight"], m, noop_cb
            )
        else:
            run_pipe_mode(
                nlp, manifest, sample_units,
                cfg["batch_size"], cfg["char_budget"], m, noop_cb
            )
        m["wall_seconds"] = time.perf_counter() - t0
        finalized = finalize_metrics(m, sampler.stop())
        finalized.pop("batch_logs", None)
        results.append(finalized)
        print(
            f"[Sweep] batch={cfg['batch_size']} chars={cfg['char_budget']} flight={cfg['in_flight']} -> "
            f"{finalized['wall_tokens_per_second']} tok/s | GPU忙={finalized['gpu_busy_ratio']*100:.1f}% | "
            f"CPU等待={finalized['cpu_wait_ratio']*100:.1f}% | VRAM峰值={finalized.get('vram_peak_reserved_mib', 0):.0f}MiB",
            flush=True,
        )
    if args.metrics_out:
        args.metrics_out.parent.mkdir(parents=True, exist_ok=True)
        args.metrics_out.write_text(json.dumps(results, ensure_ascii=False, indent=2), encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, required=True, help="readux-nlp prepare-units 导出的单元包")
    parser.add_argument("--output", type=Path, required=True, help="输出的冻结来源包 (.jsonl.gz)")
    parser.add_argument("--model", default="ja_ginza_bert_large")
    parser.add_argument("--dictionary", type=Path)
    parser.add_argument("--precision", choices=["fp16", "bf16", "fp32"], default="fp16")
    parser.add_argument("--engine", choices=["auto", "pipe", "parallel"], default="auto")
    parser.add_argument("--batch-size", default="auto")
    parser.add_argument("--max-batch-items", default="auto")
    parser.add_argument("--char-budget", default="auto", help="单批最大字符预算（auto 或整数）")
    parser.add_argument("--workers", default="auto")
    parser.add_argument("--in-flight", default="auto", help="异步 GPU/CPU 在途批次数")
    parser.add_argument("--limit", type=int, help="仅处理前 N 个单元（冒烟验证用）")
    parser.add_argument("--no-resume", action="store_true", help="忽略已有断点重新生成")
    parser.add_argument("--pack-name", default=None)
    parser.add_argument("--metrics-out", type=Path, default=None, help="性能观测 JSON 输出路径")
    parser.add_argument("--benchmark-sweep", action="store_true", help="在样本子集上对比不同批次与并发参数吞吐")
    parser.add_argument("--benchmark-units", type=int, default=240)
    args = parser.parse_args()

    preset = detect_hardware_preset(
        args.batch_size, args.max_batch_items, args.workers, args.char_budget, args.in_flight
    )
    print(f"[硬件配置] {json.dumps(preset, ensure_ascii=False)}", flush=True)

    units, book_units = load_input_units(args.input)
    if args.limit:
        units = units[: args.limit]

    checkpoint_path = args.output.with_name(args.output.name + ".checkpoint.jsonl")
    completed = {} if (args.no_resume or args.benchmark_sweep) else load_completed_from_checkpoint(checkpoint_path, args.output)
    pending = [(sha, text) for sha, text in units if sha not in completed]

    pre_worker_pool = None
    pre_prep_pool = None
    if pending and not args.benchmark_sweep and args.engine != "pipe":
        pre_worker_pool, pre_prep_pool, _ = _create_pre_cuda_pools(
            args.model, args.dictionary, preset["workers"], preset["max_batch_items"]
        )

    try:
        nlp, manifest = load_ginza_gpu(
            args.model, args.precision, preset["max_batch_items"], args.dictionary
        )
        dict_path = Path(
            next(r["path"] for r in manifest["resources"] if r["role"] == "sudachi_dictionary")
        )

        if args.benchmark_sweep:
            run_benchmark_sweep(args, nlp, manifest, dict_path, units, preset)
            return

        print(
            f"[任务统计] 总唯一单元={len(units)}, 已完成={len(completed)}, 待处理={len(pending)}, 书籍映射={len(book_units)}",
            flush=True,
        )

        final_metrics = None
        if pending:
            checkpoint_path.parent.mkdir(parents=True, exist_ok=True)
            mode = args.engine
            if mode == "auto":
                mode = "parallel" if can_use_parallel_decode(nlp, preset["workers"]) else "pipe"
            print(
                f"[执行引擎] mode={mode}, precision={args.precision}, in_flight={preset['in_flight']}, fork={pre_worker_pool is not None}",
                flush=True,
            )

            metrics = _empty_metrics(mode, preset, len(pending))
            sampler = GpuSampler(1.0)
            sampler.start()
            started = time.perf_counter()

            with (
                checkpoint_path.open("a", encoding="utf-8") as ckpt,
                ThreadPoolExecutor(max_workers=1, thread_name_prefix="ckpt-io") as ckpt_pool,
            ):
                last_ckpt_fut = None

                def _write_ckpt_lines(lines_to_write: list[str]):
                    for ln in lines_to_write:
                        ckpt.write(ln + "\n")
                    ckpt.flush()

                def on_batch(records_out, batch_tokens, b_meta):
                    nonlocal last_ckpt_fut
                    t_io = time.perf_counter()
                    lines_buf = []
                    for sha, line in records_out:
                        completed[sha] = line
                        lines_buf.append(line)
                    if last_ckpt_fut is not None:
                        last_ckpt_fut.result()
                    last_ckpt_fut = ckpt_pool.submit(_write_ckpt_lines, lines_buf)
                    metrics["checkpoint_io_seconds"] += time.perf_counter() - t_io
                    metrics["units_done"] += len(records_out)
                    metrics["tokens_done"] += batch_tokens
                    metrics["batch_logs"].append(b_meta)

                    elapsed = max(1e-6, time.perf_counter() - started)
                    rate_tok = metrics["tokens_done"] / elapsed
                    gpu_pct = 100.0 * metrics["gpu_compute_seconds"] / elapsed
                    cpu_wait_pct = 100.0 * metrics["cpu_wait_seconds"] / elapsed
                    eta = (len(pending) - metrics["units_done"]) / max(1e-6, metrics["units_done"] / elapsed)
                    vram_str = ""
                    try:
                        import torch
                        if torch.cuda.is_available():
                            cur_gb = torch.cuda.memory_allocated() / (1024**3)
                            alloc_gb = torch.cuda.max_memory_reserved() / (1024**3)
                            tot_gb = preset["vram_gb"]
                            vram_str = f" | VRAM现/峰 {cur_gb:.1f}/{alloc_gb:.1f}/{tot_gb:.1f}GB"
                    except Exception:
                        pass
                    print(
                        f"[进度] {metrics['units_done']}/{len(pending)} 单元 | {rate_tok:.0f} tok/s | "
                        f"GPU计算={gpu_pct:.0f}% CPU等待={cpu_wait_pct:.0f}%{vram_str} | ETA {eta:.0f}s",
                        flush=True,
                    )

                if mode == "parallel":
                    try:
                        run_parallel_mode(
                            nlp,
                            manifest,
                            args.model,
                            dict_path,
                            pending,
                            preset["batch_size"],
                            preset["char_budget"],
                            preset["workers"],
                            preset["in_flight"],
                            metrics,
                            on_batch,
                            pre_worker_pool=pre_worker_pool,
                            pre_prep_pool=pre_prep_pool,
                        )
                    except Exception as exc:
                        print(f"[警告] 并行解码异常，回退至 pipe 模式：{exc}", flush=True)
                        gc.collect()
                        try:
                            import torch
                            if torch.cuda.is_available():
                                torch.cuda.empty_cache()
                        except Exception:
                            pass
                        if "transformer" in nlp.pipe_names:
                            nlp.get_pipe("transformer").cfg["max_batch_items"] = min(
                                int(nlp.get_pipe("transformer").cfg.get("max_batch_items", 16384)), 16384
                            )
                        remaining = [(sha, text) for sha, text in pending if sha not in completed]
                        if remaining:
                            run_pipe_mode(
                                nlp,
                                manifest,
                                remaining,
                                min(preset["batch_size"], 48),
                                min(preset["char_budget"], 24000),
                                metrics,
                                on_batch,
                            )
                else:
                    run_pipe_mode(
                        nlp,
                        manifest,
                        pending,
                        preset["batch_size"],
                        preset["char_budget"],
                        metrics,
                        on_batch,
                    )

            metrics["wall_seconds"] = time.perf_counter() - started
            gpu_summary = sampler.stop()
            final_metrics = finalize_metrics(metrics, gpu_summary)
            summary_view = {k: v for k, v in final_metrics.items() if k != "batch_logs"}
            print(f"[性能汇总] {json.dumps(summary_view, ensure_ascii=False, indent=2)}", flush=True)

            metrics_path = args.metrics_out or args.output.with_name(args.output.name + ".metrics.json")
            metrics_path.parent.mkdir(parents=True, exist_ok=True)
            metrics_path.write_text(json.dumps(final_metrics, ensure_ascii=False, indent=2), encoding="utf-8")
            gc.collect()
    finally:
        if pre_prep_pool is not None:
            pre_prep_pool.shutdown(wait=True)
        if pre_worker_pool is not None:
            pre_worker_pool.shutdown(wait=True)

    pack_name = args.pack_name or f"{args.model}-{time.strftime('%Y%m%d-%H%M%S')}"
    tmp_output = args.output.with_name(args.output.name + ".tmp")
    with open_text_write(tmp_output, compress=(args.output.suffix == ".gz")) as out:
        meta = {
            "kind": "pack_meta",
            "name": pack_name,
            "origin": f"colab-{preset['device_name']}",
            "metadata": {
                "model": args.model,
                "precision": args.precision,
                "resource_digest": manifest["resource_digest"],
                "hardware": preset,
                "unit_count": len(units),
                "generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            },
        }
        out.write(json.dumps(meta, ensure_ascii=False, separators=(",", ":")) + "\n")
        for sha, _ in units:
            line = completed.get(sha)
            if line:
                out.write(line + "\n")
        for item in book_units:
            out.write(json.dumps(item, ensure_ascii=False, separators=(",", ":")) + "\n")
    tmp_output.replace(args.output)
    if checkpoint_path.is_file():
        checkpoint_path.unlink()
    print(f"[完成] 已输出冻结包：{args.output}（共 {len(completed)} 个单元）", flush=True)


if __name__ == "__main__":
    main()
