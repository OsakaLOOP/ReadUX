//! L9 规则条件表达式加载期编译器与正交结构原语 AST。
//!
//! 统一覆盖子域 B（关系规则与抑制）及子域 A（本地骨架排除与分支规则）：
//! - 布尔组合与括号：`(...)`、`!`（非）、`&`（与）、`|`（或，优先级低于 `&`）；
//! - 子域 B 正交结构原语：支持 `==`、`in [...]`、`in @lexicon:<set>`、单参函数调用及布尔属性；
//! - 子域 A 分支条件与骨架排除：全部在编译期解析为强类型 AST，禁止运行时字符串匹配或隐式 Legacy 回退。

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ValueMatcher {
    Equals(String),
    InList(Vec<String>),
    InLexicon(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AtomPredicate {
    // --- 子域 B：关系角色 / 标记 / 栈 ---
    Role(ValueMatcher),
    MarkerIsEmpty,
    MarkerKind(ValueMatcher),
    MarkerSurface(ValueMatcher),
    MarkerSurfaceEndsWith(String),
    MarkerIsToiuAppositive,
    StackLenEq(usize),
    StackOuterRole(ValueMatcher),
    StackHasRole(String),
    // --- 子域 B：前项引数（arg）---
    ArgLemma(ValueMatcher),
    ArgLemmaEndsWithLexicon(String),
    ArgSurface(ValueMatcher),
    ArgSurfaceStartsWith(ValueMatcher),
    ArgSurfaceEndsWithLexicon(String),
    ArgSurfaceContainsLexicon(String),
    ArgPos(ValueMatcher),
    ArgPosSub1(ValueMatcher),
    ArgPosSub2(ValueMatcher),
    ArgDepLabel(ValueMatcher),
    ArgEntityPrefix(ValueMatcher),
    ArgEntity(ValueMatcher),
    ArgHeadCformPrefix(ValueMatcher),
    ArgLastCformPrefix(ValueMatcher),
    ArgLastPos(ValueMatcher),
    ArgLastSurfaceEndsWith(String),
    ArgEndsContent(ValueMatcher),
    ArgL4HasOp(String),
    ArgL4HasInsertion(String),
    ArgHasFollowingAux,
    ArgHasAux,
    ArgHasFinalParticle,
    ArgHasAuxSurface(ValueMatcher),
    ArgHasPunct(ValueMatcher),
    ArgIsQuantifier,
    ArgIsPredicate,
    ArgIsInflectablePredicate,
    ArgIsNegative,
    ArgIsMannerNi,
    ArgIsAdverbialNi,
    // --- 子域 B：中心谓词 / 目标文节（pred / dep_target / next_bunsetsu / clause）---
    PredLemma(ValueMatcher),
    PredSurface(ValueMatcher),
    PredEntityPrefix(ValueMatcher),
    PredL4HasOp(ValueMatcher),
    PredIsNegative,
    PredIsPast,
    PredIsPredicate,
    PredIsNominal,
    PredIsAbsent,
    PredIsStativeShitaOrShite,
    PredHasWoObject,
    DepTargetLemma(ValueMatcher),
    NextBunsetsuHeadLemma(ValueMatcher),
    NextBunsetsuHeadSurface(ValueMatcher),
    NextBunsetsuSurface(ValueMatcher),
    ClauseHasInterveningParticle(String),
    InQuoteScope,
    // --- 子域 A：分支规则原语 ---
    BranchForm(String),
    BranchVariant(String),
    AntecedentKind(String),
    AntecedentIsClause,
    AntecedentIsNegative,
    AntecedentIsPast,
    AntecedentIsTeIru,
    AntecedentIsNonVolitional,
    HostIsPast,
    HostIsNegative,
    // --- 子域 A：本地骨架排除（前段 & 前接引数）---
    SkelRequireRepeatedVerb,
    SkelRequireClauseInitial,
    SkelRequireNonClauseInitial,
    SkelRequireSentenceFinal,
    SkelRequireNonSentenceFinal,
    SkelRequireHostClauseNegative,
    SkelRequireHostClausePast,
    SkelExcludePrecededByCaseNi,
    SkelExcludePrecededBySurfaces(Vec<String>),
    SkelExcludeVerbWithObj,
    SkelExcludeTrailingSurfaces(Vec<String>),
    SkelExcludeFollowedByParticle(Vec<String>),
    SkelExcludeFollowedBySpeechVerb,
    SkelExcludeFollowedByPerceptionVerb,
    SkelExcludeFollowedByNoun,
    SkelExcludeFollowedByCaseWoGa,
    AntExcludePos(Vec<String>),
    AntExcludeLemmas(Vec<String>),
    AntExcludeVolitional,
    AntExcludeAdverbTo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CompiledExpr {
    True,
    Not(Box<CompiledExpr>),
    And(Vec<CompiledExpr>),
    Or(Vec<CompiledExpr>),
    Atom(AtomPredicate),
}

impl CompiledExpr {
    pub(crate) fn contains_branch_form(&self) -> bool {
        match self {
            Self::True => false,
            Self::Not(inner) => inner.contains_branch_form(),
            Self::And(items) | Self::Or(items) => items.iter().any(Self::contains_branch_form),
            Self::Atom(AtomPredicate::BranchForm(_)) => true,
            Self::Atom(_) => false,
        }
    }

    pub(crate) fn contains_branch_variant(&self) -> bool {
        match self {
            Self::True => false,
            Self::Not(inner) => inner.contains_branch_variant(),
            Self::And(items) | Self::Or(items) => items.iter().any(Self::contains_branch_variant),
            Self::Atom(AtomPredicate::BranchVariant(_)) => true,
            Self::Atom(_) => false,
        }
    }

    pub(crate) fn is_antecedent_exclusion(&self) -> bool {
        match self {
            Self::True => false,
            Self::Not(inner) => inner.is_antecedent_exclusion(),
            Self::And(items) | Self::Or(items) => items.iter().any(Self::is_antecedent_exclusion),
            Self::Atom(
                AtomPredicate::AntExcludePos(_)
                | AtomPredicate::AntExcludeLemmas(_)
                | AtomPredicate::AntExcludeVolitional
                | AtomPredicate::AntExcludeAdverbTo,
            ) => true,
            Self::Atom(_) => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompileMode {
    Relation,
    Branch,
    Exclusion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    LParen,
    RParen,
    Not,
    And,
    Or,
    AtomText(String),
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            '!' => {
                tokens.push(Token::Not);
                i += 1;
            }
            '&' => {
                tokens.push(Token::And);
                i += 1;
            }
            '|' => {
                tokens.push(Token::Or);
                i += 1;
            }
            _ => {
                let start = i;
                let mut in_quote: Option<char> = None;
                let mut paren_depth = 0usize;
                let mut bracket_depth = 0usize;
                while i < chars.len() {
                    let ch = chars[i];
                    if let Some(q) = in_quote {
                        if ch == q {
                            in_quote = None;
                        }
                        i += 1;
                        continue;
                    }
                    match ch {
                        '\'' | '"' => {
                            in_quote = Some(ch);
                            i += 1;
                        }
                        '[' => {
                            bracket_depth += 1;
                            i += 1;
                        }
                        ']' => {
                            if bracket_depth == 0 {
                                return Err(format!("表达式中出现未匹配的 ']'：{input}"));
                            }
                            bracket_depth -= 1;
                            i += 1;
                        }
                        '(' => {
                            // 函数调用型原语（例如 arg.l4_has_op('passive')）将括号包在当前原子内
                            paren_depth += 1;
                            i += 1;
                        }
                        ')' => {
                            if paren_depth > 0 {
                                paren_depth -= 1;
                                i += 1;
                            } else {
                                break;
                            }
                        }
                        '&' | '|' | '!' if paren_depth == 0 && bracket_depth == 0 => break,
                        _ => i += 1,
                    }
                }
                if in_quote.is_some() || paren_depth != 0 || bracket_depth != 0 {
                    return Err(format!("表达式引号或括号未闭合：{input}"));
                }
                let text: String = chars[start..i].iter().collect();
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    tokens.push(Token::AtomText(trimmed.to_owned()));
                }
            }
        }
    }
    Ok(tokens)
}

fn unquote(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('\'') && s.ends_with('\'')) || (s.starts_with('"') && s.ends_with('"')))
    {
        Ok(s[1..s.len() - 1].to_owned())
    } else if !s.is_empty() {
        Ok(s.to_owned())
    } else {
        Err(format!("缺少字符串字面量：{raw}"))
    }
}

fn parse_string_list(raw: &str) -> Result<Vec<String>, String> {
    let s = raw.trim();
    if !s.starts_with('[') || !s.ends_with(']') {
        return Err(format!("期望方括号列表 [...]，实际为：{raw}"));
    }
    let inner = s[1..s.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    for ch in inner.chars() {
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            } else {
                cur.push(ch);
            }
        } else {
            match ch {
                '\'' | '"' => in_quote = Some(ch),
                ',' => {
                    let t = cur.trim();
                    if !t.is_empty() {
                        out.push(t.to_owned());
                    }
                    cur.clear();
                }
                _ => cur.push(ch),
            }
        }
    }
    let t = cur.trim();
    if !t.is_empty() {
        out.push(t.to_owned());
    }
    Ok(out)
}

fn parse_rhs_matcher(op: &str, rhs: &str) -> Result<ValueMatcher, String> {
    let r = rhs.trim();
    match op {
        "==" => Ok(ValueMatcher::Equals(unquote(r)?)),
        "in" => {
            if let Some(lex) = r.strip_prefix("@lexicon:") {
                let name = lex.trim();
                if name.is_empty() {
                    return Err(format!("空的词表引用：{rhs}"));
                }
                Ok(ValueMatcher::InLexicon(name.to_owned()))
            } else {
                Ok(ValueMatcher::InList(parse_string_list(r)?))
            }
        }
        _ => Err(format!("不支持的操作符 {op}")),
    }
}

fn parse_call_arg(atom: &str, prefix: &str) -> Result<Option<String>, String> {
    let Some(rest) = atom.strip_prefix(prefix) else {
        return Ok(None);
    };
    let rest = rest.trim();
    if !rest.starts_with('(') || !rest.ends_with(')') {
        return Err(format!("原语调用语法错误：{atom}"));
    }
    Ok(Some(unquote(&rest[1..rest.len() - 1])?))
}

fn parse_csv_items(raw: &str, prefix: &str) -> Result<Option<Vec<String>>, String> {
    let Some(rest) = raw.strip_prefix(prefix) else {
        return Ok(None);
    };
    let items: Vec<String> = rest
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if items.is_empty() {
        return Err(format!("排除项参数列表不能为空：{raw}"));
    }
    Ok(Some(items))
}

fn parse_atom_expr(raw: &str, mode: CompileMode) -> Result<CompiledExpr, String> {
    let s = raw.trim();
    if s.is_empty() || s == "default" || s == "true" {
        return Ok(CompiledExpr::True);
    }

    match mode {
        CompileMode::Branch => parse_branch_atom_expr(s),
        CompileMode::Exclusion => parse_exclusion_atom_expr(s),
        CompileMode::Relation => parse_relation_atom_expr(s),
    }
}

fn parse_branch_atom_expr(s: &str) -> Result<CompiledExpr, String> {
    if let Some(freq) = s.strip_prefix("form:") {
        let k = freq.trim();
        if k.is_empty() {
            return Err("form: 缺少活用形键名".into());
        }
        return Ok(CompiledExpr::Atom(AtomPredicate::BranchForm(k.to_owned())));
    }
    if let Some(vreq) = s.strip_prefix("variant:") {
        let v = vreq.trim();
        if v.is_empty() {
            return Err("variant: 缺少变体 ID".into());
        }
        return Ok(CompiledExpr::Atom(AtomPredicate::BranchVariant(v.to_owned())));
    }
    match s {
        "antecedent_is_clause" | "antecedent.is_clause" => {
            Ok(CompiledExpr::Atom(AtomPredicate::AntecedentIsClause))
        }
        "antecedent_negative" | "antecedent.is_negative" => {
            Ok(CompiledExpr::Atom(AtomPredicate::AntecedentIsNegative))
        }
        "antecedent_past" | "antecedent.is_past" => {
            Ok(CompiledExpr::Atom(AtomPredicate::AntecedentIsPast))
        }
        "antecedent_te_iru" | "antecedent.is_te_iru" => {
            Ok(CompiledExpr::Atom(AtomPredicate::AntecedentIsTeIru))
        }
        "antecedent_non_volitional" | "antecedent.is_non_volitional" => {
            Ok(CompiledExpr::Atom(AtomPredicate::AntecedentIsNonVolitional))
        }
        "antecedent_quoted" | "antecedent.is_quoted" => Ok(CompiledExpr::Atom(
            AtomPredicate::AntecedentKind("quoted_span".to_owned()),
        )),
        "antecedent_dict" => Ok(CompiledExpr::Atom(AtomPredicate::AntecedentKind(
            "verb_dict".to_owned(),
        ))),
        "antecedent_past_or_nominal" => Ok(CompiledExpr::Or(vec![
            CompiledExpr::Atom(AtomPredicate::AntecedentIsPast),
            CompiledExpr::Atom(AtomPredicate::AntecedentKind("nominal".to_owned())),
            CompiledExpr::Atom(AtomPredicate::AntecedentKind("nominal_no".to_owned())),
            CompiledExpr::Atom(AtomPredicate::AntecedentKind("verb_past".to_owned())),
            CompiledExpr::Atom(AtomPredicate::AntecedentKind("clause_past".to_owned())),
        ])),
        "host_past" | "host.is_past" => Ok(CompiledExpr::Atom(AtomPredicate::HostIsPast)),
        "host_negative" | "host.is_negative" => Ok(CompiledExpr::Atom(AtomPredicate::HostIsNegative)),
        kind if matches!(
            kind,
            "clause"
                | "clause_negative"
                | "clause_past"
                | "clause_plain"
                | "nominal"
                | "nominal_no"
                | "quoted_span"
                | "sahen_nominal_no"
                | "verb_continuative"
                | "verb_dict"
                | "verb_irrealis"
                | "verb_negative"
                | "verb_past"
                | "verb_te"
                | "verb_te_iru"
                | "verb_volitional"
        ) =>
        {
            Ok(CompiledExpr::Atom(AtomPredicate::AntecedentKind(
                kind.to_owned(),
            )))
        }
        _ => Err(format!("未知分支规则条件：{s}")),
    }
}

fn parse_exclusion_atom_expr(s: &str) -> Result<CompiledExpr, String> {
    let atom = match s {
        "require_repeated_verb" => AtomPredicate::SkelRequireRepeatedVerb,
        "require_clause_initial" => AtomPredicate::SkelRequireClauseInitial,
        "require_non_clause_initial" => AtomPredicate::SkelRequireNonClauseInitial,
        "require_sentence_final" => AtomPredicate::SkelRequireSentenceFinal,
        "require_non_sentence_final" => AtomPredicate::SkelRequireNonSentenceFinal,
        "require_host_clause_negative" => AtomPredicate::SkelRequireHostClauseNegative,
        "require_host_clause_past" => AtomPredicate::SkelRequireHostClausePast,
        "exclude_preceded_by_case_ni" => AtomPredicate::SkelExcludePrecededByCaseNi,
        "exclude_skeleton_verb_with_obj" => AtomPredicate::SkelExcludeVerbWithObj,
        "exclude_followed_by_speech_verb" => AtomPredicate::SkelExcludeFollowedBySpeechVerb,
        "exclude_followed_by_perception_verb" => AtomPredicate::SkelExcludeFollowedByPerceptionVerb,
        "exclude_if_followed_by_noun" => AtomPredicate::SkelExcludeFollowedByNoun,
        "exclude_followed_by_case_wo_ga" => AtomPredicate::SkelExcludeFollowedByCaseWoGa,
        "exclude_antecedent_volitional" => AtomPredicate::AntExcludeVolitional,
        "exclude_antecedent_adverb_to" => AtomPredicate::AntExcludeAdverbTo,
        _ => {
            if let Some(items) = parse_csv_items(s, "exclude_preceded_by_surfaces:")? {
                AtomPredicate::SkelExcludePrecededBySurfaces(items)
            } else if let Some(items) = parse_csv_items(s, "exclude_trailing_surfaces:")? {
                AtomPredicate::SkelExcludeTrailingSurfaces(items)
            } else if let Some(items) = parse_csv_items(s, "exclude_followed_by_particle:")? {
                AtomPredicate::SkelExcludeFollowedByParticle(items)
            } else if let Some(items) = parse_csv_items(s, "exclude_antecedent_pos:")? {
                AtomPredicate::AntExcludePos(items)
            } else if let Some(items) = parse_csv_items(s, "exclude_antecedent_lemmas:")? {
                AtomPredicate::AntExcludeLemmas(items)
            } else {
                return Err(format!("未知本地骨架排除规则：{s}"));
            }
        }
    };
    Ok(CompiledExpr::Atom(atom))
}

fn parse_relation_atom_expr(s: &str) -> Result<CompiledExpr, String> {
    // 布尔属性原语
    let bool_atom = match s {
        "marker.is_empty" => Some(AtomPredicate::MarkerIsEmpty),
        "marker.is_toiu_appositive" => Some(AtomPredicate::MarkerIsToiuAppositive),
        "arg.is_quantifier" => Some(AtomPredicate::ArgIsQuantifier),
        "arg.is_predicate" => Some(AtomPredicate::ArgIsPredicate),
        "arg.is_inflectable_predicate" => Some(AtomPredicate::ArgIsInflectablePredicate),
        "arg.is_negative" => Some(AtomPredicate::ArgIsNegative),
        "arg.is_manner_ni" => Some(AtomPredicate::ArgIsMannerNi),
        "arg.is_adverbial_ni" => Some(AtomPredicate::ArgIsAdverbialNi),
        "arg.has_following_aux" => Some(AtomPredicate::ArgHasFollowingAux),
        "arg.has_aux" => Some(AtomPredicate::ArgHasAux),
        "arg.has_final_particle" => Some(AtomPredicate::ArgHasFinalParticle),
        "pred.is_negative" => Some(AtomPredicate::PredIsNegative),
        "pred.is_past" => Some(AtomPredicate::PredIsPast),
        "pred.is_predicate" => Some(AtomPredicate::PredIsPredicate),
        "pred.is_nominal" => Some(AtomPredicate::PredIsNominal),
        "pred.is_absent" => Some(AtomPredicate::PredIsAbsent),
        "pred.is_stative_shita_or_shite" => Some(AtomPredicate::PredIsStativeShitaOrShite),
        "pred.has_wo_object" => Some(AtomPredicate::PredHasWoObject),
        "in_quote_scope" => Some(AtomPredicate::InQuoteScope),
        _ => None,
    };
    if let Some(atom) = bool_atom {
        return Ok(CompiledExpr::Atom(atom));
    }

    // 函数调用型原语
    if let Some(arg) = parse_call_arg(s, "arg.l4_has_op")? {
        return Ok(CompiledExpr::Atom(AtomPredicate::ArgL4HasOp(arg)));
    }
    if let Some(arg) = parse_call_arg(s, "arg.l4_has_insertion")? {
        return Ok(CompiledExpr::Atom(AtomPredicate::ArgL4HasInsertion(arg)));
    }
    if s.strip_prefix("pred.l4_has_op").is_some_and(|rest| rest.trim_start().starts_with('(')) {
        if let Some(arg) = parse_call_arg(s, "pred.l4_has_op")? {
            return Ok(CompiledExpr::Atom(AtomPredicate::PredL4HasOp(
                ValueMatcher::Equals(arg),
            )));
        }
    }
    if let Some(arg) = parse_call_arg(s, "stack.has_role")? {
        return Ok(CompiledExpr::Atom(AtomPredicate::StackHasRole(arg)));
    }
    if let Some(arg) = parse_call_arg(s, "marker.surface_ends_with")? {
        return Ok(CompiledExpr::Atom(AtomPredicate::MarkerSurfaceEndsWith(arg)));
    }
    if let Some(arg) = parse_call_arg(s, "arg.last_surface_ends_with")? {
        return Ok(CompiledExpr::Atom(AtomPredicate::ArgLastSurfaceEndsWith(
            arg,
        )));
    }
    if let Some(arg) = parse_call_arg(s, "clause.has_intervening_particle")? {
        return Ok(CompiledExpr::Atom(
            AtomPredicate::ClauseHasInterveningParticle(arg),
        ));
    }

    // 特殊词表后缀/包含原语
    if let Some(rhs) = s.strip_prefix("arg.surface_ends_with") {
        let r = rhs.trim();
        let lex = r
            .strip_prefix("@lexicon:")
            .ok_or_else(|| format!("arg.surface_ends_with 须接 @lexicon:<name>：{s}"))?;
        return Ok(CompiledExpr::Atom(AtomPredicate::ArgSurfaceEndsWithLexicon(
            lex.trim().to_owned(),
        )));
    }
    if let Some(rhs) = s.strip_prefix("arg.surface_contains") {
        let r = rhs.trim();
        let lex = r
            .strip_prefix("@lexicon:")
            .ok_or_else(|| format!("arg.surface_contains 须接 @lexicon:<name>：{s}"))?;
        return Ok(CompiledExpr::Atom(AtomPredicate::ArgSurfaceContainsLexicon(
            lex.trim().to_owned(),
        )));
    }
    if let Some(rhs) = s.strip_prefix("arg.lemma_ends_with") {
        let r = rhs.trim();
        let lex = r
            .strip_prefix("@lexicon:")
            .ok_or_else(|| format!("arg.lemma_ends_with 须接 @lexicon:<name>：{s}"))?;
        return Ok(CompiledExpr::Atom(AtomPredicate::ArgLemmaEndsWithLexicon(
            lex.trim().to_owned(),
        )));
    }

    // 二元比较原语：<lhs> == <rhs> 或 <lhs> in <rhs>
    fn split_binary<'a>(text: &'a str) -> Option<(&'a str, &'static str, &'a str)> {
        if let Some((lhs, rhs)) = text.split_once("==") {
            return Some((lhs.trim(), "==", rhs.trim()));
        }
        if let Some((lhs, rhs)) = text.split_once(" in ") {
            return Some((lhs.trim(), "in", rhs.trim()));
        }
        None
    }

    if let Some((lhs, op, rhs)) = split_binary(s) {
        if lhs == "stack.len" && op == "==" {
            let n: usize = rhs
                .parse()
                .map_err(|_| format!("stack.len 须接整数：{rhs}"))?;
            return Ok(CompiledExpr::Atom(AtomPredicate::StackLenEq(n)));
        }
        let matcher = parse_rhs_matcher(op, rhs)?;
        let atom = match lhs {
            "role" => AtomPredicate::Role(matcher),
            "marker.kind" => AtomPredicate::MarkerKind(matcher),
            "marker.surface" => AtomPredicate::MarkerSurface(matcher),
            "stack.outer_role" => AtomPredicate::StackOuterRole(matcher),
            "pred.lemma" => AtomPredicate::PredLemma(matcher),
            "pred.surface" => AtomPredicate::PredSurface(matcher),
            "pred.entity_prefix" => AtomPredicate::PredEntityPrefix(matcher),
            "pred.l4_has_op" => AtomPredicate::PredL4HasOp(matcher),
            "dep_target.lemma" => AtomPredicate::DepTargetLemma(matcher),
            "arg.lemma" => AtomPredicate::ArgLemma(matcher),
            "arg.surface" => AtomPredicate::ArgSurface(matcher),
            "arg.surface_starts_with" => AtomPredicate::ArgSurfaceStartsWith(matcher),
            "arg.pos" => AtomPredicate::ArgPos(matcher),
            "arg.pos_sub1" => AtomPredicate::ArgPosSub1(matcher),
            "arg.pos_sub2" => AtomPredicate::ArgPosSub2(matcher),
            "arg.dep_label" => AtomPredicate::ArgDepLabel(matcher),
            "arg.entity_prefix" => AtomPredicate::ArgEntityPrefix(matcher),
            "arg.entity" => AtomPredicate::ArgEntity(matcher),
            "arg.head_cform_prefix" => AtomPredicate::ArgHeadCformPrefix(matcher),
            "arg.last_cform_prefix" => AtomPredicate::ArgLastCformPrefix(matcher),
            "arg.last_pos" => AtomPredicate::ArgLastPos(matcher),
            "arg.ends_content" => AtomPredicate::ArgEndsContent(matcher),
            "arg.has_aux_surface" => AtomPredicate::ArgHasAuxSurface(matcher),
            "arg.has_punct" => AtomPredicate::ArgHasPunct(matcher),
            "next_bunsetsu.head_lemma" => AtomPredicate::NextBunsetsuHeadLemma(matcher),
            "next_bunsetsu.head_surface" => AtomPredicate::NextBunsetsuHeadSurface(matcher),
            "next_bunsetsu.surface" => AtomPredicate::NextBunsetsuSurface(matcher),
            _ => return Err(format!("未知结构原语属性：{lhs}（完整条件：{s}）")),
        };
        return Ok(CompiledExpr::Atom(atom));
    }

    Err(format!("无法解析规则条件表达式（须使用已注册正交原语）：{s}"))
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    mode: CompileMode,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&Token> {
        let t = self.tokens.get(self.pos);
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_or(&mut self) -> Result<CompiledExpr, String> {
        let mut items = vec![self.parse_and()?];
        while matches!(self.peek(), Some(Token::Or)) {
            self.next();
            items.push(self.parse_and()?);
        }
        if items.len() == 1 {
            Ok(items.pop().unwrap())
        } else {
            Ok(CompiledExpr::Or(items))
        }
    }

    fn parse_and(&mut self) -> Result<CompiledExpr, String> {
        let mut items = vec![self.parse_unary()?];
        while matches!(self.peek(), Some(Token::And)) {
            self.next();
            items.push(self.parse_unary()?);
        }
        if items.len() == 1 {
            Ok(items.pop().unwrap())
        } else {
            Ok(CompiledExpr::And(items))
        }
    }

    fn parse_unary(&mut self) -> Result<CompiledExpr, String> {
        if matches!(self.peek(), Some(Token::Not)) {
            self.next();
            let inner = self.parse_unary()?;
            return Ok(CompiledExpr::Not(Box::new(inner)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<CompiledExpr, String> {
        let mode = self.mode;
        match self.next() {
            Some(Token::LParen) => {
                let inner = self.parse_or()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    return Err("表达式缺少右括号 ')'".into());
                }
                Ok(inner)
            }
            Some(Token::AtomText(text)) => parse_atom_expr(text, mode),
            other => Err(format!("表达式语法意外记号：{other:?}")),
        }
    }
}

fn compile_with_mode(raw: &str, mode: CompileMode) -> Result<CompiledExpr, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "default" {
        return Ok(CompiledExpr::True);
    }
    let tokens = tokenize(trimmed)?;
    if tokens.is_empty() {
        return Ok(CompiledExpr::True);
    }
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
        mode,
    };
    let expr = parser.parse_or()?;
    if parser.pos != tokens.len() {
        return Err(format!("表达式末尾存在未消费记号：{trimmed}"));
    }
    Ok(expr)
}

/// 将子域 B 关系规则条件字符串编译为不可变 AST（空字符串或 `default` 编译为 `CompiledExpr::True`）。
pub(crate) fn compile_expr(raw: &str) -> Result<CompiledExpr, String> {
    compile_with_mode(raw, CompileMode::Relation)
}

/// 将子域 A `branch_rules` 条件字符串编译为不可变 AST。
pub(crate) fn compile_branch_expr(raw: &str) -> Result<CompiledExpr, String> {
    compile_with_mode(raw, CompileMode::Branch)
}

/// 将子域 A `LocalSkeleton.exclusions` 条件字符串编译为不可变 AST。
pub(crate) fn compile_exclusion_expr(raw: &str) -> Result<CompiledExpr, String> {
    compile_with_mode(raw, CompileMode::Exclusion)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_nested_boolean_and_orthogonal_primitives() {
        let e = compile_expr(
            "(arg.pos in ['副詞', '形状詞'] | arg.pos_sub2 == '形状詞可能') & !(pred.lemma in @lexicon:quote_predicate_to)",
        )
        .unwrap();
        assert!(matches!(e, CompiledExpr::And(_)));

        let e2 = compile_expr(
            "arg.is_quantifier & (pred.is_negative | next_bunsetsu.head_lemma in @lexicon:neg_aux_lemmas)",
        )
        .unwrap();
        assert!(matches!(e2, CompiledExpr::And(_)));

        let e3 = compile_expr(
            "arg.l4_has_insertion('は') & !clause.has_intervening_particle('を') & stack.has_role('quotative')",
        )
        .unwrap();
        assert!(matches!(e3, CompiledExpr::And(_)));

        let branch = compile_branch_expr("form:adverbial_ni | variant:colloquial_tte").unwrap();
        assert!(branch.contains_branch_form() && branch.contains_branch_variant());

        let excl = compile_exclusion_expr("exclude_antecedent_pos:NUM").unwrap();
        assert!(excl.is_antecedent_exclusion());
    }

    #[test]
    fn rejects_invalid_and_legacy_syntax() {
        assert!(compile_expr("(arg.is_quantifier & pred.is_negative").is_err());
        assert!(compile_expr("unknown.field == 'x'").is_err());
        assert!(compile_expr("pred_negative").is_err());
        assert!(compile_branch_expr("non_existent_branch_cond").is_err());
        assert!(compile_exclusion_expr("non_existent_exclusion").is_err());
    }
}
