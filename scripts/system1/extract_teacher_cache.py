"""冻结教师（支持单教师或多教师概率集成），每个分片只推理一次。"""
from functools import lru_cache
import json
from pathlib import Path
import torch
from dataset import write
from infer_teacher_soft import Teacher, DEVICE, BF16, batches, collate, move, forward
from prep_corpus import load_teacher_tokenizer
from train_teacher import arguments, load


def fuse_calibrated_probs(scores_list, weights, temps, valid_mask):
    """按验证集温度校准后做概率加权融合，返回 log-prob 形式供学生 KL/DKD 使用。"""
    fused = None
    for scores, w, temp in zip(scores_list, weights, temps):
        scaled = (scores.float().masked_fill(~valid_mask, -1e4) / max(0.05, float(temp))).softmax(dim=1)
        fused = scaled * w if fused is None else fused + scaled * w
    log_p = fused.clamp_min(1e-8).log()
    return log_p.masked_fill(~valid_mask, -1e4)


@torch.inference_mode()
def main():
    args, meta = arguments("cache")
    out = args.out
    use_structure = bool(meta.get("teacher_structure", False))
    teacher_pad_id = int(meta.get("teacher_pad_id", 0))
    primary_saved = load(out / "teacher_best.pt")
    primary_head = primary_saved.get("sense_head", "mlp")
    teacher = Teacher(meta["backbone"], use_structure=use_structure, dropout=0.0, sense_head=primary_head)
    teacher.load_state_dict(primary_saved["teacher"])
    teacher.to(DEVICE).eval()
    if BF16:
        teacher.bfloat16()
    hidden_size = int(getattr(teacher.encoder.config, "hidden_size", meta.get("teacher_hidden_size", 768)))
    if meta.get("teacher_hidden_size") != hidden_size:
        meta["teacher_hidden_size"] = hidden_size
        write(out / "corpus.json", meta)
        alt_corpus = out / "A" / "corpus.json"
        if alt_corpus.exists():
            alt_meta = json.loads(alt_corpus.read_text("utf8"))
            alt_meta["teacher_hidden_size"] = hidden_size
            write(alt_corpus, alt_meta)

    ensemble_members = []
    ens_path = out / "ensemble_teachers.json"
    if args.ensemble and ens_path.exists():
        ens_cfg = json.loads(ens_path.read_text("utf8"))
        members = ens_cfg.get("members") or []
        if len(members) >= 2:
            ensemble_members = members
            print(
                f"启用多教师概率集成 ({len(members)} 个教师): "
                f"{[(m['backbone'], m['weight'], m['temperature']) for m in members]}",
                flush=True,
            )

    primary_temp = 1.0
    primary_weight = 1.0
    aux_models = []
    if ensemble_members:
        for m in ensemble_members:
            if m["backbone"] == meta["backbone"]:
                primary_temp = float(m.get("temperature", 1.0))
                primary_weight = float(m.get("weight", 0.5))
            else:
                ckpt_path = Path(m["checkpoint"])
                if not ckpt_path.exists():
                    continue
                aux_saved = load(ckpt_path)
                aux_m = Teacher(
                    m["backbone"],
                    use_structure=use_structure,
                    dropout=0.0,
                    sense_head=aux_saved.get("sense_head", "mlp"),
                )
                aux_m.load_state_dict(aux_saved["teacher"])
                aux_m.to(DEVICE).eval()
                if BF16:
                    aux_m.bfloat16()
                _, aux_tok, aux_info = load_teacher_tokenizer(m["backbone"])
                unk_id = aux_info["teacher_unk_id"]

                @lru_cache(maxsize=131072)
                def _enc(surface, _tok=aux_tok, _unk=unk_id):
                    return _tok.encode(surface, add_special_tokens=False) or [_unk]

                aux_models.append(dict(
                    backbone=m["backbone"],
                    model=aux_m,
                    encode_piece=_enc,
                    info=aux_info,
                    temp=float(m.get("temperature", 1.0)),
                    weight=float(m.get("weight", 0.5)),
                ))

    compact = args.align_mode == "point_span"
    (out / "cache_mode.txt").write_text(args.align_mode, encoding="utf8")
    audit = json.loads((out / "audit_rows.json").read_text("utf8"))
    suspects = []
    disagreements = []
    same_family_modern = "modernbert" in meta["backbone"].lower()

    for split in ("train", "pool"):
        anchors = not compact and ((split == "pool" and meta["route"] in ("B", "AB")) or same_family_modern)
        for file in meta["stats"][split]["files"]:
            raw_rows = load(out / file)
            order = sorted(range(len(raw_rows)), key=lambda idx: len(raw_rows[idx][2]))
            rows = [raw_rows[i] for i in order]
            meta_file = out / f"meta-{file}.json"
            file_meta = None
            if aux_models and meta_file.exists():
                raw_meta = json.loads(meta_file.read_text("utf8"))
                if len(raw_meta) == len(raw_rows):
                    file_meta = [raw_meta[i] for i in order]

            cache = []
            row_offset = 0
            for b in batches(rows, args, True, shuffle=False, pad_id=teacher_pad_id):
                bsz = len(b["lengths"])
                with torch.autocast(DEVICE, dtype=torch.bfloat16, enabled=BF16):
                    scores, w = forward(teacher, move(b), True, anchors, compact)

                final_scores = scores.float()
                if aux_models and file_meta is not None:
                    batch_meta = file_meta[row_offset : row_offset + bsz]
                    valid_mask = (b["p"][:, 7:] >= 0).to(DEVICE)
                    score_list = [scores.float()]
                    weight_list = [primary_weight]
                    temp_list = [primary_temp]
                    p_prob_primary = (scores.float().masked_fill(~valid_mask, -1e4) / primary_temp).softmax(dim=1).cpu()

                    for aux in aux_models:
                        enc_piece = aux["encode_piece"]
                        cls_id = aux["info"]["teacher_cls_id"]
                        sep_id = aux["info"]["teacher_sep_id"]
                        aux_pad = aux["info"]["teacher_pad_id"]
                        aux_rows_batch = []
                        ok = True
                        for k_i, sm in enumerate(batch_meta):
                            row_ref = rows[row_offset + k_i]
                            n_words = len(row_ref[3])
                            ids = [cls_id]
                            prev_words = sm.get("prev") or ()
                            if prev_words:
                                prev_ids = []
                                for word in prev_words:
                                    prev_ids.extend(enc_piece(word))
                                ids.extend(prev_ids[-96:])
                                ids.append(sep_id)
                            ts = []
                            nxt_words = sm.get("nxt") or ()
                            max_curr_end = 512 - (2 if nxt_words else 1)
                            for surface in sm["surfaces"][:n_words]:
                                st = len(ids)
                                ids.extend(enc_piece(surface))
                                if len(ids) > max_curr_end:
                                    del ids[st:]
                                    break
                                ts.append([st, len(ids)])
                            ids.append(sep_id)
                            if nxt_words and len(ids) + 1 < 512:
                                next_ids = []
                                for word in nxt_words:
                                    next_ids.extend(enc_piece(word))
                                room = 512 - len(ids) - 1
                                if room > 0 and next_ids:
                                    ids.extend(next_ids[:min(96, room)])
                                    ids.append(sep_id)
                            if len(ts) < n_words:
                                ok = False
                                break
                            aux_rows_batch.append((
                                row_ref[0],
                                row_ref[1],
                                torch.tensor(ids, dtype=torch.int32),
                                torch.tensor(ts, dtype=torch.int16),
                                row_ref[4],
                            ))
                        if ok:
                            # 直接 collate 保证严格 1-to-1 批次与点位顺序，不被预算二次拆分
                            aux_b = collate(aux_rows_batch, teacher=True, pad_id=aux_pad)
                            with torch.autocast(DEVICE, dtype=torch.bfloat16, enabled=BF16):
                                aux_scores, _ = forward(aux["model"], move(aux_b), True, False, False)
                            if aux_scores.shape == scores.shape:
                                score_list.append(aux_scores.float())
                                weight_list.append(aux["weight"])
                                temp_list.append(aux["temp"])
                                if split == "pool":
                                    p_prob_aux = (aux_scores.float().masked_fill(~valid_mask, -1e4) / aux["temp"]).softmax(dim=1).cpu()
                                    pt_cursor = 0
                                    for sm, cnt in zip(batch_meta, torch.bincount(b["pi"]).tolist()):
                                        pts_meta = sm.get("pts") or []
                                        for local_j in range(cnt):
                                            g_idx = pt_cursor + local_j
                                            p_row = b["p"][g_idx].tolist()
                                            k1 = int(p_prob_primary[g_idx].argmax())
                                            k2 = int(p_prob_aux[g_idx].argmax())
                                            c1 = float(p_prob_primary[g_idx, k1])
                                            c2 = float(p_prob_aux[g_idx, k2])
                                            if k1 != k2 and min(c1, c2) >= 0.70 and local_j < len(pts_meta):
                                                cat, dep_s, head_s, marked = pts_meta[local_j]
                                                disagreements.append(dict(
                                                    category=cat,
                                                    text=sm["text"],
                                                    marked_text=marked,
                                                    dep_surface=dep_s,
                                                    head_surface=head_s,
                                                    primary_pred=meta["slots"][p_row[7 + k1]],
                                                    primary_conf=round(c1, 4),
                                                    aux_pred=meta["slots"][p_row[7 + k2]],
                                                    aux_conf=round(c2, 4),
                                                    min_conf=round(min(c1, c2), 4),
                                                ))
                                        pt_cursor += cnt
                    if len(score_list) > 1:
                        w_sum = sum(weight_list)
                        norm_w = [x / w_sum for x in weight_list]
                        final_scores = fuse_calibrated_probs(score_list, norm_w, temp_list, valid_mask)

                counts = torch.bincount(b["pi"]).tolist()
                if split == "train":
                    prob = final_scores.softmax(1).cpu()
                    for p, dist in zip(b["p"].tolist(), prob):
                        label, idx = p[5:7]
                        k = int(dist.argmax())
                        if k != label and 0 <= idx < len(audit):
                            suspects.append(dict(
                                audit[idx],
                                prediction=meta["slots"][p[7 + k]],
                                margin=float(dist[k] - dist[label]),
                            ))
                targets = w.half().cpu().split(counts if compact else b["lengths"].tolist())
                for soft, target in zip(final_scores.half().cpu().split(counts), targets):
                    row = rows[len(cache)]
                    cache.append((*row[:2], None, None, row[4], soft, target, *row[5:]))
                row_offset += bsz
            torch.save(cache, out / ("soft-" + file))
            print("教师缓存", file, len(rows), "句", "anchors=" + str(anchors), "ensemble=" + str(bool(aux_models and file_meta is not None)), flush=True)

    write(out / "teacher_review.json", sorted(suspects, key=lambda x: -x["margin"])[:50])
    if disagreements:
        disagreements.sort(key=lambda x: -x["min_conf"])
        write(out / "teacher_disagreement.json", disagreements[:200])
        print(f"已导出双教师高置信分歧难句 {min(200, len(disagreements))} 条 -> teacher_disagreement.json", flush=True)


if __name__ == "__main__":
    main()
