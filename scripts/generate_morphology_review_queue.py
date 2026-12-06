"""生成 50 条抽样活用规则的清洗对比待审批队列（data/validation/morphology_review_queue.json）。

严格遵循 docs/language_analysis/morphology_rule_authoring_guide.md：
1. operator 顶层与内部键序固定；
2. 接续规则树严格使用六大教学词性分组（动词／助动词、イ形容词、ナ形容词、名词、副词、文言用言）并按固定序排列；
3. label 与 steps 职责隔离，steps 仅保留必要变形/限定音便且不含目标词尾本身；
4. て形类路径显式声明 branch（"て"/"で"），所有显式/文言路径默认 exact_category: true；
5. 保留 data/validation/morphology_batch_01_export.json 中的清洗前 before 基线快照，以便完整对比审阅。
"""

import argparse
import copy
import json
from pathlib import Path

from morphology_batches.batch_02 import build_batch_02_specs
from morphology_batches.batch_03 import build_batch_03_specs
from morphology_batches.batch_04 import build_batch_04_specs
from morphology_batches.path_examples import attach_after_path_examples

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "configs" / "unidic-nlp" / "morphology" / "source"
EXP_PATH = ROOT / "crates" / "readux-core" / "resources" / "grammar" / "compiled" / "grammar_explanations.json"
AUX_BUILTIN_PATH = ROOT / "configs" / "grammar" / "auxiliaries.json"
BATCH_EXPORT_PATH = ROOT / "data" / "validation" / "morphology_batch_01_export.json"
OUT_PATH = ROOT / "data" / "validation" / "morphology_review_queue.json"
BATCH_OUT_PATHS = {
    1: OUT_PATH,
    2: ROOT / "data" / "validation" / "morphology_review_batch_02.json",
    3: ROOT / "data" / "validation" / "morphology_review_batch_03.json",
    4: ROOT / "data" / "validation" / "morphology_review_batch_04.json",
}

SIX_GROUPS = [
    "动词／助动词",
    "イ形容词",
    "ナ形容词",
    "名词",
    "副词",
    "文言用言",
]
GROUP_RANK = {g: idx for idx, g in enumerate(SIX_GROUPS)}

BANNED_RULE_GROUPS = {
    "兼容接续",
    "补助动词接续",
    "文言助动词",
    "动词活用",
    "下二段型",
    "ラ変型",
    "ナ変型",
    "四段型",
    "特殊型",
    "ナリ活用",
    "连用形补助",
    "变化接续",
    "形式名词",
    "文言形容词活用",
}

BANNED_JP_KANJI = ("動詞", "連用形", "終止形", "助動詞", "変格", "仮定形", "連体形", "トス")

DEF_ORDER = [
    "label",
    "title",
    "concept",
    "prototype",
    "display_forms",
    "variants",
    "normalized",
    "token_lemma",
    "candidates",
    "support",
    "compound_candidate",
    "connector",
    "connector_alternatives",
    "display_suffix",
]

EXE_ORDER = [
    "executor",
    "stage",
    "rule_group",
    "input_label",
    "input_category_mode",
    "input_categories",
    "input_forms",
    "exclude_input_ctypes",
    "output_category",
    "output_form",
    "preserve_state",
    "terminal_mode",
    "order_rank",
]


def load_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def build_before_data():
    """加载当前源配置及批量导出基线，用于构造清洗前 before 快照。"""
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

    batch_before = {}
    if BATCH_EXPORT_PATH.exists():
        for item in load_json(BATCH_EXPORT_PATH).get("items", []):
            batch_before[item["id"]] = (
                item.get("file", ""),
                {
                    "operator": item["operator"],
                    "rules": item["rules"],
                    "paths": item["paths"],
                    "explanation": item["explanation"],
                },
            )

    return ops, features, connections, sequences, predicates, c_aux, p_explicit, p_classical, p_pred, exps, builtins, batch_before


def extract_before(kind, env):
    """提取指定规则的清洗前快照，优先复用冻结的 batch_01 基线避免被已应用规则覆盖。"""
    ops, features, connections, sequences, predicates, c_aux, p_explicit, p_classical, p_pred, exps, builtins, batch_before = env
    if kind in batch_before:
        fname, snapshot = batch_before[kind]
        return fname, copy.deepcopy(snapshot)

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
    """按规范 §2.1 固定顺序构造 operator 字典。"""
    new_def = {k: defn_patch[k] for k in DEF_ORDER if k in defn_patch}
    for k, v in defn_patch.items():
        if k not in new_def:
            new_def[k] = v
    new_exe = {k: exe_patch[k] for k in EXE_ORDER if k in exe_patch}
    for k, v in exe_patch.items():
        if k not in new_exe:
            new_exe[k] = v
    return {
        "definition": new_def,
        "execution": new_exe,
        "connection_type": ct,
        "connection_rule": cr,
    }


def order_paths_by_six_groups(paths):
    """按六大教学词性分组固定顺序稳定排序路径数组。"""
    return sorted(paths, key=lambda p: GROUP_RANK.get(p["group"], 99))


def apply_standard_fixes(kind, before, spec):
    """基于 before 快照与规范 spec 生成清洗后的 after 快照。"""
    after = copy.deepcopy(before)
    op = after["operator"]
    defn = copy.deepcopy(op["definition"])
    exe = copy.deepcopy(op["execution"])
    ct = spec.get("connection_type", op["connection_type"])
    cr = spec["connection_rule"] if "connection_rule" in spec else op["connection_rule"]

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

    if "paths_bundle" in spec:
        after["paths"] = copy.deepcopy(spec["paths_bundle"])
    elif after["paths"] is not None:
        if "path_source" in spec:
            after["paths"]["source"] = spec["path_source"]
        if "path_rule_id" in spec:
            after["paths"]["rule_id"] = spec["path_rule_id"]
        if "path_label" in spec:
            after["paths"]["label"] = spec["path_label"]
        if "path_scope" in spec:
            if spec["path_scope"] is None:
                after["paths"].pop("scope", None)
            else:
                after["paths"]["scope"] = spec["path_scope"]
        if "paths" in spec:
            after["paths"]["paths"] = order_paths_by_six_groups(copy.deepcopy(spec["paths"]))
        else:
            after["paths"]["paths"] = order_paths_by_six_groups(after["paths"].get("paths", []))

    exp = after["explanation"]
    if "exp" in spec:
        for ek, ev in spec["exp"].items():
            exp[ek] = ev
        if "example_pairs" in spec["exp"]:
            exp["examples"] = spec["exp"]["example_pairs"]
            exp["has_example_pair"] = len(spec["exp"]["example_pairs"]) > 0
            exp["builtin_fallback_used"] = False

    after["change_summary"] = spec["summary"]
    after["expected_score"] = spec.get("expected_score", 97)
    after["deprecated"] = spec.get("deprecated", False)
    return after


def build_specs():
    """构建 50 条抽样活用规则的规范化清洗方案。"""
    # 共用：te_connection 12 条规范路径（供 te_connection / te_form 复用）
    te_paths = [
        {"id": "ichidan", "group": "动词／助动词", "label": "一段连用形", "steps": ["去る"], "branch": "て", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["上一段", "下一段"], "exclude_previous_operators": ["causative", "passive_potential"], "exact_category": True, "next": {"equals": {"surface": ["て"]}}},
        {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变き"], "branch": "て", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["カ行変格"], "exact_category": True, "next": {"equals": {"surface": ["て"]}}},
        {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变し"], "branch": "て", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["サ行変格"], "exact_category": True, "next": {"equals": {"surface": ["て"]}}},
        {"id": "godan_te", "group": "动词／助动词", "label": "五段清音", "steps": ["促音便／イ音便"], "branch": "て", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": ["て"]}}},
        {"id": "godan_de", "group": "动词／助动词", "label": "五段浊音", "steps": ["拨音便／イ音便"], "branch": "で", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": ["で"]}}},
        {"id": "masu", "group": "动词／助动词", "label": "助动词：ます", "steps": ["变まし"], "branch": "て", "categories": ["助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-マス"], "exact_category": True, "next": {"equals": {"surface": ["て"]}}},
        {"id": "desire_negative", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["变たく／なく"], "branch": "て", "categories": ["形容詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "next": {"equals": {"surface": ["て"]}}},
        {"id": "voice", "group": "动词／助动词", "label": "被动／使役连用形", "steps": ["去る"], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["continuative"], "previous_operators": ["causative", "passive_potential"], "exact_category": True, "next": {"equals": {"surface": ["て"]}}},
        {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变く"], "branch": "て", "categories": ["形容詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "next": {"equals": {"surface": ["て"]}}},
        {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "branch": "で", "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["で"]}}},
        {"id": "noun", "group": "名词", "label": "词干", "steps": [], "branch": "で", "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True, "next": {"equals": {"surface": ["で"]}}},
    ]

    # 共用：negative_ba 9 条规范路径（同时被 necessity_negative_ba_* 继承）
    negative_ba_paths = [
        {"id": "verb", "group": "动词／助动词", "label": "五段未然形", "steps": ["词尾变ア段（词尾う→わ）"], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["五段"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
        {"id": "ichidan", "group": "动词／助动词", "label": "一段未然形", "steps": ["去る"], "categories": ["動詞"], "forms": ["irrealis", "continuative"], "ctypes": ["上一段", "下一段"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
        {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变こ"], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["カ行変格"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
        {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变し"], "categories": ["動詞"], "forms": ["irrealis", "continuative"], "ctypes": ["サ行変格"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
        {"id": "auxiliary", "group": "动词／助动词", "label": "助动词未然形", "steps": ["れる→れ / せる→せ"], "categories": ["動詞", "助動詞"], "forms": ["irrealis"], "previous_operators": ["passive_potential", "causative"], "exact_category": True},
        {"id": "auxiliary_tai", "group": "动词／助动词", "label": "助动词：たい", "steps": ["词尾い变く"], "categories": ["形容詞"], "forms": ["continuative", "terminal"], "ctypes": ["助動詞-タイ"], "exact_category": True},
        {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变く"], "categories": ["形容詞"], "forms": ["continuative", "terminal"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
        {"id": "judgement", "group": "ナ形容词", "label": "词干＋で", "steps": [], "categories": ["形状詞"], "forms": ["continuative", "terminal"], "previous_operators": ["copula_de", "copula"], "exact_category": True},
        {"id": "noun", "group": "名词", "label": "词干＋で", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["continuative", "terminal"], "previous_operators": ["copula_de", "copula"], "exact_category": True},
    ]

    return {
        # ================= VERB (10) =================
        "causative": {
            "score": 85, "grade": "B", "category": "verb",
            "issues": ["irrealis路径含助動詞且隐含逆序被动＋使役", "verb_renyo_sahen_causative未限サ行変格", "input_label为「动词」偏简"],
            "summary": [
                "从原 irrealis 拆出独立 connection_rule: \"causative\"，将 execution.input_label 规范为「动词未然形」，移除逆序「被动＋使役」助动词路径",
                "路径全部归入「动词／助动词」六组规范，明确区分五段／一段／カ变／サ变（含サ变连用兼容）未然形，并限定サ行変格",
                "steps 严格写具体形态变化（词尾变ア段、去る、变こ、变さ、变し），剔除抽象术语与目标词尾",
            ],
            "exe": {"input_label": "动词未然形", "input_categories": ["動詞"]},
            "connection_rule": "causative",
            "path_rule_id": "causative",
            "path_label": "使役",
            "paths": [
                {"id": "godan", "group": "动词／助动词", "label": "五段未然形", "steps": ["词尾变ア段"], "branch": "せる", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["五段"], "exact_category": True},
                {"id": "ichidan", "group": "动词／助动词", "label": "一段未然形", "steps": ["去る"], "branch": "させる", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["上一段", "下一段"], "exact_category": True},
                {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变こ"], "branch": "させる", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["カ行変格"], "exact_category": True},
                {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变さ"], "branch": "せる", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["サ行変格"], "exact_category": True},
                {"id": "suru_continuative", "group": "动词／助动词", "label": "サ变：する（连用形）", "steps": ["变し"], "branch": "させる", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["サ行変格"], "cform_contains": ["連用形-一般"], "exact_category": True, "next": {"equals": {"ctype": ["助動詞-サセル"]}}},
            ],
            "exp": {
                "title": "使役",
                "function_summary": "表示命令、促使或容许他人执行某项动作；书面语中亦可用「しめる」。",
                "connection": "五段／サ变动词未然形＋せる；一段／カ变动词未然形＋させる。",
                "example_pairs": [
                    {"ja": "先生は子供に本を読ませた。", "zh": "老师让孩子读了书。"},
                    {"ja": "好きなだけ遊ばせた。", "zh": "允许他尽情玩耍。"},
                ],
            },
            "expected_score": 98,
        },
        "passive_potential": {
            "score": 79, "grade": "C", "category": "verb",
            "issues": ["rule_group与candidates含日语「受身」「自発」", "concept标题为「られる候选」未统一", "irrealis路径与exe不一致"],
            "summary": [
                "将 definition.candidates 统一为中文术语 [\"被动\", \"可能\", \"尊敬\", \"自发\"]",
                "从共用 irrealis 拆出独立 passive_potential 规则组，按六大分组重构为「动词／助动词」下 5 条标准路径，并通过 previous_operators: [\"causative\"] 区分使役助动词",
                "将 execution.rule_group 改为「被动／可能等」、input_label 改为「动词／助动词未然形」、input_categories 补充「助動詞」",
                "按《活用规则编写统一规范》§7.1 完善释义与双语例句",
            ],
            "def": {"candidates": ["被动", "可能", "尊敬", "自发"]},
            "exe": {"rule_group": "被动／可能等", "input_label": "动词／助动词未然形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "passive_potential",
            "path_rule_id": "passive_potential",
            "path_label": "被动／可能等",
            "paths": [
                {"id": "godan", "group": "动词／助动词", "label": "五段未然形", "steps": ["词尾变ア段"], "branch": "れる", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["五段"], "exclude_previous_operators": ["causative"], "exact_category": True},
                {"id": "ichidan", "group": "动词／助动词", "label": "一段未然形", "steps": ["去る"], "branch": "られる", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["上一段", "下一段"], "exclude_previous_operators": ["causative"], "exact_category": True},
                {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变こ"], "branch": "られる", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["カ行変格"], "exclude_previous_operators": ["causative"], "exact_category": True},
                {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变さ"], "branch": "られる", "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["サ行変格"], "exclude_previous_operators": ["causative"], "exact_category": True},
                {"id": "causative", "group": "动词／助动词", "label": "助动词：せる／させる", "steps": ["变せ／させ"], "branch": "られる", "categories": ["動詞", "助動詞"], "forms": ["irrealis"], "previous_operators": ["causative"], "exact_category": True},
            ],
            "exp": {
                "title": "被动／可能等",
                "function_summary": "表示动作的被动、可能、尊敬或自发。现代日语中五段动词表可能时通常改用可能动词（如「読める」），较少用「読まれる」。",
                "connection": "动词／助动词未然形＋れる／られる。",
                "example_pairs": [
                    {"ja": "先生に褒められた。", "zh": "受到老师表扬了。"},
                    {"ja": "ここから海が見られる。", "zh": "从这里能看见海。"},
                ],
            },
            "expected_score": 99,
        },
        "negative": {
            "score": 64, "grade": "D", "category": "verb",
            "issues": ["concept无任何例句与接续说明", "variants将ん映射为ない而词元ぬ在前冲突", "paths含非六组「名词」「口语判断否定」", "混入ぬ／ず跨词条展示"],
            "summary": [
                "遵循单条单责原则，移除 definition.display_forms 与 variants 中越界混入的「ぬ／ず／ん」，features 仅保留现代「ない」",
                "将 execution.input_label 规范为「用言或体言＋で」，input_categories 补全 [\"動詞\", \"形容詞\", \"形状詞\", \"名詞\", \"代名詞\", \"助動詞\"]",
                "按《活用规则编写统一规范》§7.2 重构 9 条规范路径（六组固定序，助动词「たい／ない」归入「动词／助动词」，口语「じゃない」通过 previous_operators 并入ナ形容词／名词）",
                "补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"display_forms": None, "variants": None},
            "exe": {
                "input_label": "用言或体言＋で",
                "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"],
                "exclude_input_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス"],
            },
            "rules": {
                "features": [
                    {"kind": "negative", "token": {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ナイ"]}}},
                    {"kind": "negative", "token": {"equals": {"pos": ["形容詞"], "base": ["ない", "無い"]}}},
                ],
                "connections": [{
                    "index": 4,
                    "action": "attach",
                    "kinds": ["negative"],
                    "when": [
                        {"next": {"equals": {"pos": ["形容詞", "助動詞"], "base": ["ない", "無い"]}}, "forms": ["continuative"], "categories": ["形状詞", "名詞", "代名詞"], "operators": ["copula_de"]},
                        {"next": {"equals": {"pos": ["形容詞", "助動詞"], "base": ["ない", "無い"]}}, "last": {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ダ"], "surface": ["じゃ"]}}, "forms": ["terminal", "continuative"], "operators": ["copula"]},
                    ],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "五段未然形", "steps": ["词尾变ア段（词尾う→わ）"], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["五段"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "ichidan", "group": "动词／助动词", "label": "一段未然形", "steps": ["去る"], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["上一段", "下一段"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变こ"], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["カ行変格"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变し"], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["サ行変格"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "auxiliary", "group": "动词／助动词", "label": "助动词未然形", "steps": ["れる→れ / せる→せ"], "categories": ["動詞", "助動詞"], "forms": ["irrealis"], "previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "auxiliary_tai", "group": "动词／助动词", "label": "助动词：たい", "steps": ["词尾い变く"], "categories": ["形容詞"], "forms": ["continuative", "terminal"], "ctypes": ["助動詞-タイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变く"], "categories": ["形容詞"], "forms": ["continuative", "terminal"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "judgement", "group": "ナ形容词", "label": "词干＋で", "steps": [], "categories": ["形状詞"], "forms": ["continuative", "terminal"], "previous_operators": ["copula_de", "copula"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干＋で", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["continuative", "terminal"], "previous_operators": ["copula_de", "copula"], "exact_category": True},
            ],
            "exp": {
                "title": "否定",
                "function_summary": "否定前项动作或状态（过去式为「なかった」，中止形为「なくて」或「ないで」）。口语中判断否定「ではない」常作「じゃない」。",
                "connection": "动词／助动词未然形、イ形容词连用形或体言＋で＋ない。",
                "example_pairs": [
                    {"ja": "今日は出かけない。", "zh": "今天不出门。"},
                    {"ja": "そんなに心配しなくてもいい。", "zh": "不用那么担心。"},
                ],
            },
            "expected_score": 99,
        },
        "past": {
            "score": 65, "grade": "D", "category": "verb",
            "issues": ["concept无任何例句与接续说明", "paths含非六组「判断」", "steps末尾混入目标词「た/だ」", "体言路径缺stem导致だった/でした失配"],
            "summary": [
                "将 execution.input_label 规范为「用言连用形或体言＋だっ／でし」，input_categories 补全「名詞」「代名詞」",
                "按《活用规则编写统一规范》§7.3 对称细化动词清浊与变格路径（区分一段／カ变／サ变／五段清音／五段浊音／使役被动），体言路径补齐 stem 与 continuative",
                "彻底剔除 steps 末项「た／だ」，将助动词「たい／ない」归入「动词／助动词」，补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {
                "input_label": "用言连用形或体言＋だっ／でし",
                "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"],
            },
            "path_label": "过去／完成",
            "paths": [
                {"id": "ichidan", "group": "动词／助动词", "label": "一段连用形", "steps": ["去る"], "branch": "た", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["上一段", "下一段"], "exclude_previous_operators": ["causative", "passive_potential"], "exact_category": True, "next": {"equals": {"surface": ["た", "たら", "たり"]}}},
                {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变き"], "branch": "た", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["カ行変格"], "exact_category": True, "next": {"equals": {"surface": ["た", "たら", "たり"]}}},
                {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变し"], "branch": "た", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["サ行変格"], "exact_category": True, "next": {"equals": {"surface": ["た", "たら", "たり"]}}},
                {"id": "godan_te", "group": "动词／助动词", "label": "五段清音", "steps": ["促音便／イ音便"], "branch": "た", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": ["た", "たら", "たり"]}}},
                {"id": "godan_de", "group": "动词／助动词", "label": "五段浊音", "steps": ["拨音便／イ音便"], "branch": "だ", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": ["だ", "だら", "だり"]}}},
                {"id": "auxiliary", "group": "动词／助动词", "label": "助动词：ます", "steps": ["变まし"], "branch": "た", "categories": ["動詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-マス"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["变たかっ／なかっ"], "branch": "た", "categories": ["形容詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "voice", "group": "动词／助动词", "label": "被动／使役连用形", "steps": ["去る"], "branch": "た", "categories": ["動詞", "助動詞"], "forms": ["continuative"], "previous_operators": ["causative", "passive_potential"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变かっ"], "branch": "た", "categories": ["形容詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干＋だっ／でし", "steps": [], "branch": "た", "categories": ["形状詞"], "forms": ["stem", "continuative"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干＋だっ／でし", "steps": [], "branch": "た", "categories": ["名詞", "代名詞"], "forms": ["stem", "continuative"], "exact_category": True},
            ],
            "exp": {
                "title": "过去",
                "function_summary": "表示过去发生的动作、已成立的状态或动作完了；在名词前作定语时兼表状态持续（如「開いたドア」），有时作「だ」。可通过た接续，进一步构成条件「たら」与列举「たり」。",
                "connection": "用言连用形或体言＋だっ／でし＋た／だ。",
                "example_pairs": [
                    {"ja": "昨日、図書館で本を読んだ。", "zh": "昨天在图书馆读了书。"},
                    {"ja": "会議の準備がようやく終わった。", "zh": "会议的准备终于结束了。"},
                ],
            },
            "expected_score": 99,
        },
        "polite_negative": {
            "score": 59, "grade": "D", "category": "verb",
            "issues": ["共用negative导致无例句与标题偏差", "rule_group为「动词活用」", "input_label为日文「動詞」", "exe与seq的助动词不一致，且不衔接でした"],
            "summary": [
                "将 concept 从 morphology.polarity.negative 独立为 morphology.polarity.polite_negative，补齐标题、释义及 2 条双语 example_pair",
                "将 execution.rule_group 规范为「敬体否定」、input_label 改为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "从共用 continuative 拆出独立 polite_negative 规则组，按六组规范合并为「动词／助动词」单条路径",
            ],
            "def": {"concept": "morphology.polarity.polite_negative"},
            "exe": {"rule_group": "敬体否定", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "polite_negative",
            "path_rule_id": "polite_negative",
            "path_label": "敬体否定",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "concept_id": "morphology.polarity.polite_negative",
                "title": "敬体否定",
                "function_summary": "以礼貌语体否定动作或状态，由「ます」的未然形「ませ」与否定助动词「ん」构成；过去否定后接「でした」构成「ませんでした」。",
                "connection": "动词或使役／被动助动词连用形＋ません（过去否定作「ませんでした」）。",
                "example_pairs": [
                    {"ja": "今日は学校へ行きません。", "zh": "今天不去学校。"},
                    {"ja": "昨日は雨が降りませんでした。", "zh": "昨天没有下雨。"},
                ],
            },
            "expected_score": 98,
        },
        "volitional": {
            "score": 89, "grade": "B", "category": "verb",
            "issues": ["input_label为「用言」偏简", "attached_*路径label包含「＋う／よう」", "ナ形容词推量路径与features排除ダ/デス矛盾", "未显式设置output_form: volitional"],
            "summary": [
                "将 execution.input_label 规范为「用言意向／未然形」、input_categories 收敛为 [\"動詞\", \"形容詞\", \"助動詞\"]，显式保持 output_form: \"volitional\"",
                "按《活用规则编写统一规范》§7.4 重构为 6 条规范路径：移除与 features[1] 排除 助動詞-ダ/デス 冲突的 ナ形容词（だろ／でしょ）及文言路径，合并词内意向与独立「う／よう」",
                "去除路径中残留的「＋う／よう」及非六组分组",
            ],
            "exe": {"input_label": "用言意向／未然形", "input_categories": ["動詞", "形容詞", "助動詞"], "output_form": "volitional"},
            "path_scope": "inflection",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "五段意向形", "steps": ["词尾变オ段"], "branch": "う", "categories": ["動詞"], "forms": ["irrealis", "volitional"], "ctypes": ["五段"], "exact_category": True},
                {"id": "ichidan", "group": "动词／助动词", "label": "一段未然形", "steps": ["去る"], "branch": "よう", "categories": ["動詞", "助動詞"], "forms": ["irrealis", "volitional"], "ctypes": ["上一段", "下一段", "助動詞-レル", "助動詞-ラレル", "助動詞-セル", "助動詞-サセル"], "exclude_ctypes": ["助動詞-マス"], "exact_category": True},
                {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变こ"], "branch": "よう", "categories": ["動詞"], "forms": ["irrealis", "volitional"], "ctypes": ["カ行変格"], "exact_category": True},
                {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变し"], "branch": "よう", "categories": ["動詞"], "forms": ["irrealis", "volitional"], "ctypes": ["サ行変格"], "exact_category": True},
                {"id": "masu", "group": "动词／助动词", "label": "助动词：ます", "steps": ["变ましょ"], "branch": "う", "categories": ["動詞", "助動詞"], "forms": ["irrealis", "volitional"], "ctypes": ["助動詞-マス"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "推量形", "steps": ["词尾い变かろ"], "branch": "う", "categories": ["形容詞"], "forms": ["irrealis", "volitional"], "exact_category": True},
            ],
            "exp": {
                "title": "意向形",
                "function_summary": "接在动词后表示说话人的意志、打算，或向对方提议共同行动；接在形容词后仅用于书面或老派语气的推测（现代判断推量见「だろう／でしょう」）。",
                "connection": "动词五段オ段／一段・变格未然形、ます形「ましょ」或形容词「かろ」＋う／よう。",
                "example_pairs": [
                    {"ja": "一緒にこの本を読もう。", "zh": "一起读这本书吧。"},
                    {"ja": "明日はいつもより早く起きよう。", "zh": "明天比平时早点起床吧。"},
                ],
            },
            "expected_score": 99,
        },
        "ba_connection": {
            "score": 73, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "与文言ど共用ba组「条件／逆接」", "paths含非六组「名词」且exe漏名詞/代名詞显式列出"],
            "summary": [
                "将 execution.rule_group 规范为「条件接续」、input_label 改为「用言假定形或体言＋なら」，input_categories 补全「名詞」「代名詞」",
                "从原共用「条件／逆接」拆出独立 connection_rule: \"ba_connection\"（与文言逆接「ど」分离），path_label 规范为「条件接续」",
                "按六组规范重构路径：助动词「たい／ない」归入「动词／助动词」并与イ形容词互斥，区分动词／形容词直接假定形与经 nara_condition（「普通形＋なら」）的接续",
            ],
            "exe": {"rule_group": "条件接续", "input_label": "用言假定形或体言＋なら", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞", "文語用言"]},
            "connection_rule": "ba_connection",
            "path_rule_id": "ba_connection",
            "path_label": "条件接续",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "假定形", "steps": ["词尾变エ段／去る加れ"], "categories": ["動詞", "助動詞"], "forms": ["conditional"], "exclude_previous_operators": ["nara_condition"], "exact_category": True},
                {"id": "verb_nara", "group": "动词／助动词", "label": "普通形＋なら", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["conditional"], "previous_operators": ["nara_condition"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["词尾い变けれ"], "categories": ["形容詞"], "forms": ["conditional"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exclude_previous_operators": ["nara_condition"], "exact_category": True},
                {"id": "auxiliary_tai_nai_nara", "group": "动词／助动词", "label": "助动词：たい／ない＋なら", "steps": [], "categories": ["形容詞"], "forms": ["conditional"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "previous_operators": ["nara_condition"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "假定形", "steps": ["词尾い变けれ"], "categories": ["形容詞"], "forms": ["conditional"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exclude_previous_operators": ["nara_condition"], "exact_category": True},
                {"id": "adjective_nara", "group": "イ形容词", "label": "普通形＋なら", "steps": [], "categories": ["形容詞"], "forms": ["conditional"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "previous_operators": ["nara_condition"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干＋なら", "steps": [], "categories": ["形状詞"], "forms": ["conditional"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干＋なら", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["conditional"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "已然形", "steps": [], "categories": ["文語用言"], "forms": ["conditional"], "exact_category": True},
            ],
            "exp": {
                "title": "ば（条件接续）",
                "function_summary": "表示前项条件成立时，后项必然或通常随之成立；也可表示恒常条件或既定事实的契机。",
                "connection": "用言假定形＋ば；名词／ナ形容词多以「なら（ば）」构成条件。",
                "example_pairs": [
                    {"ja": "安ければ買う。", "zh": "便宜就买。"},
                    {"ja": "読めば分かる。", "zh": "读了就会明白。"},
                ],
            },
            "expected_score": 97,
        },
        "noni_connection": {
            "score": 70, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "paths允许「名词终止/连体+のに」不合语法", "concept缺example_pair", "组内含非六组「名词」"],
            "summary": [
                "将 execution.rule_group 规范为「逆接与评价」、input_label 改为「用言连体形或体言＋な」，input_categories 补全「名詞」「代名詞」",
                "从共用 attributive_connections 拆出独立 noni 规则组：区分 attributive_na（「词干＋な」）与 copula_past（「词干＋だった／でした」），禁止无标记「名词＋のに」",
                "按六组规范合并动词与助动词、将「たい／ない」归入「动词／助动词」，无变形路径 steps 统一置 []",
                "为 grammar.connective.noni 补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"candidates": ["逆接", "用途与评价"]},
            "exe": {"rule_group": "逆接与评价", "input_label": "用言连体形或体言＋な", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "noni",
            "path_rule_id": "noni",
            "path_label": "逆接／用途与评价",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exclude_previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exclude_previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exclude_previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干＋な", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "na_past", "group": "ナ形容词", "label": "词干＋だった／でした", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
                {"id": "noun_na", "group": "名词", "label": "词干＋な", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "noun_past", "group": "名词", "label": "词干＋だった／でした", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
            ],
            "exp": {
                "title": "のに",
                "function_summary": "表示前件已经成立但后件结果与预期相反（常含遗憾或不满），也可接在动词连体形后表示动作的用途或评价基准。",
                "connection": "用言普通形（连体形）＋のに；名词／ナ形容词词干＋な＋のに。",
                "example_pairs": [
                    {"ja": "約束したのに、彼は来なかった。", "zh": "明明约好了，他却没有来。"},
                    {"ja": "この道具は細かい作業をするのに便利だ。", "zh": "这个工具用来做精细活很方便。"},
                ],
            },
            "expected_score": 97,
        },
        "negative_ba": {
            "score": 57, "grade": "D", "category": "verb",
            "issues": ["execution限exact動詞但seq/paths含形容词与形状词导致运行时报错", "rule_group为「动词活用」", "input_label为日文「動詞」", "concept共用通用假定形"],
            "summary": [
                "修复严重运行时报错：将 execution.input_category_mode 改为 judgement_compatible，input_categories 补全 [\"動詞\", \"形容詞\", \"形状詞\", \"名詞\", \"代名詞\", \"助動詞\"]",
                "将 rule_group 规范为「否定条件」、input_label 改为「用言未然／连用或体言＋で」",
                "拆出独立规则组 negative_ba，按否定接续统一规范六组 9 条路径（助动词「たい／ない」归入「动词／助动词」，兼容「形容詞＋じゃ＋なければ」）",
                "为 negative_ba 建立独立 concept（grammar.conditional.nakereba）及 2 条双语 example_pair",
            ],
            "def": {"concept": "grammar.conditional.nakereba"},
            "exe": {
                "rule_group": "否定条件",
                "input_label": "用言未然／连用或体言＋で",
                "input_category_mode": "judgement_compatible",
                "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"],
                "exclude_input_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス"],
            },
            "connection_rule": "negative_ba",
            "path_rule_id": "negative_ba",
            "path_label": "否定条件",
            "paths": negative_ba_paths,
            "exp": {
                "concept_id": "grammar.conditional.nakereba",
                "title": "なければ（否定条件）",
                "function_summary": "表示在前项不成立或未实施的条件下，后项得以成立或发生；口语中常约音为「なきゃ」。",
                "connection": "动词未然形／イ形容词连用形く／名词・ナ形容词＋で＋なければ。",
                "example_pairs": [
                    {"ja": "雨が降らなければ、山へ行く。", "zh": "如果不下雨，就去爬山。"},
                    {"ja": "値段が高くなければ買うつもりだ。", "zh": "如果价格不贵，我打算买。"},
                ],
            },
            "expected_score": 98,
        },
        "necessity_negative_ba_naru": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "predicate直接继承negative_ba的非六组瑕疵路径"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_ba 清洗后自动继承规范六组路径",
            ],
            "exe": {
                "rule_group": "义务",
                "input_label": "用言否定条件前缀",
                "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"],
            },
            "paths": negative_ba_paths,
            "expected_score": 97,
        },

        # ================= AUXILIARY (10) =================
        "te_connection": {
            "score": 76, "grade": "C", "category": "auxiliary",
            "issues": ["execution仅写exact動詞靠代码特判绕过", "paths含非六组「名词」「否定」", "steps末尾含「て/で」与branch未分离"],
            "summary": [
                "将 execution.input_category_mode 设为 judgement_compatible，input_categories 补全 6 类实体以真实反映 te 路径范围，input_label 规范为「用言连用形或体言」",
                "按《活用规则编写统一规范》§7.5 重构 11 条规范路径（剔除仅属于 copula_de 的副词助动词ダ路径）：全部声明 branch: \"て\"/\"で\"，剔除 steps 末项「て／で」，将「たい／ない」归入「动词／助动词」并与イ形容词互斥",
                "合并原 te_form / de_form 的 rules.features 触发条件至 te_connection",
            ],
            "exe": {
                "input_label": "用言连用形或体言",
                "input_category_mode": "judgement_compatible",
                "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"],
            },
            "rules": {
                "features": [
                    {"kind": "te_connection", "token": {"equals": {"pos": ["助詞"], "sub": ["接続助詞"], "surface": ["て", "で"]}}},
                ],
            },
            "paths": te_paths,
            "exp": {
                "title": "て形接续",
                "function_summary": "连接前后动作的先后、并列或因果关系，也是衔接补助用言的基础形态；有时作「で」。",
                "connection": "用言连用形或体言＋て／で。",
                "example_pairs": [
                    {"ja": "窓を開けて空気を入れ替える。", "zh": "打开窗户换换气。"},
                    {"ja": "この部屋は静かで過ごしやすい。", "zh": "这个房间很安静，住着很舒服。"},
                ],
            },
            "expected_score": 99,
        },
        "te_form": {
            "score": 36, "grade": "D", "category": "auxiliary",
            "issues": ["与te_connection职责完全重复", "无support字段且未进入状态机特判，触发auxiliary_missing_connector必然失效"],
            "summary": [
                "建议废弃并删除：移除重复的 te_form operator，将 rules/features.json 中对应单字「て」触发条件归并至 te_connection，彻底消除 auxiliary_missing_connector 必然失效风险",
            ],
            "deprecated": True,
            "def": {"label": "て形接续（拟废弃合并）", "title": "て形接续（拟废弃合并）"},
            "exe": {"rule_group": "て形接续（拟废弃）", "input_label": "拟并入て形接续"},
            "connection_rule": None,
            "rules": {"features": []},
            "paths_bundle": None,
            "expected_score": 98,
        },
        "te_iru": {
            "score": 82, "grade": "B", "category": "auxiliary",
            "issues": ["input_categories仅動詞漏形容词/形状词（如ないでいる/元気でいる）", "直接继承te全部14条路径未按需裁剪"],
            "summary": [
                "建立独立 connection_rule: \"te_iru\"，仅保留动词て／で／被动使役て形、否定ないで（で分支）、ナ形容词＋で、名词＋で共 6 条合法路径（剔除副词与一般イ形容词）",
                "在 definition 中显式声明 connector_alternatives: [\"copula_de\", \"negative_de\"]，在 rules/connections.json 放行 copula_de 与 negative_de＋いる／居る／おる",
                "补全 execution.input_categories 并在 paths 中显式声明 branch: \"て\"/\"で\"，按《活用规则编写统一规范》§7.6 完善释义与双语例句",
            ],
            "def": {"normalized": "ている", "connector_alternatives": ["copula_de", "negative_de"]},
            "exe": {
                "input_label": "て形或体言＋で",
                "input_category_mode": "judgement_compatible",
                "input_categories": ["動詞", "形状詞", "名詞", "代名詞", "助動詞"],
                "exclude_input_ctypes": None,
                "input_forms": None,
            },
            "connection_rule": "te_iru",
            "rules": {
                "connections": [{
                    "index": 38,
                    "action": "support",
                    "when": [
                        {"next": {"equals": {"pos": ["動詞", "形容詞", "助動詞", "名詞"]}}, "forms": ["te"]},
                        {"next": {"equals": {"pos": ["動詞"], "base": ["いる", "居る", "おる"]}}, "forms": ["continuative"], "operators": ["copula_de"]},
                        {"next": {"equals": {"pos": ["動詞", "形容詞"], "base": ["いる", "居る", "おる", "くる", "来る", "くれる", "下さる", "くださる", "ほしい", "欲しい", "あげる", "上げる", "もらう", "貰う", "いただく", "頂く", "やる"]}}, "forms": ["other"], "operators": ["negative_de"]},
                    ],
                    "support_group": "te",
                }],
            },
            "paths_bundle": {
                "source": "explicit",
                "rule_id": "te_iru",
                "label": "进行／状态持续",
                "paths": [
                    {"id": "te", "group": "动词／助动词", "label": "て形", "steps": [], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["te"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ"], "exclude_previous_operators": ["negative", "negative_de", "passive_potential", "causative"], "exact_category": True},
                    {"id": "de", "group": "动词／助动词", "label": "で形", "steps": ["拨音便／イ音便"], "branch": "で", "categories": ["動詞", "助動詞"], "forms": ["te"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exclude_previous_operators": ["negative", "negative_de", "passive_potential", "causative"], "exact_category": True},
                    {"id": "voice_negative", "group": "动词／助动词", "label": "被动／使役て形", "steps": [], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["te"], "previous_operators": ["passive_potential", "causative"], "exact_category": True},
                    {"id": "negative_de", "group": "动词／助动词", "label": "否定：ないで", "steps": [], "branch": "で", "categories": ["動詞"], "forms": ["other"], "previous_operators": ["negative_de"], "exact_category": True},
                    {"id": "na", "group": "ナ形容词", "label": "词干＋で", "steps": [], "branch": "で", "categories": ["形状詞"], "forms": ["te", "continuative"], "exact_category": True},
                    {"id": "noun", "group": "名词", "label": "词干＋で", "steps": [], "branch": "で", "categories": ["名詞", "代名詞"], "forms": ["te", "continuative"], "exact_category": True},
                ],
            },
            "exp": {
                "title": "进行／状态持续",
                "function_summary": "表示动作正在进行、习惯性反复进行，或动作结束后的持续状态；口语中常省去「い」作「てる」「でる」。",
                "connection": "动词／助动词て形或体言＋で＋いる。",
                "example_pairs": [
                    {"ja": "庭で季節の花を育てている。", "zh": "正在院子里种应季的花。"},
                    {"ja": "窓の鍵が閉まっている。", "zh": "窗户的锁正锁着。"},
                ],
            },
            "expected_score": 99,
        },
        "te_kureru": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group退回笼统「补助动词接续」", "order_rank与te_iru不统一", "input_categories仅動詞且直接继承te全集"],
            "summary": [
                "将 execution.rule_group 细化为「授受」、input_label 改为「动词／助动词て形」、order_rank 对齐补助层（31）",
                "为 input_categories 补充「形容詞」「助動詞」并配置 exclude_input_ctypes 排除一般イ形容词（仅保留助動詞-タイ/ナイ与否定て形），声明 connector_alternatives: [\"negative_de\"] 支持「ないで」，建立独立 connection_rule: \"te_kureru\"",
                "显式声明 branch: \"て\"/\"で\" 并统一六组规范与释义",
            ],
            "def": {"connector_alternatives": ["negative_de"]},
            "exe": {
                "rule_group": "授受",
                "input_label": "动词／助动词て形",
                "input_category_mode": "judgement_compatible",
                "input_categories": ["動詞", "助動詞"],
                "input_forms": ["te", "other"],
                "exclude_input_ctypes": None,
                "order_rank": 31,
            },
            "connection_rule": "te_kureru",
            "paths_bundle": {
                "source": "explicit",
                "rule_id": "te_kureru",
                "label": "授受",
                "paths": [
                    {"id": "te", "group": "动词／助动词", "label": "て形", "steps": [], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["te"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ"], "exclude_previous_operators": ["negative", "negative_de", "passive_potential", "causative"], "exact_category": True},
                    {"id": "de", "group": "动词／助动词", "label": "で形", "steps": ["拨音便／イ音便"], "branch": "で", "categories": ["動詞", "助動詞"], "forms": ["te"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exclude_previous_operators": ["negative", "negative_de", "passive_potential", "causative"], "exact_category": True},
                    {"id": "voice_negative", "group": "动词／助动词", "label": "被动／使役て形", "steps": [], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["te"], "previous_operators": ["passive_potential", "causative"], "exact_category": True},
                    {"id": "negative_de", "group": "动词／助动词", "label": "否定：ないで", "steps": [], "branch": "で", "categories": ["動詞"], "forms": ["other"], "previous_operators": ["negative_de"], "exact_category": True},
                ],
            },
            "exp": {
                "title": "受惠（てくれる）",
                "function_summary": "作补助动词，表示他人为说话人或己方执行某项动作（敬语作「てくださる」）。",
                "connection": "动词て形或否定て形＋くれる。",
                "example_pairs": [
                    {"ja": "友達が手伝ってくれた。", "zh": "朋友帮了我的忙。"},
                    {"ja": "姉が本を読んでくれた。", "zh": "姐姐给我读了书。"},
                ],
            },
            "expected_score": 97,
        },
        "te_ii": {
            "score": 74, "grade": "C", "category": "auxiliary",
            "issues": ["input_label为空", "input_categories漏形状詞/名詞/代名詞（静かでいい）", "concept缺example_pair", "直接继承te含副词路径"],
            "summary": [
                "补齐 execution.input_label 为「て形或体言＋で」、order_rank 对齐（31），input_categories 补全「形状詞」「名詞」「代名詞」",
                "显式声明 connector_alternatives: [\"copula_de\"] 并建立独立裁剪路径 te_ii（剔除副词与ます，覆盖动词／助动词／イ形容词／ナ形容词／名词共 7 条）",
                "为 grammar.permission.te_ii 补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"connector_alternatives": ["copula_de"]},
            "exe": {"input_label": "て形或体言＋で", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"], "input_forms": ["te", "continuative"], "order_rank": 31},
            "connection_rule": "te_ii",
            "rules": {
                "connections": [{
                    "index": 38,
                    "action": "support",
                    "when": [
                        {"next": {"equals": {"pos": ["動詞", "形容詞", "助動詞", "名詞"]}}, "forms": ["te"]},
                        {"next": {"equals": {"pos": ["形容詞"], "base": ["いい", "よい", "良い"]}}, "forms": ["continuative"], "operators": ["copula_de"]},
                    ],
                    "support_group": "te",
                }],
            },
            "paths_bundle": {
                "source": "explicit",
                "rule_id": "te_ii",
                "label": "许可与认可",
                "paths": [
                    {"id": "te", "group": "动词／助动词", "label": "て形", "steps": [], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["te"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "de", "group": "动词／助动词", "label": "で形", "steps": ["拨音便／イ音便"], "branch": "で", "categories": ["動詞", "助動詞"], "forms": ["te"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True},
                    {"id": "desire_negative", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["变たく／なく"], "branch": "て", "categories": ["形容詞", "助動詞"], "forms": ["te"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变く"], "branch": "て", "categories": ["形容詞"], "forms": ["te"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "na", "group": "ナ形容词", "label": "词干＋で", "steps": [], "branch": "で", "categories": ["形状詞"], "forms": ["te", "continuative"], "exact_category": True},
                    {"id": "noun", "group": "名词", "label": "词干＋で", "steps": [], "branch": "で", "categories": ["名詞", "代名詞"], "forms": ["te", "continuative"], "exact_category": True},
                ],
            },
            "exp": {
                "title": "许可／认可（ていい）",
                "function_summary": "表示许可、容许或认可；否定接续「なくていい」表示不必、无需（书面可用「よい」）。",
                "connection": "用言て形／体言＋で＋いい（书面可作「よい」）。",
                "example_pairs": [
                    {"ja": "ここに座ってもいいですか。", "zh": "可以坐在这里吗？"},
                    {"ja": "明日は早く来なくていい。", "zh": "明天不必这么早来。"},
                ],
            },
            "expected_score": 97,
        },
        "te_tamaranai": {
            "score": 63, "grade": "D", "category": "auxiliary",
            "issues": ["sequence末项死锁surface:ない导致たまらなかった/たまらなく失效", "rule_group为「补助动词接续」", "concept缺example_pair", "直接继承te含名词与副词"],
            "summary": [
                "修复严重序列缺陷：移除 sequences 第二个 token 的 surface: [\"ない\"] 限制，仅保留 pos=助動詞、ctype=助動詞-ナイ，支持「たまらなかった」「たまらなく」",
                "将 execution.rule_group 细化为「程度与感受」、input_label 改为「用言て形或ナ形容词＋で」、order_rank 对齐（31）",
                "建立独立裁剪路径 te_tamaranai（剔除名词／副词与一般使役被动分支，保留动词・助动词・イ形容词・ナ形容词＋で共 5 条并标注 branch）",
                "为 grammar.auxiliary.tamaranai 补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"connector_alternatives": ["copula_de"]},
            "exe": {"rule_group": "程度与感受", "input_label": "用言て形或ナ形容词＋で", "input_categories": ["動詞", "形容詞", "形状詞", "助動詞"], "input_forms": ["te", "continuative"], "order_rank": 31},
            "connection_rule": "te_tamaranai",
            "rules": {
                "connections": [{
                    "index": 38,
                    "action": "support",
                    "when": [
                        {"next": {"equals": {"pos": ["動詞", "形容詞", "助動詞", "名詞"]}}, "forms": ["te"]},
                        {"next": {"equals": {"pos": ["動詞"], "base": ["たまる", "堪る"]}}, "forms": ["continuative"], "operators": ["copula_de"]},
                    ],
                    "support_group": "te",
                }],
                "sequences": [{
                    "kind": "te_tamaranai",
                    "tokens": [
                        {"equals": {"pos": ["動詞"], "base": ["たまる", "堪る"]}},
                        {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ナイ"]}},
                    ],
                    "forms": ["te", "continuative"],
                    "operators": ["te_connection", "copula_de"],
                }],
            },
            "paths_bundle": {
                "source": "explicit",
                "rule_id": "te_tamaranai",
                "label": "强烈感受",
                "paths": [
                    {"id": "te", "group": "动词／助动词", "label": "て形", "steps": [], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["te"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "de", "group": "动词／助动词", "label": "で形", "steps": ["拨音便／イ音便"], "branch": "で", "categories": ["動詞", "助動詞"], "forms": ["te"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True},
                    {"id": "desire", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["变たく／なく"], "branch": "て", "categories": ["形容詞", "助動詞"], "forms": ["te"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变く"], "branch": "て", "categories": ["形容詞"], "forms": ["te"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "na", "group": "ナ形容词", "label": "词干＋で", "steps": [], "branch": "で", "categories": ["形状詞"], "forms": ["te", "continuative"], "exact_category": True},
                ],
            },
            "exp": {
                "title": "强烈感受（てたまらない）",
                "function_summary": "表示某种情感、感觉或愿望强烈到难以忍受。",
                "connection": "动词／イ形容词／「たい」て形或ナ形容词＋で＋たまらない。",
                "example_pairs": [
                    {"ja": "家族に会いたくてたまらない。", "zh": "想见家人想得不得了。"},
                    {"ja": "暑い日が続き、冷たい水が飲みたくてたまらなかった。", "zh": "接连大热天，当时非常想喝冷水。"},
                ],
            },
            "expected_score": 97,
        },
        "contracted_te_shimau": {
            "score": 66, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "contracted_te路径混入形容词/名词/否定", "规则组label为三义超长拼接", "concept缺connection"],
            "summary": [
                "从原 contracted_te 拆出独立 connection_rule: \"contracted_te_shimau\"，仅保留动词／助动词 2 条合法路径（剔除不合法的形容词／名词路径）",
                "将 connection_type 设为 \"connector\"，rule_group 规范为「完成与遗憾」，input_label 改为「动词／助动词连用形」",
                "路径声明 branch: \"て\"/\"で\"，按《活用规则编写统一规范》§7.7 完善释义与含书面／口语约音的 2 条双语 example_pair",
            ],
            "def": {"normalized": "てしまう"},
            "exe": {"rule_group": "完成与遗憾", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"], "exclude_input_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"]},
            "connection_type": "connector",
            "connection_rule": "contracted_te_shimau",
            "path_rule_id": "contracted_te_shimau",
            "path_label": "完成／遗憾／感慨",
            "paths": [
                {"id": "te", "group": "动词／助动词", "label": "て形", "steps": [], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"starts_with": {"surface": ["ちゃ"]}}},
                {"id": "de", "group": "动词／助动词", "label": "で形", "steps": ["拨音便／イ音便"], "branch": "で", "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"starts_with": {"surface": ["じゃ"]}}},
            ],
            "exp": {
                "title": "完成／遗憾／感慨",
                "function_summary": "表示动作彻底完成，或带有遗憾、意外、无奈的语气；口语中常作「ちゃう」「じゃう」。",
                "connection": "动词／助动词连用形＋てしまう（口语常作「ちゃう／じゃう」）。",
                "example_pairs": [
                    {"ja": "大切な鍵をうっかり忘れちゃった。", "zh": "一不小心把重要的钥匙给忘了。"},
                    {"ja": "宿題はもう全部やっちゃった。", "zh": "作业已经全都做完了。"},
                ],
            },
            "expected_score": 99,
        },
        "inceptive": {
            "score": 86, "grade": "B", "category": "auxiliary",
            "issues": ["input_label为日文「動詞」", "共用continuative与非复合动词混排"],
            "summary": [
                "将 execution.rule_group 归为「动作阶段」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"inceptive\"，在「动词／助动词」下合并为单条连用形路径",
                "按规范补充释义、接续说明与 2 条双语例句",
            ],
            "exe": {"rule_group": "动作阶段", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "inceptive",
            "path_rule_id": "inceptive",
            "path_label": "动作开始",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "title": "始める（动作开始）",
                "function_summary": "构成复合动词，表示前项动作或变化开始发生（偏重渐进或有意识启动）。",
                "connection": "动词或使役／被动助动词连用形＋始める。",
                "example_pairs": [
                    {"ja": "急に雨が降り始めた。", "zh": "突然下起雨来了。"},
                    {"ja": "先月から日本語を勉強し始めた。", "zh": "从上个月开始学日语了。"},
                ],
            },
            "expected_score": 98,
        },
        "excessive": {
            "score": 83, "grade": "B", "category": "auxiliary",
            "issues": ["connections[34]すぎ仅限pos=動詞未兼容接尾辞", "缺乏ない/よい词干+さ+すぎる说明", "助动词たい/ない未归入动词／助动词"],
            "summary": [
                "将 execution.rule_group 规范为「程度过度」、input_label 改为「动词连用形或形容词词干」，input_categories 补充「名詞」「助動詞」以承接 nominalization 产出的「なさ／よさ」",
                "放宽 connections[34] 的 next.pos 为 [\"動詞\", \"接尾辞\"] 并增加「名詞＋さ（nominalization）」前接分支以兼容 UniDic 切分",
                "按六组规范重构 6 条路径：将助动词「たい／ない」归入「动词／助动词」、增加「名词 | 词干＋さ」、与イ形容词互斥，并补充「なさすぎる／よさすぎる」说明与双语例句",
            ],
            "exe": {"rule_group": "程度过度", "input_label": "动词连用形或形容词词干", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 34,
                    "action": "support",
                    "when": [
                        {"next": {"equals": {"pos": ["動詞", "接尾辞"], "base": ["すぎる", "過ぎる"]}}, "categories": ["動詞", "助動詞"], "forms": ["continuative"]},
                        {"next": {"equals": {"pos": ["動詞", "接尾辞"], "base": ["すぎる", "過ぎる"]}}, "categories": ["形容詞", "形状詞"], "forms": ["stem"]},
                        {"next": {"equals": {"pos": ["動詞", "接尾辞"], "base": ["すぎる", "過ぎる"]}}, "categories": ["名詞"], "last": {"equals": {"base": ["さ"]}}, "operators": ["nominalization"], "forms": ["stem"]},
                    ],
                    "support_group": "continuative",
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "auxiliary_tai", "group": "动词／助动词", "label": "助动词：たい", "steps": ["去い"], "categories": ["形容詞"], "forms": ["stem"], "ctypes": ["助動詞-タイ"], "exact_category": True},
                {"id": "auxiliary_nai", "group": "动词／助动词", "label": "助动词：ない", "steps": ["去い加さ"], "categories": ["形容詞"], "forms": ["stem"], "ctypes": ["助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "词干", "steps": ["去い（よい／ない加さ）"], "categories": ["形容詞"], "forms": ["stem"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "noun_sa", "group": "名词", "label": "词干＋さ", "steps": [], "categories": ["名詞"], "forms": ["stem"], "previous_operators": ["nominalization"], "exact_category": True},
            ],
            "exp": {
                "title": "すぎる（过度）",
                "function_summary": "表示动作数量、频率或性质程度超出适当限度；「ない／よい」常作「なさすぎる／よさすぎる」。",
                "connection": "动词连用形或形容词・ナ形容词词干＋すぎる。",
                "example_pairs": [
                    {"ja": "昨日は夜遅くまで働きすぎた。", "zh": "昨天工作到深夜，工作得太多了。"},
                    {"ja": "この部屋は少し広すぎるかもしれない。", "zh": "这个房间可能稍微太大了点。"},
                ],
            },
            "expected_score": 98,
        },
        "ni_naru": {
            "score": 84, "grade": "B", "category": "auxiliary",
            "issues": ["nominal_change路径缺副词分支", "nominal_change路径含非六组「名词」", "rule_group为「变化接续」"],
            "summary": [
                "将 execution.rule_group 规范为「状态变化」、input_label 改为「体言或副词词干＋に」，input_categories 补充「副詞」，input_forms 补全 [\"stem\", \"continuative\", \"other\"]",
                "建立独立裁剪路径 ni_naru，按六组固定序提供「ナ形容词」「名词」「副词」3 条「词干」路径（兼容 nominal_change_ni 的 other 与 adverbial_ni 的 continuative，不重复写入连接器「に」），steps 为 []",
                "完善释义与 2 条双语例句",
            ],
            "exe": {"rule_group": "状态变化", "input_label": "体言或副词词干＋に", "input_categories": ["名詞", "代名詞", "形状詞", "副詞"], "input_forms": ["stem", "continuative", "other"]},
            "connection_rule": "ni_naru",
            "paths_bundle": {
                "source": "explicit",
                "rule_id": "ni_naru",
                "label": "状态变化",
                "paths": [
                    {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem", "continuative", "other"], "exact_category": True},
                    {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "other"], "exact_category": True},
                    {"id": "adverb", "group": "副词", "label": "词干", "steps": [], "categories": ["副詞"], "forms": ["stem", "continuative", "other"], "capabilities": 4, "exact_category": True},
                ],
            },
            "exp": {
                "title": "になる（变化）",
                "function_summary": "表示主体的身份、性质或状态自然或客观地转变为新结果（イ形容词接「くなる」）。",
                "connection": "名词／ナ形容词／部分副词词干＋に＋なる。",
                "example_pairs": [
                    {"ja": "兄は来年医者になる予定だ。", "zh": "哥哥计划明年成为医生。"},
                    {"ja": "夜になって、あたりが静かになった。", "zh": "到了晚上，周围变得安静了。"},
                ],
            },
            "expected_score": 97,
        },

        # ================= JUDGEMENT (10) =================
        "copula": {
            "score": 73, "grade": "C", "category": "judgement",
            "issues": ["rule_group为「判断与推量」", "input_label为「用言」", "paths含非六组「名词」「用言口语断定否定」", "steps暴露口语约音「じゃ」"],
            "summary": [
                "将 execution.rule_group 规范为「断定」、input_label 改为「体言词干或普通形」，input_categories 补全「代名詞」「副詞」",
                "按六组规范重构 judgement 路径：剥离「名词」「用言口语断定否定」，将用言普通形路径归入「动词／助动词」「イ形容词」（助动词「たい／ない」归入「动词／助动词」），去除「口语否定」与副词内部术语，更换第 2 条例句以覆盖「ナ形容词＋だ」",
            ],
            "exe": {"rule_group": "断定", "input_label": "体言词干或普通形", "input_categories": ["名詞", "代名詞", "形状詞", "副詞", "形容詞", "動詞", "助動詞"]},
            "paths": [
                {"id": "colloquial_predicate_janai_verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "branch": "じゃ", "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["じゃ"]}}, "following": {"equals": {"base": ["ない", "無い"]}}},
                {"id": "colloquial_predicate_janai_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "branch": "じゃ", "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "next": {"equals": {"surface": ["じゃ"]}}, "following": {"equals": {"base": ["ない", "無い"]}}},
                {"id": "colloquial_predicate_janai_adj", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "branch": "じゃ", "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "next": {"equals": {"surface": ["じゃ"]}}, "following": {"equals": {"base": ["ない", "無い"]}}},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "branch": "だ", "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "branch": "だ", "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "情态词干", "steps": [], "branch": "だ", "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "一般词干", "steps": [], "branch": "だ", "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "internal": True, "exact_category": True},
            ],
            "exp": {
                "title": "だ（断定）",
                "function_summary": "表示身份或性质的肯定判断；连用中止为「で」，过去为「だった／でした」，否定「ではない」口语中常作「じゃない」。",
                "connection": "名词／ナ形容词词干＋だ（口语否定可作「普通形＋じゃない」）。",
                "example_pairs": [
                    {"ja": "彼は学生で、妹は先生だ。", "zh": "他是学生，妹妹是老师。"},
                    {"ja": "この通りは夜になるととても静かだ。", "zh": "这条街一到晚上就很安静。"},
                ],
            },
            "expected_score": 97,
        },
        "attributive_na": {
            "score": 71, "grade": "C", "category": "judgement",
            "issues": ["rule_group为「判断与推量」", "paths含非六组「名词」「用言」", "steps含日文繁体「終止形・連体形」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「连体修饰」、input_label 改为「体言词干或限定成分」，input_categories 补全「代名詞」「副詞」",
                "按六组规范重构 judgement_attributive 路径：去除非六组「名词」「用言」及日文「終止形・連体形」，无变化路径 steps 置 []",
                "为 morphology.form.adjectival_attributive 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "连体修饰", "input_label": "体言词干或限定成分", "input_categories": ["形状詞", "名詞", "代名詞", "副詞", "動詞", "形容詞", "助動詞"]},
            "paths": [
                {"id": "restriction_nominalization", "group": "动词／助动词", "label": "连体形＋だけ", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "predecessors": [{"equals": {"pos": ["助詞"], "sub": ["副助詞"], "base": ["だけ"]}}], "following": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "restriction_nominalization_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない＋だけ", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "predecessors": [{"equals": {"pos": ["助詞"], "sub": ["副助詞"], "base": ["だけ"]}}], "following": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "restriction_nominalization_adj", "group": "イ形容词", "label": "连体形＋だけ", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "predecessors": [{"equals": {"pos": ["助詞"], "sub": ["副助詞"], "base": ["だけ"]}}], "following": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干（定语修饰）", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "exclude_following": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "noun_nominalization", "group": "名词", "label": "词干（接准体「の」）", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "following": {"equals": {"pos": ["助詞"], "lemma": ["の"], "surface": ["の", "ん"]}}},
                {"id": "adverb", "group": "副词", "label": "情态词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "一般词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "internal": True, "exact_category": True},
            ],
            "exp": {
                "title": "连体修饰（な）",
                "function_summary": "将ナ形容词词干连接至后续名词作定语；接在名词或「だけ」后接「の／ん」时，承担判断连体名词化连接。",
                "connection": "ナ形容词词干＋な＋名词；名词／「だけ」＋な＋の／ん。",
                "example_pairs": [
                    {"ja": "静かな部屋で本を読む。", "zh": "在安静的房间里读书。"},
                    {"ja": "彼は学生なのだ。", "zh": "他是学生。"},
                ],
            },
            "expected_score": 97,
        },
        "copula_past": {
            "score": 69, "grade": "C", "category": "judgement",
            "issues": ["sequences[1]でした漏動詞导致ませんでした断链", "paths steps含目标词「だっ／でし／た」", "paths含非六组「名词」且副词带引擎术语", "共用だ的concept导致释义与例句未体现过去断定"],
            "summary": [
                "修复 sequences[1]（でした）：categories 补充「動詞」「助動詞」，forms 补充「continuative」，打通「行きませんでした」敬体否定过去链",
                "清洗 judgement_past 路径：剔除 steps 中残留的目标词「だっ／でし」「た」与引擎术语，归入六大规范分组并补充「动词／助动词（助动词：ません）」路径",
                "为 だった／でした 建立独立 concept（grammar.auxiliary.datta），补充过去断定释义及 2 条双语例句",
            ],
            "def": {"concept": "grammar.auxiliary.datta"},
            "exe": {"input_label": "体言词干或用言终止形", "input_categories": ["名詞", "代名詞", "形状詞", "副詞", "形容詞", "動詞", "助動詞"]},
            "rules": {
                "sequences": [
                    {
                        "categories": ["名詞", "形状詞", "代名詞"],
                        "kind": "copula_past",
                        "forms": ["stem", "terminal", "attributive"],
                        "tokens": [
                            {"equals": {"pos": ["助動詞"], "surface": ["だっ"], "ctype": ["助動詞-ダ"]}},
                            {"equals": {"ctype": ["助動詞-タ"], "pos": ["助動詞"]}, "starts_with": {"cform": ["終止形", "連体形", "基本形"]}},
                        ],
                    },
                    {
                        "categories": ["名詞", "形状詞", "代名詞", "形容詞", "動詞", "助動詞"],
                        "kind": "copula_past",
                        "forms": ["stem", "terminal", "attributive", "continuative"],
                        "tokens": [
                            {"equals": {"pos": ["助動詞"], "surface": ["でし"], "ctype": ["助動詞-デス"]}},
                            {"equals": {"ctype": ["助動詞-タ"], "pos": ["助動詞"]}, "starts_with": {"cform": ["終止形", "連体形", "基本形"]}},
                        ],
                    },
                ],
            },
            "paths": [
                {"id": "verb_polite_neg", "group": "动词／助动词", "label": "助动词：ません", "steps": [], "branch": "でした", "categories": ["動詞", "助動詞"], "forms": ["continuative", "terminal", "attributive"], "previous_operators": ["polite_negative"], "exact_category": True},
                {"id": "auxiliary_nai", "group": "动词／助动词", "label": "助动词：ない", "steps": [], "branch": "でした", "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-ナイ"], "next": {"equals": {"surface": ["でし"]}}, "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "branch": "でした", "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "next": {"equals": {"surface": ["でし"]}}, "internal": True, "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "branch": "だった／でした", "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "branch": "だった／でした", "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "情态词干", "steps": [], "branch": "だった／でした", "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "一般词干", "steps": [], "branch": "だった／でした", "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "internal": True, "exact_category": True},
            ],
            "exp": {
                "concept_id": "grammar.auxiliary.datta",
                "title": "だった／でした（断定过去）",
                "function_summary": "断定助动词「だ／です」的过去形式，分别用于简体和敬体的过去身份、性质或状态判断（「ません＋でした」构成敬体过去否定）。",
                "connection": "名词／ナ形容词词干＋だった／でした（敬体「でした」也可接「ません」「ない」后）。",
                "example_pairs": [
                    {"ja": "去年までは大学生だった。", "zh": "直到去年还是大学生。"},
                    {"ja": "昨日の会議はとても有意義でした。", "zh": "昨天的会议非常有意义。"},
                ],
            },
            "expected_score": 98,
        },
        "politeness_desu": {
            "score": 70, "grade": "C", "category": "judgement",
            "issues": ["与deshou共用polite_judgement", "允许动词continuative接です不合法", "paths含助动词但exe未列出", "含非六组「名词」"],
            "summary": [
                "从 polite_judgement 拆出独立 politeness_desu 规则组，不再与推量「でしょう」混用路径",
                "将 execution.rule_group 规范为「敬体判断」、input_label 改为「体言词干或形容词普通形」，剔除不合法的动词直连「です」与 continuative",
                "按六组规范重构 6 条路径（含内部兜底 adverb_context），无变化路径 steps 统一置 []",
            ],
            "exe": {"rule_group": "敬体判断", "input_label": "体言词干或形容词普通形", "input_categories": ["名詞", "代名詞", "形状詞", "副詞", "形容詞"], "input_forms": ["stem", "terminal", "attributive"]},
            "connection_rule": "politeness_desu",
            "path_rule_id": "politeness_desu",
            "path_label": "敬体",
            "paths": [
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "情态词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "一般词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "internal": True, "exact_category": True},
            ],
            "expected_score": 97,
        },
        "sou_modality": {
            "score": 76, "grade": "C", "category": "judgement",
            "issues": ["rule_group只写「样态判断」漏传闻", "connections含形容词continuative", "paths含非六组「名词」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「样态与传闻」、input_label 改为「连用形・词干或普通形」，补全「代名詞」",
                "精细化 connections[7]：样态限定动词／助动词连用形与形容词／形状词词干（移除非法的形容词连用形接续）；传闻允许现代用言与体言普通形",
                "按六组规范重构 10 条路径（区分样态与传闻，并将「たい／ない」归入「动词／助动词」）",
                "为 grammar.modality.sou 补充完整释义及分别对应样态与传闻的 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "样态与传闻", "input_label": "连用形・词干或普通形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 7,
                    "action": "attach",
                    "when": [
                        {"categories": ["動詞", "助動詞"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["助動詞", "形状詞"]}}, "forms": ["continuative"]},
                        {"categories": ["動詞", "形容詞", "助動詞", "形状詞", "名詞", "代名詞"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["助動詞", "形状詞"]}}, "forms": ["terminal", "attributive"]},
                        {"categories": ["動詞", "形容詞", "助動詞", "形状詞", "名詞", "代名詞"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["名詞"], "sub": ["助動詞語幹"]}}, "forms": ["terminal", "attributive"]},
                        {"categories": ["形容詞", "形状詞"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["助動詞", "形状詞"]}}, "forms": ["stem"]},
                        {"categories": ["形容詞", "形状詞"], "next": {"equals": {"base": ["そう", "そうだ"], "pos": ["名詞"], "sub": ["助動詞語幹"]}}, "forms": ["stem"]},
                    ],
                    "kinds": ["sou_modality"],
                }],
            },
            "paths": [
                {"id": "appearance_verb", "group": "动词／助动词", "label": "连用形（样态）", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "appearance_tai", "group": "动词／助动词", "label": "助动词：たい（样态）", "steps": ["去い"], "categories": ["形容詞"], "forms": ["stem"], "ctypes": ["助動詞-タイ"], "exact_category": True},
                {"id": "appearance_nai", "group": "动词／助动词", "label": "助动词：ない（样态）", "steps": ["去い加さ"], "categories": ["形容詞"], "forms": ["stem"], "ctypes": ["助動詞-ナイ"], "exact_category": True},
                {"id": "hearsay_verb", "group": "动词／助动词", "label": "终止形／连体形（传闻）", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "hearsay_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない（传闻）", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "appearance_adjective", "group": "イ形容词", "label": "词干（样态）", "steps": ["去い（よい／ない加さ）"], "categories": ["形容詞"], "forms": ["stem"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "hearsay_adjective", "group": "イ形容词", "label": "终止形／连体形（传闻）", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "appearance_na", "group": "ナ形容词", "label": "词干（样态）", "steps": [], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "hearsay_na", "group": "ナ形容词", "label": "词干＋だ（传闻）", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula", "copula_past"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干＋だ（传闻）", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula", "copula_past"], "exact_category": True},
            ],
            "exp": {
                "title": "そうだ（样态／传闻）",
                "function_summary": "作「样态」时根据直接观察推测外观或即将发生的趋势（「ない／よい」作「なさそうだ／よさそうだ」）；作「传闻」时转述听闻信息，不随句法变形。",
                "connection": "样态接动词连用形或形容词词干；传闻接用言普通形或体言＋だ。",
                "example_pairs": [
                    {"ja": "今にも雨が降りそうだ。", "zh": "眼看就要下雨了。（样态）"},
                    {"ja": "天気予報によると、明日は雨だそうだ。", "zh": "据天气预报说，明天有雨。（传闻）"},
                ],
            },
            "expected_score": 98,
        },
        "ge_appearance": {
            "score": 93, "grade": "A", "category": "judgement",
            "issues": ["paths含「名词」「形状词可能词干」「性质名词化さ后接」等内部黑话", "input_label末尾带「等」字"],
            "summary": [
                "将 execution.rule_group 规范为「神情与样态」、input_label 改为「词干或动词连用形」",
                "按六组规范重构路径：去除「形状词可能词干」「性质名词化さ后接」等内部黑话，将「たい／ない」归入「动词／助动词」，无变形路径 steps 统一置 []",
            ],
            "exe": {"rule_group": "神情与样态", "input_label": "词干或动词连用形"},
            "rules": {
                "connections": [{
                    "index": 9,
                    "action": "attach",
                    "when": [
                        {"categories": ["形容詞", "形状詞"], "next": {"equals": {"pos": ["接尾辞"], "sub": ["形状詞的"], "base": ["げ"]}}, "forms": ["stem"]},
                        {"categories": ["名詞"], "last": {"contains": {"detail": ["形状詞可能"]}}, "next": {"equals": {"pos": ["接尾辞"], "sub": ["形状詞的"], "base": ["げ"]}}, "forms": ["stem"]},
                        {"categories": ["名詞"], "last": {"equals": {"base": ["さ"]}}, "operators": ["nominalization"], "next": {"equals": {"pos": ["接尾辞"], "sub": ["形状詞的"], "base": ["げ"]}}, "forms": ["stem"]},
                        {"categories": ["動詞", "助動詞"], "next": {"equals": {"pos": ["接尾辞"], "sub": ["形状詞的"], "base": ["げ"]}}, "forms": ["continuative"]},
                    ],
                    "kinds": ["ge_appearance"],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形（少数固定词）", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "auxiliary_tai", "group": "动词／助动词", "label": "助动词：たい", "steps": ["去い"], "categories": ["形容詞"], "forms": ["stem"], "ctypes": ["助動詞-タイ"], "exact_category": True},
                {"id": "auxiliary_nai", "group": "动词／助动词", "label": "助动词：ない", "steps": ["去い加さ"], "categories": ["形容詞"], "forms": ["stem"], "ctypes": ["助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "词干", "steps": ["去い（よい／ない加さ）"], "categories": ["形容詞"], "forms": ["stem"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "noun_keiyoudoushi", "group": "名词", "label": "情态词干", "steps": [], "categories": ["名詞"], "forms": ["stem"], "exclude_previous_operators": ["nominalization"], "exact_category": True},
                {"id": "noun_sa", "group": "名词", "label": "词干＋さ", "steps": [], "categories": ["名詞"], "forms": ["stem"], "previous_operators": ["nominalization"], "exact_category": True},
            ],
            "exp": {
                "title": "げ（神情／样态）",
                "function_summary": "接在形容词・ナ形容词词干、部分名词或动词连用形后构成ナ形容词词干，表示外观、神态或举止流露出的某种倾向。",
                "connection": "形容词／ナ形容词词干、情态名词、「なさ／よさ」或部分动词连用形＋げ。",
                "example_pairs": [
                    {"ja": "彼女は寂しげな目で窓の外を見ていた。", "zh": "她带着寂寞的神情看着窗外。"},
                    {"ja": "何か言いたげな顔をしてこちらを見た。", "zh": "露出一副欲言又止的神情朝这边看过来。"},
                ],
            },
            "expected_score": 99,
        },
        "you_modality": {
            "score": 68, "grade": "C", "category": "judgement",
            "issues": ["exe缺代名詞导致私のような在Stem时报错", "paths.label只写「推量」漏比况", "paths允许名词+な+よう不规范", "concept缺example_pair"],
            "summary": [
                "将 execution.input_categories 补全「代名詞」、rule_group 规范为「比况判断」、input_label 改为「用言普通形或体言＋の」",
                "按《活用规则编写统一规范》§7.8 重构 4 条规范路径：剔除不规范的「名词＋な＋よう」，合并「动词／助动词」，无变形路径 steps 置 []",
                "补充完整释义及覆盖推量与比况的 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "比况判断", "input_label": "用言普通形或体言＋の", "input_categories": ["動詞", "形容詞", "名詞", "代名詞", "形状詞", "助動詞"]},
            "path_label": "比况／推量",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干＋な", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "na_past", "group": "ナ形容词", "label": "词干＋だった／でした", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干＋の", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の"]}}},
                {"id": "noun_past", "group": "名词", "label": "词干＋だった／でした", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
            ],
            "exp": {
                "title": "比况／推量",
                "function_summary": "根据直接观察到的迹象作出推测判断，也可表示比喻或举例（定语用「ような」，状语用「ように」）。",
                "connection": "用言普通形或体言＋の／ナ形容词＋な＋ようだ。",
                "example_pairs": [
                    {"ja": "玄関の音がしたから、誰か来たようだ。", "zh": "玄关响了一声，好像有人来了。"},
                    {"ja": "まるで夢のような話だ。", "zh": "简直像做梦一样的事情。"},
                ],
            },
            "expected_score": 99,
        },
        "rashii_modality": {
            "score": 72, "grade": "C", "category": "judgement",
            "issues": ["exe缺代名詞", "paths含非六组「名词」", "concept缺example_pair"],
            "summary": [
                "将 execution.input_categories 补全「代名詞」、rule_group 规范为「推量判断」、input_label 改为「体言词干或用言普通形」",
                "按六组规范合并「动词／助动词」路径，无变形路径 steps 统一置 []",
                "为 grammar.modality.rashii 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "推量判断", "input_label": "体言词干或用言普通形", "input_categories": ["動詞", "形容詞", "名詞", "代名詞", "形状詞", "助動詞"]},
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "らしい（推量）",
                "function_summary": "根据传闻或客观依据作出推量判断；接名词后也可表示具有典型特征（连用修饰用「らしく」）。",
                "connection": "用言普通形或名词／ナ形容词词干＋らしい。",
                "example_pairs": [
                    {"ja": "明日は雪が降るらしい。", "zh": "看样子／听说明天会下雪。"},
                    {"ja": "彼はその計画に参加しないらしい。", "zh": "他好像不参加那个计划。"},
                ],
            },
            "expected_score": 97,
        },
        "hazu_modality": {
            "score": 65, "grade": "C", "category": "judgement",
            "issues": ["exe缺代名詞且connections漏形状詞", "rule_group为「判断与推量」", "paths允许名词+な+はず不规范且na路径缺attributive_na声明", "steps含内部术语「连续词尾成员」", "concept缺example_pair"],
            "summary": [
                "将 execution.input_categories 补全「代名詞」、rule_group 规范为「预期判断」、input_label 改为「用言连体形或体言＋の」",
                "为 connections[14] 补充「形状詞」，并在ナ形容词路径补充 previous_operators: [\"attributive_na\"] 以承接「静かなはず」状态链",
                "清洗 hazu 路径：移除不规范的「名词＋な＋はず」，合并「动词／助动词」，剔除「连续词尾成员」内部术语并置 steps: []；补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "预期判断", "input_label": "用言连体形或体言＋の", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 14,
                    "action": "attach",
                    "when": [{
                        "next": {"equals": {"pos": ["名詞"], "lemma": ["筈", "はず"]}},
                        "forms": ["attributive"],
                        "categories": ["動詞", "形容詞", "形状詞", "助動詞"],
                    }],
                    "kinds": ["hazu_modality"],
                }],
            },
            "path_label": "预期",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["attributive"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连体形", "steps": [], "categories": ["形容詞"], "forms": ["attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干＋な", "steps": [], "categories": ["形状詞"], "forms": ["attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干＋の", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の"]}}},
            ],
            "exp": {
                "title": "はず（预期）",
                "function_summary": "根据既有前提或常理推断某事按理应当如此（常作「はずだ／はずがない」）。",
                "connection": "用言连体形、ナ形容词词干＋な或名词＋の＋はず。",
                "example_pairs": [
                    {"ja": "彼はもうすぐ到着するはずだ。", "zh": "他按理说很快就要到了。"},
                    {"ja": "この道はいつも静かなはずだ。", "zh": "这条路平时应该是安静的。"},
                ],
            },
            "expected_score": 97,
        },
        "obligation": {
            "score": 74, "grade": "C", "category": "judgement",
            "issues": ["paths含助动词但exe缺助動詞", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「当为判断」、input_label 改为「动词／助动词终止・连体形」、input_categories 补充「助動詞」",
                "按六组规范合并「动词／助动词」路径，无变形路径 steps 统一置 []",
                "为 grammar.obligation.beki 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "当为判断", "input_label": "动词／助动词终止・连体形", "input_categories": ["動詞", "助動詞", "文語用言"]},
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "终止形／连体形", "steps": [], "categories": ["文語用言"], "forms": ["terminal", "attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "べきだ（当为）",
                "function_summary": "表示从道义、规范或合理性出发认为应当采取某种行动或符合某种状态；作定语用「べき」，サ变动词「する」常作「すべきだ」（亦可见「するべきだ」）。",
                "connection": "动词／助动词终止形（连体形）＋べきだ。",
                "example_pairs": [
                    {"ja": "一度交わした約束は守るべきだ。", "zh": "一旦许下的承诺就应当遵守。"},
                    {"ja": "もっと早く専門家に相談すべきだった。", "zh": "本应该更早向专家咨询的。"},
                ],
            },
            "expected_score": 97,
        },

        # ================= CLASSICAL (10) =================
        "classical_adjective": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group「文言形容词活用」偏窄", "paths的label/steps全为8形长串且混入「假定形」", "按5种POS复制粘贴路径"],
            "summary": [
                "将 execution.rule_group 规范为「文言用言活用」、input_label 改为「文言用言词干或词尾」",
                "按《活用规则编写统一规范》§4H 合并为「文言用言」单条多 categories 路径，补充 scope: \"inflection\"，并去掉混入的现代「假定形」",
                "为 grammar.classical.adjective 补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"label": "文言用言活用", "title": "文言用言活用"},
            "exe": {"rule_group": "文言用言活用", "input_label": "文言用言词干或词尾"},
            "path_scope": "inflection",
            "path_label": "文言用言活用",
            "paths": [
                {"id": "classical_paradigm", "group": "文言用言", "label": "文言六活用形", "steps": ["ク／シク／ナリ／タリ活用"], "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["stem", "irrealis", "continuative", "terminal", "attributive", "conditional", "imperative"], "exact_category": True},
            ],
            "exp": {
                "title": "文言用言活用",
                "function_summary": "文言形容词（ク活用・シク活用）与文言形容动词（ナリ活用・タリ活用）按未然、连用、终止、连体、已然、命令六形变化；后续助动词依据实际活用形接续。",
                "connection": "由文言用言词干与对应活用词尾构成。",
                "example_pairs": [
                    {"ja": "美しき花を眺む。", "zh": "眺望美丽的花朵。"},
                    {"ja": "堂々たる態度で語る。", "zh": "以堂堂正正的态度讲述。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_ru": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group为「下二段型」", "input_label为日文", "paths.label含「受身」", "steps长串重复", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言被动／可能等」、input_label 改为「四段／ナ变／ラ变未然形」，补齐 input_categories",
                "按《活用规则编写统一规范》§4H 合并为「文言用言」单条多 categories 路径，steps 置 []",
                "更新 grammar.classical.ru 摘要用语（「受身」→「被动」）并补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言被动／可能等", "input_label": "四段／ナ变／ラ变未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言被动／可能等",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "四段・ナ变・ラ变未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "ctypes": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"], "exact_category": True},
            ],
            "exp": {
                "title": "る（文言被动／可能等）",
                "function_summary": "文言助动词，表示被动、自发、可能或尊敬。",
                "connection": "四段・ナ变・ラ变动词未然形＋る。",
                "example_pairs": [
                    {"ja": "人に笑はる。", "zh": "被人嘲笑。（被动）"},
                    {"ja": "故郷の母が思はる。", "zh": "不禁想起故乡的母亲。（自发）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_sasu": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group为「下二段型」", "input_label为日文", "steps写成「排除指定活用型」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言使役／尊敬」、input_label 改为「四段・ナ变・ラ变以外未然形」，补齐 input_categories",
                "按《活用规则编写统一规范》§4H 合并为「文言用言」单条多 categories 路径，去除「排除指定活用型」内部文案",
                "为 grammar.classical.sasu 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言使役／尊敬", "input_label": "四段・ナ变・ラ变以外未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言使役／尊敬",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "一段・二段・カ变・サ变未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exclude_ctypes": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"], "exact_category": True},
            ],
            "exp": {
                "title": "さす（文言使役／尊敬）",
                "function_summary": "文言助动词，表示使役或最高尊敬（常与「給ふ」连用）。",
                "connection": "一段・二段・カ变・サ变动词未然形＋さす。",
                "example_pairs": [
                    {"ja": "使者に文を見せさす。", "zh": "让使者看信件。（使役）"},
                    {"ja": "帝、歌を詠ませ給ふ。", "zh": "天皇陛下吟咏和歌。（尊敬）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_ki": {
            "score": 67, "grade": "C", "category": "classical",
            "issues": ["inputs含terminal缺区分说明", "rule_group为「特殊型」", "input_label为日文", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言过去」、input_label 改为「文言用言连用形」，补齐 input_categories",
                "将 classical_aux.inputs 拆分为「用言连用形」（标准接续）与「动词终止形（兼容）」，并在「文言用言」组内合并多 categories 路径",
                "为 grammar.classical.ki 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言过去", "input_label": "文言用言连用形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "rules": {
                "classical_aux": [{
                    "lemma": "き",
                    "rule": "classical_ki",
                    "class_name": "特殊型",
                    "ctype": ["助動詞-キ"],
                    "forms": {"未然形": ["せ"], "終止形": ["き"], "連体形": ["し"], "已然形": ["しか"]},
                    "connection": ["連用形"],
                    "inputs": [
                        {"id": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"]},
                        {"id": "input1", "categories": ["文語用言", "動詞"], "forms": ["terminal"], "ctype": ["文語カ行変格", "カ行変格", "文語サ行変格", "サ行変格", "文語ラ行変格", "ラ行変格"]},
                    ],
                }],
            },
            "path_label": "文言过去",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "input1", "group": "文言用言", "label": "カ变／サ变／ラ变特殊形", "steps": [], "input": "input1", "categories": ["文語用言", "動詞"], "forms": ["terminal"], "ctypes": ["文語カ行変格", "カ行変格", "文語サ行変格", "サ行変格", "文語ラ行変格", "ラ行変格"], "exact_category": True},
            ],
            "exp": {
                "title": "き（文言过去）",
                "function_summary": "文言过去助动词（き／し／しか），主要表示亲身经历的过去事实；接カ变・サ变动词时有「来し／せし」等特殊搭配（仅接用言连用形及上述特定变格搭配）。",
                "connection": "用言连用形＋き。",
                "example_pairs": [
                    {"ja": "昔、その山を見き。", "zh": "从前曾见过那座山。"},
                    {"ja": "若かりし日々を思ふ。", "zh": "追忆年轻时的岁月。"},
                ],
            },
            "expected_score": 96,
        },
        "classical_ri": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「ラ変型」", "input_label为日文", "paths.label词序不统一", "steps长串重复", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言完了／存续」、input_label 改为「サ变未然形或四段已然形」，补齐 input_categories",
                "按《活用规则编写统一规范》§4H 合并为「文言用言」下 2 条路径（サ变未然形｜变せ；四段已然形｜词尾变エ段）",
                "为 grammar.classical.ri 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言完了／存续", "input_label": "サ变未然形或四段已然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言完了／存续",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "サ变未然形", "steps": ["变せ"], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "ctypes": ["文語サ行変格", "サ行変格"], "exact_category": True},
                {"id": "input1", "group": "文言用言", "label": "四段已然形", "steps": ["词尾变エ段"], "input": "input1", "categories": ["文語用言", "動詞"], "forms": ["conditional"], "ctypes": ["文語四段", "四段"], "exact_category": True},
            ],
            "exp": {
                "title": "り（文言完了／存续）",
                "function_summary": "文言助动词，表示动作已经完成或结果持续存在。",
                "connection": "サ变动词未然形（せ）或四段动词已然形（エ段）＋り。",
                "example_pairs": [
                    {"ja": "桜の花咲けり。", "zh": "樱花盛开着。"},
                    {"ja": "人多く集まれり。", "zh": "众人已经聚集于此。"},
                ],
            },
            "expected_score": 98,
        },
        "classical_classical_nu": {
            "score": 61, "grade": "D", "category": "classical",
            "issues": ["完了ぬinputs误含irrealis未然形极易误吞否定ぬ", "rule_group为「ナ変型」", "input_label为日文", "concept缺example_pair"],
            "summary": [
                "修复严重语言学误判：从 classical_aux.inputs 移除「irrealis」（未然形），完了助动词「ぬ」只接连用形，绝不接未然形",
                "将 execution.rule_group 规范为「文言完了／自然成立」、input_label 改为「文言用言连用形」，补齐 input_categories",
                "合并为「文言用言」单条路径，并为 grammar.classical.nu 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言完了／自然成立", "input_label": "文言用言连用形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "rules": {
                "classical_aux": [{
                    "lemma": "ぬ",
                    "rule": "classical_classical_nu",
                    "class_name": "ナ変型",
                    "ctype": ["助動詞-ヌ", "文語助動詞-ヌ"],
                    "forms": {"未然形": ["な"], "連用形": ["に"], "終止形": ["ぬ"], "連体形": ["ぬる"], "已然形": ["ぬれ"], "命令形": ["ね"]},
                    "connection": ["連用形"],
                    "inputs": [{"id": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"]}],
                }],
            },
            "path_label": "文言完了／自然成立",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "exact_category": True},
            ],
            "exp": {
                "title": "ぬ（文言完了／自然成立）",
                "function_summary": "文言助动词，表示动作完成、变化自然成立或确信（区别于接未然形的否定「ず」连体形「ぬ」）。",
                "connection": "用言连用形＋ぬ。",
                "example_pairs": [
                    {"ja": "春過ぎて夏来にけり。", "zh": "春去夏已至。"},
                    {"ja": "花はみな散りぬ。", "zh": "花儿全都凋零了。"},
                ],
            },
            "expected_score": 98,
        },
        "classical_beshi": {
            "score": 67, "grade": "C", "category": "classical",
            "issues": ["input0未排除ズ/ヌ", "input1路径steps长达110+字符撑爆UI", "rule_group笼统为「文言助动词」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言推量／当然」、input_label 改为「文言用言终止形或ラ变连体形」",
                "在 classical_aux.inputs[0] 仅排除「助動詞-ズ」「文語助動詞-ズ」（保留完了「ぬ」终止形接续），并在 input2 通过 previous_operators: [\"negative_zuni\"] 与 input0 精确互斥，避免误伤完了助动词「ぬ」",
                "按《活用规则编写统一规范》§7.10 合并为「文言用言」下 3 条路径，彻底消除超长 cType 枚举与 UI 溢出",
                "补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言推量／当然", "input_label": "文言用言终止形或ラ变连体形"},
            "rules": {
                "classical_aux": [{
                    "lemma": "べし",
                    "aliases": ["べき"],
                    "rule": "classical_beshi",
                    "class_name": "ク活用",
                    "ctype": ["助動詞-ベシ", "文語助動詞-ベシ"],
                    "forms": {"未然形": ["べく", "べから"], "連用形": ["べく", "べかり"], "終止形": ["べし"], "連体形": ["べき", "べかる"], "已然形": ["べけれ"]},
                    "connection": ["終止形とラ変型の連体形"],
                    "inputs": [
                        {"id": "input0", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["terminal"], "exclude_ctype": ["文語ラ行変格", "ラ行変格", "助動詞-ケリ", "助動詞-タリ", "助動詞-リ", "助動詞-メリ", "助動詞-ナリ", "助動詞-ズ", "文語助動詞-ズ"]},
                        {"id": "input1", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["attributive"], "ctype": ["文語ラ行変格", "ラ行変格", "助動詞-ケリ", "助動詞-タリ", "助動詞-リ", "助動詞-メリ", "助動詞-ナリ"]},
                        {"id": "input2", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["attributive"], "ctype": ["助動詞-ズ", "助動詞-ヌ", "文語助動詞-ズ", "文語助動詞-ヌ"]},
                    ],
                }],
            },
            "path_label": "文言推量／当然",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "一般动词・形容词终止形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["terminal"], "exclude_ctypes": ["文語ラ行変格", "ラ行変格", "助動詞-ケリ", "助動詞-タリ", "助動詞-リ", "助動詞-メリ", "助動詞-ナリ", "助動詞-ズ", "文語助動詞-ズ"], "exclude_previous_operators": ["negative_zuni"], "exact_category": True},
                {"id": "input1", "group": "文言用言", "label": "ラ变及ラ变型助动词连体形", "steps": [], "input": "input1", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["attributive"], "ctypes": ["文語ラ行変格", "ラ行変格", "助動詞-ケリ", "助動詞-タリ", "助動詞-リ", "助動詞-メリ", "助動詞-ナリ"], "exact_category": True},
                {"id": "input2", "group": "文言用言", "label": "文言助动词：ず", "steps": ["变ざる"], "input": "input2", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["attributive"], "ctypes": ["助動詞-ズ", "助動詞-ヌ", "文語助動詞-ズ", "文語助動詞-ヌ"], "previous_operators": ["negative_zuni"], "exact_category": True},
            ],
            "exp": {
                "title": "べし（文言推量／当然）",
                "function_summary": "文言助动词，表示推量、当然、意志、命令或可能；现代书面语中主要保留「べし」「べき」「べく」。",
                "connection": "一般动词／形容词终止形、ラ变及ラ变型助动词连体形、文言助动词「ず」连体形（ざる）＋べし。",
                "example_pairs": [
                    {"ja": "一度した約束は必ず守るべし。", "zh": "一旦许下的诺言就必须遵守。"},
                    {"ja": "今のうちに読むべき本がたくさんある。", "zh": "趁现在有很多应该读的书。"},
                ],
            },
            "expected_score": 99,
        },
        "classical_mu": {
            "score": 74, "grade": "C", "category": "classical",
            "issues": ["rule_group为「四段型」", "input_label偏简为「未然形」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言推量／意志」、input_label 改为「文言用言未然形」，补齐 input_categories",
                "合并为「文言用言」单条路径，并为 grammar.classical.mu 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言推量／意志", "input_label": "文言用言未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言推量／意志",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exact_category": True},
            ],
            "exp": {
                "title": "む（文言推量／意志／婉曲）",
                "function_summary": "文言助动词（む／め），表示推量、意志、劝诱、假定或婉曲；有时作「ん」。",
                "connection": "用言未然形＋む（ん）。",
                "example_pairs": [
                    {"ja": "いざ、都へ行かむ。", "zh": "来吧，前往京城吧。（意志）"},
                    {"ja": "明日は雨降らむ。", "zh": "明天大概要下雨吧。（推量）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_nari_copula": {
            "score": 72, "grade": "C", "category": "classical",
            "issues": ["rule_group为「ナリ活用」", "paths含非六组「名词」且input1按5种POS复制", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言断定／存在」、input_label 改为「体言词干或用言连体形」，补齐 input_categories",
                "清洗 paths：体言分入「ナ形容词」「名词」；input1 合并为「文言用言」单条多 categories 路径，去除重复复制",
                "为 grammar.classical.nari_copula 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言断定／存在", "input_label": "体言词干或用言连体形", "input_category_mode": "judgement_compatible", "input_categories": ["名詞", "代名詞", "形状詞", "動詞", "形容詞", "助動詞", "文語用言"]},
            "path_label": "文言断定／存在",
            "paths": [
                {"id": "input0_na", "group": "ナ形容词", "label": "词干", "steps": [], "input": "input0", "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input0_noun", "group": "名词", "label": "词干", "steps": [], "input": "input0", "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input1", "group": "文言用言", "label": "用言连体形", "steps": [], "input": "input1", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "なり（文言断定／存在）",
                "function_summary": "文言断定助动词，表示断定或存在（区别于接终止形的传闻・推定「なり」）。",
                "connection": "体言词干或用言连体形＋なり。",
                "example_pairs": [
                    {"ja": "春はあけぼのなり。", "zh": "春以黎明为最美。（断定）"},
                    {"ja": "都にあるなり。", "zh": "乃在京城之中。（存在／断定）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_gotoshi": {
            "score": 69, "grade": "C", "category": "classical",
            "issues": ["缺display_forms", "sequences漏形状詞/助動詞", "paths.label为「如同／仿佛」不统一", "paths含非六组「名词」且input1按5种POS复制", "concept缺example_pair"],
            "summary": [
                "在 definition 中补齐 display_forms: [\"ごとし\", \"ごとき\"] 与 variants 配套",
                "将 execution.rule_group 规范为「文言比况」、input_label 改为「体言＋の或用言连体形」，input_categories 补全「名詞」「代名詞」",
                "为 sequences 补充「形状詞」「助動詞」；将 classical_aux.inputs[1] 与 paths[input1] 对齐为 [\"terminal\", \"attributive\"]，合并规范为「ナ形容词」「名词」「文言用言」3 条",
                "为 grammar.classical.gotoshi 补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"display_forms": ["ごとし", "ごとき"]},
            "exe": {"rule_group": "文言比况", "input_label": "体言＋の或用言连体形", "input_categories": ["名詞", "代名詞", "動詞", "形容詞", "形状詞", "助動詞", "文語用言"]},
            "rules": {
                "sequences": [{
                    "kind": "classical_gotoshi",
                    "head": 1,
                    "tokens": [
                        {"equals": {"surface": ["の"], "pos": ["助詞"], "sub": ["格助詞", "連体化"]}},
                        {"equals": {"pos": ["助動詞", "形容詞"], "base": ["ごとし", "如し"]}},
                    ],
                    "forms": ["stem", "terminal", "attributive"],
                    "categories": ["名詞", "代名詞", "動詞", "形容詞", "形状詞", "助動詞", "文語用言"],
                }],
                "classical_aux": [{
                    "lemma": "ごとし",
                    "aliases": ["如し"],
                    "rule": "classical_gotoshi",
                    "class_name": "ク活用",
                    "ctype": ["助動詞-ゴトシ", "文語助動詞-ゴトシ"],
                    "forms": {"未然形": ["ごとく"], "連用形": ["ごとく"], "終止形": ["ごとし"], "連体形": ["ごとき"]},
                    "connection": ["体言或连体形"],
                    "inputs": [
                        {"id": "input0", "categories": ["名詞", "形状詞", "代名詞"], "forms": ["stem"]},
                        {"id": "input1", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["terminal", "attributive"]},
                    ],
                }],
            },
            "path_label": "文言比况",
            "paths": [
                {"id": "input0_na", "group": "ナ形容词", "label": "词干＋の", "steps": [], "input": "input0", "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input0_noun", "group": "名词", "label": "词干＋の", "steps": [], "input": "input0", "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input1", "group": "文言用言", "label": "用言连体形", "steps": [], "input": "input1", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "ごとし（文言比况）",
                "function_summary": "文言比况助动词（ごとく／ごとし／ごとき），用于书面语中表示比喻或举例。",
                "connection": "体言＋の或用言连体形（＋の）＋ごとし。",
                "example_pairs": [
                    {"ja": "光陰矢のごとし。", "zh": "光阴似箭。"},
                    {"ja": "雪のごとき白き肌。", "zh": "如雪般洁白的肌肤。"},
                ],
            },
            "expected_score": 97,
        },

        # ================= CONVERSION / ADVERB / INSERTION (10) =================
        "desire": {
            "score": 86, "grade": "B", "category": "conversion",
            "issues": ["input_label为日文「動詞」", "rule_group「主观愿望」可统一为「愿望」", "concept缺connection说明", "共用continuative与补助动词混排"],
            "summary": [
                "将 execution.rule_group 统一为「愿望」、input_label 改为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "从共用 continuative 拆出独立 connection_rule: \"desire\"，在「动词／助动词」下合并为单条连用形路径",
                "补充接续说明与 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "愿望", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "desire",
            "path_rule_id": "desire",
            "path_label": "愿望",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "title": "たい（愿望）",
                "function_summary": "表达说话人自身（或在疑问句中第二人称）想要做某事的愿望。",
                "connection": "动词（及使役／被动助动词）连用形＋たい。",
                "example_pairs": [
                    {"ja": "熱いお茶を飲みたい。", "zh": "想喝热茶。"},
                    {"ja": "今年の夏は北海道へ行ってみたい。", "zh": "今年夏天想去北海道看看。"},
                ],
            },
            "expected_score": 98,
        },
        "ease": {
            "score": 86, "grade": "B", "category": "conversion",
            "issues": ["input_label为日文「動詞」", "rule_group为「形容词转换」未体现难易功能", "共用continuative与助动词混排"],
            "summary": [
                "将 execution.rule_group 统一为「难易」、input_label 改为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "从共用 continuative 拆出独立 connection_rule: \"ease\"，在「动词／助动词」下合并为单条连用形路径",
                "完善释义与 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "难易", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "ease",
            "path_rule_id": "ease",
            "path_label": "难易",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "title": "やすい（容易）",
                "function_summary": "表示前项动作易于实施或具有易于发生某种变化的倾向。",
                "connection": "动词连用形＋やすい。",
                "example_pairs": [
                    {"ja": "この本は説明が丁寧で読みやすい。", "zh": "这本书解说细致，很容易读。"},
                    {"ja": "ガラスのコップは壊れやすい。", "zh": "玻璃杯很容易碎。"},
                ],
            },
            "expected_score": 98,
        },
        "nominalization": {
            "score": 81, "grade": "B", "category": "conversion",
            "issues": ["paths含非六组「名词」「用言」与黑话「谓语连体形」「经连体修饰な」", "摘要漏掉「の／ん」", "使用connector反向展开旧标签"],
            "summary": [
                "将 execution.input_label 规范为「用言连体形或形容词词干」，input_categories 补全「名詞」「代名詞」",
                "按《活用规则编写统一规范》§7.9 重构 11 条规范路径：改用 previous_operators: [\"attributive_na\"] 直写「词干＋な」，补充 copula_past（「词干＋だった／でした」），并将「たい／ない」全数归入「动词／助动词」与イ形容词互斥",
                "在默认 concept 释义与 2 条双语例句中同时完整覆盖「さ」与「の（ん）」双变体",
            ],
            "def": {"display_forms": ["さ", "の"]},
            "exe": {"input_label": "用言连体形或形容词词干", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞", "文語用言"]},
            "paths": [
                {"id": "no_verb", "group": "动词／助动词", "label": "连体形", "steps": [], "branch": "の／ん", "categories": ["動詞", "助動詞", "文語用言"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "no_auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "branch": "の／ん", "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "sa_auxiliary_tai", "group": "动词／助动词", "label": "助动词：たい", "steps": ["去い"], "branch": "さ", "categories": ["形容詞", "助動詞"], "forms": ["stem"], "ctypes": ["助動詞-タイ"], "exact_category": True, "next": {"equals": {"base": ["さ"]}}},
                {"id": "sa_auxiliary_nai", "group": "动词／助动词", "label": "助动词：ない", "steps": ["去い加さ"], "branch": "さ", "categories": ["形容詞", "助動詞"], "forms": ["stem"], "ctypes": ["助動詞-ナイ"], "exact_category": True, "next": {"equals": {"base": ["さ"]}}},
                {"id": "sa_adjective", "group": "イ形容词", "label": "词干", "steps": ["去い（よい／ない加さ）"], "branch": "さ", "categories": ["形容詞"], "forms": ["stem"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "next": {"equals": {"base": ["さ"]}}},
                {"id": "no_adjective", "group": "イ形容词", "label": "连体形", "steps": [], "branch": "の／ん", "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "sa_na", "group": "ナ形容词", "label": "词干", "steps": [], "branch": "さ", "categories": ["形状詞"], "forms": ["stem"], "exact_category": True, "next": {"equals": {"base": ["さ"]}}},
                {"id": "no_na_attributive", "group": "ナ形容词", "label": "词干＋な", "steps": [], "branch": "の／ん", "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["attributive_na"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "no_na_past", "group": "ナ形容词", "label": "词干＋だった／でした", "steps": [], "branch": "の／ん", "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "no_noun_na", "group": "名词", "label": "词干＋な", "steps": [], "branch": "の／ん", "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["attributive_na"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}},
                {"id": "no_noun_past", "group": "名词", "label": "词干＋だった／でした", "steps": [], "branch": "の／ん", "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True, "next": {"equals": {"surface": ["の", "ん"]}}},
            ],
            "exp": {
                "title": "名词化",
                "function_summary": "将性质、程度或分句转化为名词性成分。「さ」将形容词性质的抽象程度名词化；「の」（口语常作「ん」）将具体的动作、状态或事实指代为名词。",
                "connection": "形容词／ナ形容词词干＋さ；用言连体形或体言＋な＋の／ん。",
                "example_pairs": [
                    {"ja": "富士山の高さに驚いた。", "zh": "被富士山的高度震撼了。"},
                    {"ja": "朝早く起きるのはなかなか大変だ。", "zh": "早上早起相当不容易。"},
                ],
            },
            "expected_score": 99,
        },
        "koto_nominalization": {
            "score": 78, "grade": "C", "category": "conversion",
            "issues": ["input_label为空", "rule_group为「形式名词」", "缺形状詞(+な)+こと路径与connections", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「内容名词化」、input_label 补齐为「用言连体形或体言＋な」、input_categories 补全「形状詞」「名詞」「代名詞」",
                "为 connections[2] 补充「形状詞」及经 copula_past 修饰的「名詞」「代名詞」；按六组规范重构 koto 6 条路径（将「たい／ない」归入「动词／助动词」，补充ナ形容词「词干＋な」「词干＋だった／でした」及名词「词干＋だった／でした」）",
                "为 grammar.formal.koto 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "内容名词化", "input_label": "用言连体形或体言＋な", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 2,
                    "action": "attach",
                    "kinds": ["koto_nominalization"],
                    "when": [
                        {
                            "next": {"equals": {"pos": ["名詞"], "lemma": ["事", "こと"], "base": ["こと", "事"]}},
                            "categories": ["動詞", "形容詞", "形状詞", "助動詞"],
                            "forms": ["terminal", "attributive"],
                        },
                        {
                            "next": {"equals": {"pos": ["名詞"], "lemma": ["事", "こと"], "base": ["こと", "事"]}},
                            "categories": ["名詞", "代名詞"],
                            "forms": ["terminal", "attributive"],
                            "operators": ["copula_past"],
                        },
                    ],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干＋な", "steps": [], "categories": ["形状詞"], "forms": ["attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "na_past", "group": "ナ形容词", "label": "词干＋だった／でした", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
                {"id": "noun_past", "group": "名词", "label": "词干＋だった／でした", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
            ],
            "exp": {
                "title": "こと（内容名词化）",
                "function_summary": "形式名词「こと」接在用言连体形后，将动作、状态或命题转化为名词性成分，用以指称抽象内容、事实或事件。",
                "connection": "用言连体形或ナ形容词词干＋な＋こと。",
                "example_pairs": [
                    {"ja": "毎日運動することが大切だ。", "zh": "每天运动是很重要的。"},
                    {"ja": "部屋が静かなことが気に入っている。", "zh": "很喜欢房间很安静这一点。"},
                ],
            },
            "expected_score": 97,
        },
        "kamoshirenai": {
            "score": 67, "grade": "C", "category": "conversion",
            "issues": ["exe缺名詞/代名詞导致名词+かもしれない运行时报错", "rule_group为「兼容接续」", "paths含非六组「名词」", "concept缺example_pair"],
            "summary": [
                "修复运行时报错：为 execution.input_categories 补充「名詞」「代名詞」，与 sequences 及 paths 对齐",
                "将 execution.rule_group 规范为「可能性」、input_label 改为「体言词干或用言普通形」",
                "按六组规范合并「动词／助动词」路径，无变形路径 steps 置 []",
                "为 grammar.modality.kamo 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "可能性", "input_label": "体言词干或用言普通形", "input_categories": ["名詞", "代名詞", "動詞", "形容詞", "形状詞", "助動詞"]},
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "かもしれない（可能性）",
                "function_summary": "表示说话人认为某事存在成立的可能性，语气较不确定；口语中常简略作「かも」。",
                "connection": "用言普通形或名词／ナ形容词词干＋かもしれない。",
                "example_pairs": [
                    {"ja": "明日は雨が降るかもしれない。", "zh": "明天可能会下雨。"},
                    {"ja": "あの人は先生かもしれない。", "zh": "那个人可能是老师。"},
                ],
            },
            "expected_score": 97,
        },
        "shika_nai": {
            "score": 77, "grade": "C", "category": "conversion",
            "issues": ["input_label为空", "paths允许形状詞/形容詞/たいない直接接しかない偏宽", "含非六组「名词」", "concept缺example_pair"],
            "summary": [
                "补齐 execution.input_label 为「动词普通形或名词」，收紧无效的「形状词／イ形容词／たい・ない直接接しかない」（从 input_categories、sequences 与 paths 移除「形状詞」「形容詞」）",
                "按六组规范保留「动词／助动词」与「名词」2 条合法路径，无变形路径 steps 统一置 []",
                "为 grammar.restriction.shika_nai 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"input_label": "动词普通形或名词", "input_categories": ["動詞", "助動詞", "名詞", "代名詞"]},
            "rules": {
                "sequences": [{
                    "kind": "shika_nai",
                    "head": 1,
                    "tokens": [
                        {"equals": {"pos": ["助詞"], "sub": ["副助詞"], "base": ["しか"]}},
                        {"equals": {"pos": ["形容詞", "助動詞"], "base": ["ない", "無い"]}},
                    ],
                    "categories": ["動詞", "助動詞", "名詞", "代名詞"],
                    "forms": ["stem", "terminal", "attributive"],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "しかない（唯一选择）",
                "function_summary": "表示除前项以外别无他法或没有其他选择。",
                "connection": "动词普通形（连体形）或名词＋しかない。",
                "example_pairs": [
                    {"ja": "自分でやってみるしかない。", "zh": "只能自己试着做做看了。"},
                    {"ja": "今はこれしかない。", "zh": "现在只有这个了。"},
                ],
            },
            "expected_score": 96,
        },
        "adverb_suru": {
            "score": 81, "grade": "B", "category": "adverb",
            "issues": ["paths含非六组「可活用副词」", "input_label含「サ变可能词干」偏简", "concept缺example_pair"],
            "summary": [
                "将 execution.input_label 规范为「情态副词词干」",
                "按六组规范拆分为「ナ形容词」「副词」两条路径，去除「可活用副词」「サ变可能」黑话，无变形路径 steps 置 []",
                "为 grammar.adverb.suru 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"input_label": "情态副词词干"},
            "paths": [
                {"id": "suru_na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem"], "capabilities": 2, "exact_category": True},
                {"id": "suru", "group": "副词", "label": "词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 2, "exact_category": True},
            ],
            "exp": {
                "title": "副词＋する（动词化）",
                "function_summary": "部分情态副词或拟声拟态词与「する」结合，构成表达状态或动作的动词性谓语。",
                "connection": "具备相应接续资格的副词词干＋する。",
                "example_pairs": [
                    {"ja": "毛布がふわふわしている。", "zh": "毛毯软绵绵的。"},
                    {"ja": "原因がはっきりした。", "zh": "原因明确了。"},
                ],
            },
            "expected_score": 97,
        },
        "adverb_to": {
            "score": 81, "grade": "B", "category": "adverb",
            "issues": ["paths含非六组「可活用副词」", "input_label含片假名「トス」", "concept缺example_pair"],
            "summary": [
                "将 execution.input_label 规范为「状态副词或タリ活用词干」，去除片假名「トス」",
                "按六组规范拆分为「ナ形容词」「副词」两条路径，去除「可活用副词」「トス可能」黑话，无变形路径 steps 置 []",
                "为 grammar.adverb.to 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"input_label": "状态副词或タリ活用词干"},
            "paths": [
                {"id": "to_na", "group": "ナ形容词", "label": "タリ活用词干", "steps": [], "categories": ["形状詞"], "forms": ["stem"], "capabilities": 8, "exact_category": True},
                {"id": "to", "group": "副词", "label": "词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 8, "exact_category": True},
            ],
            "exp": {
                "title": "副词＋と（状态修饰）",
                "function_summary": "部分情态副词或タリ活用词干后接「と」，描写动作方式或呈现状态；后接「する」时构成状态谓语。",
                "connection": "状态副词词干或タリ活用词干＋と。",
                "example_pairs": [
                    {"ja": "自分の意見を堂々と述べた。", "zh": "大方坦率地阐述了自己的意见。"},
                    {"ja": "遠くの山がくっきりと見える。", "zh": "远处的山清晰可见。"},
                ],
            },
            "expected_score": 97,
        },
        "adverb_to_suru": {
            "score": 81, "grade": "B", "category": "adverb",
            "issues": ["paths含非六组「可活用副词」", "input_label偏简", "concept缺example_pair"],
            "summary": [
                "将 execution.input_label 规范为「副词状态修饰「と」」",
                "按六组规范拆分为「ナ形容词」「副词」两条路径（不重复写入连接器「と」），steps 置 []",
                "为 grammar.adverb.to_suru 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"input_label": "副词状态修饰「と」"},
            "paths": [
                {"id": "to_suru_na", "group": "ナ形容词", "label": "タリ活用词干", "steps": [], "categories": ["形状詞"], "forms": ["other"], "capabilities": 8, "connector": "adverb_to", "connector_paths": ["to_na"], "previous_operators": ["adverb_to"], "exact_category": True},
                {"id": "to_suru", "group": "副词", "label": "词干", "steps": [], "categories": ["副詞"], "forms": ["other"], "capabilities": 8, "connector": "adverb_to", "connector_paths": ["to"], "previous_operators": ["adverb_to"], "exact_category": True},
            ],
            "exp": {
                "title": "副词＋とする（状态述语化）",
                "function_summary": "由「副词＋と」连接「する」构成动词性谓语，常以「〜とした」修饰名词，描写事物的状态或性质。",
                "connection": "状态副词词干或タリ活用词干＋と＋する。",
                "example_pairs": [
                    {"ja": "堂々とした態度で話す。", "zh": "以从容大方的态度讲话。"},
                    {"ja": "窓からの眺めが広々としている。", "zh": "从窗外望去的视野十分开阔。"},
                ],
            },
            "expected_score": 97,
        },
        "insertion": {
            "score": 82, "grade": "B", "category": "insertion",
            "issues": ["16条路径label/steps全一模一样无位置区分", "paths含非六组「名词」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「插入成分」、input_label 概括为「已成立的活用链」",
                "按六组规范合并动词与助动词并清洗为 13 条路径，按 4 类允许语法位置标明 label（「て形补助间」「谓语末尾」「词干后」「连用形焦点」），steps 置 []",
                "为 grammar.morphology.insertion 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "插入成分", "input_label": "已成立的活用链"},
            "paths": [
                {"id": "te_support_verb", "group": "动词／助动词", "label": "て形补助间", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["te"], "exact_category": True, "evidence": ["insertion_position:te_support"], "previous_operators": ["te_connection"]},
                {"id": "te_support_tai_nai", "group": "动词／助动词", "label": "て形补助间（たい／ない）", "steps": [], "categories": ["形容詞"], "forms": ["te"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "evidence": ["insertion_position:te_support"], "previous_operators": ["te_connection"]},
                {"id": "predicate_suffix_verb", "group": "动词／助动词", "label": "谓语末尾", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "evidence": ["insertion_position:predicate_suffix"]},
                {"id": "predicate_suffix_tai_nai", "group": "动词／助动词", "label": "谓语末尾（たい／ない）", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "evidence": ["insertion_position:predicate_suffix"]},
                {"id": "continuative_focus_verb", "group": "动词／助动词", "label": "连用形焦点", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exact_category": True, "evidence": ["insertion_position:continuative_focus"]},
                {"id": "continuative_focus_tai_nai", "group": "动词／助动词", "label": "连用形焦点（たい／ない）", "steps": [], "categories": ["形容詞"], "forms": ["continuative"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "evidence": ["insertion_position:continuative_focus"]},
                {"id": "te_support_adjective", "group": "イ形容词", "label": "て形补助间", "steps": [], "categories": ["形容詞"], "forms": ["te"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "evidence": ["insertion_position:te_support"], "previous_operators": ["te_connection"]},
                {"id": "predicate_suffix_adjective", "group": "イ形容词", "label": "谓语末尾", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "evidence": ["insertion_position:predicate_suffix"]},
                {"id": "continuative_focus_adjective", "group": "イ形容词", "label": "连用形焦点", "steps": [], "categories": ["形容詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "evidence": ["insertion_position:continuative_focus"]},
                {"id": "te_support_na", "group": "ナ形容词", "label": "て形补助间", "steps": [], "categories": ["形状詞"], "forms": ["te"], "exact_category": True, "evidence": ["insertion_position:te_support"], "previous_operators": ["te_connection"]},
                {"id": "predicate_suffix_na", "group": "ナ形容词", "label": "谓语末尾", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "exact_category": True, "evidence": ["insertion_position:predicate_suffix"]},
                {"id": "nominal_suffix_na", "group": "ナ形容词", "label": "词干后", "steps": [], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True, "evidence": ["insertion_position:nominal_suffix"]},
                {"id": "te_support_noun", "group": "名词", "label": "て形补助间", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["te"], "exact_category": True, "evidence": ["insertion_position:te_support"], "previous_operators": ["te_connection"]},
                {"id": "nominal_suffix_noun", "group": "名词", "label": "词干后", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True, "evidence": ["insertion_position:nominal_suffix"]},
                {"id": "te_support_classical", "group": "文言用言", "label": "て形补助间", "steps": [], "categories": ["文語用言"], "forms": ["te"], "exact_category": True, "evidence": ["insertion_position:te_support"], "previous_operators": ["te_connection"]},
                {"id": "predicate_suffix_classical", "group": "文言用言", "label": "谓语末尾", "steps": [], "categories": ["文語用言"], "forms": ["terminal", "attributive"], "exact_category": True, "evidence": ["insertion_position:predicate_suffix"]},
            ],
            "exp": {
                "title": "插入成分（提示／限定助词）",
                "function_summary": "在保持谓语活用链原有语法关系的前提下，在接缝位置插入系助词或副助词（如「は」「も」「だけ」），表达对比、追加、强调或限定。",
                "connection": "仅允许插入于て形补助间、谓语末尾、体言词干后与连用形焦点四处语法位置。",
                "example_pairs": [
                    {"ja": "そんなことを言ってはいけない。", "zh": "不能说那样的话。"},
                    {"ja": "名前だけは覚えている。", "zh": "至少名字还记得。"},
                ],
            },
            "expected_score": 97,
        },
    }


def validate_after_items(queue):
    """对生成的 50 条 after 快照执行《活用规则编写统一规范》静态合规校验。"""
    errors = []
    for item in queue:
        kid = item["id"]
        after = item["after"]
        op = after["operator"]

        if list(op.keys()) != ["definition", "execution", "connection_type", "connection_rule"]:
            errors.append(f"{kid}: operator 顶层键序错误: {list(op.keys())}")

        defn = op["definition"]
        expected_def_keys = [k for k in DEF_ORDER if k in defn] + [k for k in defn if k not in DEF_ORDER]
        if list(defn.keys()) != expected_def_keys:
            errors.append(f"{kid}: definition 键序不规范: {list(defn.keys())}")

        exe = op["execution"]
        expected_exe_keys = [k for k in EXE_ORDER if k in exe] + [k for k in exe if k not in EXE_ORDER]
        if list(exe.keys()) != expected_exe_keys:
            errors.append(f"{kid}: execution 键序不规范: {list(exe.keys())}")

        if not after.get("deprecated"):
            rg = exe.get("rule_group", "")
            if rg in BANNED_RULE_GROUPS:
                errors.append(f"{kid}: rule_group 使用禁用词 {rg!r}")

            il = exe.get("input_label", "")
            if not il or len(il) > 14:
                errors.append(f"{kid}: input_label 长度违规 ({len(il)}字): {il!r}")
            for jp in BANNED_JP_KANJI:
                if jp in il:
                    errors.append(f"{kid}: input_label 含日文汉字/术语 {jp!r}: {il!r}")

            exp = after["explanation"]
            summary_txt = exp.get("function_summary", "")
            if not summary_txt or not exp.get("connection") or len(exp.get("example_pairs", [])) < 2:
                errors.append(f"{kid}: explanation 摘要、接续说明或双语例句不足")
            for filler in ("自身按", "整体按", "按下一段", "按上一段", "按五段", "按イ形容词", "按ナ形容词", "按下二段", "按ラ变", "按ナ变", "按四段", "按特殊型", "按ク活用", "按形容动词", "受前项音便", "读作浊音", "后续可继续否定", "接续相同", "相同接续"):
                if filler in summary_txt:
                    errors.append(f"{kid}: function_summary 含空洞套话或禁用表述 {filler!r}")

        pb = after.get("paths")
        if pb is not None:
            is_te = (
                kid in ("te_connection", "de_form", "copula_de")
                or kid.startswith("te_")
                or kid.startswith("contracted_te_")
            )
            conn_id = defn.get("connector")
            last_rank = -1
            path_cats = set()
            for p in pb.get("paths", []):
                if "internal" in p and type(p["internal"]) is not bool:
                    errors.append(f"{kid}/{p['id']}: internal 字段必须为布尔值")
                if kid in ("negative", "negative_ba", "negative_tewa", "negative_to") or kid.startswith("necessity_negative_"):
                    if "助動詞-ナイ" in p.get("ctypes", []):
                        errors.append(f"{kid}/{p['id']}: 否定链路径禁止接收 助動詞-ナイ")
                if kid == "politeness_desu" and "動詞" in p.get("categories", []):
                    errors.append(f"{kid}/{p['id']}: politeness_desu 禁止直连 動詞")
                if kid in ("enumerative", "tari_dekiru", "tari_suru") and ("助動詞-マス" in p.get("ctypes", []) or "でし" in p.get("label", "")):
                    errors.append(f"{kid}/{p['id']}: たり 类禁止包含 ます 或 でし")
                if kid in ("tewa_condition", "prohibition_tewa_condition_dame", "prohibition_tewa_condition_ikeru", "prohibition_tewa_condition_naru") and "助動詞-マス" in p.get("ctypes", []):
                    errors.append(f"{kid}/{p['id']}: ては 类禁止包含 ます")
                if kid == "shika_nai" and "形容詞" in p.get("categories", []):
                    errors.append(f"{kid}/{p['id']}: shika_nai 禁止直连 形容詞")
                lbl = p.get("label", "")
                if any(bad in lbl for bad in ("口语否定", "分词容错", "分词恢复", "句中显式判断", "（兼容）", "连用兼容", "切分兼容", "词干还原", "语境判断", "判断过去")):
                    errors.append(f"{kid}/{p['id']}: label 含内部/生硬用语 {lbl!r}")
                if p.get("group") == "动词／助动词" and lbl == "动词连用形":
                    errors.append(f"{kid}/{p['id']}: 「动词／助动词」组下未分段不应重复词性写「动词连用形」")
                if conn_id == "nominal_change_ni" and "＋に" in lbl:
                    errors.append(f"{kid}/{p['id']}: label 重复连接器「に」: {lbl!r}")
                if conn_id in ("adverb_to", "volitional_to_connection") and "＋と" in lbl:
                    errors.append(f"{kid}/{p['id']}: label 重复连接器「と」: {lbl!r}")
                g = p.get("group")
                if g not in GROUP_RANK:
                    errors.append(f"{kid}/{p['id']}: 非法 group={g!r}")
                else:
                    r = GROUP_RANK[g]
                    if r < last_rank:
                        errors.append(f"{kid}/{p['id']}: group={g!r} 未按六组固定顺序排列")
                    last_rank = r
                if not p.get("exact_category"):
                    errors.append(f"{kid}/{p['id']}: 缺少 exact_category: true")
                steps = p.get("steps")
                if not isinstance(steps, list) or any(not isinstance(s, str) or not s for s in steps):
                    errors.append(f"{kid}/{p['id']}: steps 必须为非空字符串数组或 []")
                if is_te and p.get("branch") not in ("て", "で"):
                    errors.append(f"{kid}/{p['id']}: て形类路径缺少合法 branch")
                if not is_te and "branch" in p:
                    br = p.get("branch")
                    if not isinstance(br, str) or not br.strip():
                        errors.append(f"{kid}/{p['id']}: branch 必须为非空字符串")
                path_cats.update(p.get("categories", []))

            if not is_te:
                has_branch = [bool(p.get("branch")) for p in pb.get("paths", [])]
                if any(has_branch) and not all(has_branch):
                    errors.append(f"{kid}: 同一规则下若启用 branch，所有路径均须声明 branch")

            if pb.get("source") == "classical" and after.get("rules", {}).get("classical_aux"):
                caux = after["rules"]["classical_aux"][0]
                expected_inputs = {
                    (cat, tuple(cond["forms"]), tuple(cond.get("ctype", [])), tuple(cond.get("exclude_ctype", [])))
                    for cond in caux["inputs"]
                    for cat in cond["categories"]
                }
                actual_inputs = {
                    (cat, tuple(p["forms"]), tuple(p.get("ctypes", [])), tuple(p.get("exclude_ctypes", [])))
                    for p in pb.get("paths", [])
                    for cat in p.get("categories", [])
                }
                if actual_inputs != expected_inputs:
                    errors.append(f"{kid}: paths 与 classical_aux.inputs 不一致")

            if exe.get("input_category_mode") != "any":
                missing_cats = path_cats - set(exe.get("input_categories", []))
                if missing_cats:
                    errors.append(f"{kid}: execution.input_categories 缺失路径词类 {sorted(missing_cats)}")

    if errors:
        raise ValueError("规范校验失败:\n" + "\n".join(f"  - {e}" for e in errors))


def build_and_write_batch(batch_no: int, specs: dict, env, source_ops: set):
    """生成并校验单个批次审阅队列 JSON，同时保留该批次已有的审阅批注状态。"""
    out_path = BATCH_OUT_PATHS[batch_no]
    existing_decisions = {}
    if out_path.exists():
        try:
            old = load_json(out_path)
            for it in old.get("items", []):
                existing_decisions[it["id"]] = (it.get("status", "pending"), it.get("comment", ""), it.get("reviewed_at"))
        except Exception:
            pass

    missing = [k for k in specs if k not in source_ops]
    if missing:
        raise KeyError(f"第 {batch_no} 批包含源配置中不存在的算子: {missing}")

    queue = []
    for idx, (kind, spec) in enumerate(specs.items(), 1):
        fname, before = extract_before(kind, env)
        after = apply_standard_fixes(kind, before, spec)
        attach_after_path_examples(kind, after)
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

    validate_after_items(queue)

    payload = {
        "schema": "readux.morphology-review-queue.v1",
        "batch": batch_no,
        "total": len(queue),
        "items": queue,
    }
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"第 {batch_no} 批已生成并校验通过 {len(queue)} 条待审规则 -> {out_path} ({out_path.stat().st_size} bytes)")
    return [it["id"] for it in queue]


def main():
    parser = argparse.ArgumentParser(description="生成活用规则清洗审阅队列（分批/全量）")
    parser.add_argument("--batch", choices=["1", "2", "3", "4", "all"], default="all", help="指定生成批次（默认 all）")
    args = parser.parse_args()

    env = build_before_data()
    source_ops = set(env[0].keys())
    batch_builders = {
        1: build_specs,
        2: build_batch_02_specs,
        3: build_batch_03_specs,
        4: build_batch_04_specs,
    }

    if args.batch == "all":
        all_ids = []
        for bno, builder in batch_builders.items():
            all_ids.extend(build_and_write_batch(bno, builder(), env, source_ops))
        if len(all_ids) != len(set(all_ids)):
            dups = [k for k in set(all_ids) if all_ids.count(k) > 1]
            raise ValueError(f"跨批次存在重复算子: {dups}")
        uncovered = sorted(source_ops - set(all_ids))
        if uncovered:
            raise ValueError(f"全量覆盖缺失算子 ({len(uncovered)}): {uncovered}")
        print(f"全量校验通过：共 {len(all_ids)}/{len(source_ops)} 个算子，无遗漏无重复。")
    else:
        bno = int(args.batch)
        build_and_write_batch(bno, batch_builders[bno](), env, source_ops)


if __name__ == "__main__":
    main()
