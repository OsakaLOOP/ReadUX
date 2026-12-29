//! 关西方言及西日本口语的 UniDic 词法预处理修复层。
//!
//! 职责：在 `build_morphemes_and_gaps` 与 L4 活用状态机运行前，以幂等、坐标严格守恒的规则
//! 修复 CWJ/CSJ 双语域在关西方言高频形态上的切分与词形误判，保证词元、活用链、句法与词典查询一致。

use crate::model::{FeatureField, ProviderToken, SourceAnalysis, FIELD_LABELS, FIELD_NAMES};
use std::borrow::Cow;

pub(crate) fn f(token: &ProviderToken, index: usize) -> &str {
    token
        .fields
        .get(index)
        .and_then(|field| field.value.as_deref())
        .unwrap_or("")
}

pub(crate) fn set_f(token: &mut ProviderToken, index: usize, value: &str) {
    if let Some(field) = token.fields.get_mut(index) {
        if value.is_empty() {
            field.raw = Some("*".into());
            field.value = None;
        } else {
            field.raw = Some(value.to_owned());
            field.value = Some(value.to_owned());
        }
    }
}

fn empty_fields() -> Vec<FeatureField> {
    FIELD_NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| FeatureField {
            index,
            name: (*name).to_owned(),
            label: FIELD_LABELS[index].to_owned(),
            raw: Some("*".into()),
            value: None,
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_token(
    template: &ProviderToken,
    surface: &str,
    char_range: [usize; 2],
    byte_range: [usize; 2],
    pos1: &str,
    pos2: &str,
    ctype: &str,
    cform: &str,
    lform: &str,
    lemma: &str,
    orth_base: &str,
    kana: &str,
    kana_base: &str,
) -> ProviderToken {
    let mut fields = empty_fields();
    let mut tok = ProviderToken {
        index: template.index,
        surface: surface.to_owned(),
        char_range,
        byte_range,
        lexicon_type: template.lexicon_type.clone(),
        left_id: template.left_id,
        right_id: template.right_id,
        word_cost: template.word_cost,
        total_cost: template.total_cost,
        raw_feature: template.raw_feature.clone(),
        fields: std::mem::take(&mut fields),
    };
    set_f(&mut tok, 0, pos1);
    set_f(&mut tok, 1, pos2);
    set_f(&mut tok, 4, ctype);
    set_f(&mut tok, 5, cform);
    set_f(&mut tok, 6, lform);
    set_f(&mut tok, 7, lemma);
    set_f(&mut tok, 8, surface);
    set_f(&mut tok, 9, kana);
    set_f(&mut tok, 10, orth_base);
    set_f(&mut tok, 11, kana_base);
    set_f(&mut tok, 20, kana);
    set_f(&mut tok, 21, kana_base);
    tok
}

pub(crate) fn contiguous(a: &ProviderToken, b: &ProviderToken) -> bool {
    a.char_range[1] == b.char_range[0] && a.byte_range[1] == b.byte_range[0]
}

fn is_clause_end(tokens: &[ProviderToken], next_idx: usize) -> bool {
    match tokens.get(next_idx) {
        None => true,
        Some(t) => {
            f(t, 0) == "補助記号"
                && matches!(
                    t.surface.as_str(),
                    "。" | "？" | "?" | "！" | "!" | "、" | "，" | "」" | "』" | "）" | ")" | "…"
                )
        }
    }
}

fn is_sentence_end(tokens: &[ProviderToken], next_idx: usize) -> bool {
    match tokens.get(next_idx) {
        None => true,
        Some(t) => {
            f(t, 0) == "補助記号"
                && matches!(
                    t.surface.as_str(),
                    "。" | "？" | "?" | "！" | "!" | "」" | "』" | "）" | ")" | "…"
                )
        }
    }
}

/// 在当前分句内向前扫描是否存在格助词「を」，用于保护及物动词（如「彼女を寝とる」）不被拆解。
fn has_clause_wo_before(tokens: &[ProviderToken], idx: usize) -> bool {
    let mut k = idx;
    while k > 0 {
        k -= 1;
        let t = &tokens[k];
        if f(t, 0) == "補助記号" {
            break;
        }
        if f(t, 0) == "助詞" && f(t, 1) == "格助詞" && t.surface == "を" {
            return true;
        }
        if matches!(f(t, 0), "動詞" | "助動詞")
            && (f(t, 5).starts_with("終止形") || f(t, 1) == "接続助詞")
        {
            break;
        }
    }
    false
}

/// 受控单字イ形容词词干映射表：用于恢复 CWJ/CSJ 中「白＋うなっ(唸る)」类误切。
fn adj_u_onbin_stem(stem: &str) -> Option<(&'static str, &'static str, &'static str)> {
    // (lemma/orthBase, lForm/kanaBase, u-onbin kana)
    match stem {
        "白" => Some(("白い", "シロイ", "シロウ")),
        "黒" => Some(("黒い", "クロイ", "クロウ")),
        "赤" => Some(("赤い", "アカイ", "アコウ")),
        "青" => Some(("青い", "アオイ", "アオウ")),
        "軽" => Some(("軽い", "カルイ", "カルウ")),
        "丸" => Some(("丸い", "マルイ", "マルウ")),
        "重" => Some(("重い", "オモイ", "オモウ")),
        "悪" => Some(("悪い", "ワルイ", "ワルウ")),
        "良" => Some(("良い", "ヨイ", "ヨウ")),
        "早" => Some(("早い", "ハヤイ", "ハヨウ")),
        "遅" => Some(("遅い", "オソイ", "オソウ")),
        "高" => Some(("高い", "タカイ", "タコウ")),
        "安" => Some(("安い", "ヤスイ", "ヤスウ")),
        "広" => Some(("広い", "ヒロイ", "ヒロウ")),
        "狭" => Some(("狭い", "セマイ", "セモウ")),
        "深" => Some(("深い", "フカイ", "フコウ")),
        "浅" => Some(("浅い", "アサイ", "アソウ")),
        "強" => Some(("強い", "ツヨイ", "ツヨウ")),
        "弱" => Some(("弱い", "ヨワイ", "ヨウ")),
        "遠" => Some(("遠い", "トオイ", "トオウ")),
        "近" => Some(("近い", "チカイ", "チコウ")),
        "長" => Some(("長い", "ナガイ", "ナゴウ")),
        "短" => Some(("短い", "ミジカイ", "ミジコウ")),
        "太" => Some(("太い", "フトイ", "フトウ")),
        "細" => Some(("細い", "ホソイ", "ホソウ")),
        "固" => Some(("固い", "カタイ", "カトウ")),
        "硬" => Some(("硬い", "カタイ", "カトウ")),
        "薄" => Some(("薄い", "ウスイ", "ウスウ")),
        "濃" => Some(("濃い", "コイ", "コウ")),
        "暗" => Some(("暗い", "クライ", "クロウ")),
        "暑" => Some(("暑い", "アツイ", "アツウ")),
        "熱" => Some(("熱い", "アツイ", "アツウ")),
        "寒" => Some(("寒い", "サムイ", "サムウ")),
        "甘" => Some(("甘い", "アマイ", "アモウ")),
        "辛" => Some(("辛い", "カライ", "カロウ")),
        "苦" => Some(("苦い", "ニガイ", "ニゴウ")),
        "痛" => Some(("痛い", "イタイ", "イトウ")),
        "古" => Some(("古い", "フルイ", "フルウ")),
        "若" => Some(("若い", "ワカイ", "ワコウ")),
        "低" => Some(("低い", "ヒクイ", "ヒクウ")),
        "厚" => Some(("厚い", "アツイ", "アツウ")),
        "荒" => Some(("荒い", "アライ", "アロウ")),
        "渋" => Some(("渋い", "シブイ", "シブウ")),
        "緩" => Some(("緩い", "ユルイ", "ユルウ")),
        "凄" => Some(("凄い", "スゴイ", "スゴウ")),
        _ => None,
    }
}

/// 明确非动作谓语名词白名单：用于在无「を」且紧接平假名「やっ/やろう」时区隔关西断定与动词「遣る」。
fn is_non_action_copula_noun(surface: &str) -> bool {
    matches!(
        surface,
        "雨" | "雪"
            | "晴れ"
            | "曇り"
            | "風"
            | "学生"
            | "先生"
            | "嘘"
            | "ほんま"
            | "本当"
            | "中止"
            | "休み"
            | "暇"
            | "大阪"
            | "京都"
            | "無理"
            | "駄目"
            | "だめ"
            | "大丈夫"
    )
}

fn has_kansai_sentence_cue(tokens: &[ProviderToken]) -> bool {
    tokens.iter().any(|t| {
        matches!(f(t, 4), "助動詞-ヘン" | "助動詞-ヒン" | "助動詞-ヤ")
            || (f(t, 0) == "助動詞" && matches!(f(t, 7), "とる" | "はる" | "へん"))
            || (f(t, 0) == "助詞" && matches!(f(t, 7), "ねん" | "やん" | "さかい"))
            || f(t, 5) == "連用形-ウ音便"
            || (f(t, 0) == "形容詞" && t.surface == "ええ")
    })
}

fn may_need_normalization(tokens: &[ProviderToken]) -> bool {
    tokens.iter().any(|t| {
        matches!(f(t, 4), "助動詞-ヘン" | "助動詞-ヒン" | "助動詞-ヤ" | "五段-ワア行" | "文語助動詞-ム")
            || matches!(
                f(t, 7),
                "書き替える" | "唸る" | "冷凍" | "寝取る" | "湿る" | "遣る" | "ちゃう" | "待つ" | "とく"
            )
            || matches!(
                t.surface.as_str(),
                "や" | "で" | "ええ" | "もう" | "けー" | "見ん"
            )
            || crate::classical_preprocess::may_need_classical_or_emphatic_normalization(t)
    })
}

fn toru_kana(rest: &str) -> &'static str {
    match rest {
        "とる" => "トル",
        "とっ" => "トッ",
        "とら" => "トラ",
        "とり" => "トリ",
        "とれ" => "トレ",
        "とろ" => "トロ",
        _ => "トル",
    }
}

fn naru_kana(rest: &str) -> &'static str {
    match rest {
        "なる" => "ナル",
        "なっ" => "ナッ",
        "なり" => "ナリ",
        "なら" => "ナラ",
        "なれ" => "ナレ",
        "なろ" => "ナロ",
        _ => "ナル",
    }
}

/// 对 `ProviderToken` 切片执行关西方言词法预处理归一化（幂等、坐标守恒）。
pub fn normalize_source_tokens(tokens: &[ProviderToken]) -> Cow<'_, [ProviderToken]> {
    if tokens.is_empty() || !may_need_normalization(tokens) {
        return Cow::Borrowed(tokens);
    }

    // Pass 1: 结构性重切分与合并
    let mut out: Vec<ProviderToken> = Vec::with_capacity(tokens.len() + 2);
    let mut changed = false;
    let mut i = 0;
    let len = tokens.len();

    while i < len {
        let cur = &tokens[i];

        if let Some(consumed) = crate::classical_preprocess::try_rewrite_step(tokens, i, &mut out)
        {
            changed = true;
            i += consumed;
            continue;
        }

        // P1: 書かへ[書き替える] + ん[助動詞-ヌ] / んかっ[助動詞-ナイ] -> 書か[書く] + へん / へんかっ
        if i + 1 < len
            && cur.surface == "書かへ"
            && f(cur, 0) == "動詞"
            && f(cur, 7) == "書き替える"
            && contiguous(cur, &tokens[i + 1])
            && f(&tokens[i + 1], 0) == "助動詞"
            && ((tokens[i + 1].surface == "ん" && f(&tokens[i + 1], 4) == "助動詞-ヌ")
                || (tokens[i + 1].surface == "んかっ" && f(&tokens[i + 1], 4) == "助動詞-ナイ"))
        {
            let next = &tokens[i + 1];
            let kaka_chars = 2; // "書か"
            let kaka_bytes = "書か".len();
            let mid_char = cur.char_range[0] + kaka_chars;
            let mid_byte = cur.byte_range[0] + kaka_bytes;
            let t_kaka = build_token(
                cur,
                "書か",
                [cur.char_range[0], mid_char],
                [cur.byte_range[0], mid_byte],
                "動詞",
                "一般",
                "五段-カ行",
                "未然形-一般",
                "カク",
                "書く",
                "書く",
                "カカ",
                "カク",
            );
            let is_past = next.surface == "んかっ";
            let t_hen = build_token(
                next,
                if is_past { "へんかっ" } else { "へん" },
                [mid_char, next.char_range[1]],
                [mid_byte, next.byte_range[1]],
                "助動詞",
                "",
                "助動詞-ヘン",
                if is_past { "連用形-一般" } else { "終止形-一般" },
                "ヘン",
                "へん",
                "へん",
                if is_past { "ヘンカッ" } else { "ヘン" },
                "ヘン",
            );
            out.push(t_kaka);
            out.push(t_hen);
            changed = true;
            i += 2;
            continue;
        }

        // P2-merge: けー[感動詞] + へ[感動詞] + ん[感動詞] -> けー[来る/未然形] + へん[助動詞-ヘン]
        if i + 2 < len
            && cur.surface == "けー"
            && f(cur, 0) == "感動詞"
            && tokens[i + 1].surface == "へ"
            && f(&tokens[i + 1], 0) == "感動詞"
            && tokens[i + 2].surface == "ん"
            && f(&tokens[i + 2], 0) == "感動詞"
            && contiguous(cur, &tokens[i + 1])
            && contiguous(&tokens[i + 1], &tokens[i + 2])
        {
            let t_ke = build_token(
                cur,
                "けー",
                cur.char_range,
                cur.byte_range,
                "動詞",
                "非自立可能",
                "カ行変格",
                "未然形-一般",
                "クル",
                "来る",
                "くる",
                "ケー",
                "クル",
            );
            let t_hen = build_token(
                &tokens[i + 1],
                "へん",
                [tokens[i + 1].char_range[0], tokens[i + 2].char_range[1]],
                [tokens[i + 1].byte_range[0], tokens[i + 2].byte_range[1]],
                "助動詞",
                "",
                "助動詞-ヘン",
                "終止形-一般",
                "ヘン",
                "へん",
                "へん",
                "ヘン",
                "ヘン",
            );
            out.push(t_ke);
            out.push(t_hen);
            changed = true;
            i += 3;
            continue;
        }

        // P4a: <AdjStem>[名詞] + うな*[動詞/唸る] -> <stem>う[形容詞/ウ音便] + な*[動詞/成る]
        if i + 1 < len
            && f(cur, 0) == "名詞"
            && contiguous(cur, &tokens[i + 1])
            && f(&tokens[i + 1], 0) == "動詞"
            && f(&tokens[i + 1], 7) == "唸る"
            && tokens[i + 1].surface.starts_with('う')
        {
            if let Some((adj_lemma, adj_lform, adj_u_kana)) = adj_u_onbin_stem(&cur.surface) {
                let next = &tokens[i + 1];
                let rest = &next.surface['う'.len_utf8()..];
                if matches!(rest, "なる" | "なっ" | "なり" | "なら" | "なれ" | "なろ") {
                    let mid_char = cur.char_range[1] + 1;
                    let mid_byte = cur.byte_range[1] + 'う'.len_utf8();
                    let adj_surface = format!("{}う", cur.surface);
                    let t_adj = build_token(
                        cur,
                        &adj_surface,
                        [cur.char_range[0], mid_char],
                        [cur.byte_range[0], mid_byte],
                        "形容詞",
                        "一般",
                        "形容詞",
                        "連用形-ウ音便",
                        adj_lform,
                        adj_lemma,
                        adj_lemma,
                        adj_u_kana,
                        adj_lform,
                    );
                    let t_naru = build_token(
                        next,
                        rest,
                        [mid_char, next.char_range[1]],
                        [mid_byte, next.byte_range[1]],
                        "動詞",
                        "非自立可能",
                        "五段-ラ行",
                        f(next, 5),
                        "ナル",
                        "成る",
                        "なる",
                        naru_kana(rest),
                        "ナル",
                    );
                    out.push(t_adj);
                    out.push(t_naru);
                    changed = true;
                    i += 2;
                    continue;
                }
            }
        }

        // P5a: しと*[動詞/湿る] (纯平假名) -> し[為る/連用形] + と*[助動詞/とる]
        if f(cur, 0) == "動詞" && f(cur, 7) == "湿る" && cur.surface.starts_with("しと") {
            let rest = &cur.surface['し'.len_utf8()..];
            if matches!(rest, "とる" | "とっ" | "とら" | "とり" | "とれ" | "とろ") {
                let mid_char = cur.char_range[0] + 1;
                let mid_byte = cur.byte_range[0] + 'し'.len_utf8();
                let t_shi = build_token(
                    cur,
                    "し",
                    [cur.char_range[0], mid_char],
                    [cur.byte_range[0], mid_byte],
                    "動詞",
                    "非自立可能",
                    "サ行変格",
                    "連用形-一般",
                    "スル",
                    "為る",
                    "する",
                    "シ",
                    "スル",
                );
                let t_toru = build_token(
                    cur,
                    rest,
                    [mid_char, cur.char_range[1]],
                    [mid_byte, cur.byte_range[1]],
                    "助動詞",
                    "",
                    "五段-ラ行",
                    f(cur, 5),
                    "トル",
                    "とる",
                    "とる",
                    toru_kana(rest),
                    "トル",
                );
                out.push(t_shi);
                out.push(t_toru);
                changed = true;
                i += 1;
                continue;
            }
        }

        // P5b: 寝と*[動詞/寝取る] (平假名「と」、同分句无「を」、后不接受身「れ/られ」) -> 寝[寝る] + と*[とる]
        if f(cur, 0) == "動詞" && f(cur, 7) == "寝取る" && cur.surface.starts_with("寝と") {
            let rest = &cur.surface['寝'.len_utf8()..];
            let followed_by_passive = tokens.get(i + 1).is_some_and(|next| {
                contiguous(cur, next)
                    && f(next, 0) == "助動詞"
                    && matches!(f(next, 7), "れる" | "られる")
            });
            if matches!(rest, "とる" | "とっ" | "とら" | "とり" | "とれ" | "とろ")
                && !followed_by_passive
                && !has_clause_wo_before(tokens, i)
            {
                let mid_char = cur.char_range[0] + 1;
                let mid_byte = cur.byte_range[0] + '寝'.len_utf8();
                let t_ne = build_token(
                    cur,
                    "寝",
                    [cur.char_range[0], mid_char],
                    [cur.byte_range[0], mid_byte],
                    "動詞",
                    "一般",
                    "下一段-ナ行",
                    "連用形-一般",
                    "ネル",
                    "寝る",
                    "寝る",
                    "ネ",
                    "ネル",
                );
                let t_toru = build_token(
                    cur,
                    rest,
                    [mid_char, cur.char_range[1]],
                    [mid_byte, cur.byte_range[1]],
                    "助動詞",
                    "",
                    "五段-ラ行",
                    f(cur, 5),
                    "トル",
                    "とる",
                    "とる",
                    toru_kana(rest),
                    "トル",
                );
                out.push(t_ne);
                out.push(t_toru);
                changed = true;
                i += 1;
                continue;
            }
        }

        // P6a: や[助動詞-ヤ/未然形-一般] + ん[助動詞-ヌ] -> やん[助詞/終助詞]
        if i + 1 < len
            && cur.surface == "や"
            && f(cur, 0) == "助動詞"
            && f(cur, 4) == "助動詞-ヤ"
            && f(cur, 5) == "未然形-一般"
            && contiguous(cur, &tokens[i + 1])
            && tokens[i + 1].surface == "ん"
            && f(&tokens[i + 1], 0) == "助動詞"
            && f(&tokens[i + 1], 4) == "助動詞-ヌ"
            && (is_clause_end(tokens, i + 2)
                || tokens.get(i + 2).is_some_and(|after| {
                    f(after, 0) == "助詞"
                        && matches!(after.surface.as_str(), "か" | "な" | "ね" | "わ" | "け")
                }))
        {
            let next = &tokens[i + 1];
            let t_yan = build_token(
                cur,
                "やん",
                [cur.char_range[0], next.char_range[1]],
                [cur.byte_range[0], next.byte_range[1]],
                "助詞",
                "終助詞",
                "",
                "",
                "ヤン",
                "やん",
                "やん",
                "ヤン",
                "ヤン",
            );
            out.push(t_yan);
            changed = true;
            i += 2;
            continue;
        }

        // P6h-merge: <動詞未然形> + ん[助動詞-ヌ|文語助動詞-ム] + と[格助詞] + い[居る/連用形] + て[接続助詞]
        // 恢复为 ん[助動詞-ヌ] + とい[助動詞/とく/イ音便] + て
        if i + 3 < len
            && cur.surface == "ん"
            && f(cur, 0) == "助動詞"
            && matches!(f(cur, 4), "助動詞-ヌ" | "文語助動詞-ム")
            && out
                .last()
                .is_some_and(|prev| contiguous(prev, cur) && f(prev, 0) == "動詞" && f(prev, 5).starts_with("未然形"))
            && tokens[i + 1].surface == "と"
            && f(&tokens[i + 1], 0) == "助詞"
            && tokens[i + 2].surface == "い"
            && f(&tokens[i + 2], 0) == "動詞"
            && f(&tokens[i + 2], 7) == "居る"
            && f(&tokens[i + 2], 5).starts_with("連用形")
            && tokens[i + 3].surface == "て"
            && f(&tokens[i + 3], 0) == "助詞"
            && f(&tokens[i + 3], 1) == "接続助詞"
            && contiguous(cur, &tokens[i + 1])
            && contiguous(&tokens[i + 1], &tokens[i + 2])
            && contiguous(&tokens[i + 2], &tokens[i + 3])
        {
            let t_n = build_token(
                cur,
                "ん",
                cur.char_range,
                cur.byte_range,
                "助動詞",
                "",
                "助動詞-ヌ",
                "終止形-撥音便",
                "ズ",
                "ず",
                "ぬ",
                "ン",
                "ズ",
            );
            let t_toi = build_token(
                &tokens[i + 1],
                "とい",
                [tokens[i + 1].char_range[0], tokens[i + 2].char_range[1]],
                [tokens[i + 1].byte_range[0], tokens[i + 2].byte_range[1]],
                "助動詞",
                "",
                "五段-カ行",
                "連用形-イ音便",
                "トク",
                "とく",
                "とく",
                "トイ",
                "トク",
            );
            out.push(t_n);
            out.push(t_toi);
            changed = true;
            i += 3;
            continue;
        }

        // P6i-split: 見ん[動詞/上一段-マ行/終止形-撥音便/見る] + とい[とく] -> 見[未然形] + ん[助動詞-ヌ]
        if i + 1 < len
            && cur.surface == "見ん"
            && f(cur, 0) == "動詞"
            && f(cur, 4) == "上一段-マ行"
            && f(cur, 5) == "終止形-撥音便"
            && f(cur, 7) == "見る"
            && contiguous(cur, &tokens[i + 1])
            && f(&tokens[i + 1], 0) == "助動詞"
            && f(&tokens[i + 1], 7) == "とく"
        {
            let mid_char = cur.char_range[0] + 1;
            let mid_byte = cur.byte_range[0] + '見'.len_utf8();
            let t_mi = build_token(
                cur,
                "見",
                [cur.char_range[0], mid_char],
                [cur.byte_range[0], mid_byte],
                "動詞",
                "非自立可能",
                "上一段-マ行",
                "未然形-一般",
                "ミル",
                "見る",
                "見る",
                "ミ",
                "ミル",
            );
            let t_n = build_token(
                cur,
                "ん",
                [mid_char, cur.char_range[1]],
                [mid_byte, cur.byte_range[1]],
                "助動詞",
                "",
                "助動詞-ヌ",
                "終止形-撥音便",
                "ズ",
                "ず",
                "ぬ",
                "ン",
                "ズ",
            );
            out.push(t_mi);
            out.push(t_n);
            changed = true;
            i += 1;
            continue;
        }

        out.push(cur.clone());
        i += 1;
    }

    for (idx, tok) in out.iter_mut().enumerate() {
        tok.index = idx;
    }

    // Pass 2: 原地字段恢复
    if crate::classical_preprocess::normalize_pass2_fields(&mut out) {
        changed = true;
    }
    let kansai_cue = has_kansai_sentence_cue(&out);
    let n = out.len();
    for idx in 0..n {
        let next_is_hen = idx + 1 < n
            && contiguous(&out[idx], &out[idx + 1])
            && f(&out[idx + 1], 0) == "助動詞"
            && matches!(f(&out[idx + 1], 4), "助動詞-ヘン" | "助動詞-ヒン");
        let next_is_hin = next_is_hen && f(&out[idx + 1], 4) == "助動詞-ヒン";

        // P2-fields: サ変/カ変否定变体前项误标恢复
        if next_is_hen {
            if out[idx].surface == "せー"
                && f(&out[idx], 0) == "動詞"
                && f(&out[idx], 4) == "サ行変格"
                && f(&out[idx], 5) == "命令形"
            {
                set_f(&mut out[idx], 5, "未然形-一般");
                changed = true;
            } else if out[idx].surface == "せ"
                && f(&out[idx], 0) == "動詞"
                && f(&out[idx], 4) == "文語サ行変格"
                && f(&out[idx], 7) == "為る"
            {
                set_f(&mut out[idx], 4, "サ行変格");
                set_f(&mut out[idx], 5, "未然形-セ");
                set_f(&mut out[idx], 10, "する");
                changed = true;
            } else if matches!(out[idx].surface.as_str(), "こー" | "こお")
                && f(&out[idx], 0) != "動詞"
            {
                let surface = out[idx].surface.clone();
                let kana = if surface == "こー" { "コー" } else { "コオ" };
                let cr = out[idx].char_range;
                let br = out[idx].byte_range;
                let tpl = out[idx].clone();
                out[idx] = build_token(
                    &tpl,
                    &surface,
                    cr,
                    br,
                    "動詞",
                    "非自立可能",
                    "カ行変格",
                    "未然形-一般",
                    "クル",
                    "来る",
                    "くる",
                    kana,
                    "クル",
                );
                changed = true;
            } else if next_is_hin && out[idx].surface == "しー" && f(&out[idx], 0) != "動詞" {
                let cr = out[idx].char_range;
                let br = out[idx].byte_range;
                let tpl = out[idx].clone();
                out[idx] = build_token(
                    &tpl,
                    "しー",
                    cr,
                    br,
                    "動詞",
                    "非自立可能",
                    "サ行変格",
                    "連用形-一般",
                    "スル",
                    "為る",
                    "する",
                    "シー",
                    "スル",
                );
                changed = true;
            } else if next_is_hin
                && ((out[idx].surface == "きい"
                    && f(&out[idx], 0) == "動詞"
                    && f(&out[idx], 7) == "聞く")
                    || (out[idx].surface == "きー" && f(&out[idx], 0) != "動詞"))
            {
                let surface = out[idx].surface.clone();
                let kana = if surface == "きー" { "キー" } else { "キイ" };
                let cr = out[idx].char_range;
                let br = out[idx].byte_range;
                let tpl = out[idx].clone();
                out[idx] = build_token(
                    &tpl,
                    &surface,
                    cr,
                    br,
                    "動詞",
                    "非自立可能",
                    "カ行変格",
                    "連用形-一般",
                    "クル",
                    "来る",
                    "くる",
                    kana,
                    "クル",
                );
                changed = true;
            } else if next_is_hin
                && out[idx].surface == "来い"
                && f(&out[idx], 0) == "動詞"
                && f(&out[idx], 4) == "カ行変格"
                && f(&out[idx], 5) == "命令形"
            {
                set_f(&mut out[idx], 5, "連用形-一般");
                changed = true;
            }
        }

        // P3: 五段ワ行ウ音便活用形恢复（CWJ/CSJ 将 買うて/買うたり/違うた/払うて 等标为終止形/連体形）
        if idx + 1 < n
            && f(&out[idx], 0) == "動詞"
            && f(&out[idx], 4) == "五段-ワア行"
            && out[idx].surface.ends_with('う')
            && matches!(f(&out[idx], 5), "終止形-一般" | "連体形-一般")
            && contiguous(&out[idx], &out[idx + 1])
        {
            let next = &out[idx + 1];
            let followed_by_te_ta_aux = (f(next, 0) == "助詞"
                && f(next, 1) == "接続助詞"
                && next.surface == "て")
                || (f(next, 0) == "助動詞" && f(next, 4) == "助動詞-タ")
                || (f(next, 0) == "助詞" && f(next, 1) == "副助詞" && next.surface == "たり")
                || (f(next, 0) == "助動詞"
                    && matches!(f(next, 7), "てる" | "とる" | "とく" | "ちゃう"));
            if followed_by_te_ta_aux {
                set_f(&mut out[idx], 5, "連用形-ウ音便");
                changed = true;
            }
        }

        // P4b: 冷とう[名詞/冷凍] + 成る/て/ない -> 冷たい[形容詞/連用形-ウ音便]
        if idx + 1 < n
            && out[idx].surface == "冷とう"
            && f(&out[idx], 0) == "名詞"
            && f(&out[idx], 7) == "冷凍"
            && contiguous(&out[idx], &out[idx + 1])
        {
            let next = &out[idx + 1];
            let ok = (f(next, 0) == "動詞" && matches!(f(next, 7), "成る" | "なる"))
                || (f(next, 0) == "助詞" && f(next, 1) == "接続助詞" && next.surface == "て")
                || (f(next, 0) == "形容詞" && matches!(f(next, 7), "無い" | "ない"));
            if ok {
                let cr = out[idx].char_range;
                let br = out[idx].byte_range;
                let tpl = out[idx].clone();
                out[idx] = build_token(
                    &tpl,
                    "冷とう",
                    cr,
                    br,
                    "形容詞",
                    "一般",
                    "形容詞",
                    "連用形-ウ音便",
                    "ツメタイ",
                    "冷たい",
                    "冷たい",
                    "ツメトウ",
                    "ツメタイ",
                );
                changed = true;
            }
        }

        // P6b: CSJ 句末「名詞/代名詞/形状詞/準体助詞 + や[助詞/終助詞]」恢复为 助動詞-ヤ；
        // 以及 CWJ「名詞/代名詞/形状詞 + や[助詞/副助詞] + あら[有る/未然形] + へん/ん」恢复为 助動詞-ヤ
        if idx > 0
            && out[idx].surface == "や"
            && f(&out[idx], 0) == "助詞"
            && contiguous(&out[idx - 1], &out[idx])
        {
            let prev = &out[idx - 1];
            let prev_is_predicable = matches!(f(prev, 0), "名詞" | "代名詞" | "形状詞")
                || (f(prev, 0) == "助詞"
                    && f(prev, 1) == "準体助詞"
                    && matches!(prev.surface.as_str(), "ん" | "の"));
            let csj_final_ya = f(&out[idx], 1) == "終助詞" && is_clause_end(&out, idx + 1);
            let cwj_ya_arahen = f(&out[idx], 1) == "副助詞"
                && idx + 2 < n
                && contiguous(&out[idx], &out[idx + 1])
                && contiguous(&out[idx + 1], &out[idx + 2])
                && out[idx + 1].surface == "あら"
                && f(&out[idx + 1], 0) == "動詞"
                && f(&out[idx + 1], 7) == "有る"
                && f(&out[idx + 2], 0) == "助動詞"
                && matches!(f(&out[idx + 2], 4), "助動詞-ヘン" | "助動詞-ヒン" | "助動詞-ヌ");
            if prev_is_predicable && (csj_final_ya || cwj_ya_arahen) {
                let cr = out[idx].char_range;
                let br = out[idx].byte_range;
                let tpl = out[idx].clone();
                out[idx] = build_token(
                    &tpl,
                    "や",
                    cr,
                    br,
                    "助動詞",
                    "",
                    "助動詞-ヤ",
                    "終止形-一般",
                    "ヤ",
                    "や",
                    "や",
                    "ヤ",
                    "ヤ",
                );
                changed = true;
            }
        }

        // P6c: CWJ 句末「用言/助動詞(終止形/連体形) + で[助詞/接続助詞/て]」恢复为关西告知終助詞「で」
        if idx > 0
            && out[idx].surface == "で"
            && f(&out[idx], 0) == "助詞"
            && f(&out[idx], 1) == "接続助詞"
            && f(&out[idx], 7) == "て"
            && contiguous(&out[idx - 1], &out[idx])
            && is_sentence_end(&out, idx + 1)
        {
            let prev = &out[idx - 1];
            let prev_terminal = matches!(f(prev, 0), "動詞" | "形容詞" | "助動詞")
                && (f(prev, 5).starts_with("終止形") || f(prev, 5).starts_with("連体形"));
            if prev_terminal {
                set_f(&mut out[idx], 1, "終助詞");
                set_f(&mut out[idx], 6, "デ");
                set_f(&mut out[idx], 7, "で");
                set_f(&mut out[idx], 10, "で");
                changed = true;
            }
        }

        // P6d: CWJ 非句首「ええ[感動詞]」+ 句末助詞(で/わ/やん/やろ/か/な/ね/よ) -> 形容詞「良い」
        if idx > 0
            && out[idx].surface == "ええ"
            && f(&out[idx], 0) == "感動詞"
            && f(&out[idx - 1], 0) != "補助記号"
            && idx + 1 < n
            && contiguous(&out[idx], &out[idx + 1])
        {
            let next_surf = out[idx + 1].surface.as_str();
            let next_is_de = next_surf == "で";
            let next_pos = f(&out[idx + 1], 0);
            let kansai_ending = matches!(next_surf, "で" | "わ" | "やん" | "やろ" | "か" | "な" | "ね" | "よ")
                && matches!(next_pos, "助詞" | "助動詞")
                && is_clause_end(&out, idx + 2);
            if kansai_ending {
                let cr = out[idx].char_range;
                let br = out[idx].byte_range;
                let tpl = out[idx].clone();
                out[idx] = build_token(
                    &tpl,
                    "ええ",
                    cr,
                    br,
                    "形容詞",
                    "非自立可能",
                    "形容詞",
                    "終止形-一般",
                    "ヨイ",
                    "良い",
                    "よい",
                    "エエ",
                    "ヨイ",
                );
                if next_is_de && f(&out[idx + 1], 0) == "助詞" && f(&out[idx + 1], 1) == "格助詞" {
                    set_f(&mut out[idx + 1], 1, "終助詞");
                }
                changed = true;
            }
        }

        // P6e: CWJ「て/で[接続助詞] + もう[副詞] + た/たら/たり」-> もう[動詞-非自立可能/仕舞う/ウ音便]
        if idx > 0
            && idx + 1 < n
            && out[idx].surface == "もう"
            && f(&out[idx], 0) == "副詞"
            && contiguous(&out[idx - 1], &out[idx])
            && contiguous(&out[idx], &out[idx + 1])
            && f(&out[idx - 1], 0) == "助詞"
            && f(&out[idx - 1], 1) == "接続助詞"
            && matches!(out[idx - 1].surface.as_str(), "て" | "で")
            && ((f(&out[idx + 1], 0) == "助動詞" && f(&out[idx + 1], 4) == "助動詞-タ")
                || (f(&out[idx + 1], 0) == "助詞" && out[idx + 1].surface == "たり"))
        {
            let cr = out[idx].char_range;
            let br = out[idx].byte_range;
            let tpl = out[idx].clone();
            out[idx] = build_token(
                &tpl,
                "もう",
                cr,
                br,
                "動詞",
                "非自立可能",
                "五段-ワア行",
                "連用形-ウ音便",
                "シマウ",
                "仕舞う",
                "まう",
                "モウ",
                "マウ",
            );
            changed = true;
        }

        // P6j: CWJ「て/で[接続助詞] + まっ[動詞/待つ] + た/たら/たり」（纯平假名「まっ」）
        // 在无意识/关西语境下恢复为「仕舞う(まう)」
        if idx > 0
            && idx + 1 < n
            && out[idx].surface == "まっ"
            && f(&out[idx], 0) == "動詞"
            && f(&out[idx], 7) == "待つ"
            && contiguous(&out[idx - 1], &out[idx])
            && contiguous(&out[idx], &out[idx + 1])
            && f(&out[idx - 1], 0) == "助詞"
            && f(&out[idx - 1], 1) == "接続助詞"
            && matches!(out[idx - 1].surface.as_str(), "て" | "で")
            && ((f(&out[idx + 1], 0) == "助動詞" && f(&out[idx + 1], 4) == "助動詞-タ")
                || (f(&out[idx + 1], 0) == "助詞" && out[idx + 1].surface == "たり"))
        {
            let prev_verb_cue = idx >= 2
                && f(&out[idx - 2], 0) == "動詞"
                && matches!(
                    f(&out[idx - 2], 7),
                    "忘れる"
                        | "死ぬ"
                        | "食べる"
                        | "言う"
                        | "読む"
                        | "飲む"
                        | "落ちる"
                        | "落とす"
                        | "壊れる"
                        | "壊す"
                        | "消える"
                        | "寝る"
                        | "泣く"
                        | "笑う"
                        | "買う"
                        | "使う"
                        | "負ける"
                        | "間違える"
                        | "遅れる"
                );
            let sentence_cue = kansai_cue
                || out
                    .iter()
                    .any(|t| matches!(t.surface.as_str(), "うっかり" | "つい" | "全部" | "もう"));
            if prev_verb_cue && sentence_cue {
                let cr = out[idx].char_range;
                let br = out[idx].byte_range;
                let tpl = out[idx].clone();
                out[idx] = build_token(
                    &tpl,
                    "まっ",
                    cr,
                    br,
                    "動詞",
                    "非自立可能",
                    "五段-ワア行",
                    "連用形-促音便",
                    "シマウ",
                    "仕舞う",
                    "まう",
                    "マッ",
                    "マウ",
                );
                changed = true;
            }
        }

        // P6f: CWJ 受控恢复「やっ/やろう[動詞/遣る]」->「助動詞-ヤ」（保护 ゲームやった/勉強やろう/明日やろう）
        if idx > 0
            && f(&out[idx], 0) == "動詞"
            && f(&out[idx], 7) == "遣る"
            && contiguous(&out[idx - 1], &out[idx])
            && !has_clause_wo_before(&out, idx)
        {
            let is_ya_past = out[idx].surface == "やっ"
                && idx + 1 < n
                && contiguous(&out[idx], &out[idx + 1])
                && ((f(&out[idx + 1], 0) == "助動詞" && f(&out[idx + 1], 4) == "助動詞-タ")
                    || (f(&out[idx + 1], 0) == "助詞" && out[idx + 1].surface == "たり")
                    || (f(&out[idx + 1], 0) == "助動詞" && out[idx + 1].surface == "たり"));
            let is_ya_vol = out[idx].surface == "やろう" && f(&out[idx], 5) == "意志推量形";
            if is_ya_past || is_ya_vol {
                let prev = &out[idx - 1];
                let safe_prev = f(prev, 0) == "形状詞"
                    || (f(prev, 0) == "助詞" && f(prev, 1) == "準体助詞")
                    || (is_ya_vol
                        && matches!(f(prev, 0), "動詞" | "形容詞" | "助動詞")
                        && (f(prev, 5).starts_with("終止形") || f(prev, 5).starts_with("連体形")))
                    || (f(prev, 0) == "名詞" && is_non_action_copula_noun(&prev.surface))
                    || (prev.surface == "晴れ"
                        && f(prev, 0) == "動詞"
                        && f(prev, 7) == "晴れる"
                        && idx + 1 < n
                        && out[idx + 1].surface == "たり");
                if safe_prev {
                    // 若「晴れ」被 CWJ 标为动词连用形且处于「雨やったり晴れやったり」，恢复「晴れ」为名词
                    if prev.surface == "晴れ" && f(prev, 0) == "動詞" {
                        let pcr = out[idx - 1].char_range;
                        let pbr = out[idx - 1].byte_range;
                        let ptpl = out[idx - 1].clone();
                        out[idx - 1] = build_token(
                            &ptpl,
                            "晴れ",
                            pcr,
                            pbr,
                            "名詞",
                            "普通名詞",
                            "",
                            "",
                            "ハレ",
                            "晴れ",
                            "晴れ",
                            "ハレ",
                            "ハレ",
                        );
                    }
                    let surface = out[idx].surface.clone();
                    let cr = out[idx].char_range;
                    let br = out[idx].byte_range;
                    let tpl = out[idx].clone();
                    out[idx] = build_token(
                        &tpl,
                        &surface,
                        cr,
                        br,
                        "助動詞",
                        "",
                        "助動詞-ヤ",
                        if is_ya_vol { "意志推量形" } else { "連用形-促音便" },
                        "ヤ",
                        "や",
                        "や",
                        if is_ya_vol { "ヤロウ" } else { "ヤッ" },
                        "ヤ",
                    );
                    // CSJ「雨やったり晴れやったり」中第二个「たり」若被标为文语完了，统一为副助词「たり」
                    if is_ya_past
                        && idx + 1 < n
                        && out[idx + 1].surface == "たり"
                        && f(&out[idx + 1], 4).starts_with("文語助動詞-タリ")
                    {
                        let ncr = out[idx + 1].char_range;
                        let nbr = out[idx + 1].byte_range;
                        let ntpl = out[idx + 1].clone();
                        out[idx + 1] = build_token(
                            &ntpl,
                            "たり",
                            ncr,
                            nbr,
                            "助詞",
                            "副助詞",
                            "",
                            "",
                            "タリ",
                            "たり",
                            "たり",
                            "タリ",
                            "タリ",
                        );
                    }
                    changed = true;
                }
            }
        }

        // P6g: CSJ 非动词后的「ちゃう[助動詞]」恢复为关西动词「違う(ちゃう)」
        if f(&out[idx], 0) == "助動詞" && f(&out[idx], 7) == "ちゃう" && f(&out[idx], 4) == "五段-ワア行"
        {
            let preceded_by_verb_cont = idx > 0
                && contiguous(&out[idx - 1], &out[idx])
                && matches!(f(&out[idx - 1], 0), "動詞" | "助動詞")
                && f(&out[idx - 1], 5).starts_with("連用形");
            if !preceded_by_verb_cont {
                set_f(&mut out[idx], 0, "動詞");
                set_f(&mut out[idx], 1, "一般");
                set_f(&mut out[idx], 6, "チガウ");
                set_f(&mut out[idx], 7, "違う");
                changed = true;
            }
        }

        // P6h-field: CWJ 关西否定语境下「かなわ/わから/しら/あか + ん[文語助動詞-ム]」恢复为否定「助動詞-ヌ」
        if idx > 0
            && out[idx].surface == "ん"
            && f(&out[idx], 0) == "助動詞"
            && f(&out[idx], 4) == "文語助動詞-ム"
            && contiguous(&out[idx - 1], &out[idx])
            && f(&out[idx - 1], 0) == "動詞"
            && f(&out[idx - 1], 5).starts_with("未然形")
            && matches!(
                f(&out[idx - 1], 7),
                "敵う" | "分かる" | "知る" | "明く" | "出来る" | "できる"
            )
            && kansai_cue
            && !out
                .get(idx + 1)
                .is_some_and(|next| matches!(next.surface.as_str(), "と" | "ばかり"))
        {
            set_f(&mut out[idx], 4, "助動詞-ヌ");
            set_f(&mut out[idx], 6, "ズ");
            set_f(&mut out[idx], 7, "ず");
            set_f(&mut out[idx], 10, "ぬ");
            changed = true;
        }
    }

    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(tokens)
    }
}

/// 就地归一化 `SourceAnalysis` 的词元列表，并同步更新 `runs` 的 `token_range`。
pub fn normalize_source_analysis(source: &mut SourceAnalysis) {
    let normalized = normalize_source_tokens(&source.tokens);
    if let Cow::Owned(tokens) = normalized {
        source.tokens = tokens;
        if source.runs.len() == 1 {
            source.runs[0].token_range = [0, source.tokens.len()];
        } else {
            for run in &mut source.runs {
                let start = source
                    .tokens
                    .partition_point(|t| t.char_range[0] < run.char_range[0]);
                let end = source
                    .tokens
                    .partition_point(|t| t.char_range[1] <= run.char_range[1]);
                run.token_range = [start, end];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(
        index: usize,
        surface: &str,
        char_range: [usize; 2],
        byte_range: [usize; 2],
        pos1: &str,
        pos2: &str,
        ctype: &str,
        cform: &str,
        lemma: &str,
        base: &str,
    ) -> ProviderToken {
        let tpl = ProviderToken {
            index,
            surface: surface.into(),
            char_range,
            byte_range,
            lexicon_type: "system".into(),
            left_id: 0,
            right_id: 0,
            word_cost: 0,
            total_cost: 0,
            raw_feature: String::new(),
            fields: Vec::new(),
        };
        build_token(
            &tpl, surface, char_range, byte_range, pos1, pos2, ctype, cform, "", lemma, base, "",
            "",
        )
    }

    #[test]
    fn splits_kakahen_and_is_idempotent() {
        let tokens = vec![
            mk(0, "書かへ", [0, 3], [0, 9], "動詞", "一般", "下一段-ア行", "未然形-一般", "書き替える", "書かへる"),
            mk(1, "ん", [3, 4], [9, 12], "助動詞", "", "助動詞-ヌ", "終止形-撥音便", "ず", "ぬ"),
        ];
        let once = normalize_source_tokens(&tokens);
        assert_eq!(once.len(), 2);
        assert_eq!(once[0].surface, "書か");
        assert_eq!(once[0].char_range, [0, 2]);
        assert_eq!(f(&once[0], 7), "書く");
        assert_eq!(once[1].surface, "へん");
        assert_eq!(once[1].char_range, [2, 4]);
        assert_eq!(f(&once[1], 4), "助動詞-ヘン");
        let twice = normalize_source_tokens(&once);
        assert!(matches!(twice, Cow::Borrowed(_)));
    }

    #[test]
    fn splits_shirounatta_into_adj_and_naru() {
        let tokens = vec![
            mk(0, "白", [0, 1], [0, 3], "名詞", "普通名詞", "", "", "白", "白"),
            mk(1, "うなっ", [1, 4], [3, 12], "動詞", "一般", "五段-ラ行", "連用形-促音便", "唸る", "うなる"),
            mk(2, "た", [4, 5], [12, 15], "助動詞", "", "助動詞-タ", "終止形-一般", "た", "た"),
        ];
        let fixed = normalize_source_tokens(&tokens);
        assert_eq!(fixed[0].surface, "白う");
        assert_eq!(fixed[0].char_range, [0, 2]);
        assert_eq!(f(&fixed[0], 0), "形容詞");
        assert_eq!(f(&fixed[0], 7), "白い");
        assert_eq!(fixed[1].surface, "なっ");
        assert_eq!(fixed[1].char_range, [2, 4]);
        assert_eq!(f(&fixed[1], 7), "成る");
    }

    #[test]
    fn splits_intransitive_netoru_but_protects_transitive_wo() {
        let intrans = vec![
            mk(0, "部屋", [0, 2], [0, 6], "名詞", "普通名詞", "", "", "部屋", "部屋"),
            mk(1, "で", [2, 3], [6, 9], "助詞", "格助詞", "", "", "で", "で"),
            mk(2, "寝とる", [3, 6], [9, 18], "動詞", "一般", "五段-ラ行", "終止形-一般", "寝取る", "寝とる"),
        ];
        let fixed = normalize_source_tokens(&intrans);
        assert_eq!(fixed.len(), 4);
        assert_eq!(fixed[2].surface, "寝");
        assert_eq!(fixed[3].surface, "とる");
        assert_eq!(f(&fixed[3], 0), "助動詞");

        let trans = vec![
            mk(0, "彼女", [0, 2], [0, 6], "代名詞", "", "", "", "彼女", "彼女"),
            mk(1, "を", [2, 3], [6, 9], "助詞", "格助詞", "", "", "を", "を"),
            mk(2, "寝とる", [3, 6], [9, 18], "動詞", "一般", "五段-ラ行", "終止形-一般", "寝取る", "寝とる"),
        ];
        let kept = normalize_source_tokens(&trans);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[2].surface, "寝とる");
    }

    #[test]
    fn restores_godan_wa_u_onbin_before_te_ta_toru() {
        let tokens = vec![
            mk(0, "買う", [0, 2], [0, 6], "動詞", "一般", "五段-ワア行", "終止形-一般", "買う", "買う"),
            mk(1, "て", [2, 3], [6, 9], "助詞", "接続助詞", "", "", "て", "て"),
        ];
        let fixed = normalize_source_tokens(&tokens);
        assert_eq!(f(&fixed[0], 5), "連用形-ウ音便");
    }

    #[test]
    fn protects_standard_yaru_expressions() {
        let tokens = vec![
            mk(0, "勉強", [0, 2], [0, 6], "名詞", "普通名詞", "", "", "勉強", "勉強"),
            mk(1, "やろう", [2, 5], [6, 15], "動詞", "非自立可能", "五段-ラ行", "意志推量形", "遣る", "やる"),
        ];
        let kept = normalize_source_tokens(&tokens);
        assert_eq!(f(&kept[1], 0), "動詞");
        assert_eq!(f(&kept[1], 7), "遣る");
    }
}
