"""将 configs/unidic-nlp/constructions/source/ 编译为正式双运行产物与清单，并执行文案规范校验。

用法：
  python -X utf8 scripts/build_construction_catalog.py          # 校验并生成 compiled/ 产物
  python -X utf8 scripts/build_construction_catalog.py --check  # 仅校验源目录与已生成产物是否同步
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
CONSTRUCTIONS_DIR = ROOT / "configs" / "unidic-nlp" / "constructions"
SOURCE_DIR = CONSTRUCTIONS_DIR / "source"
BUNDLES_DIR = SOURCE_DIR / "bundles"
COMPILED_DIR = CONSTRUCTIONS_DIR / "compiled"
LEXICONS_DIR = ROOT / "configs" / "unidic-nlp" / "lexicons"
LEXICONS_COMPILED_DIR = LEXICONS_DIR / "compiled"

REGISTRY_SCHEMA = "readux.construction-registry.v3"
RULES_SOURCE_SCHEMA = "readux.construction-rules-source.v2"
RELATION_RULES_SOURCE_SCHEMA = "readux.relation-rules-source.v1"
MORPHOLOGY_GROUP_RULES_SOURCE_SCHEMA = "readux.morphology-group-rules-source.v1"
ENTRIES_SOURCE_SCHEMA = "readux.construction-entries-source.v2"
ENTRY_BUNDLE_SCHEMA = "readux.entry-bundle.v1"
REGRESSION_SCHEMA = "readux.construction-regression.v1"

COMPILED_MATCHER_SCHEMA = "readux.construction-matcher.v3"
COMPILED_ENTRIES_SCHEMA = "readux.construction-entries.v3"
COMPILED_MANIFEST_SCHEMA = "readux.construction-manifest.v3"
COMPILED_LEXICON_SCHEMA = "readux.shared-lexicon.v1"

LEXICON_REF_RE = re.compile(r"@lexicon:([a-zA-Z0-9_]+)")

VALID_PASSES = {"pass1_local_core", "pass2_cross_bunsetsu", "pass3_correlative_frame"}
VALID_RULE_STATUSES = {"draft", "reviewed", "deprecated"}
VALID_ENTRY_STATUSES = {"draft", "reviewed"}
VALID_RELATION_TARGET_KINDS = {
    "case_relation",
    "modification",
    "coordination",
    "clause_link",
    "bunsetsu_dep",
}

# 面向用户文案的内部术语黑名单（阻断编译）
INTERNAL_TERM_RE = re.compile(
    r"(GiNZA|UniDic|\bUD\b|\bL[4789]\b|Pass\s*[123]|\bG[1-7]\b|\bR[12]\b|\bE1\b|"
    r"\bobj\b|\bobl\b|\bacl\b|\badvcl\b|\bfixed\b|\badvmod\b|\bNUM\b|"
    r"same_lemma|QuoteScope|DepClass|\bobserved\b|\bcandidate\b|"
    r"\bskeleton\b|\bantecedent\b|\bconsequent\b|"
    r"literal_split|fast_local|deep_reasoning|\boperator\b)",
    re.IGNORECASE,
)

# 英文括号注释，例如 (Skeleton) / (about_to)
ENGLISH_PAREN_RE = re.compile(r"[（(]\s*[A-Za-z][A-Za-z0-9_\- ]*\s*[）)]")

# 对话体 / 内部规范自白短语
FORBIDDEN_PHRASES = (
    "请点击",
    "点击查看",
    "本条不归入",
    "不归入本条",
    "不作固定构式",
    "否定算子",
    "从句论元",
    "充当论元",
    "真值条件",
    "内部扁平",
    "非递归",
    "机械从句",
    "高亮当前命中",
)

# 模板占位符提取
PLACEHOLDER_RE = re.compile(r"\{([a-zA-Z0-9_]+)\}")

# 日语假名检测（用于拦截 function_title 夹带括号日语重复形）
KANA_PAREN_RE = re.compile(r"[（(][^）)]*[\u3040-\u30ff〜][^）)]*[）)]")

RELATION_BOOL_PRIMITIVES = {
    "marker.is_empty",
    "marker.is_toiu_appositive",
    "arg.is_quantifier",
    "arg.is_predicate",
    "arg.is_inflectable_predicate",
    "arg.is_negative",
    "arg.is_manner_ni",
    "arg.is_adverbial_ni",
    "arg.has_following_aux",
    "arg.has_aux",
    "arg.has_final_particle",
    "pred.is_negative",
    "pred.is_past",
    "pred.is_predicate",
    "pred.is_nominal",
    "pred.is_absent",
    "pred.is_stative_shita_or_shite",
    "pred.has_wo_object",
    "in_quote_scope",
}
RELATION_CALL_PRIMITIVES = {
    "arg.l4_has_op",
    "arg.l4_has_insertion",
    "pred.l4_has_op",
    "stack.has_role",
    "marker.surface_ends_with",
    "arg.last_surface_ends_with",
    "clause.has_intervening_particle",
}
RELATION_LEXICON_SUFFIX_PRIMITIVES = {
    "arg.surface_ends_with",
    "arg.surface_contains",
    "arg.lemma_ends_with",
}
RELATION_BINARY_LHS = {
    "role",
    "marker.kind",
    "marker.surface",
    "stack.outer_role",
    "pred.lemma",
    "pred.surface",
    "pred.entity_prefix",
    "pred.l4_has_op",
    "dep_target.lemma",
    "arg.lemma",
    "arg.surface",
    "arg.surface_starts_with",
    "arg.pos",
    "arg.pos_sub1",
    "arg.pos_sub2",
    "arg.dep_label",
    "arg.entity_prefix",
    "arg.entity",
    "arg.head_cform_prefix",
    "arg.last_cform_prefix",
    "arg.last_pos",
    "arg.ends_content",
    "arg.has_aux_surface",
    "arg.has_punct",
    "next_bunsetsu.head_lemma",
    "next_bunsetsu.head_surface",
    "next_bunsetsu.surface",
}
BRANCH_VALID_IDENTIFIERS = {
    "antecedent_is_clause",
    "antecedent.is_clause",
    "antecedent_negative",
    "antecedent.is_negative",
    "antecedent_past",
    "antecedent.is_past",
    "antecedent_te_iru",
    "antecedent.is_te_iru",
    "antecedent_non_volitional",
    "antecedent.is_non_volitional",
    "antecedent_quoted",
    "antecedent.is_quoted",
    "antecedent_dict",
    "antecedent_past_or_nominal",
    "host_past",
    "host.is_past",
    "host_negative",
    "host.is_negative",
    "clause",
    "clause_negative",
    "clause_past",
    "clause_plain",
    "nominal",
    "nominal_no",
    "quoted_span",
    "sahen_nominal_no",
    "verb_continuative",
    "verb_dict",
    "verb_irrealis",
    "verb_negative",
    "verb_past",
    "verb_te",
    "verb_te_iru",
    "verb_volitional",
}
EXCLUSION_UNIT_NAMES = {
    "require_clause_initial",
    "require_non_clause_initial",
    "require_sentence_final",
    "require_non_sentence_final",
    "require_host_clause_negative",
    "require_host_clause_past",
    "exclude_preceded_by_case_ni",
    "exclude_skeleton_verb_with_obj",
    "exclude_followed_by_speech_verb",
    "exclude_followed_by_perception_verb",
    "exclude_if_followed_by_noun",
    "exclude_followed_by_case_wo_ga",
    "exclude_antecedent_volitional",
    "exclude_antecedent_adverb_to",
    "require_repeated_verb",
}
EXCLUSION_CSV_PREFIXES = (
    "exclude_preceded_by_surfaces:",
    "exclude_trailing_surfaces:",
    "exclude_followed_by_particle:",
    "exclude_antecedent_pos:",
    "exclude_antecedent_lemmas:",
)


def _tokenize_compiled_expr(raw: str) -> list[tuple[str, str]]:
    tokens: list[tuple[str, str]] = []
    i, n = 0, len(raw)
    while i < n:
        ch = raw[i]
        if ch.isspace():
            i += 1
            continue
        if ch in ("(", ")", "!", "&", "|"):
            tokens.append((ch, ch))
            i += 1
            continue
        start = i
        in_quote: str | None = None
        paren_depth = 0
        bracket_depth = 0
        while i < n:
            c = raw[i]
            if in_quote is not None:
                if c == in_quote:
                    in_quote = None
                i += 1
                continue
            if c in ("'", '"'):
                in_quote = c
                i += 1
            elif c == "[":
                bracket_depth += 1
                i += 1
            elif c == "]":
                if bracket_depth == 0:
                    raise ValueError(f"出现未匹配的 ']': {raw}")
                bracket_depth -= 1
                i += 1
            elif c == "(":
                paren_depth += 1
                i += 1
            elif c == ")":
                if paren_depth > 0:
                    paren_depth -= 1
                    i += 1
                else:
                    break
            elif c in ("&", "|", "!") and paren_depth == 0 and bracket_depth == 0:
                break
            else:
                i += 1
        if in_quote is not None or paren_depth != 0 or bracket_depth != 0:
            raise ValueError(f"引号或括号未闭合: {raw}")
        atom = raw[start:i].strip()
        if atom:
            tokens.append(("ATOM", atom))
    return tokens


def _unquote_literal(raw: str) -> str:
    s = raw.strip()
    if len(s) >= 2 and ((s[0] == "'" and s[-1] == "'") or (s[0] == '"' and s[-1] == '"')):
        val = s[1:-1]
    elif s:
        val = s
    else:
        raise ValueError(f"缺少字符串字面量: {raw}")
    return val


def _validate_list_literal(raw: str) -> None:
    s = raw.strip()
    if not (s.startswith("[") and s.endswith("]")):
        raise ValueError(f"期望方括号列表 [...]: {raw}")
    inner = s[1:-1].strip()
    if not inner:
        return
    in_quote: str | None = None
    cur: list[str] = []
    items: list[str] = []
    for ch in inner:
        if in_quote is not None:
            if ch == in_quote:
                in_quote = None
            else:
                cur.append(ch)
        elif ch in ("'", '"'):
            in_quote = ch
        elif ch == ",":
            t = "".join(cur).strip()
            if t:
                items.append(t)
            cur.clear()
        else:
            cur.append(ch)
    if in_quote is not None:
        raise ValueError(f"列表内引号未闭合: {raw}")
    t = "".join(cur).strip()
    if t:
        items.append(t)
    if not items:
        raise ValueError(f"列表项解析失败: {raw}")


def _validate_atom_expr(atom: str, mode: str, known_lexicon_names: set[str]) -> None:
    s = atom.strip()
    if s in ("", "default", "true"):
        return
    if mode == "branch":
        if s.startswith("form:"):
            if not s[5:].strip():
                raise ValueError("form: 缺少活用形键名")
            return
        if s.startswith("variant:"):
            if not s[8:].strip():
                raise ValueError("variant: 缺少变体 ID")
            return
        if s not in BRANCH_VALID_IDENTIFIERS:
            raise ValueError(f"未知分支条件标识: {s}")
        return
    if mode == "exclusion":
        if s in EXCLUSION_UNIT_NAMES:
            return
        for pref in EXCLUSION_CSV_PREFIXES:
            if s.startswith(pref):
                rest = [x.strip() for x in s[len(pref):].split(",") if x.strip()]
                if not rest:
                    raise ValueError(f"排除项参数列表不能为空: {s}")
                return
        raise ValueError(f"未知本地骨架排除规则: {s}")

    # mode == "relation"
    if s in RELATION_BOOL_PRIMITIVES:
        return
    for fn in RELATION_CALL_PRIMITIVES:
        if s.startswith(fn):
            rest = s[len(fn):].strip()
            if rest.startswith("(") and rest.endswith(")"):
                _unquote_literal(rest[1:-1])
                return
            if fn != "pred.l4_has_op":
                raise ValueError(f"原语调用语法错误: {s}")
    for pref in RELATION_LEXICON_SUFFIX_PRIMITIVES:
        if s.startswith(pref):
            rhs = s[len(pref):].strip()
            if not rhs.startswith("@lexicon:"):
                raise ValueError(f"{pref} 须接 @lexicon:<name>: {s}")
            lex = rhs[len("@lexicon:"):].strip()
            if lex not in known_lexicon_names:
                raise ValueError(f"引用了未定义词表 @lexicon:{lex}")
            return
    if "==" in s:
        lhs, rhs = s.split("==", 1)
        lhs, rhs = lhs.strip(), rhs.strip()
        if lhs == "stack.len":
            if not rhs.isdigit():
                raise ValueError(f"stack.len 须接整数: {rhs}")
            return
        if lhs not in RELATION_BINARY_LHS:
            raise ValueError(f"未知结构原语属性: {lhs}")
        _unquote_literal(rhs)
        return
    if " in " in s:
        lhs, rhs = s.split(" in ", 1)
        lhs, rhs = lhs.strip(), rhs.strip()
        if lhs not in RELATION_BINARY_LHS:
            raise ValueError(f"未知结构原语属性: {lhs}")
        if rhs.startswith("@lexicon:"):
            lex = rhs[len("@lexicon:"):].strip()
            if not lex or lex not in known_lexicon_names:
                raise ValueError(f"引用了未定义词表 @lexicon:{lex}")
        else:
            _validate_list_literal(rhs)
        return
    raise ValueError(f"未知或已废弃的规则条件表达式（须使用已注册正交原语）: {s}")


def validate_compiled_expr(
    raw: str,
    mode: str,
    known_lexicon_names: set[str],
    where: str,
    errors: list[str],
) -> None:
    trimmed = raw.strip()
    if not trimmed or trimmed == "default":
        return
    try:
        tokens = _tokenize_compiled_expr(trimmed)
        if not tokens:
            return
        pos = [0]

        def peek() -> tuple[str, str] | None:
            return tokens[pos[0]] if pos[0] < len(tokens) else None

        def nxt() -> tuple[str, str] | None:
            t = peek()
            if t is not None:
                pos[0] += 1
            return t

        def parse_or() -> None:
            parse_and()
            while peek() is not None and peek()[0] == "|":
                nxt()
                parse_and()

        def parse_and() -> None:
            parse_unary()
            while peek() is not None and peek()[0] == "&":
                nxt()
                parse_unary()

        def parse_unary() -> None:
            if peek() is not None and peek()[0] == "!":
                nxt()
                parse_unary()
                return
            parse_primary()

        def parse_primary() -> None:
            tok = nxt()
            if tok is None:
                raise ValueError(f"表达式意外结束: {trimmed}")
            if tok[0] == "(":
                parse_or()
                closing = nxt()
                if closing is None or closing[0] != ")":
                    raise ValueError(f"缺少右括号 ')': {trimmed}")
            elif tok[0] == "ATOM":
                _validate_atom_expr(tok[1], mode, known_lexicon_names)
            else:
                raise ValueError(f"表达式意外记号 {tok[1]}: {trimmed}")

        parse_or()
        if pos[0] != len(tokens):
            raise ValueError(f"表达式末尾存在未消费记号: {trimmed}")
    except ValueError as exc:
        errors.append(f"{where} 表达式校验失败：{exc}")


def unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"JSON 对象存在重复键：{key}")
        result[key] = value
    return result


def read_json(path: Path) -> dict:
    if not path.is_file():
        raise FileNotFoundError(f"缺少必要源文件：{path.relative_to(ROOT)}")
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_object)


def strip_placeholders(text: str) -> str:
    return PLACEHOLDER_RE.sub("", text)


def check_user_text_purity(text: str, where: str, errors: list[str], *, allow_placeholders: bool = False) -> None:
    if not isinstance(text, str):
        errors.append(f"{where} 应为字符串")
        return
    inspected = strip_placeholders(text) if allow_placeholders else text
    m = INTERNAL_TERM_RE.search(inspected)
    if m:
        errors.append(f"{where} 泄露内部术语「{m.group(0)}」：{text}")
    m2 = ENGLISH_PAREN_RE.search(inspected)
    if m2:
        errors.append(f"{where} 含有禁止的英文括号注释「{m2.group(0)}」：{text}")
    for phrase in FORBIDDEN_PHRASES:
        if phrase in inspected:
            errors.append(f"{where} 含有禁止的对话体或内部自白「{phrase}」：{text}")


def check_exclusion_valid(excl: str, allowed_exclusions: list[str]) -> bool:
    for spec in allowed_exclusions:
        if spec.endswith(":"):
            if excl.startswith(spec) and len(excl) > len(spec):
                return True
        elif excl == spec:
            return True
    return False


def declared_slots_for_rule(rule: dict) -> set[str]:
    m = rule["matcher"]
    kind = m["kind"]
    if kind == "local_skeleton":
        slots = {"skeleton"}
        for sk in m.get("skeleton", []):
            slots.add(sk["name"])
        if m.get("antecedent"):
            slots.add("antecedent")
        if m.get("consequent"):
            slots.add("consequent")
        return slots
    if kind == "collocation":
        return {"arg", "pred", "skeleton"}
    if kind == "correlative":
        return {"head", "mid", "tail", "skeleton"}
    return set()


def validate_entry(
    entry: dict,
    file_name: str,
    registers: set[str],
    all_entries: dict[str, dict],
    errors: list[str],
) -> str | None:
    eid = entry.get("id", "")
    if not eid:
        errors.append(f"{file_name} 存在空 entry.id")
        return None
    if eid in all_entries:
        errors.append(f"重复的 entry.id：{eid}")
        return None
    where = f"entry[{eid}]"
    canonical = entry.get("canonical_form", "")
    fn_title = entry.get("function_title", "")
    if not canonical:
        errors.append(f"{where}.canonical_form 不能为空")
    if not fn_title:
        errors.append(f"{where}.function_title 不能为空")
    check_user_text_purity(fn_title, f"{where}.function_title", errors)
    if KANA_PAREN_RE.search(fn_title):
        errors.append(f"{where}.function_title 禁止在括号中重复日语构式形：{fn_title}")
    core_ja = re.sub(r"[〜／（）()・\s]", "", canonical)
    if len(core_ja) >= 2 and core_ja in fn_title:
        errors.append(f"{where}.function_title 重复包含了 canonical_form 核心词面：{fn_title}")

    override = entry.get("category_label_override")
    if override is not None:
        check_user_text_purity(override, f"{where}.category_label_override", errors)

    reg = entry.get("register", "")
    if reg not in registers:
        errors.append(f"{where}.register 值无效：{reg}（允许：{sorted(registers)}）")

    if entry.get("review_status") not in VALID_ENTRY_STATUSES:
        errors.append(f"{where}.review_status 无效：{entry.get('review_status')}")

    comp = entry.get("composition_pattern", "")
    if "[" in comp or "]" in comp:
        errors.append(f"{where}.composition_pattern 禁止使用方括号 [...]：{comp}")
    if "+" in comp:
        errors.append(f"{where}.composition_pattern 应使用全角 ＋ 而非半角 +：{comp}")
    check_user_text_purity(comp, f"{where}.composition_pattern", errors, allow_placeholders=True)

    summary = entry.get("summary") or {}
    for skey in ("generic", "contextual_template"):
        stext = summary.get(skey, "")
        if not stext:
            errors.append(f"{where}.summary.{skey} 不能为空")
        for forbidden_ph in ("{variant_note}", "{tail_note}", "{semantic_branch_desc}"):
            if forbidden_ph in stext:
                errors.append(f"{where}.summary.{skey} 禁止残留 {forbidden_ph}")
        check_user_text_purity(
            stext,
            f"{where}.summary.{skey}",
            errors,
            allow_placeholders=(skey == "contextual_template"),
        )

    sense_ids: set[str] = set()
    for idx, sense in enumerate(entry.get("senses", [])):
        sid = sense.get("id", "")
        if not sid or sid in sense_ids:
            errors.append(f"{where}.senses[{idx}] id 缺失或重复：{sid}")
        sense_ids.add(sid)
        is_internal_split = sid == "literal_split"
        if not is_internal_split:
            check_user_text_purity(sense.get("title", ""), f"{where}.senses[{sid}].title", errors)
            check_user_text_purity(sense.get("generic", ""), f"{where}.senses[{sid}].generic", errors)
        ctpl = sense.get("contextual_template", "")
        for forbidden_ph in ("{variant_note}", "{tail_note}", "{semantic_branch_desc}"):
            if forbidden_ph in ctpl:
                errors.append(f"{where}.senses[{sid}].contextual_template 禁止残留 {forbidden_ph}")
        if not is_internal_split:
            check_user_text_purity(
                ctpl, f"{where}.senses[{sid}].contextual_template", errors, allow_placeholders=True
            )
        s_conn = sense.get("connection")
        if s_conn is not None:
            if not isinstance(s_conn, str) or not s_conn.strip():
                errors.append(f"{where}.senses[{sid}].connection 应为非空字符串")
            else:
                if "+" in s_conn:
                    errors.append(f"{where}.senses[{sid}].connection 应使用全角 ＋ 而非半角 +：{s_conn}")
                check_user_text_purity(s_conn, f"{where}.senses[{sid}].connection", errors)
        for ex_idx, ex in enumerate(sense.get("examples", [])):
            if not isinstance(ex, dict) or not ex.get("ja") or not ex.get("zh"):
                errors.append(f"{where}.senses[{sid}].examples[{ex_idx}] 缺少 ja 或 zh")
            else:
                check_user_text_purity(ex["zh"], f"{where}.senses[{sid}].examples[{ex_idx}].zh", errors)

    conn_ids: set[str] = set()
    for idx, conn in enumerate(entry.get("connections", [])):
        cid = conn.get("id", "")
        ctext = conn.get("text", "")
        if not cid or cid in conn_ids:
            errors.append(f"{where}.connections[{idx}] id 缺失或重复：{cid}")
        conn_ids.add(cid)
        if "+" in ctext:
            errors.append(f"{where}.connections[{cid}].text 应使用全角 ＋ 而非半角 +：{ctext}")
        if "condition" in conn or "when" in conn:
            errors.append(f"{where}.connections[{cid}] 不得包含机器判定条件字段")
        check_user_text_purity(ctext, f"{where}.connections[{cid}].text", errors)

    for idx, note in enumerate(entry.get("usage_notes", [])):
        check_user_text_purity(note, f"{where}.usage_notes[{idx}]", errors)
    for idx, note in enumerate(entry.get("contrast_notes", [])):
        check_user_text_purity(note, f"{where}.contrast_notes[{idx}]", errors)
    for idx, ex in enumerate(entry.get("examples", [])):
        if not ex.get("ja") or not ex.get("zh"):
            errors.append(f"{where}.examples[{idx}] 缺少 ja 或 zh")

    inflection_variant_ids: set[str] = set()
    for idx, iv in enumerate(entry.get("inflection_variants", [])):
        iv_id = iv.get("id", "")
        if not iv_id or iv_id in inflection_variant_ids:
            errors.append(f"{where}.inflection_variants[{idx}] id 缺失或重复：{iv_id}")
        inflection_variant_ids.add(iv_id)
        if iv.get("form_title"):
            check_user_text_purity(iv["form_title"], f"{where}.inflection_variants[{iv_id}].form_title", errors)
        if iv.get("syntax_role"):
            check_user_text_purity(iv["syntax_role"], f"{where}.inflection_variants[{iv_id}].syntax_role", errors)
        if iv.get("contextual_usage"):
            check_user_text_purity(iv["contextual_usage"], f"{where}.inflection_variants[{iv_id}].contextual_usage", errors)
        cid = iv.get("connection_id")
        if cid and cid not in conn_ids:
            errors.append(f"{where}.inflection_variants[{iv_id}].connection_id 引用不存在的接续分支：{cid}")

    all_entries[eid] = entry
    return eid


def validate_entry_placeholders(
    entry: dict,
    allowed_slots: set[str],
    context_label: str,
    errors: list[str],
) -> None:
    eid = entry["id"]
    templates = [
        ("composition_pattern", entry.get("composition_pattern", "")),
        ("summary.contextual_template", (entry.get("summary") or {}).get("contextual_template", "")),
    ]
    for s in entry.get("senses", []):
        templates.append((f"senses[{s['id']}].contextual_template", s.get("contextual_template", "")))
    for field_name, tpl in templates:
        for ph in PLACEHOLDER_RE.findall(tpl):
            if ph not in allowed_slots:
                errors.append(
                    f"{context_label} -> entry[{eid}].{field_name} 使用了未声明的占位符 {{{ph}}}（允许：{sorted(allowed_slots)}）"
                )


def compile_shared_lexicon(errors: list[str]) -> tuple[dict, set[str]]:
    ortho_path = LEXICONS_DIR / "orthography_groups.json"
    sem_path = LEXICONS_DIR / "semantic_sets.json"
    shields_path = LEXICONS_DIR / "morpheme_shields.json"
    structural_path = LEXICONS_DIR / "structural_lists.json"

    ortho_doc = read_json(ortho_path)
    sem_doc = read_json(sem_path)
    shields_doc = read_json(shields_path)
    structural_doc = read_json(structural_path) if structural_path.is_file() else {}

    ortho_groups: dict[str, list[str]] = ortho_doc.get("groups", {})
    sem_sets: dict[str, list[str]] = sem_doc.get("sets", {})
    shield_rules: list[dict] = shields_doc.get("rules", [])
    structural_lists: dict[str, list[str]] = structural_doc.get("lists", {})
    l7_ortho_keys = ortho_doc.get("l7_groups", [])
    l7_sem_keys = sem_doc.get("l7_sets", [])

    for k in l7_ortho_keys:
        if k not in ortho_groups:
            errors.append(f"orthography_groups.json: l7_groups 引用了未定义的组 {k}")
    for k in l7_sem_keys:
        if k not in sem_sets:
            errors.append(f"semantic_sets.json: l7_sets 引用了未定义的集合 {k}")

    seen_shield_ids: set[str] = set()
    for srule in shield_rules:
        sid = srule.get("id", "")
        if not sid or sid in seen_shield_ids:
            errors.append(f"morpheme_shields.json 存在空或重复规则 id：{sid}")
            continue
        seen_shield_ids.add(sid)
        for pat in srule.get("pattern", []):
            ref_o = pat.get("surface_in_orthography")
            if ref_o and ref_o not in ortho_groups:
                errors.append(f"morpheme_shields.json[{sid}] 引用了未定义的正字法组：{ref_o}")
            ref_no = pat.get("lemma_not_in_orthography")
            if ref_no and ref_no not in ortho_groups:
                errors.append(f"morpheme_shields.json[{sid}] 引用了未定义的正字法排除组：{ref_no}")
            ref_s = pat.get("surface_in_semantic")
            if ref_s and ref_s not in sem_sets:
                errors.append(f"morpheme_shields.json[{sid}] 引用了未定义的语义集：{ref_s}")

    l7_bytes = json.dumps(
        {
            "orthography": {k: ortho_groups.get(k, []) for k in sorted(l7_ortho_keys)},
            "semantic": {k: sem_sets.get(k, []) for k in sorted(l7_sem_keys)},
            "morpheme_shields": shield_rules,
            "structural_lists": structural_lists,
        },
        ensure_ascii=False,
        separators=(",", ":"),
        sort_keys=True,
    ).encode("utf-8")
    l9_bytes = json.dumps(
        {
            "orthography": ortho_groups,
            "semantic": sem_sets,
        },
        ensure_ascii=False,
        separators=(",", ":"),
        sort_keys=True,
    ).encode("utf-8")

    l7_digest = hashlib.sha256(l7_bytes).hexdigest()[:16]
    l9_digest = hashlib.sha256(l9_bytes).hexdigest()[:16]

    compiled = {
        "schema": COMPILED_LEXICON_SCHEMA,
        "l7_lexicon_digest": l7_digest,
        "l9_lexicon_digest": l9_digest,
        "orthography_groups": ortho_groups,
        "semantic_sets": sem_sets,
        "morpheme_shields": shield_rules,
        "structural_lists": structural_lists,
    }
    all_names = set(ortho_groups.keys()) | set(sem_sets.keys())
    return compiled, all_names


def compile_catalog(bump_epoch: bool = False) -> tuple[dict, dict, dict, dict, list[str]]:
    errors: list[str] = []
    compiled_lexicon, known_lexicon_names = compile_shared_lexicon(errors)

    # 1. 加载单一词表 schema_registry.json
    registry = read_json(SOURCE_DIR / "schema_registry.json")
    if registry.get("schema") != REGISTRY_SCHEMA:
        errors.append(f"schema_registry.json 的 schema 应为 {REGISTRY_SCHEMA}")

    categories: dict[str, dict] = registry.get("categories", {})
    relation_categories: dict[str, dict] = registry.get("relation_categories", {})
    morphology_group_categories: dict[str, dict] = registry.get("morphology_group_categories", {})
    short_labels: dict[str, list[str]] = registry.get("short_labels", {})
    case_subtypes: dict[str, str] = registry.get("case_subtypes", {})
    particle_layer_roles: dict[str, str] = registry.get("particle_layer_roles", {})
    morphology_group_kinds: dict[str, str] = registry.get("morphology_group_kinds", {})
    construction_pos_types: dict[str, str] = registry.get("construction_pos_types", {})
    inflection_form_keys: dict[str, str] = registry.get("inflection_form_keys", {})
    registers: set[str] = set(registry.get("registers", []))
    variant_labels: dict[str, str] = registry.get("variant_labels", {})
    clause_relation_kinds: dict[str, str] = registry.get("clause_relation_kinds", {})
    dep_classes: set[str] = set(registry.get("dep_classes", []))
    antecedent_kinds: set[str] = set(registry.get("antecedent_kinds", []))
    consequent_kinds: set[str] = set(registry.get("consequent_kinds", [])) | antecedent_kinds
    allowed_exclusions: list[str] = list(registry.get("exclusions", []))
    reusable_slots: dict[str, dict] = registry.get("reusable_slots", {})

    all_valid_short_labels: set[str] = set()
    for bucket, labels in short_labels.items():
        for lbl in labels:
            check_user_text_purity(lbl, f"schema_registry.short_labels.{bucket}", errors)
            all_valid_short_labels.add(lbl)

    for cat_map_name, cat_map in (
        ("categories", categories),
        ("relation_categories", relation_categories),
        ("morphology_group_categories", morphology_group_categories),
    ):
        for cat_key, meta in cat_map.items():
            check_user_text_purity(
                meta.get("user_label", ""), f"schema_registry.{cat_map_name}.{cat_key}.user_label", errors
            )

    for vid, vlabel in variant_labels.items():
        check_user_text_purity(vlabel, f"schema_registry.variant_labels.{vid}", errors)
        if KANA_PAREN_RE.search(vlabel):
            errors.append(f"schema_registry.variant_labels.{vid} 禁止括号拼接日语形：{vlabel}")
    for crk, cr_label in clause_relation_kinds.items():
        check_user_text_purity(cr_label, f"schema_registry.clause_relation_kinds.{crk}", errors)
    for k, lbl in case_subtypes.items():
        check_user_text_purity(lbl, f"schema_registry.case_subtypes.{k}", errors)
    for k, lbl in particle_layer_roles.items():
        check_user_text_purity(lbl, f"schema_registry.particle_layer_roles.{k}", errors)
    for k, lbl in morphology_group_kinds.items():
        check_user_text_purity(lbl, f"schema_registry.morphology_group_kinds.{k}", errors)
    for k, lbl in construction_pos_types.items():
        check_user_text_purity(lbl, f"schema_registry.construction_pos_types.{k}", errors)
    for k, lbl in inflection_form_keys.items():
        check_user_text_purity(lbl, f"schema_registry.inflection_form_keys.{k}", errors)

    # 2. 按 schema_registry 加载 G1-G7 entries 与 rules
    def validate_entry_inflection_keys(entry: dict) -> None:
        eid = entry["id"]
        for iv in entry.get("inflection_variants", []):
            iv_id = iv.get("id", "")
            if iv_id and iv_id not in inflection_form_keys:
                errors.append(f"entry[{eid}].inflection_variants[{iv_id}] 未登记在 schema_registry.inflection_form_keys")

    def validate_rule_inflection(inf: dict | None, where: str, slot_names: set[str] | None) -> None:
        if inf is None:
            return
        pos = inf.get("pos", "")
        if pos not in construction_pos_types:
            errors.append(f"{where}.inflection.pos 无效：{pos}")
        anchor_slot = inf.get("anchor_slot")
        if anchor_slot and slot_names is not None and anchor_slot not in slot_names:
            errors.append(f"{where}.inflection.anchor_slot 指向无效槽位：{anchor_slot}")
        if inf.get("base_form"):
            check_user_text_purity(inf["base_form"], f"{where}.inflection.base_form", errors)
        for fk in inf.get("accept_forms", []):
            if fk not in inflection_form_keys:
                errors.append(f"{where}.inflection.accept_forms 包含未登记形式：{fk}")

    all_entries: dict[str, dict] = {}
    entries_by_category: dict[str, int] = {}
    all_rules: list[dict] = []
    rule_ids: set[str] = set()
    rules_by_category: dict[str, int] = {}
    rules_by_pass: dict[str, int] = {}

    for cat_key, meta in categories.items():
        stem = meta["file_stem"]
        entry_file = SOURCE_DIR / "entries" / f"{stem}.json"
        rule_file = SOURCE_DIR / "rules" / f"{stem}.json"

        ed = read_json(entry_file)
        if ed.get("schema") != ENTRIES_SOURCE_SCHEMA:
            errors.append(f"{entry_file.name} 的 schema 应为 {ENTRIES_SOURCE_SCHEMA}")
        if ed.get("category") != cat_key:
            errors.append(f"{entry_file.name} 的 category ({ed.get('category')}) 与注册项 {cat_key} 不符")

        entries_by_category[cat_key] = 0
        for entry in ed.get("entries", []):
            if validate_entry(entry, entry_file.name, registers, all_entries, errors):
                entries_by_category[cat_key] += 1
                validate_entry_inflection_keys(entry)

        rd = read_json(rule_file)
        if rd.get("schema") != RULES_SOURCE_SCHEMA:
            errors.append(f"{rule_file.name} 的 schema 应为 {RULES_SOURCE_SCHEMA}")
        if rd.get("category") != cat_key:
            errors.append(f"{rule_file.name} 的 category ({rd.get('category')}) 与注册项 {cat_key} 不符")

        rules_by_category[cat_key] = 0
        for rule in rd.get("rules", []):
            rid = rule.get("id", "")
            if not rid:
                errors.append(f"{rule_file.name} 存在空 rule.id")
                continue
            if rid in rule_ids:
                errors.append(f"重复的 rule.id：{rid}")
                continue
            rule_ids.add(rid)
            all_rules.append({"category": cat_key, **rule})
            rules_by_category[cat_key] += 1
            p = rule.get("pass", "")
            rules_by_pass[p] = rules_by_pass.get(p, 0) + 1

    # 3. 加载子域 B（R1/R2）关系规则与词条
    all_relation_rules: list[dict] = []
    relation_rule_ids: set[str] = set()
    for cat_key, meta in relation_categories.items():
        stem = meta["file_stem"]
        entry_file = SOURCE_DIR / "entries" / f"{stem}.json"
        rule_file = SOURCE_DIR / "rules" / f"{stem}.json"

        ed = read_json(entry_file)
        if ed.get("schema") != ENTRIES_SOURCE_SCHEMA:
            errors.append(f"{entry_file.name} 的 schema 应为 {ENTRIES_SOURCE_SCHEMA}")
        if ed.get("category") != cat_key:
            errors.append(f"{entry_file.name} 的 category ({ed.get('category')}) 与注册项 {cat_key} 不符")

        entries_by_category[cat_key] = 0
        for entry in ed.get("entries", []):
            eid = validate_entry(entry, entry_file.name, registers, all_entries, errors)
            if eid:
                entries_by_category[cat_key] += 1
                validate_entry_placeholders(
                    entry,
                    {"source", "marker", "target", "stack"},
                    f"relation_entry[{cat_key}]",
                    errors,
                )

        rd = read_json(rule_file)
        if rd.get("schema") != RELATION_RULES_SOURCE_SCHEMA:
            errors.append(f"{rule_file.name} 的 schema 应为 {RELATION_RULES_SOURCE_SCHEMA}")
        if rd.get("category") != cat_key:
            errors.append(f"{rule_file.name} 的 category ({rd.get('category')}) 与注册项 {cat_key} 不符")

        for rule in rd.get("rules", []):
            rid = rule.get("id", "")
            if not rid or rid in relation_rule_ids:
                errors.append(f"{rule_file.name} 存在空或重复的 relation rule.id：{rid}")
                continue
            relation_rule_ids.add(rid)
            all_relation_rules.append({"category": cat_key, **rule})

    # 3.5 加载可选的单条目自治包（bundles/*.json，JSON 格式，与旧目录互斥去重）
    rubrics_path = SOURCE_DIR / "rubrics.json"
    rubrics_entries = (
        read_json(rubrics_path).get("entries", {}) if rubrics_path.is_file() else {}
    )
    bundle_disambiguation_overrides: dict[str, dict] = {}
    if BUNDLES_DIR.is_dir():
        for bundle_path in sorted(BUNDLES_DIR.glob("*.json")):
            bd = read_json(bundle_path)
            if bd.get("schema") != ENTRY_BUNDLE_SCHEMA:
                errors.append(f"{bundle_path.name} 的 schema 应为 {ENTRY_BUNDLE_SCHEMA}")
                continue
            cat_key = bd.get("category", "")
            if cat_key not in relation_categories:
                errors.append(f"{bundle_path.name} 的 category ({cat_key}) 未在 relation_categories 注册")
                continue
            entry = bd.get("entry")
            rule = bd.get("rule")
            if not isinstance(entry, dict) or not isinstance(rule, dict):
                errors.append(f"{bundle_path.name} 必须包含 entry 与 rule 对象")
                continue
            eid = validate_entry(entry, bundle_path.name, registers, all_entries, errors)
            if eid:
                entries_by_category[cat_key] = entries_by_category.get(cat_key, 0) + 1
                validate_entry_placeholders(
                    entry,
                    {"source", "marker", "target", "stack"},
                    f"bundle_entry[{bundle_path.name}]",
                    errors,
                )
            rid = rule.get("id", "")
            if not rid or rid in relation_rule_ids:
                errors.append(f"{bundle_path.name} 存在空或重复的 relation rule.id：{rid}")
            else:
                relation_rule_ids.add(rid)
                all_relation_rules.append({"category": cat_key, **rule})
            if isinstance(bd.get("disambiguation"), dict) and eid:
                bundle_disambiguation_overrides[eid] = bd["disambiguation"]
            if "rubric" in bd and bd["rubric"] is not None:
                rb = bd["rubric"]
                if not isinstance(rb, dict) or not isinstance(rb.get("prompt"), str):
                    errors.append(f"{bundle_path.name} 的 rubric 必须为包含字符串 prompt 的对象")
                elif "version" in rb and not isinstance(rb["version"], int):
                    errors.append(f"{bundle_path.name} 的 rubric.version 必须为整数")
                elif eid and eid in rubrics_entries:
                    errors.append(f"Entry Bundle {eid} 与 rubrics.json 重复声明 rubric")

    # 4. 加载子域 C（E1）连续活用规则与词条
    all_morphology_group_rules: list[dict] = []
    morph_rule_ids: set[str] = set()
    for cat_key, meta in morphology_group_categories.items():
        stem = meta["file_stem"]
        entry_file = SOURCE_DIR / "entries" / f"{stem}.json"
        rule_file = SOURCE_DIR / "rules" / f"{stem}.json"

        ed = read_json(entry_file)
        if ed.get("schema") != ENTRIES_SOURCE_SCHEMA:
            errors.append(f"{entry_file.name} 的 schema 应为 {ENTRIES_SOURCE_SCHEMA}")
        if ed.get("category") != cat_key:
            errors.append(f"{entry_file.name} 的 category ({ed.get('category')}) 与注册项 {cat_key} 不符")

        entries_by_category[cat_key] = 0
        for entry in ed.get("entries", []):
            eid = validate_entry(entry, entry_file.name, registers, all_entries, errors)
            if eid:
                entries_by_category[cat_key] += 1
                validate_entry_inflection_keys(entry)
                validate_entry_placeholders(
                    entry,
                    {"stem", "group"},
                    f"morphology_group_entry[{cat_key}]",
                    errors,
                )

        rd = read_json(rule_file)
        if rd.get("schema") != MORPHOLOGY_GROUP_RULES_SOURCE_SCHEMA:
            errors.append(f"{rule_file.name} 的 schema 应为 {MORPHOLOGY_GROUP_RULES_SOURCE_SCHEMA}")
        if rd.get("category") != cat_key:
            errors.append(f"{rule_file.name} 的 category ({rd.get('category')}) 与注册项 {cat_key} 不符")

        for rule in rd.get("rules", []):
            rid = rule.get("id", "")
            if not rid or rid in morph_rule_ids:
                errors.append(f"{rule_file.name} 存在空或重复的 morphology_group rule.id：{rid}")
                continue
            morph_rule_ids.add(rid)
            all_morphology_group_rules.append({"category": cat_key, **rule})

    # 5. 二阶段跨规则与跨词条引用完整性校验（G1-G7）
    for rule in all_rules:
        rid = rule["id"]
        where = f"rule[{rid}]"
        eid = rule.get("entry_id", "")
        if eid not in all_entries:
            errors.append(f"{where}.entry_id 引用不存在：{eid}")
            continue
        entry = all_entries[eid]

        if rule.get("pass") not in VALID_PASSES:
            errors.append(f"{where}.pass 无效：{rule.get('pass')}")
        if rule.get("status") not in VALID_RULE_STATUSES:
            errors.append(f"{where}.status 无效：{rule.get('status')}")

        matcher = rule.get("matcher") or {}
        kind = matcher.get("kind")
        refined_role = matcher.get("refined_role")
        if refined_role is not None:
            check_user_text_purity(refined_role, f"{where}.matcher.refined_role", errors)
            if KANA_PAREN_RE.search(refined_role):
                errors.append(f"{where}.matcher.refined_role 禁止括号拼接日语形：{refined_role}")

        cr_kind = matcher.get("clause_relation_kind")
        if cr_kind is not None and cr_kind not in clause_relation_kinds:
            errors.append(f"{where}.matcher.clause_relation_kind 无效：{cr_kind}")

        if kind == "local_skeleton":
            anchors = matcher.get("anchors") or {}
            anchor_count = (
                len(anchors.get("fixed_surfaces", []))
                + len(anchors.get("lemmas", []))
                + len(anchors.get("surfaces", []))
                + len(anchors.get("l4_operators", []))
            )
            if anchor_count == 0:
                errors.append(f"{where}.matcher.anchors 必须至少声明一个编译期锚点")

            raw_skeleton = matcher.get("skeleton", [])
            expanded_skeleton = []
            for raw_slot in raw_skeleton:
                if "$ref" in raw_slot:
                    ref_name = raw_slot["$ref"]
                    if ref_name not in reusable_slots:
                        errors.append(f"{where}.skeleton 引用未登记 reusable_slots：{ref_name}")
                        continue
                    slot_copy = json.loads(json.dumps(reusable_slots[ref_name]))
                    for k, v in raw_slot.items():
                        if k != "$ref":
                            slot_copy[k] = v
                    expanded_skeleton.append(slot_copy)
                else:
                    expanded_skeleton.append(raw_slot)
            matcher["skeleton"] = expanded_skeleton
            skeleton = expanded_skeleton
            slot_names = {s["name"] for s in skeleton}
            tail_slot = matcher.get("tail_inflection_slot")
            if tail_slot and tail_slot not in slot_names:
                errors.append(f"{where}.matcher.tail_inflection_slot 指向无效槽位：{tail_slot}")

            for slot in skeleton:
                for alt in slot.get("alternatives", []):
                    for tok in alt:
                        vid = tok.get("variant_id")
                        if vid is not None and vid not in variant_labels:
                            errors.append(f"{where}.skeleton[{slot['name']}] 引用未登记 variant_id：{vid}")

            for ext_key in ("antecedent", "consequent"):
                ext = matcher.get(ext_key)
                if ext:
                    dc = ext.get("dep_class")
                    if dc and dc not in dep_classes:
                        errors.append(f"{where}.{ext_key}.dep_class 无效：{dc}")
                    valid_acc = antecedent_kinds if ext_key == "antecedent" else consequent_kinds
                    for acc in ext.get("accept", []):
                        if acc not in valid_acc:
                            errors.append(f"{where}.{ext_key}.accept 包含未登记类型：{acc}")

            for excl in matcher.get("exclusions", []):
                if not check_exclusion_valid(excl, allowed_exclusions):
                    errors.append(f"{where}.exclusions 包含未登记排除项：{excl}")
                validate_compiled_expr(
                    excl, "exclusion", known_lexicon_names, f"{where}.exclusions[{excl}]", errors
                )
            validate_rule_inflection(rule.get("inflection"), where, slot_names)

        elif kind == "collocation":
            dc = matcher.get("dep_class")
            if dc and dc not in dep_classes:
                errors.append(f"{where}.matcher.dep_class 无效：{dc}")
            if not matcher.get("arg_lemmas") or not matcher.get("pred_lemmas"):
                errors.append(f"{where}.matcher 缺少 arg_lemmas 或 pred_lemmas")
            validate_rule_inflection(rule.get("inflection"), where, {"arg", "pred"})

        elif kind == "correlative":
            for ref_field in ("head_rule_ids", "tail_rule_ids", "supersedes_tail_rule_ids"):
                for ref_id in matcher.get(ref_field, []):
                    if ref_id not in rule_ids:
                        errors.append(f"{where}.matcher.{ref_field} 引用不存在的规则：{ref_id}")
            if matcher.get("mode") == "bi_anchor":
                for ep_key in ("head", "tail"):
                    ep = matcher.get(ep_key)
                    if not isinstance(ep, dict):
                        errors.append(f"{where}.matcher bi_anchor 缺少 {ep_key} 端点规格")
                        continue
                    for ref_id in ep.get("rule_ids", []):
                        if ref_id not in rule_ids:
                            errors.append(f"{where}.matcher.{ep_key}.rule_ids 引用不存在的规则：{ref_id}")
            validate_rule_inflection(rule.get("inflection"), where, {"head", "tail"})
        else:
            errors.append(f"{where}.matcher.kind 无效：{kind}")

        branch_rules = rule.get("branch_rules") or {}
        entry_conn_ids = {c["id"] for c in entry.get("connections", [])}
        entry_sense_ids = {s["id"] for s in entry.get("senses", [])}
        for cb in branch_rules.get("connections", []):
            bid = cb.get("branch_id", "")
            when = cb.get("when", "")
            if bid not in entry_conn_ids:
                errors.append(f"{where}.branch_rules.connections 引用不存在的接续分支：{bid}")
            if when.startswith("variant:"):
                vid = when[len("variant:"):]
                if vid not in variant_labels:
                    errors.append(f"{where}.branch_rules.connections[{bid}] 引用未登记 variant_id：{vid}")
            elif when.startswith("form:"):
                fid = when[len("form:"):]
                if fid not in inflection_form_keys:
                    errors.append(f"{where}.branch_rules.connections[{bid}] 引用未登记 inflection_form_key：{fid}")
            validate_compiled_expr(
                when,
                "branch",
                known_lexicon_names,
                f"{where}.branch_rules.connections[{bid}].when",
                errors,
            )
        for sb in branch_rules.get("senses", []):
            bid = sb.get("branch_id", "")
            swhen = sb.get("when", "")
            if bid not in entry_sense_ids:
                errors.append(f"{where}.branch_rules.senses 引用不存在的语义分支：{bid}")
            if swhen.startswith("form:"):
                fid = swhen[len("form:"):]
                if fid not in inflection_form_keys:
                    errors.append(f"{where}.branch_rules.senses[{bid}] 引用未登记 inflection_form_key：{fid}")
            validate_compiled_expr(
                swhen,
                "branch",
                known_lexicon_names,
                f"{where}.branch_rules.senses[{bid}].when",
                errors,
            )
            res_mode = sb.get("resolution")
            if res_mode is not None and res_mode not in ("hard", "candidate"):
                errors.append(f"{where}.branch_rules.senses[{bid}].resolution 仅允许 hard / candidate，实际为 {res_mode}")

        declared = declared_slots_for_rule(rule)
        validate_entry_placeholders(entry, declared, where, errors)

    # 6. 校验关系规则（R1/R2）
    for rrule in all_relation_rules:
        rid = rrule["id"]
        where = f"relation_rule[{rid}]"
        eid = rrule.get("entry_id", "")
        if eid not in all_entries:
            errors.append(f"{where}.entry_id 引用不存在：{eid}")
            continue
        if rrule.get("status") not in VALID_RULE_STATUSES:
            errors.append(f"{where}.status 无效：{rrule.get('status')}")
        if rrule.get("target_kind") not in VALID_RELATION_TARGET_KINDS:
            errors.append(f"{where}.target_kind 无效：{rrule.get('target_kind')}")
        slabel = rrule.get("short_label", "")
        check_user_text_purity(slabel, f"{where}.short_label", errors)
        if slabel and slabel not in all_valid_short_labels:
            errors.append(f"{where}.short_label 未登记在 schema_registry.short_labels：{slabel}")
        rtitle = rrule.get("refined_role_title", "")
        check_user_text_purity(rtitle, f"{where}.refined_role_title", errors)
        crk = rrule.get("clause_relation_kind")
        if crk is not None and crk not in clause_relation_kinds:
            errors.append(f"{where}.clause_relation_kind 无效：{crk}")
        default_sense = rrule.get("default_sense_id")
        sense_ids = {s["id"] for s in all_entries[eid].get("senses", [])}
        if default_sense and default_sense not in sense_ids:
            errors.append(f"{where}.default_sense_id 在词条 {eid} 中不存在：{default_sense}")
        for b_idx, branch in enumerate(rrule.get("sense_branches", [])):
            b_where = f"{where}.sense_branches[{b_idx}]"
            b_sense = branch.get("sense_id")
            if b_sense and b_sense not in sense_ids:
                errors.append(f"{b_where}.sense_id 在词条 {eid} 中不存在：{b_sense}")
            for cand in branch.get("candidate_sense_ids", []):
                if cand not in sense_ids:
                    errors.append(f"{b_where}.candidate_sense_ids 在词条 {eid} 中不存在：{cand}")
            b_slabel = branch.get("short_label")
            if b_slabel:
                check_user_text_purity(b_slabel, f"{b_where}.short_label", errors)
                if b_slabel not in all_valid_short_labels:
                    errors.append(f"{b_where}.short_label 未登记在 schema_registry.short_labels：{b_slabel}")
            b_rtitle = branch.get("refined_role_title")
            if b_rtitle:
                check_user_text_purity(b_rtitle, f"{b_where}.refined_role_title", errors)
            b_crk = branch.get("clause_relation_kind")
            if b_crk is not None and b_crk not in clause_relation_kinds:
                errors.append(f"{b_where}.clause_relation_kind 无效：{b_crk}")
            b_status = branch.get("status")
            if b_status is not None and b_status not in {"observed", "candidate"}:
                errors.append(f"{b_where}.status 无效：{b_status}")

    # 7. 校验连续活用分组规则（E1）
    for mrule in all_morphology_group_rules:
        rid = mrule["id"]
        where = f"morphology_group_rule[{rid}]"
        eid = mrule.get("entry_id", "")
        if eid not in all_entries:
            errors.append(f"{where}.entry_id 引用不存在：{eid}")
            continue
        if mrule.get("status") not in VALID_RULE_STATUSES:
            errors.append(f"{where}.status 无效：{mrule.get('status')}")
        gk = mrule.get("group_kind", "")
        if gk not in morphology_group_kinds:
            errors.append(f"{where}.group_kind 无效：{gk}")
        rlabel = mrule.get("row_label", "")
        if not rlabel:
            errors.append(f"{where}.row_label 不能为空")
        check_user_text_purity(rlabel, f"{where}.row_label", errors)
        seq = mrule.get("sequence", [])
        if not isinstance(seq, list) or len(seq) == 0:
            errors.append(f"{where}.sequence 必须为非空数组")
        default_sense = mrule.get("default_sense_id")
        if default_sense:
            sense_ids = {s["id"] for s in all_entries[eid].get("senses", [])}
            if default_sense not in sense_ids:
                errors.append(f"{where}.default_sense_id 在词条 {eid} 中不存在：{default_sense}")
        validate_rule_inflection(mrule.get("inflection"), where, None)

    # 8. 校验回归用例库 regression/cases.json
    regression = read_json(SOURCE_DIR / "regression" / "cases.json")
    if regression.get("schema") != REGRESSION_SCHEMA:
        errors.append(f"regression/cases.json 的 schema 应为 {REGRESSION_SCHEMA}")
    case_ids: set[str] = set()
    all_known_rule_ids = rule_ids | relation_rule_ids | morph_rule_ids
    for idx, case in enumerate(regression.get("cases", [])):
        cid = case.get("id", "")
        if not cid or cid in case_ids:
            errors.append(f"regression.cases[{idx}] id 缺失或重复：{cid}")
        case_ids.add(cid)
        for ref_field in ("expect_rules", "forbid_rules"):
            for ref_id in case.get(ref_field, []):
                if ref_id not in all_known_rule_ids:
                    errors.append(f"regression.cases[{cid}].{ref_field} 引用不存在的规则：{ref_id}")

    if errors:
        return {}, {}, {}, {}, errors

    # 9. 构建运行编译产物与内容摘要哈希
    compiled_rules = []
    for rule in all_rules:
        if rule.get("status") == "deprecated":
            continue
        compiled_rules.append(
            {
                "id": rule["id"],
                "entry_id": rule["entry_id"],
                "pass": rule["pass"],
                "category": rule["category"],
                "priority": rule.get("priority", 100),
                "matcher": rule["matcher"],
                **({"internal_relations": rule["internal_relations"]} if "internal_relations" in rule else {}),
                "branch_rules": rule.get("branch_rules", {"connections": [], "senses": []}),
                "inflection": rule.get("inflection"),
            }
        )

    compiled_relation_rules = []
    for rrule in all_relation_rules:
        if rrule.get("status") == "deprecated":
            continue
        match_cond = rrule.get("match", {}).get("condition")
        if match_cond:
            validate_compiled_expr(
                match_cond,
                "relation",
                known_lexicon_names,
                f"relation_rule[{rrule['id']}].match.condition",
                errors,
            )
        for sup in rrule.get("suppressions", []):
            when_expr = sup.get("when", "")
            validate_compiled_expr(
                when_expr,
                "relation",
                known_lexicon_names,
                f"relation_rule[{rrule['id']}].suppression[{sup.get('id')}].when",
                errors,
            )
        for branch in rrule.get("sense_branches", []):
            when_expr = branch.get("when") or ""
            if when_expr:
                validate_compiled_expr(
                    when_expr,
                    "relation",
                    known_lexicon_names,
                    f"relation_rule[{rrule['id']}].branch[{branch.get('id') or when_expr}].when",
                    errors,
                )
            res_mode = branch.get("resolution")
            if res_mode is not None and res_mode not in ("hard", "candidate"):
                errors.append(f"{rrule['id']} 的分支 resolution 仅允许 hard / candidate，实际为 {res_mode}")
        compiled_relation_rules.append(
            {
                "id": rrule["id"],
                "category": rrule["category"],
                "entry_id": rrule["entry_id"],
                "target_kind": rrule["target_kind"],
                "short_label": rrule["short_label"],
                "refined_role_title": rrule["refined_role_title"],
                "preserves_l7_label": bool(rrule.get("preserves_l7_label", False)),
                "priority": rrule.get("priority", 100),
                "clause_relation_kind": rrule.get("clause_relation_kind"),
                "default_sense_id": rrule.get("default_sense_id"),
                "related_l4_ops": rrule.get("related_l4_ops", []),
                "suppressions": rrule.get("suppressions", []),
                "sense_branches": rrule.get("sense_branches", []),
                "match": rrule.get("match", {}),
            }
        )

    compiled_morphology_group_rules = []
    for mrule in all_morphology_group_rules:
        if mrule.get("status") == "deprecated":
            continue
        compiled_morphology_group_rules.append(
            {
                "id": mrule["id"],
                "entry_id": mrule["entry_id"],
                "group_kind": mrule["group_kind"],
                "row_label": mrule["row_label"],
                "priority": mrule.get("priority", 100),
                "min_matched_ops": mrule.get("min_matched_ops", 1),
                "require_chain_pos": mrule.get("require_chain_pos", []),
                "default_sense_id": mrule.get("default_sense_id"),
                "sense_branches": mrule.get("sense_branches", []),
                "inflection": mrule.get("inflection"),
                "sequence": mrule["sequence"],
            }
        )

    compiled_entries_map: dict[str, dict] = {}
    for eid, entry in all_entries.items():
        # 编译输出用户可见词条时物理剥离内部控制项 literal_split（仍保留在 matcher disambiguation_pool 供引擎判定）。
        visible_senses = []
        for s in entry.get("senses", []):
            if s.get("id") == "literal_split":
                continue
            item = {
                "id": s["id"],
                "title": s["title"],
                "generic": s["generic"],
                "contextual_template": s.get("contextual_template", ""),
            }
            if s.get("connection"):
                item["connection"] = s["connection"]
            if s.get("examples"):
                item["examples"] = s["examples"]
            visible_senses.append(item)
        compiled_entry = {
            "id": entry["id"],
            "canonical_form": entry["canonical_form"],
            "function_title": entry["function_title"],
            "category_label_override": entry.get("category_label_override"),
            "register": entry["register"],
            "jlpt": entry.get("jlpt", ""),
            "composition_pattern": entry["composition_pattern"],
            "summary": entry["summary"],
            "senses": visible_senses,
            "connections": entry.get("connections", []),
            "usage_notes": entry.get("usage_notes", []),
            "contrast_notes": entry.get("contrast_notes", []),
            "examples": entry.get("examples", []),
            "inflection_variants": entry.get("inflection_variants", []),
        }
        if entry.get("reading"):
            compiled_entry["reading"] = entry["reading"]
        compiled_entries_map[eid] = compiled_entry

    category_labels = {
        **{k: v["user_label"] for k, v in categories.items()},
        **{k: v["user_label"] for k, v in relation_categories.items()},
        **{k: v["user_label"] for k, v in morphology_group_categories.items()},
    }

    policy = read_json(SOURCE_DIR / "disambiguation.json")
    tiers = {}
    levels = ("deterministic", "static_parallel", "fast_local", "deep_reasoning")
    for tier in levels:
        for eid in policy[tier]:
            if eid in tiers or eid not in all_entries:
                errors.append(f"消歧档位重复或词条不存在：{eid}")
            tiers[eid] = tier
    for eid, bdis in bundle_disambiguation_overrides.items():
        btier = bdis.get("default_tier")
        if btier not in levels:
            errors.append(f"Entry Bundle {eid} 的 default_tier 无效：{btier}")
        elif eid in tiers:
            errors.append(f"Entry Bundle {eid} 与 disambiguation.json 重复声明消歧档位")
        else:
            tiers[eid] = btier

    for eid, entry in compiled_entries_map.items():
        entry["sense_display_mode"] = "parallel" if tiers.get(eid) == "static_parallel" else "resolved"

    for rule in compiled_rules + compiled_relation_rules + compiled_morphology_group_rules:
        eid = rule["entry_id"]
        senses = {s["id"]: s for s in all_entries[eid].get("senses", [])}
        if tiers.get(eid) == "static_parallel":
            rule["display_mode"] = "parallel"
            continue
        if tiers.get(eid) == "deterministic":
            rule["deterministic"] = True
            continue
        if len(senses) < 2:
            continue
        if eid not in tiers:
            errors.append(f"多义词条缺少消歧档位：{eid}")
            continue
        rid = rule["id"]
        bdis = bundle_disambiguation_overrides.get(eid, {})
        branches = rule.get("sense_branches", rule.get("branch_rules", {}).get("senses", []))
        hard = list(policy["hard_branches"].get(rid, []))
        # 若分支自身声明了 resolution="hard"，不再依赖 disambiguation.json 拷贝 when 表达式字符串。
        if set(hard) - {b.get("when") for b in branches}:
            errors.append(f"硬判条件未定义：{rid}")
        pool = bdis.get("candidate_pool") or policy.get("candidate_pools", {}).get(rid, list(senses))
        default = bdis.get("default_sense_id") or rule.get("default_sense_id") or next(
            (b["branch_id"] for b in branches if b.get("when") == "default" and "branch_id" in b),
            next(iter(senses)))
        if len(set(pool)) < 2 or len(set(pool)) != len(pool) or set(pool) - senses.keys() or default not in pool:
            errors.append(f"候选池或默认义项无效：{rid}")
            continue
        displays = {}
        for sid, sense in senses.items():
            branch = next((b for b in branches if b.get("sense_id") == sid), {})
            display = {"label": sense["title"], "gloss": sense["generic"]}
            if "short_label" in rule:
                display.update(short_label=branch.get("short_label", rule["short_label"]),
                               refined_role_title=branch.get("refined_role_title", rule["refined_role_title"]
                                                             if sid == default else sense["title"]),
                               preserves_l7_label=branch.get("preserves_l7_label",
                                                             rule["preserves_l7_label"] if sid == default else False),
                               clause_relation_kind=branch.get("clause_relation_kind", rule.get("clause_relation_kind")))
            if "row_label" in rule:
                display["row_label"] = rule["row_label"]
            display.update(policy["sense_display_map"].get(f"{eid}::{sid}", {}))
            display.update(bdis.get("sense_display_map", {}).get(sid, {}))
            displays[sid] = display
        rule["disambiguation_pool"] = dict(default_tier=tiers[eid], candidate_pool=pool,
                                           default_sense_id=default, hard_branches=hard,
                                           sense_display_map=displays)
    if errors:
        return {}, {}, {}, {}, errors

    # 计算单条目级修订摘要 entry_revisions（仅哈希该条目关联规则与词表版本，实现跨条目修订隔离）
    rules_by_entry: dict[str, list[dict]] = {}
    for rule in compiled_rules + compiled_relation_rules + compiled_morphology_group_rules:
        rules_by_entry.setdefault(rule["entry_id"], []).append(rule)
    entry_revisions: dict[str, str] = {}
    for eid in sorted(all_entries.keys()):
        erules = sorted(rules_by_entry.get(eid, []), key=lambda r: r["id"])
        referenced_lex: dict[str, list[str]] = {}
        for r in erules:
            for item in r.get("suppressions", []) + r.get("sense_branches", []):
                for ref in LEXICON_REF_RE.findall(item.get("when") or ""):
                    if ref in compiled_lexicon["semantic_sets"]:
                        referenced_lex[ref] = compiled_lexicon["semantic_sets"][ref]
                    elif ref in compiled_lexicon["orthography_groups"]:
                        referenced_lex[ref] = compiled_lexicon["orthography_groups"][ref]
        raw_entry_rev = json.dumps(
            {
                "entry_id": eid,
                "rules": erules,
                "lexicons": referenced_lex,
            },
            ensure_ascii=False,
            separators=(",", ":"),
            sort_keys=True,
        ).encode("utf-8")
        entry_revisions[eid] = hashlib.sha256(raw_entry_rev).hexdigest()[:16]

    catalog_generated_at = int(registry.get("catalog_epoch", 1))

    matcher_core_bytes = json.dumps(
        {
            "rules": compiled_rules,
            "relation_rules": compiled_relation_rules,
            "morphology_group_rules": compiled_morphology_group_rules,
            "variant_labels": variant_labels,
        },
        ensure_ascii=False,
        separators=(",", ":"),
        sort_keys=True,
    ).encode("utf-8")
    entries_core_bytes = json.dumps(
        {
            "entries": compiled_entries_map,
            "category_labels": category_labels,
            "variant_labels": variant_labels,
            "clause_relation_labels": clause_relation_kinds,
            "short_labels": short_labels,
            "case_subtypes": case_subtypes,
            "particle_layer_roles": particle_layer_roles,
            "morphology_group_kinds": morphology_group_kinds,
            "construction_pos_types": construction_pos_types,
            "inflection_form_keys": inflection_form_keys,
        },
        ensure_ascii=False,
        separators=(",", ":"),
        sort_keys=True,
    ).encode("utf-8")

    matcher_sha256 = hashlib.sha256(matcher_core_bytes).hexdigest()
    entries_sha256 = hashlib.sha256(entries_core_bytes).hexdigest()
    catalog_revision = hashlib.sha256(f"{matcher_sha256}:{entries_sha256}".encode("utf-8")).hexdigest()[:16]

    if bump_epoch:
        manifest_path = COMPILED_DIR / "manifest.json"
        if manifest_path.is_file():
            try:
                prev_manifest = read_json(manifest_path)
            except Exception:
                prev_manifest = {}
            if prev_manifest.get("catalog_revision") != catalog_revision:
                prev_epoch = int(prev_manifest.get("catalog_generated_at", catalog_generated_at))
                catalog_generated_at = max(catalog_generated_at, prev_epoch) + 1
                registry["catalog_epoch"] = catalog_generated_at
                (SOURCE_DIR / "schema_registry.json").write_text(
                    format_json(registry), encoding="utf-8", newline="\n"
                )

    compiled_matcher = {
        "schema": COMPILED_MATCHER_SCHEMA,
        "catalog_revision": catalog_revision,
        "catalog_generated_at": catalog_generated_at,
        "entry_revisions": entry_revisions,
        "construction_pos_types": construction_pos_types,
        "inflection_form_keys": inflection_form_keys,
        "rules": compiled_rules,
        "relation_rules": compiled_relation_rules,
        "morphology_group_rules": compiled_morphology_group_rules,
    }

    compiled_entries = {
        "schema": COMPILED_ENTRIES_SCHEMA,
        "catalog_revision": catalog_revision,
        "category_labels": category_labels,
        "variant_labels": variant_labels,
        "clause_relation_labels": clause_relation_kinds,
        "short_labels": short_labels,
        "case_subtypes": case_subtypes,
        "particle_layer_roles": particle_layer_roles,
        "morphology_group_kinds": morphology_group_kinds,
        "construction_pos_types": construction_pos_types,
        "inflection_form_keys": inflection_form_keys,
        "entries": compiled_entries_map,
    }

    manifest = {
        "schema": COMPILED_MANIFEST_SCHEMA,
        "catalog_revision": catalog_revision,
        "catalog_generated_at": catalog_generated_at,
        "l7_lexicon_digest": compiled_lexicon["l7_lexicon_digest"],
        "l9_lexicon_digest": compiled_lexicon["l9_lexicon_digest"],
        "matcher_schema": COMPILED_MATCHER_SCHEMA,
        "entries_schema": COMPILED_ENTRIES_SCHEMA,
        "matcher_sha256": matcher_sha256,
        "entries_sha256": entries_sha256,
        "counts": {
            "rules": len(compiled_rules),
            "relation_rules": len(compiled_relation_rules),
            "morphology_group_rules": len(compiled_morphology_group_rules),
            "entries": len(compiled_entries_map),
            "regression_cases": len(regression.get("cases", [])),
            "by_category": rules_by_category,
            "by_pass": rules_by_pass,
            "entries_by_category": entries_by_category,
        },
        "entry_revisions": entry_revisions,
    }

    return compiled_matcher, compiled_entries, manifest, compiled_lexicon, []


def format_json(obj: dict) -> str:
    return json.dumps(obj, ensure_ascii=False, indent=2) + "\n"


def main() -> int:
    global CONSTRUCTIONS_DIR, SOURCE_DIR, BUNDLES_DIR, COMPILED_DIR, LEXICONS_DIR, LEXICONS_COMPILED_DIR
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="仅校验源目录与已生成 compiled/ 产物是否一致")
    parser.add_argument(
        "--unidic-dir",
        type=Path,
        default=None,
        help="覆盖 unidic-nlp 根目录（内含 constructions/ 与 lexicons/），供私有仓单一真源编译使用",
    )
    args = parser.parse_args()

    if args.unidic_dir is not None:
        base = args.unidic_dir.resolve()
        CONSTRUCTIONS_DIR = base / "constructions"
        SOURCE_DIR = CONSTRUCTIONS_DIR / "source"
        BUNDLES_DIR = SOURCE_DIR / "bundles"
        COMPILED_DIR = CONSTRUCTIONS_DIR / "compiled"
        LEXICONS_DIR = base / "lexicons"
        LEXICONS_COMPILED_DIR = LEXICONS_DIR / "compiled"

    matcher, entries, manifest, lexicon, errors = compile_catalog(bump_epoch=not args.check)
    if errors:
        print(f"构式目录校验失败（共 {len(errors)} 项错误）：", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    outputs = {
        COMPILED_DIR / "construction_matcher.json": format_json(matcher),
        COMPILED_DIR / "construction_entries.json": format_json(entries),
        COMPILED_DIR / "manifest.json": format_json(manifest),
        LEXICONS_COMPILED_DIR / "shared_lexicon.json": format_json(lexicon),
    }

    if args.check:
        mismatches = []
        for path, expected in outputs.items():
            rel_label = str(path.relative_to(ROOT)) if path.is_relative_to(ROOT) else str(path)
            if not path.is_file():
                mismatches.append(f"缺少编译产物：{rel_label}")
            elif path.read_text(encoding="utf-8") != expected:
                mismatches.append(f"编译产物已过期：{rel_label}")
        if mismatches:
            print("构式编译产物校验失败：", file=sys.stderr)
            for m in mismatches:
                print(f"  - {m}", file=sys.stderr)
            return 1
        print(
            f"构式目录校验通过：{manifest['counts']['rules']} 条构式规则，"
            f"{manifest['counts']['relation_rules']} 条关系规则，"
            f"{manifest['counts']['morphology_group_rules']} 条连续活用规则，"
            f"{manifest['counts']['entries']} 条词条，"
            f"{manifest['counts']['regression_cases']} 条回归用例，"
            f"revision={manifest['catalog_revision']}"
        )
        return 0

    COMPILED_DIR.mkdir(parents=True, exist_ok=True)
    LEXICONS_COMPILED_DIR.mkdir(parents=True, exist_ok=True)
    for path, content in outputs.items():
        path.write_bytes(content.encode("utf-8"))
    print(
        f"构式目录编译完成：{manifest['counts']['rules']} 条构式规则，"
        f"{manifest['counts']['relation_rules']} 条关系规则，"
        f"{manifest['counts']['morphology_group_rules']} 条连续活用规则，"
        f"{manifest['counts']['entries']} 条词条，"
        f"{manifest['counts']['regression_cases']} 条回归用例，"
        f"revision={manifest['catalog_revision']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
