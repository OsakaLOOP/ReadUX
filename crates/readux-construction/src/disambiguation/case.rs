use super::*;

/// 在独立格关系进入消歧前检查原句。复合标记可能占据整个目标区间，
/// 也可能只圈出首个助词，因此右侧从助词本身结束的位置开始。
pub fn case_suppression(
    entry: &str,
    range: [usize; 2],
    sentence: &SentenceInput,
) -> Option<&'static str> {
    use crate::phrase::UdPos;
    let marker = match entry.strip_prefix("relation.case.")? {
        "ni" => "に",
        "to" => "と",
        "mo" => "も",
        "ha" => "は",
        "ga" => "が",
        "de" => "で",
        "kara" => "から",
        "yori" => "より",
        _ => return None,
    };
    let tokens = &sentence.tokens;
    let i = tokens.partition_point(|t| t.char_range[0] < range[0]);
    let first = tokens.get(i)?;
    if first.char_range[0] != range[0] || !first.surface.starts_with(marker) {
        return None;
    }
    let before = &tokens[..i];
    let after = &tokens[i + 1..];
    let text = |ts: &[InputToken]| ts.iter().map(|t| t.surface.as_str()).collect::<String>();
    let left = text(&before[i.saturating_sub(24)..]);
    let right = format!(
        "{}{}",
        &first.surface[marker.len()..],
        text(&after[..after.len().min(32)])
    );
    let prev = before.last().map_or("", |t| t.surface.as_str());
    let next = after.first().map_or("", |t| t.surface.as_str());
    let starts = |forms: &[&str]| forms.iter().any(|s| right.starts_with(s));
    let ends = |forms: &[&str]| forms.iter().any(|s| left.ends_with(s));
    let initial = |word: &str| {
        left.strip_suffix(word).is_some_and(|prefix| {
            prefix
                .trim_end()
                .chars()
                .next_back()
                .is_none_or(|c| "「『。！？（".contains(c))
        })
    };
    let preceding = |pos: UdPos| before.last().is_some_and(|t| t.upos == pos as u8);
    let following = |pos: UdPos| after.first().is_some_and(|t| t.upos == pos as u8);
    let nominal = preceding(UdPos::Noun) || preceding(UdPos::Propn) || ends(&["さ", "）", "」"]);
    match marker {
        "に" => {
            if starts(&[
                "対し",
                "対する",
                "対して",
                "関し",
                "関する",
                "依り",
                "依れば",
                "依ると",
                "依らず",
                "より",
                "よって",
                "よれば",
                "よると",
                "於て",
                "於いて",
                "おいて",
                "基いて",
                "基づい",
                "基づく",
                "従って",
                "従つて",
                "反して",
                "際し",
                "際して",
                "限らず",
                "限る",
                "加えて",
                "加え、",
                "してみれば",
                "すぎな",
                "過ぎな",
                "過ぎぬ",
                "すぎません",
                "過ぎません",
            ]) && !starts(&["基いてい", "基づいてい"])
                || starts(&["あっては"]) && !matches!(prev, "上" | "下" | "中" | "内" | "外")
                || ends(&["を中心", "ととも", "と共", "じゃなし", "ではなし"])
                || matches!(prev, "他" | "ほか")
                    && before
                        .iter()
                        .rev()
                        .nth(1)
                        .is_some_and(|t| t.surface == "の")
                || (starts(&["つけて", "付けて"]) && matches!(prev, "何事" | "万事" | "何"))
            {
                return Some("case.compound");
            }
            if starts(&["なる", "なっ", "なり", "なら", "なれ", "成る"])
                && before
                    .iter()
                    .rev()
                    .take(4)
                    .take_while(|t| {
                        ![UdPos::Adp, UdPos::Punct, UdPos::Aux]
                            .iter()
                            .any(|p| t.upos == *p as u8)
                    })
                    .any(|t| matches!(t.surface.as_str(), "御" | "お" | "ご"))
                && (preceding(UdPos::Verb) || ends(&["り", "し", "み", "き", "い", "れ"]))
            {
                return Some("case.honorific");
            }
            if matches!(
                prev,
                "並び" | "並" | "ならび" | "おまけ" | "代り" | "代わり"
            ) || (initial("同時") && next == "、")
            {
                return Some("case.connective");
            }
            if ends(&["なこと", "な事", "いこと", "い事"])
                && !starts(&["なる", "なっ", "する", "し", "ついて"])
                && (next == "、" || ends(&["不思議な事", "不思議なこと", "幸いなこと"]))
                || ends(&["思う", "察する", "考える", "代える"])
                    && preceding(UdPos::Verb)
                    && !starts(&["は", "も", "足る", "至", "過ぎ"])
            {
                return Some("case.comment");
            }
            if matches!(
                prev,
                "本当"
                    | "ほんと"
                    | "ほんとう"
                    | "絶対"
                    | "すぐ"
                    | "直ぐ"
                    | "一向"
                    | "まさか"
                    | "まこと"
                    | "誠"
                    | "とっさ"
                    | "咄嗟"
                    | "さすが"
                    | "流石"
                    | "互い"
                    | "互"
                    | "いまだ"
                    | "未だ"
                    | "常"
                    | "つね"
                    | "真"
                    | "一般"
                    | "大体"
                    | "ただ"
                    | "仮り"
                    | "仮"
                    | "割合"
                    | "中々"
                    | "実際"
                    | "次第"
                    | "徐々"
                    | "ついで"
                    | "永久"
            ) && !starts(&[
                "なる",
                "なっ",
                "なり",
                "する",
                "しよう",
                "向け",
                "ある",
                "あり",
            ]) || ends(&["それなり", "お互い", "御互", "すで", "既"])
            {
                return Some("case.adverb");
            }
            if nominal
                && following(UdPos::Noun)
                && after.get(1).is_some_and(|t| t.surface == "を")
                && starts_with_wearing_verb(&after[2..])
            {
                return Some("case.coordination");
            }
        }
        "と" => {
            // 言说动词接续条件、原因或句末语气时，单独的引用格仍然成立。
            let attributive = after.get(1).is_some_and(|t| {
                [UdPos::Noun, UdPos::Propn, UdPos::Adj]
                    .iter()
                    .any(|pos| t.upos == *pos as u8)
                    || matches!(t.surface.as_str(), "の" | "よう" | "ふう" | "ぐらい" | "くらい")
            });
            let continuation = after.get(1).map(|t| t.surface.as_str());
            if matches!(next, "いう" | "言う" | "云う" | "謂う")
                && (attributive
                    || nominal && continuation == Some("と")
                    || range[1] > range[0] + 1
                        && matches!(continuation, Some("が" | "から" | "て" | "、"))
                        && next == "いう")
                || starts(&["いった", "云った", "言った"])
                    && (prev == "、" || starts(&["いったこと", "いったもの", "いった例"]))
            {
                return Some("case.to_iu");
            }
            if initial("それ") && !following(UdPos::Verb) {
                return Some("case.connective");
            }
            if matches!(prev, "自然" | "あれこれ" | "彼此" | "次々" | "続々")
                || ends(&[
                    "彼れ此れ",
                    "日一日",
                    "年一年",
                    "いずれなり",
                    "何なり",
                    "／″＼",
                    "ーっ",
                ])
                || prev == "何" && starts(&["なき", "なく", "その", "致し", "しても"])
                || next == "なく" && (left.contains("となく") || ends(&["誰かれ", "誰彼"]))
            {
                return Some("case.adverb");
            }
            if starts(&["──", "━━"]) {
                return Some("case.index");
            }
            let paired = before.iter().rev().take(24).enumerate().any(|(k, t)| {
                t.surface == "と"
                    && t.upos == UdPos::Adp as u8
                    && k > 0
                    && i > k + 1
                    && before[i - k - 2].upos != UdPos::Verb as u8
                    && !before[i - k..].iter().any(|t| t.surface == "は")
                    && !matches!(before[i - k - 2].surface.as_str(), "など" | "なんて")
                    && !matches!(
                        before[i - k].surface.as_str(),
                        "いう" | "云う" | "言う" | "いっ" | "する" | "し"
                    )
            });
            let list_end = ["とに", "とが", "とは", "との", "とで", "と、"]
                .iter()
                .any(|s| right.contains(s));
            let suffix = prev.chars().last();
            let parallel_nouns = after.iter().take(6).enumerate().any(|(j, t)| {
                matches!(t.surface.as_str(), "が" | "は" | "に" | "の")
                    && j > 0
                    && !after[..j].iter().any(|u| u.upos == UdPos::Adp as u8)
                    && (suffix == after[j - 1].surface.chars().last()
                        || matches!(
                            (prev, after[j - 1].surface.as_str()),
                            ("生まれ", "育ち") | ("性", "さ") | ("さ", "性")
                        ))
            });
            if nominal
                && (paired
                    && (matches!(next, "で" | "、" | "に" | "あっ")
                        || starts(&["二つ", "三つ", "四つ"])
                        || after.windows(2).take(10).any(|w| {
                            w[0].surface == "と" && matches!(w[1].surface.as_str(), "に" | "が")
                        }))
                    || next == "、"
                        && (list_end && prev.ends_with('さ')
                            || right.contains("いずれも")
                            || right.contains("に分かれ")
                            || prev == "こと"
                            || suffix.is_some_and(|c| {
                                right.contains(&format!("{c}と"))
                                    || right.contains(&format!("{c}に"))
                                    || right.contains(&format!("{c}は"))
                            }))
                    || parallel_nouns
                    || matches!(prev, "年" | "月" | "日" | "時間")
                        && (next == "少し" || left.contains('、') && starts(&["過ぎ", "経っ"]))
                    || preceding(UdPos::Propn)
                        && left.contains('、')
                        && starts(&["移り", "巡り", "回り"])
                    || following(UdPos::Verb)
                        && left.contains("した")
                        && right.contains("れた")
                        && right.contains("らは"))
                || preceding(UdPos::Sym) && following(UdPos::Sym)
                || following(UdPos::Propn) && right.contains("のカップリング")
            {
                return Some("case.coordination");
            }
        }
        "も" if ends(&["けれど", "けど", "ながら", "つつ"])
            || prev == "で"
                && (preceding(UdPos::Aux) && right.contains("でも") || next == "、") =>
        {
            return Some("case.connective")
        }
        "も" if ends(&[
            "いかに",
            "如何に",
            "もし",
            "若し",
            "あくまで",
            "かりそめに",
            "仮に",
        ]) || prev == "こと" && starts(&["なげ", "無げ"]) =>
        {
            return Some("case.adverb")
        }
        "で" if initial("そこ")
            && !sentence.prev_sentence.as_deref().is_some_and(|s| {
                let topic = s.trim_end_matches(['。', 'さ', 'だ', 'よ', 'ね']);
                ["所", "場所", "地点", "町", "村", "市"]
                    .iter()
                    .any(|x| topic.ends_with(x))
                    || topic
                        .chars()
                        .last()
                        .is_some_and(|c| ('ァ'..='ヶ').contains(&c))
                        && starts(&["地方", "地元", "現地", "住民"])
            })
            || prev == "そこ" && next == "、"
            || prev == "一方" && next == "、"
            || initial("そのうえ")
            || initial("その上") =>
        {
            return Some("case.connective")
        }
        "で" if next == "かけ"
            && preceding(UdPos::Noun)
            && before.iter().rev().take(4).any(|t| t.surface == "へ") =>
        {
            return Some("case.lexical_verb")
        }
        "から"
            if matches!(prev, "て" | "で") && preceding(UdPos::Sconj)
                || starts(&["見て"])
                    && !starts(&["見てた", "見てい", "見てる", "見ても", "見てく"])
                || starts(&["見ると", "言えば", "云えば", "いえば", "すると"]) =>
        {
            return Some("case.compound")
        }
        "が" if prev == next
            && preceding(UdPos::Num)
            && right
                .strip_prefix(prev)
                .is_some_and(|s| s.starts_with("まで")) =>
        {
            return Some("case.idiom")
        }
        "は" if prev == "の"
            && before.iter().rev().nth(1).is_some_and(|t| {
                [UdPos::Verb, UdPos::Aux, UdPos::Adj]
                    .iter()
                    .any(|p| t.upos == *p as u8)
            }) =>
        {
            return Some("case.nominalization")
        }
        "より" if ends(&["という", "っていう", "と云う", "と言う"]) => {
            return Some("case.compound")
        }
        "より"
            if initial("それ")
                && (starts(&["か、", "どうせ", "何", "お前", "おめえ", "君"])
                    || following(UdPos::Propn) && right.contains("さん、")) =>
        {
            return Some("case.connective")
        }
        "より"
            if preceding(UdPos::Adv) || left.contains("よりも") && starts(&["先", "後", "前"]) =>
        {
            return Some("case.degree")
        }
        _ => {}
    }
    None
}

fn starts_with_wearing_verb(tokens: &[InputToken]) -> bool {
    tokens
        .first()
        .is_some_and(|t| matches!(t.surface.as_str(), "履い" | "はい" | "穿い" | "着" | "被っ"))
}
