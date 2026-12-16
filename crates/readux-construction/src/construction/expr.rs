//! L9 规则条件表达式加载期编译器与正交结构原语 AST。
//!
//! 支持：
//! - 布尔组合与括号：`(...)`、`!`（非）、`&`（与）、`|`（或，优先级低于 `&`）；
//! - 正交结构原语（无需修改 Rust 代码即可在 JSON 中组合新词条的判断与抑制条件）：
//!   - `pred.lemma in @lexicon:<set>` / `pred.lemma == '<v>'` / `pred.lemma in ['a','b']`
//!   - `arg.lemma in @lexicon:<set>` / `arg.lemma == '<v>'` / `arg.lemma in ['a','b']`
//!   - `arg.surface == '<v>'` / `arg.surface in ['a','b']` / `arg.surface_ends_with @lexicon:<set>` / `arg.surface_contains @lexicon:<set>`
//!   - `arg.pos == '<p>'` / `arg.pos in ['...']`
//!   - `arg.pos_sub2 == '<p>'` / `arg.pos_sub2 in ['...']`
//!   - `arg.dep_label == '<d>'` / `arg.dep_label in ['...']`
//!   - `arg.entity_prefix in ['...']` / `arg.entity_prefix == '<p>'`
//!   - `arg.l4_has_op('<op>')` / `arg.l4_has_insertion('<surf>')`
//!   - `next_bunsetsu.head_lemma in @lexicon:<set>` / `next_bunsetsu.surface == '<v>'`
//!   - `clause.has_intervening_particle('<p>')`
//!   - 布尔属性：`arg.is_quantifier`、`arg.is_predicate`、`pred.is_negative`、`pred.is_past`、`pred.is_predicate`、`pred.is_absent`、`in_quote_scope`
//! - 向下兼容既有原子谓词名（`Legacy(String)`）。

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ValueMatcher {
    Equals(String),
    InList(Vec<String>),
    InLexicon(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AtomPredicate {
    True,
    PredLemma(ValueMatcher),
    ArgLemma(ValueMatcher),
    ArgSurface(ValueMatcher),
    ArgSurfaceEndsWithLexicon(String),
    ArgSurfaceContainsLexicon(String),
    ArgPos(ValueMatcher),
    ArgPosSub2(ValueMatcher),
    ArgDepLabel(ValueMatcher),
    ArgEntityPrefix(ValueMatcher),
    ArgL4HasOp(String),
    ArgL4HasInsertion(String),
    ArgIsQuantifier,
    ArgIsPredicate,
    PredIsNegative,
    PredIsPast,
    PredIsPredicate,
    PredIsAbsent,
    NextBunsetsuHeadLemma(ValueMatcher),
    NextBunsetsuSurface(ValueMatcher),
    ClauseHasInterveningParticle(String),
    InQuoteScope,
    Legacy(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CompiledExpr {
    True,
    Not(Box<CompiledExpr>),
    And(Vec<CompiledExpr>),
    Or(Vec<CompiledExpr>),
    Atom(AtomPredicate),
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

fn parse_atom(raw: &str) -> Result<AtomPredicate, String> {
    let s = raw.trim();
    if s.is_empty() || s == "default" || s == "true" {
        return Ok(AtomPredicate::True);
    }
    // 布尔属性原语
    match s {
        "arg.is_quantifier" => return Ok(AtomPredicate::ArgIsQuantifier),
        "arg.is_predicate" => return Ok(AtomPredicate::ArgIsPredicate),
        "pred.is_negative" => return Ok(AtomPredicate::PredIsNegative),
        "pred.is_past" => return Ok(AtomPredicate::PredIsPast),
        "pred.is_predicate" => return Ok(AtomPredicate::PredIsPredicate),
        "pred.is_absent" => return Ok(AtomPredicate::PredIsAbsent),
        "in_quote_scope" => return Ok(AtomPredicate::InQuoteScope),
        _ => {}
    }

    // 函数调用型原语
    if let Some(arg) = parse_call_arg(s, "arg.l4_has_op")? {
        return Ok(AtomPredicate::ArgL4HasOp(arg));
    }
    if let Some(arg) = parse_call_arg(s, "arg.l4_has_insertion")? {
        return Ok(AtomPredicate::ArgL4HasInsertion(arg));
    }
    if let Some(arg) = parse_call_arg(s, "clause.has_intervening_particle")? {
        return Ok(AtomPredicate::ClauseHasInterveningParticle(arg));
    }

    // 特殊词表后缀/包含原语
    if let Some(rhs) = s.strip_prefix("arg.surface_ends_with") {
        let r = rhs.trim();
        let lex = r
            .strip_prefix("@lexicon:")
            .ok_or_else(|| format!("arg.surface_ends_with 须接 @lexicon:<name>：{s}"))?;
        return Ok(AtomPredicate::ArgSurfaceEndsWithLexicon(
            lex.trim().to_owned(),
        ));
    }
    if let Some(rhs) = s.strip_prefix("arg.surface_contains") {
        let r = rhs.trim();
        let lex = r
            .strip_prefix("@lexicon:")
            .ok_or_else(|| format!("arg.surface_contains 须接 @lexicon:<name>：{s}"))?;
        return Ok(AtomPredicate::ArgSurfaceContainsLexicon(
            lex.trim().to_owned(),
        ));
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
        let matcher = parse_rhs_matcher(op, rhs)?;
        return match lhs {
            "pred.lemma" => Ok(AtomPredicate::PredLemma(matcher)),
            "arg.lemma" => Ok(AtomPredicate::ArgLemma(matcher)),
            "arg.surface" => Ok(AtomPredicate::ArgSurface(matcher)),
            "arg.pos" => Ok(AtomPredicate::ArgPos(matcher)),
            "arg.pos_sub2" => Ok(AtomPredicate::ArgPosSub2(matcher)),
            "arg.dep_label" => Ok(AtomPredicate::ArgDepLabel(matcher)),
            "arg.entity_prefix" => Ok(AtomPredicate::ArgEntityPrefix(matcher)),
            "next_bunsetsu.head_lemma" => Ok(AtomPredicate::NextBunsetsuHeadLemma(matcher)),
            "next_bunsetsu.surface" => Ok(AtomPredicate::NextBunsetsuSurface(matcher)),
            _ => Err(format!("未知结构原语属性：{lhs}（完整条件：{s}）")),
        };
    }

    // 向下兼容传统原子谓词标识符（仅允许 ASCII 标识符字符）
    if s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Ok(AtomPredicate::Legacy(s.to_owned()));
    }
    Err(format!("无法解析规则条件表达式：{s}"))
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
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
        match self.next() {
            Some(Token::LParen) => {
                let inner = self.parse_or()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    return Err("表达式缺少右括号 ')'".into());
                }
                Ok(inner)
            }
            Some(Token::AtomText(text)) => Ok(CompiledExpr::Atom(parse_atom(text)?)),
            other => Err(format!("表达式语法意外记号：{other:?}")),
        }
    }
}

/// 将规则条件字符串编译为不可变 AST（空字符串或 `default` 编译为 `CompiledExpr::True`）。
pub(crate) fn compile_expr(raw: &str) -> Result<CompiledExpr, String> {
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
    };
    let expr = parser.parse_or()?;
    if parser.pos != tokens.len() {
        return Err(format!("表达式末尾存在未消费记号：{trimmed}"));
    }
    Ok(expr)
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

        let e3 =
            compile_expr("arg.l4_has_insertion('は') & !clause.has_intervening_particle('を')")
                .unwrap();
        assert!(matches!(e3, CompiledExpr::And(_)));

        let legacy = compile_expr(
            "arg_quantifier_to & pred_negative | arg_quantifier_to & next_bunsetsu_is_naku",
        )
        .unwrap();
        assert!(matches!(legacy, CompiledExpr::Or(_)));
    }

    #[test]
    fn rejects_invalid_syntax() {
        assert!(compile_expr("(arg.is_quantifier & pred.is_negative").is_err());
        assert!(compile_expr("unknown.field == 'x'").is_err());
    }
}
