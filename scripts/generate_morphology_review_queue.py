"""生成 50 条抽样活用规则的清洗对比待审批队列（data/validation/morphology_review_queue.json）。"""

import copy
import glob
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "configs" / "unidic-nlp" / "morphology" / "source"
EXP_PATH = ROOT / "crates" / "readux-core" / "resources" / "grammar" / "compiled" / "grammar_explanations.json"
AUX_BUILTIN_PATH = ROOT / "configs" / "grammar" / "auxiliaries.json"
OUT_PATH = ROOT / "data" / "validation" / "morphology_review_queue.json"


def load_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def build_before_data():
    ops = {}
    for f in sorted((SRC / "operators").glob("*.json")):
        for k, v in load_json(f).items():
            ops[k] = (f.name, v)

    features = load_json(SRC / "rules" / "features.json")
    connections = load_json(SRC / "rules" / "connections.json")
    sequences = load_json(SRC / "rules" / "sequences.json")
    predicates = load_json(SRC / "rules" / "predicate_links.json")
    c_aux = load_json(SRC / "classical" / "auxiliaries.json")
    p_explicit = load_json(SRC / "paths" / "explicit.json")
    p_classical = load_json(SRC / "paths" / "classical.json")
    p_pred = load_json(SRC / "paths" / "predicates.json")

    exps = {e["concept_id"]: e for e in load_json(EXP_PATH)["explanations"]}
    builtins = {e["headword"]: e for e in load_json(AUX_BUILTIN_PATH)["entries"]}
    return ops, features, connections, sequences, predicates, c_aux, p_explicit, p_classical, p_pred, exps, builtins


def extract_before(kind, env):
    ops, features, connections, sequences, predicates, c_aux, p_explicit, p_classical, p_pred, exps, builtins = env
    fname, op = ops[kind]
    defn = op["definition"]
    cr = op.get("connection_rule")
    conn_id = defn.get("connector")

    rel_features = [x for x in features if x.get("kind") == kind]
    rel_sequences = [x for x in sequences if x.get("kind") == kind]
    rel_predicates = [x for x in predicates if x.get("kind") == kind]
    rel_c_aux = [x for x in c_aux if x.get("rule") == kind]

    op_sg = defn.get("support", {}).get("group")
    rel_conns = []
    for idx, c in enumerate(connections):
        kinds_list = c.get("kinds") or []
        sg = c.get("support_group")
        if kind in kinds_list or (sg and op_sg and sg == op_sg):
            rel_conns.append({"index": idx, **c})

    path_bundle = None
    if cr:
        if cr in p_explicit:
            path_bundle = {"source": "explicit", "rule_id": cr, **p_explicit[cr]}
        elif cr in p_classical:
            c_entry = next((x for x in c_aux if x.get("rule") == kind), None)
            resolved_paths = []
            for p in p_classical[cr]["paths"]:
                np = copy.deepcopy(p)
                if c_entry and "input" in p:
                    inp = next((i for i in c_entry["inputs"] if i["id"] == p["input"]), None)
                    if inp:
                        np["forms"] = inp.get("forms", [])
                        if "ctype" in inp:
                            np["ctypes"] = inp["ctype"]
                        if "exclude_ctype" in inp:
                            np["exclude_ctypes"] = inp["exclude_ctype"]
                resolved_paths.append(np)
            path_bundle = {"source": "classical", "rule_id": cr, "label": p_classical[cr]["label"], "paths": resolved_paths}
        elif cr in p_pred:
            link = next((x for x in predicates if x.get("kind") == kind), None)
            prefix_rule_id = ops[link["prefix"]][1].get("connection_rule") if link and link["prefix"] in ops else None
            inherited = copy.deepcopy(p_explicit.get(prefix_rule_id, {}).get("paths", [])) if prefix_rule_id else []
            path_bundle = {"source": "predicates", "rule_id": cr, "label": p_pred[cr]["label"], "predicate": p_pred[cr]["predicate"], "paths": inherited}
    elif conn_id and conn_id in ops:
        c_cr = ops[conn_id][1].get("connection_rule")
        if c_cr and c_cr in p_explicit:
            path_bundle = {"source": f"via_connector:{conn_id}", "rule_id": c_cr, **p_explicit[c_cr]}

    cid = defn["concept"]
    e = exps.get(cid, {})
    ep = [{"ja": b.get("label", ""), "zh": b.get("text", "")} for b in e.get("body_blocks", []) if b.get("kind") == "example_pair"]
    mono = [{"ja": ex, "zh": ""} for ex in e.get("examples", [])]

    support = defn.get("support", {})
    headword = support.get("expanded", [None])[0]
    if not headword:
        proto = defn.get("prototype", "")
        headword = proto[1:] if support.get("group") in ("te", "contracted") else (
            support["bases"][0] if support.get("group") in ("enumerative", "volitional", "nominal_change") else proto
        )
    builtin = builtins.get(headword) or builtins.get(defn.get("prototype", ""))
    builtin_examples = builtin.get("senses", [{}])[0].get("examples", []) if builtin else []
    builtin_meaning = builtin.get("senses", [{}])[0].get("meaning", "") if builtin else ""

    explanation = {
        "concept_id": cid,
        "title": e.get("title", ""),
        "function_summary": e.get("function_summary", ""),
        "connection": e.get("connection", ""),
        "example_pairs": ep,
        "examples": ep if ep else (builtin_examples if builtin_examples else mono),
        "has_example_pair": len(ep) > 0,
        "builtin_fallback_used": len(ep) == 0 and len(builtin_examples) > 0,
        "builtin_meaning": builtin_meaning,
    }

    return fname, {
        "operator": op,
        "rules": {
            "features": rel_features,
            "connections": rel_conns,
            "sequences": rel_sequences,
            "predicates": rel_predicates,
            "classical_aux": rel_c_aux,
        },
        "paths": path_bundle,
        "explanation": explanation,
    }


def make_ordered_operator(defn_patch, exe_patch, ct, cr):
    def_order = [
        "label", "title", "concept", "prototype", "display_forms", "variants",
        "normalized", "token_lemma", "candidates", "support", "compound_candidate",
        "connector", "connector_alternatives", "display_suffix"
    ]
    exe_order = [
        "stage", "executor", "rule_group", "input_label", "input_category_mode",
        "input_categories", "input_forms", "exclude_input_ctypes", "output_category",
        "output_form", "preserve_state", "terminal_mode", "order_rank"
    ]
    new_def = {k: defn_patch[k] for k in def_order if k in defn_patch}
    for k, v in defn_patch.items():
        if k not in new_def:
            new_def[k] = v
    new_exe = {k: exe_patch[k] for k in exe_order if k in exe_patch}
    for k, v in exe_patch.items():
        if k not in new_exe:
            new_exe[k] = v
    return {
        "definition": new_def,
        "execution": new_exe,
        "connection_type": ct,
        "connection_rule": cr,
    }


def norm_group_name(g: str) -> str:
    return {
        "名词": "名词／代词",
        "可活用副词": "副词",
        "形容词": "イ形容词",
        "否定": "イ形容词",
        "判断": "ナ形容词",
        "名词／ナ形容词": "ナ形容词",
    }.get(g, g)


def apply_standard_fixes(kind, before, spec):
    after = copy.deepcopy(before)
    op = after["operator"]
    defn = copy.deepcopy(op["definition"])
    exe = copy.deepcopy(op["execution"])
    ct = spec.get("connection_type", op["connection_type"])
    cr = spec.get("connection_rule", op["connection_rule"])

    for k, v in spec.get("def", {}).items():
        if v is None:
            defn.pop(k, None)
        else:
            defn[k] = v
    for k, v in spec.get("exe", {}).items():
        if v is None:
            exe.pop(k, None)
        else:
            exe[k] = v

    after["operator"] = make_ordered_operator(defn, exe, ct, cr)

    if "rules" in spec:
        for rk, rv in spec["rules"].items():
            after["rules"][rk] = rv

    if after["paths"] is not None:
        if "path_rule_id" in spec:
            after["paths"]["rule_id"] = spec["path_rule_id"]
        if "path_label" in spec:
            after["paths"]["label"] = spec["path_label"]
        if "paths" in spec:
            after["paths"]["paths"] = spec["paths"]
        else:
            for p in after["paths"].get("paths", []):
                p["group"] = norm_group_name(p["group"])

    exp = after["explanation"]
    if "exp" in spec:
        for ek, ev in spec["exp"].items():
            exp[ek] = ev
        if "example_pairs" in spec["exp"]:
            exp["examples"] = spec["exp"]["example_pairs"]
            exp["has_example_pair"] = len(spec["exp"]["example_pairs"]) > 0
            exp["builtin_fallback_used"] = False

    after["change_summary"] = spec["summary"]
    after["expected_score"] = spec.get("expected_score", 95)
    after["deprecated"] = spec.get("deprecated", False)
    return after


def build_specs():
    return {
        # ================= VERB (10) =================
        "causative": {
            "score": 85, "grade": "B", "category": "verb",
            "issues": ["irrealis路径含助動詞但execution只写動詞", "verb_renyo_sahen_causative未限サ行変格", "input_label为「动词」偏简"],
            "summary": [
                "将 execution.input_label 规范为「动词未然形」，input_categories 补充「助動詞」（兼容使役＋被动等复合助动词）",
                "为 irrealis/verb_renyo_sahen_causative 路径补充 ctypes: [\"サ行変格\"] 精确限定サ变动词，分支标题精炼为「サ变动词」",
                "将共用组 irrealis.label 规范为「被动／可能等／使役」，paths 文案精简直观",
                "按维基文法条目体例完善摘要与接续说明"
            ],
            "exe": {"input_label": "动词未然形", "input_categories": ["動詞", "助動詞"]},
            "path_label": "被动／可能等／使役",
            "paths": [
                {"id": "verb", "group": "动词", "label": "动词", "steps": ["未然形"], "categories": ["動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "助动词", "steps": ["未然形"], "categories": ["助動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "verb_renyo_sahen_causative", "group": "动词", "label": "サ变动词", "steps": ["连用形「し」"], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["サ行変格"], "cform_contains": ["連用形-一般"], "exact_category": True, "next": {"equals": {"ctype": ["助動詞-サセル"]}}}
            ],
            "exp": {
                "title": "使役（せる／させる）",
                "function_summary": "接在动词未然形后，表示主语命令、促使或容许他人执行某项动作；整体按下一段动词活用。",
                "connection": "五段／サ变动词未然形＋せる；一段／カ变动词未然形＋させる（书面亦可作「しめる」）。",
                "example_pairs": [
                    {"ja": "先生は子供に本を読ませた。", "zh": "老师让孩子读了书。"},
                    {"ja": "好きなだけ遊ばせた。", "zh": "允许他尽情玩耍。"}
                ]
            },
            "expected_score": 97,
        },
        "passive_potential": {
            "score": 79, "grade": "C", "category": "verb",
            "issues": ["rule_group与candidates含日语「受身」「自発」", "concept标题为「られる候选」未统一", "irrealis路径与exe不一致"],
            "summary": [
                "将 definition.candidates 统一为中文术语 [\"被动\", \"可能\", \"尊敬\", \"自发\"]",
                "将 execution.rule_group 改为「被动／可能等」、input_label 改为「动词未然形」、input_categories 补充「助動詞」",
                "将 concept.title 统一为「被动／可能等」",
                "同步对齐共用 irrealis 路径"
            ],
            "def": {"candidates": ["被动", "可能", "尊敬", "自发"]},
            "exe": {"rule_group": "被动／可能等", "input_label": "动词未然形", "input_categories": ["動詞", "助動詞"]},
            "path_label": "被动／可能等／使役",
            "paths": [
                {"id": "verb", "group": "动词", "label": "未然形", "steps": ["未然形"], "categories": ["動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "未然形", "steps": ["未然形"], "categories": ["助動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "verb_renyo_sahen_causative", "group": "动词", "label": "サ变连用形兼容＋させる", "steps": ["连用形（UniDic サ变兼容）"], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["サ行変格"], "cform_contains": ["連用形-一般"], "exact_category": True, "next": {"equals": {"ctype": ["助動詞-サセル"]}}}
            ],
            "exp": {"title": "被动／可能等"},
            "expected_score": 95,
        },
        "negative": {
            "score": 64, "grade": "D", "category": "verb",
            "issues": ["concept无任何例句与接续说明", "variants将ん映射为ない而词元ぬ在前冲突", "paths含非七组「名词／ナ形容词」「口语判断否定」"],
            "summary": [
                "补充 morphology.polarity.negative 的接续说明及 2 条双语 example_pair",
                "调整 variants：将「ん」归为「ぬ」口语拨音便或明确区分，避免与词元「ぬ」顺序冲突；保留 display_forms: [\"ない\", \"ぬ\", \"ず\"]",
                "将 negative 路径规范为七组（拆分判断否定到「ナ形容词」「名词／代词」，口语「じゃない」归入对应词类）",
                "将 execution.input_label 规范为「用言未然形／形容词连用形」"
            ],
            "def": {
                "variants": [
                    {"token": {"equals": {"lemma": ["ぬ"], "surface": ["ん"]}}, "form": "ぬ"},
                    {"token": {"equals": {"lemma": ["ぬ"]}}, "form": "ぬ"},
                    {"token": {"equals": {"surface": ["ぬ"]}}, "form": "ぬ"},
                    {"token": {"equals": {"lemma": ["ず"]}}, "form": "ず"},
                    {"token": {"equals": {"surface": ["ず"]}}, "form": "ず"}
                ]
            },
            "exe": {"input_label": "用言未然形／形容词连用形"},
            "paths": [
                {"id": "verb", "group": "动词", "label": "未然形", "steps": ["未然形"], "categories": ["動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "未然形", "steps": ["未然形"], "categories": ["助動詞"], "forms": ["irrealis"], "exclude_ctypes": ["助動詞-マス"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连用形く", "steps": ["连用形：く"], "categories": ["形容詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "judgement_na", "group": "ナ形容词", "label": "判断连用形で", "steps": ["词干", "判断连用形：で"], "categories": ["形状詞"], "forms": ["continuative"], "previous_operators": ["copula_de"], "predecessors": [{}, {"equals": {"surface": ["で"]}}], "exact_category": True},
                {"id": "judgement_noun", "group": "名词／代词", "label": "判断连用形で", "steps": ["词干", "判断连用形：で"], "categories": ["名詞", "代名詞"], "forms": ["continuative"], "previous_operators": ["copula_de"], "predecessors": [{}, {"equals": {"surface": ["で"]}}], "exact_category": True},
                {"id": "judgement_janai_na", "group": "ナ形容词", "label": "口语判断缩约じゃ", "steps": ["词干", "口语断定：じゃ"], "categories": ["形状詞"], "forms": ["terminal", "continuative"], "previous_operators": ["copula"], "predecessors": [{}, {"equals": {"surface": ["じゃ"]}}], "exact_category": True},
                {"id": "judgement_janai_noun", "group": "名词／代词", "label": "口语判断缩约じゃ", "steps": ["词干", "口语断定：じゃ"], "categories": ["名詞", "代名詞"], "forms": ["terminal", "continuative"], "previous_operators": ["copula"], "predecessors": [{}, {"equals": {"surface": ["じゃ"]}}], "exact_category": True}
            ],
            "exp": {
                "title": "否定",
                "function_summary": "否定前项动作、状态或性质判断，后续按イ形容词（ない）或文言／口语形式（ぬ／ず）继续。",
                "connection": "动词未然形＋ない／ぬ；イ形容词连用形「く」＋ない；名词／ナ形容词判断连用「で／じゃ」＋ない。",
                "example_pairs": [
                    {"ja": "今日は出かけない。", "zh": "今天不出门。"},
                    {"ja": "この部屋は広くない。", "zh": "这个房间不宽敞。"}
                ]
            },
            "expected_score": 95,
        },
        "past": {
            "score": 65, "grade": "D", "category": "verb",
            "issues": ["concept无任何例句与接续说明", "paths含非七组「判断」", "steps末尾混入目标词「た/だ」", "auxiliary分支缺categories"],
            "summary": [
                "补充 morphology.tense.past 的接续说明及 2 条双语 example_pair（覆盖动词音便清浊与形容词过去）",
                "清洗 past 路径：移除 steps 末项的目标词「た／だ」，只描述前接形与音便条件",
                "为 auxiliary 路径补齐 categories: [\"助動詞\"]；将「文言用言」从助动词拆出归入「文言用言」组；将「判断」归入「ナ形容词」与「名词／代词」",
                "将 execution.input_label 规范为「用言连用形」"
            ],
            "exe": {"input_label": "用言连用形"},
            "paths": [
                {"id": "verb_te", "group": "动词", "label": "一段／变格／五段清音", "steps": ["连用形及音便"], "categories": ["動詞"], "forms": ["continuative"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス"], "next": {"equals": {"surface": ["た", "たら", "たり"]}}, "exact_category": True},
                {"id": "verb_de", "group": "动词", "label": "五段ガ・ナ・バ・マ行", "steps": ["连用形；拨音便／イ音便"], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "next": {"equals": {"surface": ["だ", "だら", "だり"]}}, "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "形容词及ない／たい", "steps": ["连用形：かっ"], "categories": ["形容詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "敬体ます／其他助动词", "steps": ["连用形：まし等"], "categories": ["助動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "文言助动词连用", "steps": ["连用形"], "categories": ["文語用言"], "forms": ["continuative"], "exact_category": True},
                {"id": "judgement_na", "group": "ナ形容词", "label": "判断连用形", "steps": ["判断连用形：だっ／でし"], "categories": ["形状詞"], "forms": ["continuative"], "exact_category": True}
            ],
            "exp": {
                "title": "过去",
                "function_summary": "表示动作或状态发生在过去，或表示动作已经完成、结果持续。",
                "connection": "动词连用形（含音便）／イ形容词连用形「かっ」／ます连用形「まし」＋た／だ。",
                "example_pairs": [
                    {"ja": "昨日、図書館で本を読んだ。", "zh": "昨天在图书馆读了书。"},
                    {"ja": "外はとても寒かった。", "zh": "外面非常冷。"}
                ]
            },
            "expected_score": 95,
        },
        "polite_negative": {
            "score": 59, "grade": "D", "category": "verb",
            "issues": ["共用negative导致无例句与标题偏差", "rule_group为「动词活用」", "input_label为日文「動詞」", "exe与seq的助动词不一致，且不衔接でした"],
            "summary": [
                "将 concept 从 morphology.polarity.negative 独立为 morphology.polarity.polite_negative，补齐标题「敬体否定」、摘要及 2 条双语 example_pair",
                "将 execution.rule_group 规范为「敬体否定」、input_label 改为「动词连用形」、input_categories 补充「助動詞」（兼容使役/被动后接ません）",
                "将 connection_rule 从共用 continuative 拆为独立 polite_negative（或保持精确前接并排除マス/タ/デス/ダ）",
                "配合 copula_past 增加 動詞 前项以打通「〜ませんでした」完整链"
            ],
            "def": {"concept": "morphology.polarity.polite_negative"},
            "exe": {"rule_group": "敬体否定", "input_label": "动词连用形", "input_categories": ["動詞", "助動詞"]},
            "path_rule_id": "polite_negative",
            "path_label": "敬体否定",
            "paths": [
                {"id": "verb", "group": "动词", "label": "连用形", "steps": ["连用形"], "categories": ["動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "使役／被动等连用形", "steps": ["连用形"], "categories": ["助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True}
            ],
            "exp": {
                "concept_id": "morphology.polarity.polite_negative",
                "title": "敬体否定",
                "function_summary": "以礼貌语体否定动作或状态，过去形式接「でした」构成「ませんでした」。",
                "connection": "动词连用形＋ません；过去否定为动词连用形＋ませんでした。",
                "example_pairs": [
                    {"ja": "今日は学校へ行きません。", "zh": "今天不去学校。"},
                    {"ja": "昨日は雨が降りませんでした。", "zh": "昨天没有下雨。"}
                ]
            },
            "expected_score": 95,
        },
        "volitional": {
            "score": 89, "grade": "B", "category": "verb",
            "issues": ["input_label为「用言」偏简", "attached_*路径label包含「＋う／よう」", "未显式设置output_form: volitional"],
            "summary": [
                "将 execution.input_label 概括为「用言未然形／意向形」，显式设置 output_form: \"volitional\"",
                "将 7 条路径的分支标题统一为简明品词名（「动词」「形容词」「形容动词」「助动词」「文言用言」），去除「＋う／よう」冗余",
                "按维基文法条目体例完善摘要与接续说明"
            ],
            "exe": {"input_label": "用言未然形／意向形", "output_form": "volitional"},
            "paths": [
                {"id": "attached_verb", "group": "动词", "label": "独立词尾「う／よう」", "steps": ["未然形"], "categories": ["動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "attached_auxiliary", "group": "助动词", "label": "独立词尾「う／よう」", "steps": ["未然形"], "categories": ["助動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "verb", "group": "动词", "label": "动词", "steps": ["意向形"], "categories": ["動詞"], "forms": ["volitional"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "形容词", "steps": ["意向形"], "categories": ["形容詞"], "forms": ["volitional"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "形容动词", "steps": ["意向形"], "categories": ["形状詞"], "forms": ["volitional"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "助动词", "steps": ["意向形"], "categories": ["助動詞"], "forms": ["volitional"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "文言用言", "steps": ["意向形"], "categories": ["文語用言"], "forms": ["volitional"], "exact_category": True}
            ],
            "exp": {
                "title": "意向形（う／よう）",
                "function_summary": "表示说话人的意志或打算，以及向对方提出共同行动的提议。",
                "connection": "五段动词「お」段未然形＋う；一段・カ变・サ变动词未然形＋よう（词内已融合时为意向形）。",
                "example_pairs": [
                    {"ja": "一緒に本を読もう。", "zh": "一起读书吧。"},
                    {"ja": "明日は早く起きようと思う。", "zh": "我想明天早点起床。"}
                ]
            },
            "expected_score": 98,
        },
        "ba_connection": {
            "score": 73, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "与文言ど共用ba组「条件／逆接」", "paths含非七组「名词」且exe漏名詞/代名詞显式列出"],
            "summary": [
                "将 execution.rule_group 规范为「条件接续」、input_label 改为「用言假定形」",
                "将 ba 规则组从文言逆接ど拆分，label 规范为「条件接续」，现代条件统一写「假定形」",
                "将 paths 中的「名词」改为七组规范「名词／代词」，并在 input_categories 中显式补全「名詞」「代名詞」"
            ],
            "exe": {"rule_group": "条件接续", "input_label": "用言假定形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞", "文語用言"]},
            "path_label": "条件接续",
            "paths": [
                {"id": "verb", "group": "动词", "label": "假定形", "steps": ["假定形"], "categories": ["動詞"], "forms": ["conditional"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "假定形", "steps": ["假定形"], "categories": ["形容詞"], "forms": ["conditional"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "假定形", "steps": ["假定形"], "categories": ["形状詞"], "forms": ["conditional"], "exact_category": True},
                {"id": "noun", "group": "名词／代词", "label": "判断假定形", "steps": ["判断假定形"], "categories": ["名詞", "代名詞"], "forms": ["conditional"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "假定形", "steps": ["假定形"], "categories": ["助動詞"], "forms": ["conditional"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "已然形", "steps": ["已然形"], "categories": ["文語用言"], "forms": ["conditional"], "exact_category": True}
            ],
            "expected_score": 96,
        },
        "noni_connection": {
            "score": 70, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "paths允许「名词终止/连体+のに」不合语法", "concept缺example_pair", "组内含非七组「名词」"],
            "summary": [
                "将 execution.rule_group 规范为「逆接」、input_label 改为「用言连体形」",
                "将 noni 从共用 attributive_connections 中细化或规范路径：名词前接必须经过「な」（connector: attributive_na）或判断谓语，禁止无标记「名词＋のに」",
                "将 paths 中的「名词」改为七组规范「名词／代词」",
                "为 grammar.connective.noni 补充 2 条双语 example_pair（体现逆接与用途评价）"
            ],
            "exe": {"rule_group": "逆接", "input_label": "用言连体形"},
            "path_label": "逆接／用途与评价／原因",
            "paths": [
                {"id": "verb", "group": "动词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "连体形な／终止形", "steps": ["连体形：な／终止形"], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "noun_na", "group": "名词／代词", "label": "经判断连体形な", "steps": ["判断连体形：な"], "categories": ["名詞", "代名詞"], "forms": ["attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["文語用言"], "forms": ["terminal", "attributive"], "exact_category": True}
            ],
            "exp": {
                "title": "のに",
                "function_summary": "表示前件成立但后件与预期相反的逆接关系，也可表示前项动作的用途或评价基准。",
                "connection": "用言连体形＋のに；名词／ナ形容词词干＋な＋のに。",
                "example_pairs": [
                    {"ja": "約束したのに、彼は来なかった。", "zh": "明明约好了，他却没有来。"},
                    {"ja": "この道具は細かい作業をするのに便利だ。", "zh": "这个工具用来做精细活很方便。"}
                ]
            },
            "expected_score": 94,
        },
        "negative_ba": {
            "score": 57, "grade": "D", "category": "verb",
            "issues": ["execution限exact動詞但seq/paths含形容词与形状词导致运行时报错", "rule_group为「动词活用」", "input_label为日文「動詞」", "concept共用通用假定形"],
            "summary": [
                "修复严重运行时报错：将 execution.input_category_mode 改为 judgement_compatible，input_categories 补全 [\"動詞\", \"形容詞\", \"形状詞\", \"名詞\", \"代名詞\", \"助動詞\"]",
                "将 rule_group 规范为「否定条件」、input_label 改为「动词未然形／形容词连用形／判断连用」",
                "为 negative_ba 建立独立 concept（grammar.conditional.nakereba）及 2 条双语 example_pair，不再与普通假定形混淆",
                "将判断否定路径拆分至七组「ナ形容词」与「名词／代词」"
            ],
            "def": {"concept": "grammar.conditional.nakereba"},
            "exe": {
                "rule_group": "否定条件",
                "input_label": "动词未然形／形容词连用形／判断连用",
                "input_category_mode": "judgement_compatible",
                "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]
            },
            "path_rule_id": "negative_ba",
            "path_label": "否定条件",
            "paths": [
                {"id": "verb", "group": "动词", "label": "未然形", "steps": ["未然形"], "categories": ["動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "未然形", "steps": ["未然形"], "categories": ["助動詞"], "forms": ["irrealis"], "exclude_ctypes": ["助動詞-マス"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连用形く", "steps": ["连用形：く"], "categories": ["形容詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "judgement_na", "group": "ナ形容词", "label": "判断连用形で", "steps": ["词干", "判断连用形：で"], "categories": ["形状詞"], "forms": ["continuative"], "previous_operators": ["copula_de"], "predecessors": [{}, {"equals": {"surface": ["で"]}}], "exact_category": True},
                {"id": "judgement_noun", "group": "名词／代词", "label": "判断连用形で", "steps": ["词干", "判断连用形：で"], "categories": ["名詞", "代名詞"], "forms": ["continuative"], "previous_operators": ["copula_de"], "predecessors": [{}, {"equals": {"surface": ["で"]}}], "exact_category": True}
            ],
            "exp": {
                "concept_id": "grammar.conditional.nakereba",
                "title": "なければ（否定条件）",
                "function_summary": "表示在前项不成立或未实施的条件下，后项成立；口语中可缩略为「なきゃ」。",
                "connection": "动词未然形／形容词连用形く／名词・ナ形容词＋で＋なければ。",
                "example_pairs": [
                    {"ja": "雨が降らなければ、山へ行く。", "zh": "如果不下雨，就去爬山。"},
                    {"ja": "値段が高くなければ買うつもりだ。", "zh": "如果价格不贵，我打算买。"}
                ]
            },
            "expected_score": 96,
        },
        "necessity_negative_ba_naru": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "predicate直接继承negative_ba的非七组瑕疵路径"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」",
                "随 prefix: negative_ba 清洗后自动继承规范七组路径（动词／助动词／イ形容词／ナ形容词／名词／代词）"
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀"},
            "paths": [
                {"id": "verb", "group": "动词", "label": "未然形", "steps": ["未然形"], "categories": ["動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "未然形", "steps": ["未然形"], "categories": ["助動詞"], "forms": ["irrealis"], "exclude_ctypes": ["助動詞-マス"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连用形く", "steps": ["连用形：く"], "categories": ["形容詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "judgement_na", "group": "ナ形容词", "label": "判断连用形で", "steps": ["词干", "判断连用形：で"], "categories": ["形状詞"], "forms": ["continuative"], "previous_operators": ["copula_de"], "predecessors": [{}, {"equals": {"surface": ["で"]}}], "exact_category": True},
                {"id": "judgement_noun", "group": "名词／代词", "label": "判断连用形で", "steps": ["词干", "判断连用形：で"], "categories": ["名詞", "代名詞"], "forms": ["continuative"], "previous_operators": ["copula_de"], "predecessors": [{}, {"equals": {"surface": ["で"]}}], "exact_category": True}
            ],
            "expected_score": 96,
        },

        # ================= AUXILIARY (10) =================
        "te_connection": {
            "score": 76, "grade": "C", "category": "auxiliary",
            "issues": ["execution仅写exact動詞靠代码特判绕过", "paths含非七组「名词」「否定」", "steps末尾含「て/で」受前端耦合限制"],
            "summary": [
                "将 execution.input_category_mode 设为 judgement_compatible，input_categories 补全 7 类实体以真实反映 te 路径范围",
                "将 input_label 规范为「用言连用形／判断词干」",
                "清洗 te 路径 group：将「名词」改为「名词／代词」，将「否定」并入「イ形容词」（注明后续解除前端 steps 末项耦合后再去除「て／で」）"
            ],
            "exe": {
                "input_label": "用言连用形／判断词干",
                "input_category_mode": "judgement_compatible",
                "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞", "副詞"],
                "input_forms": ["continuative", "stem", "terminal", "attributive"]
            },
            "expected_score": 92,
        },
        "te_form": {
            "score": 36, "grade": "D", "category": "auxiliary",
            "issues": ["与te_connection职责完全重复", "无support字段且未进入状态机特判，触发auxiliary_missing_connector必然失效"],
            "summary": [
                "建议废弃／合并：将 rules/features.json 中的 te_form 特征直接归并到 te_connection（或移除此幽灵条目），彻底消除必然触发 auxiliary_missing_connector 的失效规则"
            ],
            "deprecated": True,
            "exe": {"rule_group": "て形接续（待废弃合并）", "input_label": "待合并至 te_connection"},
            "expected_score": 95,
        },
        "te_iru": {
            "score": 82, "grade": "B", "category": "auxiliary",
            "issues": ["input_categories仅動詞漏形容词/形状词（如ないでいる/元気でいる）", "经te继承非七组group", "te路径部分steps过长或含内部术语"],
            "summary": [
                "将 execution.input_label 概括为「用言て形」，input_categories 补充「形容詞」「形状詞」「名詞」「代名詞」「助動詞」",
                "精简继承的 te 路径：全部归入七组规范分组，分支名与条件采用标准用语（如「五段（清音）」「五段（浊音）」「形容动词」）",
                "按维基文法体例完善接续说明与双语例句"
            ],
            "exe": {"input_label": "用言て形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"], "input_forms": ["te"]},
            "exp": {
                "title": "ている（进行／状态持续）",
                "function_summary": "接在用言「て形」后作补助动词，表示动作正在进行、习惯性重复或动作结果形成的持续状态。",
                "connection": "动词／形容词／形容动词て形（て／で）＋いる（口语可缩略为「てる」）。",
                "example_pairs": [
                    {"ja": "今、図書館でレポートを書いている。", "zh": "现在正在图书馆写报告。"},
                    {"ja": "部屋の電気がついている。", "zh": "房间的灯亮着。"}
                ]
            },
            "expected_score": 96,
        },
        "te_kureru": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group退回笼统「补助动词接续」", "order_rank与te_iru不统一", "input_categories仅動詞"],
            "summary": [
                "将 execution.rule_group 细化为「授受」、input_label 改为「用言て形」、order_rank 对齐补助层（31）",
                "为 input_categories 补充「形容詞」「助動詞」（覆盖「行かないでくれた」等否定て形授受）",
                "随 te 路径统一七组分组"
            ],
            "exe": {"rule_group": "授受", "input_label": "用言て形", "input_categories": ["動詞", "形容詞", "助動詞"], "input_forms": ["te"], "order_rank": 31},
            "expected_score": 95,
        },
        "te_ii": {
            "score": 74, "grade": "C", "category": "auxiliary",
            "issues": ["input_label为空", "input_categories漏形状詞/名詞/代名詞（静かでいい）", "concept缺example_pair"],
            "summary": [
                "补齐 execution.input_label 为「用言／体言て形」",
                "为 input_categories 补充「形状詞」「名詞」「代名詞」（覆盖「静かでいい」「学生でもいい」）",
                "为 grammar.permission.te_ii 补充 2 条双语 example_pair（包含肯定许可与「なくていい」不必用法）"
            ],
            "exe": {"input_label": "用言／体言て形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "exp": {
                "example_pairs": [
                    {"ja": "ここに座ってもいいですか。", "zh": "可以坐在这里吗？"},
                    {"ja": "明日は早く来なくていい。", "zh": "明天不必这么早来。"}
                ]
            },
            "expected_score": 95,
        },
        "te_tamaranai": {
            "score": 63, "grade": "D", "category": "auxiliary",
            "issues": ["sequence末项死锁surface:ない导致たまらなかった/たまらなく失效", "rule_group为「补助动词接续」", "concept缺example_pair"],
            "summary": [
                "修复严重序列缺陷：移除 sequences 第二个 token 的 surface: [\"ない\"] 限制，仅保留 pos=助動詞、ctype=助動詞-ナイ，支持「たまらなかった」「たまらなく」",
                "将 execution.rule_group 细化为「强烈感受与持续」（或「评价补助」）、input_label 改为「用言／体言て形」",
                "为 grammar.auxiliary.tamaranai 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "评价补助", "input_label": "用言／体言て形", "input_forms": ["te"]},
            "rules": {
                "sequences": [{
                    "kind": "te_tamaranai",
                    "tokens": [
                        {"equals": {"pos": ["動詞"], "base": ["たまる", "堪る"]}},
                        {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ナイ"]}}
                    ],
                    "forms": ["te"],
                    "operators": ["te_connection"]
                }]
            },
            "exp": {
                "title": "てたまらない（强烈感受）",
                "example_pairs": [
                    {"ja": "家族に会いたくてたまらない。", "zh": "想见家人想得不得了。"},
                    {"ja": "暑い日が続き、冷たい水が飲みたくてたまらなかった。", "zh": "接连大热天，当时非常想喝冷水。"}
                ]
            },
            "expected_score": 95,
        },
        "contracted_te_shimau": {
            "score": 66, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "contracted_te路径混入形容词/名词/否定", "规则组label为三义超长拼接", "concept缺connection"],
            "summary": [
                "将 execution.rule_group 统一为「完成与遗憾」（与 te_shimau 一致）、input_label 改为「动词连用形／て形」",
                "精简 contracted_te 路径组：label 改为「缩约て形接续」，将组内非七组「名词」「否定」规范化并剔除不发生ちゃう／とく缩约的冗余路径",
                "补充 grammar.auxiliary.shimau 的 connection 说明"
            ],
            "exe": {"rule_group": "完成与遗憾", "input_label": "动词连用形／て形"},
            "path_label": "缩约て形接续",
            "paths": [
                {"id": "ichidan", "group": "动词", "label": "一段动词", "steps": ["连用形：去る"], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["上一段", "下一段"], "exclude_previous_operators": ["causative", "passive_potential"], "next": {"starts_with": {"surface": ["て", "ちゃ", "と"]}}, "exact_category": True},
                {"id": "kuru", "group": "动词", "label": "カ变动词", "steps": ["连用形：き"], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["カ行変格"], "next": {"starts_with": {"surface": ["て", "ちゃ", "と"]}}, "exact_category": True},
                {"id": "suru", "group": "动词", "label": "サ变动词", "steps": ["连用形：し"], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["サ行変格"], "next": {"starts_with": {"surface": ["て", "ちゃ", "と"]}}, "exact_category": True},
                {"id": "godan_te", "group": "动词", "label": "五段动词 · 清音", "steps": ["连用形・イ音便／促音便"], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "next": {"starts_with": {"surface": ["て", "ちゃ", "と"]}}, "exact_category": True},
                {"id": "godan_de", "group": "动词", "label": "五段动词 · 浊音", "steps": ["连用形・拨音便／イ音便"], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "next": {"starts_with": {"surface": ["で", "じゃ", "ど"]}}, "exact_category": True},
                {"id": "voice", "group": "助动词", "label": "被动／使役", "steps": ["连用形：去る"], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "previous_operators": ["causative", "passive_potential"], "next": {"starts_with": {"surface": ["て", "ちゃ", "と"]}}, "exact_category": True}
            ],
            "exp": {"connection": "动词て形（て／で）＋しまう；口语缩略为「ちゃう／じゃう」。"},
            "expected_score": 93,
        },
        "inceptive": {
            "score": 86, "grade": "B", "category": "auxiliary",
            "issues": ["input_label为日文「動詞」", "continuative路径含助动词与exe略差"],
            "summary": [
                "将 execution.input_label 规范为「动词连用形」，rule_group 归为「动作阶段」",
                "将 input_categories 补充「助動詞」（兼容使役／被动后接「始める」），并按维基体例补充简要对比说明"
            ],
            "exe": {"rule_group": "动作阶段", "input_label": "动词连用形", "input_categories": ["動詞", "助動詞"]},
            "paths": [
                {"id": "verb", "group": "动词", "label": "动词", "steps": ["连用形"], "categories": ["動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "使役／被动助动词", "steps": ["连用形"], "categories": ["助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True}
            ],
            "exp": {
                "title": "始める（动作开始）",
                "function_summary": "接在动词连用形后作补助动词，表示前项动作或变化开始进行（偏重渐进或有意识启动）。",
                "connection": "动词（及使役／被动助动词）连用形＋始める；自身按下一段动词活用。",
                "example_pairs": [
                    {"ja": "急に雨が降り始めた。", "zh": "突然下起雨来了。"},
                    {"ja": "先月から日本語を勉強し始めた。", "zh": "从上个月开始学日语了。"}
                ]
            },
            "expected_score": 97,
        },
        "excessive": {
            "score": 83, "grade": "B", "category": "auxiliary",
            "issues": ["connections[34]すぎ仅限pos=動詞未兼容接尾辞", "缺乏ない/よい词干+さ+すぎる说明"],
            "summary": [
                "将 execution.rule_group 规范为「过度」，input_label 概括为「动词连用形／形容词词干」",
                "放宽 connections[34] 的 next.pos 为 [\"動詞\", \"接尾辞\"] 以兼容 UniDic 切分",
                "路径标题与条件采用标准用语（「动词」「形容词」「形容动词」）并完善维基式摘要与例句"
            ],
            "exe": {"rule_group": "过度", "input_label": "动词连用形／形容词词干"},
            "paths": [
                {"id": "verb", "group": "动词", "label": "动词", "steps": ["连用形"], "categories": ["動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "形容词", "steps": ["词干"], "categories": ["形容詞"], "forms": ["stem"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "形容动词", "steps": ["词干"], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True}
            ],
            "exp": {
                "title": "すぎる（过度）",
                "function_summary": "接在动词连用形或形容词・形容动词词干后，表示动作数量、频率或性质程度超出适当限度。",
                "connection": "动词连用形／形容词・形容动词词干＋すぎる（「ない／よい」常作「なさすぎる／よさすぎる」）。",
                "example_pairs": [
                    {"ja": "昨日は夜遅くまで働きすぎた。", "zh": "昨天工作到深夜，工作得太多了。"},
                    {"ja": "この部屋は少し広すぎるかもしれない。", "zh": "这个房间可能稍微太大了点。"}
                ]
            },
            "expected_score": 96,
        },
        "ni_naru": {
            "score": 84, "grade": "B", "category": "auxiliary",
            "issues": ["nominal_change路径缺副词na_da分支", "nominal_change路径含非七组「名词」"],
            "summary": [
                "将 execution.input_label 概括为「名词・形容动词＋「に」」",
                "清洗 nominal_change 路径：采用「名词／代词」「形容动词」「情态副词」标准短标题与极简条件行"
            ],
            "exe": {"input_label": "名词・形容动词＋「に」", "input_categories": ["名詞", "代名詞", "形状詞", "副詞"]},
            "paths": [
                {"id": "noun", "group": "名词／代词", "label": "名词／代名词", "steps": ["词干"], "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "形容动词", "steps": ["词干"], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "情态副词", "steps": ["词干（可接「だ」）"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True}
            ],
            "exp": {
                "title": "になる（变化）",
                "function_summary": "表示主体的身份、性质或状态发生转变，成为前项所示的新结果。",
                "connection": "名词＋格助词「に」／形容动词连用形「に」＋なる。",
                "example_pairs": [
                    {"ja": "兄は来年医者になる予定だ。", "zh": "哥哥计划明年成为医生。"},
                    {"ja": "夜になって、あたりが静かになった。", "zh": "到了晚上，周围变得安静了。"}
                ]
            },
            "expected_score": 96,
        },

        # ================= JUDGEMENT (10) =================
        "copula": {
            "score": 73, "grade": "C", "category": "judgement",
            "issues": ["rule_group为「判断与推量」", "input_label为「用言」", "paths含非七组「名词」「用言口语断定否定」"],
            "summary": [
                "将 execution.rule_group 规范为「断定」、input_label 改为「体言／判断词干」",
                "清洗 judgement 路径组：将「名词」改为「名词／代词」，将口语否定判断「じゃない」拆归「イ形容词」「动词」「助动词」并精确限定"
            ],
            "exe": {"rule_group": "断定", "input_label": "体言／判断词干"},
            "paths": [
                {"id": "noun", "group": "名词／代词", "label": "判断词干", "steps": ["判断词干"], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "判断词干", "steps": ["判断词干"], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "具备な／だ资格", "steps": ["词干；具备な／だ接续资格"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "句中显式判断", "steps": ["无活用词干；句中显式判断"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "exact_category": True},
                {"id": "colloquial_predicate_janai_verb", "group": "动词", "label": "口语否定判断じゃ", "steps": ["普通形；口语判断「じゃ」"], "categories": ["動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["じゃ"]}}, "following": {"equals": {"base": ["ない", "無い"]}}},
                {"id": "colloquial_predicate_janai_adj", "group": "イ形容词", "label": "口语否定判断じゃ", "steps": ["普通形；口语判断「じゃ」"], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["じゃ"]}}, "following": {"equals": {"base": ["ない", "無い"]}}}
            ],
            "expected_score": 94,
        },
        "attributive_na": {
            "score": 71, "grade": "C", "category": "judgement",
            "issues": ["rule_group为「判断与推量」", "paths含非七组「名词」「用言」", "steps含日文繁体「終止形・連体形」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「连体修饰」、input_label 改为「体言／判断词干／限定名词化」",
                "清洗 judgement_attributive 路径：将「名词」改为「名词／代词」，「用言」拆归动词／イ形容词／助动词，steps 繁体日文改为中文「终止形／连体形」",
                "为 morphology.form.adjectival_attributive 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "连体修饰", "input_label": "体言／判断词干／限定名词化"},
            "paths": [
                {"id": "na", "group": "ナ形容词", "label": "连体修饰", "steps": ["词干"], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词／代词", "label": "一般判断连体", "steps": ["词干；不后接の／ん"], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "exclude_following": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "noun_nominalization", "group": "名词／代词", "label": "名词化前接", "steps": ["词干；后接の／ん"], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "following": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "adverb", "group": "副词", "label": "具备な／だ资格", "steps": ["词干；具备な／だ接续资格"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "句中显式判断", "steps": ["无活用词干；句中显式判断"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "exact_category": True},
                {"id": "restriction_nominalization_verb", "group": "动词", "label": "限定后名词化接续", "steps": ["终止形／连体形；前接だけ且后接の／ん"], "categories": ["動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "predecessors": [{"equals": {"pos": ["助詞"], "sub": ["副助詞"], "base": ["だけ"]}}], "following": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}}
            ],
            "exp": {
                "title": "连体修饰（な）",
                "function_summary": "连接ナ形容词词干与被修饰名词，或在「名词＋な＋の／ん」中承担连体名词化连接。",
                "connection": "ナ形容词词干＋な＋名词；名词／限定成分＋な＋の／ん。",
                "example_pairs": [
                    {"ja": "静かな部屋で本を読む。", "zh": "在安静的房间里读书。"},
                    {"ja": "彼は学生なのだ。", "zh": "他是学生。"}
                ]
            },
            "expected_score": 94,
        },
        "copula_past": {
            "score": 69, "grade": "C", "category": "judgement",
            "issues": ["sequences[1]でした漏動詞导致ませんでした断链", "paths steps含目标词「だっ／でし／た」", "paths含非七组「名词」"],
            "summary": [
                "修复 sequences[1]（でした）：在 categories 中补充「動詞」与「助動詞」，打通「行きませんでした」等敬体否定过去接续",
                "清洗 judgement_past 路径：从 steps 中移除目标词「だっ／でし」「た」，改为纯前接条件；将「名词」改为「名词／代词」；增加「动词」（经ません）路径"
            ],
            "exe": {"input_categories": ["名詞", "代名詞", "形状詞", "形容詞", "動詞", "助動詞"]},
            "rules": {
                "sequences": [
                    {
                        "categories": ["名詞", "形状詞", "代名詞"],
                        "kind": "copula_past",
                        "forms": ["stem", "terminal", "attributive"],
                        "tokens": [
                            {"equals": {"pos": ["助動詞"], "surface": ["だっ"], "ctype": ["助動詞-ダ"]}},
                            {"equals": {"ctype": ["助動詞-タ"], "pos": ["助動詞"]}, "starts_with": {"cform": ["終止形", "連体形", "基本形"]}}
                        ]
                    },
                    {
                        "categories": ["名詞", "形状詞", "代名詞", "形容詞", "動詞", "助動詞"],
                        "kind": "copula_past",
                        "forms": ["stem", "terminal", "attributive", "continuative"],
                        "tokens": [
                            {"equals": {"pos": ["助動詞"], "surface": ["でし"], "ctype": ["助動詞-デス"]}},
                            {"equals": {"ctype": ["助動詞-タ"], "pos": ["助動詞"]}, "starts_with": {"cform": ["終止形", "連体形", "基本形"]}}
                        ]
                    }
                ]
            },
            "paths": [
                {"id": "noun", "group": "名词／代词", "label": "判断词干（だった／でした）", "steps": ["词干"], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "判断词干（だった／でした）", "steps": ["词干"], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "敬体过去（でした）", "steps": ["终止形／连体形"], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "verb_polite_neg", "group": "动词", "label": "敬体否定过去（ませんでした）", "steps": ["敬体否定：ません"], "categories": ["動詞"], "previous_operators": ["polite_negative"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "具备な／だ资格", "steps": ["词干；具备な／だ接续资格"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "句中显式判断", "steps": ["无活用词干；句中显式判断"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "exact_category": True}
            ],
            "expected_score": 95,
        },
        "politeness_desu": {
            "score": 70, "grade": "C", "category": "judgement",
            "issues": ["与deshou共用polite_judgement", "允许动词continuative接です不合法", "paths含助动词但exe未列出", "含非七组「名词」"],
            "summary": [
                "将 execution.rule_group 规范为「敬体」、input_categories 补充「助動詞」",
                "从 polite_judgement 拆分出独立 politeness_desu 规则组（不再与推量でしょう混排）",
                "移除动词／助动词路径中不合语法的 continuative 许可，仅保留准体/终止/连体（如「行くのです」或口语「行くです」标记为口语）",
                "将「名词」改为「名词／代词」"
            ],
            "exe": {"rule_group": "敬体", "input_label": "体言／判断词干／用言终结", "input_categories": ["名詞", "代名詞", "形状詞", "形容詞", "動詞", "助動詞"]},
            "path_rule_id": "politeness_desu",
            "path_label": "敬体",
            "paths": [
                {"id": "noun", "group": "名词／代词", "label": "判断词干", "steps": ["词干"], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "判断词干", "steps": ["词干"], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "verb", "group": "动词", "label": "敬体收尾（口语／准体后）", "steps": ["终止形／连体形"], "categories": ["動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "助动词敬体收尾", "steps": ["终止形／连体形"], "categories": ["助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "具备な／だ资格", "steps": ["词干；具备な／だ接续资格"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "句中显式判断", "steps": ["无活用词干；句中显式判断"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "exact_category": True}
            ],
            "expected_score": 95,
        },
        "sou_modality": {
            "score": 76, "grade": "C", "category": "judgement",
            "issues": ["rule_group只写「样态判断」漏传闻", "connections含形容词continuative且缺文言", "paths含非七组「名词」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「样态／传闻」、input_label 改为「用言连用形・词干（样态）／普通形（传闻）」，补全「代名詞」「文語用言」",
                "精细化 connections[7]：样态分支限定 动词连用形 与 形容词／形状词词干（移除错误的高くそうだ连用形）；传闻分支允许 用言终止／连体形",
                "清洗 sou 路径中的「名词」为「名词／代词」",
                "为 grammar.modality.sou 补充 2 条分别对应「样态」与「传闻」的双语 example_pair"
            ],
            "exe": {
                "rule_group": "样态／传闻",
                "input_label": "用言连用形・词干（样态）／普通形（传闻）",
                "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞", "文語用言"]
            },
            "rules": {
                "connections": [{
                    "index": 7,
                    "action": "attach",
                    "when": [
                        {"categories": ["動詞", "助動詞"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["助動詞", "形状詞"]}}, "forms": ["continuative"]},
                        {"categories": ["動詞", "形容詞", "助動詞", "形状詞", "文語用言"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["助動詞", "形状詞"]}}, "forms": ["terminal", "attributive"]},
                        {"categories": ["動詞", "形容詞", "助動詞", "形状詞", "文語用言"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["名詞"], "sub": ["助動詞語幹"]}}, "forms": ["terminal", "attributive"]},
                        {"categories": ["形容詞", "形状詞"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["助動詞", "形状詞"]}}, "forms": ["stem"]},
                        {"categories": ["形容詞", "形状詞"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["名詞"], "sub": ["助動詞語幹"]}}, "forms": ["stem"]}
                    ],
                    "kinds": ["sou_modality"]
                }]
            },
            "exp": {
                "example_pairs": [
                    {"ja": "今にも雨が降りそうだ。", "zh": "眼看就要下雨了。（样态）"},
                    {"ja": "天気予報によると、明日は雨だそうだ。", "zh": "据天气预报说，明天有雨。（传闻）"}
                ]
            },
            "expected_score": 96,
        },
        "ge_appearance": {
            "score": 93, "grade": "A", "category": "judgement",
            "issues": ["paths含「名词」「形状词可能词干」「性质名词化さ后接」等内部黑话", "input_label末尾带「等」字"],
            "summary": [
                "将 execution.input_label 概括为「词干／动词连用形」，rule_group 统一为「神情／样态」",
                "改用标准维基语法术语重构路径分支名：去除「形状词可能词干」「さ后接」等黑话，改为「形容动词」「形容动词性名词」「「さ」派生名词」与「词干＋「さ」」"
            ],
            "exe": {"rule_group": "神情／样态", "input_label": "词干／动词连用形"},
            "paths": [
                {"id": "adjective", "group": "イ形容词", "label": "形容词", "steps": ["词干（含「たい／ない」）"], "categories": ["形容詞"], "forms": ["stem"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "形容动词", "steps": ["词干"], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "noun_keiyoudoushi", "group": "名词／代词", "label": "形容动词性名词", "steps": ["词干"], "categories": ["名詞"], "forms": ["stem"], "exact_category": True, "exclude_previous_operators": ["nominalization"]},
                {"id": "noun_sa", "group": "名词／代词", "label": "「さ」派生名词", "steps": ["词干＋「さ」"], "categories": ["名詞"], "forms": ["stem"], "exact_category": True, "previous_operators": ["nominalization"]},
                {"id": "verb", "group": "动词", "label": "动词", "steps": ["连用形"], "categories": ["動詞"], "forms": ["continuative"], "exact_category": True}
            ],
            "exp": {
                "title": "げ（神情／样态）",
                "function_summary": "接在形容词・形容动词词干、部分名词或动词连用形后构成形容动词词干，表示外观、神态或举止流露出的某种倾向。",
                "connection": "形容词／形容动词词干、形容动词性名词、「なさ／よさ」或部分动词连用形＋げ；后续按形容动词活用。",
                "example_pairs": [
                    {"ja": "彼女は寂しげな目で窓の外を見ていた。", "zh": "她带着寂寞的神情看着窗外。"},
                    {"ja": "何か言いたげな顔をしてこちらを見た。", "zh": "露出一副欲言又止的神情朝这边看过来。"}
                ]
            },
            "expected_score": 99,
        },
        "you_modality": {
            "score": 68, "grade": "C", "category": "judgement",
            "issues": ["exe缺代名詞导致私のような在Stem时报错", "paths.label只写「推量」漏比况", "paths允许名词+な+よう不规范", "concept缺example_pair"],
            "summary": [
                "将 execution.input_categories 补全「代名詞」、rule_group 规范为「比况／推量」、input_label 改为「用言连体形／名词＋の」",
                "清洗 you 路径组：label 改为「比况／推量」，将「名词」改为「名词／代词」，移除或收紧不规范的「名词＋な＋よう」，规范「名词＋の」条件行",
                "为 grammar.modality.you 补充 2 条覆盖推量与比况的双语 example_pair"
            ],
            "exe": {"rule_group": "比况／推量", "input_label": "用言连体形／名词＋の", "input_categories": ["動詞", "形容詞", "名詞", "代名詞", "形状詞", "助動詞"]},
            "path_label": "比况／推量",
            "paths": [
                {"id": "verb", "group": "动词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "连体形な", "steps": ["连体形：な"], "categories": ["形状詞"], "forms": ["attributive"], "exact_category": True},
                {"id": "noun", "group": "名词／代词", "label": "经の接续", "steps": ["词干；后接の"], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の"]}}},
                {"id": "auxiliary", "group": "助动词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["助動詞"], "forms": ["terminal", "attributive"], "exact_category": True}
            ],
            "exp": {
                "title": "ようだ（比况／推量）",
                "example_pairs": [
                    {"ja": "外に誰か来たようだ。", "zh": "外面好像有人来了。（推量）"},
                    {"ja": "まるで夢のような話だ。", "zh": "简直像梦一样的故事。（比况）"}
                ]
            },
            "expected_score": 95,
        },
        "rashii_modality": {
            "score": 72, "grade": "C", "category": "judgement",
            "issues": ["exe缺代名詞", "paths含非七组「名词」", "concept缺example_pair"],
            "summary": [
                "将 execution.input_categories 补全「代名詞」、rule_group 规范为「推量」、input_label 改为「体言／用言普通形」",
                "清洗 rashii 路径中的「名词」为七组规范「名词／代词」",
                "为 grammar.modality.rashii 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "推量", "input_label": "体言／用言普通形", "input_categories": ["動詞", "形容詞", "名詞", "代名詞", "形状詞", "助動詞"]},
            "exp": {
                "title": "らしい（推量）",
                "example_pairs": [
                    {"ja": "明日は雪が降るらしい。", "zh": "听说／看样子明天会下雪。"},
                    {"ja": "彼はその計画に参加しないらしい。", "zh": "他好像不参加那个计划。"}
                ]
            },
            "expected_score": 95,
        },
        "hazu_modality": {
            "score": 65, "grade": "C", "category": "judgement",
            "issues": ["exe缺代名詞", "rule_group为「判断与推量」", "paths允许名词+な+はず不规范", "steps含内部术语「连续词尾成员」", "concept缺example_pair"],
            "summary": [
                "将 execution.input_categories 补全「代名詞」、rule_group 规范为「预期」、input_label 改为「用言连体形／名词＋の」",
                "清洗 hazu 路径：移除不规范的「名词＋な＋はず」，「名词」改为「名词／代词」，steps 去除内部术语改为「词干；后接の」",
                "为 grammar.expectation.hazu 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "预期", "input_label": "用言连体形／名词＋の", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": [
                {"id": "verb", "group": "动词", "label": "连体形", "steps": ["连体形"], "categories": ["動詞"], "forms": ["attributive"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连体形", "steps": ["连体形"], "categories": ["形容詞"], "forms": ["attributive"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "连体形な", "steps": ["连体形：な"], "categories": ["形状詞"], "forms": ["attributive"], "exact_category": True},
                {"id": "noun", "group": "名词／代词", "label": "经の接续", "steps": ["词干；后接の"], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の"]}}},
                {"id": "auxiliary", "group": "助动词", "label": "连体形", "steps": ["连体形"], "categories": ["助動詞"], "forms": ["attributive"], "exact_category": True}
            ],
            "exp": {
                "title": "はず（预期）",
                "example_pairs": [
                    {"ja": "彼はもうすぐ到着するはずだ。", "zh": "他按理说很快就要到了。"},
                    {"ja": "この道はいつも静かなはずだ。", "zh": "这条路平时应该是安静的。"}
                ]
            },
            "expected_score": 95,
        },
        "obligation": {
            "score": 74, "grade": "C", "category": "judgement",
            "issues": ["paths含助动词但exe缺助動詞", "独立べき未进入现代当为", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「当为」、input_label 改为「动词／助动词终止・连体形」、input_categories 补充「助動詞」",
                "补充 grammar.obligation.beki 的 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "当为", "input_label": "动词／助动词终止・连体形", "input_categories": ["動詞", "助動詞", "文語用言"]},
            "exp": {
                "title": "べきだ（当为）",
                "example_pairs": [
                    {"ja": "一度交わした約束は守るべきだ。", "zh": "一旦许下的承诺就应当遵守。"},
                    {"ja": "もっと早く専門家に相談すべきだった。", "zh": "本应该更早向专家咨询的。"}
                ]
            },
            "expected_score": 94,
        },

        # ================= CLASSICAL (10) =================
        "classical_adjective": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group「文言形容词活用」偏窄", "paths的label/steps全为8形长串且混入「假定形」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言用言范式」、input_label 改为「文言用言词干／词尾」",
                "精简 5 条路径的 label 与 steps，去掉混入的现代「假定形」，规范为「文言词内六形（未然／连用／终止／连体／已然／命令）」",
                "为 grammar.classical.adjective 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言用言范式", "input_label": "文言用言词干／词尾"},
            "paths": [
                {"id": p["id"], "group": p["group"], "label": "文言六活用形", "steps": ["未然／连用／终止／连体／已然／命令形"], "categories": p["categories"], "forms": p["forms"], "exact_category": True}
                for p in []  # placeholder replaced below
            ],
            "exp": {
                "title": "文言用言活用",
                "example_pairs": [
                    {"ja": "美しき花を眺む。", "zh": "眺望美丽的花朵。"},
                    {"ja": "堂々たる態度で語る。", "zh": "以堂堂正正的态度讲述。"}
                ]
            },
            "expected_score": 94,
        },
        "classical_ru": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group为「下二段型」", "input_label为日文", "paths.label含「受身」", "steps长串重复", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言被动／可能等」、input_label 改为「四段／ナ变／ラ变未然形」",
                "清洗 paths：paths.label 统一为「被动／自发／可能／尊敬」，各路径 label 精简为「四段／ナ变／ラ变」、steps 精简为「未然形」",
                "更新 grammar.classical.ru 摘要用语（「受身」→「被动」）并补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言被动／可能等", "input_label": "四段／ナ变／ラ变未然形"},
            "path_label": "被动／自发／可能／尊敬",
            "paths": [
                {"id": "input0_classical", "group": "文言用言", "label": "四段／ナ变／ラ变", "steps": ["未然形"], "input": "input0", "categories": ["文語用言"], "forms": ["irrealis"], "ctypes": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"]},
                {"id": "input0_verb", "group": "动词", "label": "四段／ナ变／ラ变", "steps": ["未然形"], "input": "input0", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"]}
            ],
            "exp": {
                "title": "る（文言被动／自发／可能／尊敬）",
                "function_summary": "文言助动词「る」，接在四段、ナ变、ラ变动词未然形后，表示被动、自发、可能或尊敬。",
                "connection": "四段・ナ变・ラ变动词未然形＋る。",
                "example_pairs": [
                    {"ja": "人に笑はる。", "zh": "被人嘲笑。（被动）"},
                    {"ja": "故郷の母が思はる。", "zh": "不禁想起故乡的母亲。（自发）"}
                ]
            },
            "expected_score": 95,
        },
        "classical_sasu": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group为「下二段型」", "input_label为日文", "steps写成「排除指定活用型」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言使役／尊敬」、input_label 改为「四段・ナ变・ラ变以外未然形」",
                "精简 paths 的 label 为「一段／二段／カ变／サ变等」、steps 为「未然形；排除四段・ナ变・ラ变」",
                "为 grammar.classical.sasu 补充接续说明及 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言使役／尊敬", "input_label": "四段・ナ变・ラ变以外未然形"},
            "paths": [
                {"id": "input0_classical", "group": "文言用言", "label": "一段／二段／カ变／サ变等", "steps": ["未然形；排除四段・ナ变・ラ变"], "input": "input0", "categories": ["文語用言"], "forms": ["irrealis"], "exclude_ctypes": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"]},
                {"id": "input0_verb", "group": "动词", "label": "一段／二段／カ变／サ变等", "steps": ["未然形；排除四段・ナ变・ラ变"], "input": "input0", "categories": ["動詞"], "forms": ["irrealis"], "exclude_ctypes": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"]}
            ],
            "exp": {
                "title": "さす（文言使役／尊敬）",
                "function_summary": "文言助动词「さす」，接在四段、ナ变、ラ变以外的用言未然形后，表示使役或最高尊敬。",
                "connection": "四段・ナ变・ラ变以外动词未然形＋さす。",
                "example_pairs": [
                    {"ja": "使者に文を見せさす。", "zh": "让使者看信件。（使役）"},
                    {"ja": "帝、歌を詠ませ給ふ。", "zh": "天皇陛下吟咏和歌。（尊敬）"}
                ]
            },
            "expected_score": 95,
        },
        "classical_ki": {
            "score": 67, "grade": "C", "category": "classical",
            "issues": ["inputs含terminal缺古典依据说明", "rule_group为「特殊型」", "input_label为日文", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言过去」、input_label 改为「用言连用形」",
                "将 classical_aux.inputs 中「终止形」从无条件放宽改为明确注释（或拆出独立容错说明），路径 label 区分标准连用形与 UniDic 终止形容错",
                "为 grammar.classical.ki 补充摘要细节及 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言过去", "input_label": "用言连用形"},
            "paths": [
                {"id": "input0_classical", "group": "文言用言", "label": "文言用言连用", "steps": ["连用形（含部分分词终止形兼容）"], "input": "input0", "categories": ["文語用言"], "forms": ["continuative", "terminal"]},
                {"id": "input0_verb", "group": "动词", "label": "动词连用", "steps": ["连用形（含部分分词终止形兼容）"], "input": "input0", "categories": ["動詞"], "forms": ["continuative", "terminal"]}
            ],
            "exp": {
                "title": "き（文言过去）",
                "function_summary": "文言过去助动词「き」，主要表示说话人亲身经历的过去事实。",
                "connection": "用言连用形＋き（接カ变・サ变时存在「来し／せし」等特殊搭配）。",
                "example_pairs": [
                    {"ja": "昔、その山を見き。", "zh": "从前曾见过那座山。"},
                    {"ja": "若かりし日々を思ふ。", "zh": "追忆年轻时的岁月。"}
                ]
            },
            "expected_score": 94,
        },
        "classical_ri": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「ラ変型」", "input_label为日文", "paths.label词序不统一", "steps长串重复", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言完了／存续」、input_label 改为「サ变未然形／四段已然形」",
                "清洗路径：paths.label 统一为「完了／存续」，子路径 label 简明写「サ变」「四段」，steps 写「未然形」「已然形」",
                "为 grammar.classical.ri 补充摘要与 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言完了／存续", "input_label": "サ变未然形／四段已然形"},
            "path_label": "完了／存续",
            "paths": [
                {"id": "input0_classical", "group": "文言用言", "label": "サ变", "steps": ["未然形"], "input": "input0", "categories": ["文語用言"], "forms": ["irrealis"], "ctypes": ["文語サ行変格", "サ行変格"]},
                {"id": "input0_verb", "group": "动词", "label": "サ变", "steps": ["未然形"], "input": "input0", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["文語サ行変格", "サ行変格"]},
                {"id": "input1_classical", "group": "文言用言", "label": "四段", "steps": ["已然形"], "input": "input1", "categories": ["文語用言"], "forms": ["conditional"], "ctypes": ["文語四段", "四段"]},
                {"id": "input1_verb", "group": "动词", "label": "四段", "steps": ["已然形"], "input": "input1", "categories": ["動詞"], "forms": ["conditional"], "ctypes": ["文語四段", "四段"]}
            ],
            "exp": {
                "title": "り（文言完了／存续）",
                "function_summary": "文言助动词「り」，表示动作已经完成或动作结果持续存在。",
                "connection": "サ变动词未然形（せ）＋り；四段动词已然形＋り。",
                "example_pairs": [
                    {"ja": "桜の花咲けり。", "zh": "樱花盛开着。"},
                    {"ja": "人多く集まれり。", "zh": "众人已经聚集于此。"}
                ]
            },
            "expected_score": 96,
        },
        "classical_classical_nu": {
            "score": 61, "grade": "D", "category": "classical",
            "issues": ["完了ぬinputs误含irrealis未然形极易误吞否定ぬ", "rule_group为「ナ変型」", "input_label为日文", "concept缺example_pair"],
            "summary": [
                "修复严重语言学误判：从 classical_aux.inputs 中移除「irrealis」（未然形），完了助动词「ぬ」只接连用形，绝不接未然形（未然形＋ぬ为否定ず的连体形）",
                "将 execution.rule_group 规范为「文言完了／自然成立」、input_label 改为「用言连用形」",
                "将路径 steps 修正为「连用形」，为 grammar.classical.nu 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言完了／自然成立", "input_label": "用言连用形"},
            "rules": {
                "classical_aux": [{
                    "lemma": "ぬ", "rule": "classical_classical_nu", "class_name": "ナ変型",
                    "ctype": ["助動詞-ヌ", "文語助動詞-ヌ"],
                    "forms": {"未然形": ["な"], "連用形": ["に"], "終止形": ["ぬ"], "連体形": ["ぬる"], "已然形": ["ぬれ"], "命令形": ["ね"]},
                    "connection": ["連用形"],
                    "inputs": [{"id": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"]}]
                }]
            },
            "paths": [
                {"id": "input0_classical", "group": "文言用言", "label": "文言用言连用", "steps": ["连用形"], "input": "input0", "categories": ["文語用言"], "forms": ["continuative"]},
                {"id": "input0_verb", "group": "动词", "label": "动词连用", "steps": ["连用形"], "input": "input0", "categories": ["動詞"], "forms": ["continuative"]}
            ],
            "exp": {
                "title": "ぬ（文言完了／自然成立）",
                "function_summary": "文言助动词「ぬ」，接在用言连用形后表示动作完成、变化自然成立或确信。",
                "connection": "用言连用形＋ぬ（注意与接在未然形后的否定「ず」连体形「ぬ」区分）。",
                "example_pairs": [
                    {"ja": "春過ぎて夏来にけり。", "zh": "春去夏已至。"},
                    {"ja": "花はみな散りぬ。", "zh": "花儿全都凋零了。"}
                ]
            },
            "expected_score": 96,
        },
        "classical_beshi": {
            "score": 67, "grade": "C", "category": "classical",
            "issues": ["input0未排除ズ/ヌ", "input1路径steps长达110+字符撑爆UI", "rule_group笼统为「文言助动词」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言推量／当然」、input_label 改为「用言终止形／ラ变系连体形」",
                "在 classical_aux.inputs[0] 的 exclude_ctype 补齐「助動詞-ズ」「助動詞-ヌ」「文語助動詞-ズ」「文語助動詞-ヌ」与 input1 互斥",
                "精简全部 10 条路径的 label 与 steps（例如「非ラ变系」「终止形」；「ラ变系（含ケリ・タリ・リ・ズ等）」「连体形」），彻底消除超长 UI 溢出",
                "为 grammar.classical.beshi 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言推量／当然", "input_label": "用言终止形／ラ变系连体形"},
            "path_label": "推量／当然等",
            "paths": [
                {"id": "input0_classical", "group": "文言用言", "label": "非ラ变系用言", "steps": ["终止形"], "input": "input0", "categories": ["文語用言"], "forms": ["terminal"]},
                {"id": "input0_verb", "group": "动词", "label": "非ラ变动词", "steps": ["终止形"], "input": "input0", "categories": ["動詞"], "forms": ["terminal"]},
                {"id": "input0_adjective", "group": "イ形容词", "label": "イ形容词", "steps": ["终止形"], "input": "input0", "categories": ["形容詞"], "forms": ["terminal"]},
                {"id": "input0_na", "group": "ナ形容词", "label": "ナ形容词", "steps": ["终止形"], "input": "input0", "categories": ["形状詞"], "forms": ["terminal"]},
                {"id": "input0_auxiliary", "group": "助动词", "label": "非ラ变型助动词", "steps": ["终止形"], "input": "input0", "categories": ["助動詞"], "forms": ["terminal"]},
                {"id": "input1_classical", "group": "文言用言", "label": "ラ变系・カリ／ザリ型", "steps": ["连体形"], "input": "input1", "categories": ["文語用言"], "forms": ["attributive"]},
                {"id": "input1_verb", "group": "动词", "label": "ラ变动词", "steps": ["连体形"], "input": "input1", "categories": ["動詞"], "forms": ["attributive"]},
                {"id": "input1_adjective", "group": "イ形容词", "label": "カリ活用", "steps": ["连体形"], "input": "input1", "categories": ["形容詞"], "forms": ["attributive"]},
                {"id": "input1_na", "group": "ナ形容词", "label": "ナリ活用", "steps": ["连体形"], "input": "input1", "categories": ["形状詞"], "forms": ["attributive"]},
                {"id": "input1_auxiliary", "group": "助动词", "label": "ラ变型助动词（ケリ・タリ・リ・ズ等）", "steps": ["连体形"], "input": "input1", "categories": ["助動詞"], "forms": ["attributive"]}
            ],
            "exp": {
                "example_pairs": [
                    {"ja": "明日必ず行くべし。", "zh": "明天务必前往。"},
                    {"ja": "守るべき約束を忘るな。", "zh": "勿忘应当遵守的约定。"}
                ]
            },
            "expected_score": 95,
        },
        "classical_mu": {
            "score": 74, "grade": "C", "category": "classical",
            "issues": ["rule_group为「四段型」", "input_label偏简为「未然形」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言推量／意志」、input_label 改为「用言未然形」",
                "为 grammar.classical.mu 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言推量／意志", "input_label": "用言未然形"},
            "exp": {
                "example_pairs": [
                    {"ja": "いざ、都へ行かむ。", "zh": "来吧，前往京城吧。（意志）"},
                    {"ja": "明日は雨降らむ。", "zh": "明天大概要下雨吧。（推量）"}
                ]
            },
            "expected_score": 96,
        },
        "classical_nari_copula": {
            "score": 72, "grade": "C", "category": "classical",
            "issues": ["rule_group为「ナリ活用」", "paths含非七组「名词」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言断定／存在」、input_label 改为「体言词干／用言连体形」",
                "将 paths 中的「名词」改为七组规范「名词／代词」",
                "为 grammar.classical.nari_copula 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "文言断定／存在", "input_label": "体言词干／用言连体形"},
            "exp": {
                "example_pairs": [
                    {"ja": "春はあけぼのなり。", "zh": "春以黎明为最美。（断定）"},
                    {"ja": "都にあるなり。", "zh": "乃在京城之中。（存在／断定）"}
                ]
            },
            "expected_score": 95,
        },
        "classical_gotoshi": {
            "score": 69, "grade": "C", "category": "classical",
            "issues": ["缺display_forms", "sequences漏形状詞/助動詞", "paths.label为「如同／仿佛」不统一", "paths含非七组「名词」", "concept缺example_pair"],
            "summary": [
                "在 definition 中补齐 display_forms: [\"ごとし\", \"ごとき\"] 与 variants 配套",
                "将 execution.rule_group 规范为「文言比况」、input_label 改为「体言＋の／用言连体形」",
                "为 sequences 补充「形状詞」「助動詞」；将 paths.label 统一为「比况」、组名「名词」改为「名词／代词」",
                "为 grammar.classical.gotoshi 补充 2 条双语 example_pair"
            ],
            "def": {"display_forms": ["ごとし", "ごとき"]},
            "exe": {"rule_group": "文言比况", "input_label": "体言＋の／用言连体形"},
            "rules": {
                "sequences": [{
                    "kind": "classical_gotoshi",
                    "head": 1,
                    "tokens": [
                        {"equals": {"surface": ["の"], "pos": ["助詞"], "sub": ["格助詞", "連体化"]}},
                        {"equals": {"pos": ["助動詞", "形容詞"], "base": ["ごとし", "如し"]}}
                    ],
                    "forms": ["stem", "terminal", "attributive"],
                    "categories": ["名詞", "代名詞", "動詞", "形容詞", "形状詞", "助動詞", "文語用言"]
                }]
            },
            "path_label": "比况",
            "exp": {
                "example_pairs": [
                    {"ja": "光陰矢のごとし。", "zh": "光阴似箭。"},
                    {"ja": "雪のごとき白き肌。", "zh": "如雪般洁白的肌肤。"}
                ]
            },
            "expected_score": 95,
        },

        # ================= CONVERSION / ADVERB / INSERTION (10) =================
        "desire": {
            "score": 86, "grade": "B", "category": "conversion",
            "issues": ["input_label为日文「動詞」", "rule_group「主观愿望」可统一为「愿望」", "concept缺connection说明"],
            "summary": [
                "将 execution.rule_group 统一为「愿望」、input_label 改为「动词连用形」、input_categories 补充「助動詞」",
                "按维基文法体例完善摘要、接续说明与双语例句"
            ],
            "exe": {"rule_group": "愿望", "input_label": "动词连用形", "input_categories": ["動詞", "助動詞"]},
            "paths": [
                {"id": "verb", "group": "动词", "label": "动词", "steps": ["连用形"], "categories": ["動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "使役／被动助动词", "steps": ["连用形"], "categories": ["助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True}
            ],
            "exp": {
                "title": "たい（愿望）",
                "function_summary": "接在动词连用形后，表达说话人自身（或疑问句中第二人称）想要做某事的愿望；整体按形容词活用。",
                "connection": "动词（及使役／被动助动词）连用形＋たい。",
                "example_pairs": [
                    {"ja": "熱いお茶を飲みたい。", "zh": "想喝热茶。"},
                    {"ja": "今年の夏は北海道へ行ってみたい。", "zh": "今年夏天想去北海道看看。"}
                ]
            },
            "expected_score": 97,
        },
        "ease": {
            "score": 86, "grade": "B", "category": "conversion",
            "issues": ["input_label为日文「動詞」", "rule_group为「形容词转换」未体现难易功能"],
            "summary": [
                "将 execution.rule_group 统一为「难易」、input_label 改为「动词连用形」、input_categories 补充「助動詞」",
                "按维基文法体例完善摘要与接续说明"
            ],
            "exe": {"rule_group": "难易", "input_label": "动词连用形", "input_categories": ["動詞", "助動詞"]},
            "paths": [
                {"id": "verb", "group": "动词", "label": "动词", "steps": ["连用形"], "categories": ["動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "助动词", "steps": ["连用形"], "categories": ["助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True}
            ],
            "exp": {
                "title": "やすい（容易）",
                "function_summary": "接在动词连用形后构成形容词，表示前项动作易于实施或具有易于发生某种变化的倾向。",
                "connection": "动词连用形＋やすい；后续按形容词活用。",
                "example_pairs": [
                    {"ja": "この本は説明が丁寧で読みやすい。", "zh": "这本书解说细致，很容易读。"},
                    {"ja": "ガラスのコップは壊れやすい。", "zh": "玻璃杯很容易碎。"}
                ]
            },
            "expected_score": 97,
        },
        "nominalization": {
            "score": 81, "grade": "B", "category": "conversion",
            "issues": ["有variant.form: の但缺display_forms", "paths含非七组「名词」「用言」与黑话「谓语连体形」「经连体修饰な」", "no_classical缺少connections支持", "grammar.functional.sa缺example_pair"],
            "summary": [
                "补齐 display_forms: [\"さ\", \"の\"]；input_label 概括为「用言词干（さ）／连体形（の）」",
                "使用标准术语与极简短句重构 12 条路径（去除「谓语连体形」「经连体修饰な」等绕口标签，改用「形容动词」「经「な」接「の」」「连体形＋「だけな」」）",
                "在 connections[23]/[25] 补充「文語用言」与路径一致；为 grammar.functional.sa 补充 2 条双语例句"
            ],
            "def": {"display_forms": ["さ", "の"]},
            "exe": {"input_label": "词干（さ）／连体形（の）"},
            "paths": [
                {"id": "no_judgement_noun", "group": "名词／代词", "label": "名词谓语接「の」", "steps": ["连体形"], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "exact_category": True, "exclude_previous_operators": ["attributive_na"], "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "no_noun_na", "group": "名词／代词", "label": "经「な」接「の」", "steps": ["词干＋「な」"], "categories": ["名詞", "代名詞"], "forms": ["attributive"], "exact_category": True, "connector": "attributive_na", "connector_paths": ["noun_nominalization"], "next": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "sa_adjective", "group": "イ形容词", "label": "性质名词化「さ」", "steps": ["词干"], "categories": ["形容詞"], "forms": ["stem"], "exact_category": True, "next": {"equals": {"base": ["さ"]}}},
                {"id": "sa_na", "group": "ナ形容词", "label": "性质名词化「さ」", "steps": ["词干"], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True, "next": {"equals": {"base": ["さ"]}}},
                {"id": "sa_auxiliary", "group": "助动词", "label": "性质名词化「さ」", "steps": ["词干"], "categories": ["助動詞"], "forms": ["stem"], "exact_category": True, "next": {"equals": {"base": ["さ"]}}},
                {"id": "no_verb", "group": "动词", "label": "准体助词「の」", "steps": ["连体形"], "categories": ["動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}, "exclude_previous_operators": ["attributive_na"]},
                {"id": "no_adjective", "group": "イ形容词", "label": "准体助词「の」", "steps": ["连体形"], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}, "exclude_previous_operators": ["attributive_na"]},
                {"id": "no_na", "group": "ナ形容词", "label": "形容动词接「の」", "steps": ["连体形"], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "exact_category": True, "exclude_previous_operators": ["attributive_na"], "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "no_na_attributive", "group": "ナ形容词", "label": "经「な」接「の」", "steps": ["词干＋「な」"], "categories": ["形状詞"], "forms": ["attributive"], "exact_category": True, "connector": "attributive_na", "connector_paths": ["na", "adverb", "adverb_context"], "next": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "no_auxiliary", "group": "助动词", "label": "准体助词「の」", "steps": ["连体形"], "categories": ["助動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}, "exclude_previous_operators": ["attributive_na"]},
                {"id": "no_classical", "group": "文言用言", "label": "准体助词「の」", "steps": ["连体形"], "categories": ["文語用言"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "no_restriction_na_verb", "group": "动词", "label": "「だけ」后接「の」", "steps": ["连体形＋「だけな」"], "categories": ["動詞"], "forms": ["attributive"], "exact_category": True, "connector": "attributive_na", "connector_paths": ["restriction_nominalization"], "next": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}}
            ],
            "exp": {
                "title": "さ（性质名词化）",
                "function_summary": "接尾辞「さ」接在形容词或形容动词词干后，将性质、程度或状态转化为抽象名词。",
                "connection": "形容词・形容动词词干／「ない・たい」词干＋さ。",
                "example_pairs": [
                    {"ja": "山の高さを測る。", "zh": "测量山的高度。"},
                    {"ja": "静かさが心地よい。", "zh": "宁静令人感到舒适。"}
                ]
            },
            "expected_score": 96,
        },
        "koto_nominalization": {
            "score": 78, "grade": "C", "category": "conversion",
            "issues": ["input_label为空", "缺形状詞(+な)+こと路径与connections", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「内容名词化」、input_label 补齐为「用言连体形」、input_categories 补充「形状詞」",
                "为 connections[2] 与 koto 路径补充「ナ形容词」（经「な」或连体形）分支",
                "为 grammar.formal.koto 补充 2 条双语 example_pair"
            ],
            "exe": {"rule_group": "内容名词化", "input_label": "用言连体形", "input_categories": ["動詞", "形容詞", "形状詞", "助動詞"]},
            "paths": [
                {"id": "verb", "group": "动词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "连体形な", "steps": ["连体形：な"], "categories": ["形状詞"], "forms": ["attributive"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["助動詞"], "forms": ["terminal", "attributive"], "exact_category": True}
            ],
            "exp": {
                "title": "こと（内容名词化）",
                "example_pairs": [
                    {"ja": "毎日運動することが大切だ。", "zh": "每天运动是很重要的。"},
                    {"ja": "部屋が静かなことが気に入っている。", "zh": "很喜欢房间很安静这一点。"}
                ]
            },
            "expected_score": 95,
        },
        "kamoshirenai": {
            "score": 67, "grade": "C", "category": "conversion",
            "issues": ["exe缺名詞/代名詞导致名词+かもしれない运行时报错", "rule_group为「兼容接续」", "paths含非七组「名词」", "concept缺example_pair"],
            "summary": [
                "修复运行时报错：为 execution.input_categories 补充「名詞」「代名詞」，与 sequences 及 paths 对齐",
                "将 execution.rule_group 规范为「可能性」、input_label 改为「体言／用言普通形」",
                "将 paths 中的「名词」改为七组规范「名词／代词」",
                "为 grammar.modality.kamo 补充 2 条双语 example_pair（包含名词与动词用法）"
            ],
            "exe": {"rule_group": "可能性", "input_label": "体言／用言普通形", "input_categories": ["名詞", "代名詞", "動詞", "形容詞", "形状詞", "助動詞", "文語用言"]},
            "exp": {
                "title": "かもしれない（可能性）",
                "example_pairs": [
                    {"ja": "明日は雨が降るかもしれない。", "zh": "明天可能会下雨。"},
                    {"ja": "あの人は先生かもしれない。", "zh": "那个人可能是老师。"}
                ]
            },
            "expected_score": 95,
        },
        "shika_nai": {
            "score": 77, "grade": "C", "category": "conversion",
            "issues": ["input_label为空", "paths允许形状詞直接接しかない偏宽", "含非七组「名词」", "concept缺example_pair"],
            "summary": [
                "补齐 execution.input_label 为「体言／用言普通形」",
                "将 paths 中的「名词」改为七组规范「名词／代词」，并明确形状词需先经「に／で」或谓语化（收紧无效的「形状词词干直接接しかない」）",
                "为 grammar.restriction.shika_nai 补充 2 条双语 example_pair"
            ],
            "exe": {"input_label": "体言／用言普通形"},
            "paths": [
                {"id": "noun", "group": "名词／代词", "label": "词干／终止形／连体形", "steps": ["词干"], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "verb", "group": "动词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary", "group": "助动词", "label": "终止形／连体形", "steps": ["终止形／连体形"], "categories": ["助動詞"], "forms": ["terminal", "attributive"], "exact_category": True}
            ],
            "exp": {
                "title": "しかない（唯一选择）",
                "example_pairs": [
                    {"ja": "自分でやってみるしかない。", "zh": "只能自己试着做做看了。"},
                    {"ja": "今はこれしかない。", "zh": "现在只有这个了。"}
                ]
            },
            "expected_score": 94,
        },
        "adverb_suru": {
            "score": 81, "grade": "B", "category": "adverb",
            "issues": ["paths含非七组「可活用副词」", "input_label含「サ变可能词干」偏简", "concept缺example_pair"],
            "summary": [
                "将 execution.input_label 概括为「可接「する」的副词」",
                "将路径分组从「可活用副词」统一为「副词」／「ナ形容词」，条件行精炼为「词干（可接「する」）」",
                "按维基文法体例完善摘要、接续说明与双语例句"
            ],
            "exe": {"input_label": "可接「する」的副词"},
            "paths": [
                {"id": "suru", "group": "副词", "label": "情态副词", "steps": ["词干（可接「する」）"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 2, "exact_category": True},
                {"id": "suru_na", "group": "ナ形容词", "label": "副词性形容动词", "steps": ["词干（可接「する」）"], "categories": ["形状詞"], "forms": ["stem"], "capabilities": 2, "exact_category": True}
            ],
            "exp": {
                "title": "副词＋する（动词化）",
                "function_summary": "部分情态副词或拟声拟态词直接与「する」结合，构成整体サ变动词表示状态或动作。",
                "connection": "具备サ变资格的副词词干＋する；后续按サ变动词活用。",
                "example_pairs": [
                    {"ja": "毛布がふわふわしている。", "zh": "毛毯软绵绵的。"},
                    {"ja": "原因がはっきりした。", "zh": "原因明确了。"}
                ]
            },
            "expected_score": 96,
        },
        "adverb_to": {
            "score": 81, "grade": "B", "category": "adverb",
            "issues": ["paths含非七组「可活用副词」", "input_label含片假名「トス」", "concept缺example_pair"],
            "summary": [
                "将 execution.input_label 概括为「可接「と」的副词」",
                "将路径分组从「可活用副词」统一为「副词」／「ナ形容词」，条件行精炼为「词干（可接「と」）」",
                "按维基文法体例完善摘要与双语例句"
            ],
            "exe": {"input_label": "可接「と」的副词"},
            "paths": [
                {"id": "to", "group": "副词", "label": "情态副词", "steps": ["词干（可接「と」）"], "categories": ["副詞"], "forms": ["stem"], "capabilities": 8, "exact_category": True},
                {"id": "to_na", "group": "ナ形容词", "label": "タリ活用形容动词", "steps": ["词干（可接「と」）"], "categories": ["形状詞"], "forms": ["stem"], "capabilities": 8, "exact_category": True}
            ],
            "exp": {
                "title": "副词＋と（状态修饰）",
                "function_summary": "部分情态副词或拟态词后接格助词「と」，作为连用修饰语描写动作方式或呈现状态。",
                "connection": "具备「と」接续资格的副词词干／タリ活用词干＋格助词「と」。",
                "example_pairs": [
                    {"ja": "自分の意見を堂々と述べた。", "zh": "大方坦率地阐述了自己的意见。"},
                    {"ja": "遠くの山がくっきりと見える。", "zh": "远处的山清晰可见。"}
                ]
            },
            "expected_score": 96,
        },
        "adverb_to_suru": {
            "score": 81, "grade": "B", "category": "adverb",
            "issues": ["paths含非七组「可活用副词」", "input_label含日文「と」", "concept缺example_pair"],
            "summary": [
                "将 execution.input_label 概括为「副词「〜と」状态修饰」",
                "将路径分组从「可活用副词」统一为「副词」／「ナ形容词」，分支名精炼为「「と」修饰成分」",
                "按维基文法体例完善摘要与双语例句"
            ],
            "exe": {"input_label": "副词「〜と」状态修饰"},
            "paths": [
                {"id": "to_suru", "group": "副词", "label": "「と」修饰成分", "steps": ["「と」形"], "categories": ["副詞"], "forms": ["other"], "capabilities": 8, "connector": "adverb_to", "connector_paths": ["to"], "previous_operators": ["adverb_to"], "exact_category": True},
                {"id": "to_suru_na", "group": "ナ形容词", "label": "「と」修饰成分", "steps": ["「と」形"], "categories": ["形状詞"], "forms": ["other"], "capabilities": 8, "connector": "adverb_to", "connector_paths": ["to_na"], "previous_operators": ["adverb_to"], "exact_category": True}
            ],
            "exp": {
                "title": "副词＋とする（状态述语化）",
                "function_summary": "由「副词＋と」进一步连接「する」构成整体动词性谓语，多以「〜とした」描写事物状态或性质。",
                "connection": "具备「と」资格的副词词干＋と＋する；后续按サ变动词活用。",
                "example_pairs": [
                    {"ja": "堂々とした態度で話す。", "zh": "以从容大方的态度讲话。"},
                    {"ja": "窓からの眺めが広々としている。", "zh": "从窗外望去的视野十分开阔。"}
                ]
            },
            "expected_score": 96,
        },
        "insertion": {
            "score": 82, "grade": "B", "category": "insertion",
            "issues": ["16条路径label/steps全一模一样无位置区分", "paths含非七组「名词」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「插入成分」、input_label 概括为「已成立的活用链」",
                "清洗 16 条 insertion 路径：归入七组规范，并按 4 类语法位置精简标题与条件（「て形补助间」「谓语末尾」「名词后」「连用形焦点」）",
                "按维基文法体例完善摘要与双语例句"
            ],
            "exe": {"rule_group": "插入成分", "input_label": "已成立的活用链"},
            "exp": {
                "title": "插入成分（提示／限定助词）",
                "function_summary": "在保持谓语活用链原有语法关系的前提下，在接缝位置插入系助词或副助词，表达对比、追加、强调或限定。",
                "connection": "允许插入于「て形补助间」「谓语末尾」「名词词干后」「连用形焦点」四处语法位置。",
                "example_pairs": [
                    {"ja": "そんなことを言ってはいけない。", "zh": "不能说那样的话。"},
                    {"ja": "名前だけは覚えている。", "zh": "至少名字还记得。"}
                ]
            },
            "expected_score": 96,
        },
    }


def post_fix_generated_paths(kind, before, after):
    if kind == "classical_adjective" and before["paths"]:
        after["paths"]["paths"] = [
            {
                "id": p["id"],
                "group": norm_group_name(p["group"]),
                "label": "文言词内活用",
                "steps": ["未然／连用／终止／连体／已然／命令形"],
                "categories": p["categories"],
                "forms": p["forms"],
                "exact_category": True,
            }
            for p in before["paths"]["paths"]
        ]
    elif kind == "insertion" and before["paths"]:
        pos_labels = {
            "te_support": ("て形补助间", "て形（补助用言前）"),
            "predicate_suffix": ("谓语末尾", "终止形／连体形"),
            "nominal_suffix": ("名词词干后", "词干"),
            "continuative_focus": ("连用形焦点", "连用形"),
        }
        new_paths = []
        for p in before["paths"]["paths"]:
            np = copy.deepcopy(p)
            np["group"] = norm_group_name(p["group"])
            ev = (p.get("evidence") or [""])[0].replace("insertion_position:", "")
            lbl, stp = pos_labels.get(ev, (p["label"], p["steps"][0]))
            np["label"] = lbl
            np["steps"] = [stp]
            new_paths.append(np)
        after["paths"]["paths"] = new_paths
    elif kind == "te_iru" and after["paths"]:
        te_clean = {
            "adverb": ("副词", "情态副词", ["词干（可接「だ」）"]),
            "adverb_context": ("副词", "句中判断副词", ["词干（显式判断）"]),
            "ichidan": ("动词", "一段动词", ["连用形"]),
            "kuru": ("动词", "カ变动词", ["连用形「き」"]),
            "suru": ("动词", "サ变动词", ["连用形「し」"]),
            "godan_te": ("动词", "五段（清音）", ["连用形（音便）"]),
            "godan_de": ("动词", "五段（浊音）", ["连用形（拨音／イ音便）"]),
            "voice": ("助动词", "使役／被动", ["连用形"]),
            "masu": ("助动词", "敬体「ます」", ["连用形「まし」"]),
            "adjective": ("イ形容词", "形容词", ["连用形「く」"]),
            "negative": ("イ形容词", "否定「ない」", ["连用形「なく」"]),
            "desire": ("助动词", "愿望「たい」", ["连用形「たく」"]),
            "na": ("ナ形容词", "形容动词", ["词干"]),
            "noun": ("名词／代词", "名词／代名词", ["词干"]),
        }
        for p in after["paths"]["paths"]:
            if p["id"] in te_clean:
                g, l, s = te_clean[p["id"]]
                p["group"] = g
                p["label"] = l
                p["steps"] = s


def main():
    existing_decisions = {}
    if OUT_PATH.exists():
        try:
            old = load_json(OUT_PATH)
            for it in old.get("items", []):
                existing_decisions[it["id"]] = (it.get("status", "pending"), it.get("comment", ""), it.get("reviewed_at"))
        except Exception:
            pass

    env = build_before_data()
    specs = build_specs()

    queue = []
    for idx, (kind, spec) in enumerate(specs.items(), 1):
        fname, before = extract_before(kind, env)
        after = apply_standard_fixes(kind, before, spec)
        post_fix_generated_paths(kind, before, after)
        st, cmt, rat = existing_decisions.get(kind, ("pending", "", None))
        queue.append({
            "id": kind,
            "order": idx,
            "category": spec["category"],
            "file": fname,
            "score": spec["score"],
            "grade": spec["grade"],
            "expected_score": after["expected_score"],
            "issues": spec["issues"],
            "status": st,
            "comment": cmt,
            "reviewed_at": rat,
            "before": before,
            "after": after,
        })

    payload = {
        "schema": "readux.morphology-review-queue.v1",
        "total": len(queue),
        "items": queue,
    }
    OUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    OUT_PATH.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"Generated {len(queue)} review items -> {OUT_PATH} ({OUT_PATH.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
