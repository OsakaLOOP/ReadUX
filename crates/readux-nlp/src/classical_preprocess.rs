//! 文言カリ活用、历史假名遣いハ行四段动词及礼貌强调否定「やしません」的词法预处理修复。

use super::dialect_preprocess::{build_token, contiguous, f, set_f};
use crate::model::ProviderToken;

/// 快速检测是否可能命中本模块的预处理规则，避免常规现代语文本产生多余分配。
pub(crate) fn may_need_classical_or_emphatic_normalization(t: &ProviderToken) -> bool {
    matches!(f(t, 7), "やんす" | "然る" | "借りる")
        || matches!(t.surface.as_str(), "は" | "はん" | "はむ" | "はず")
        || t.surface.ends_with("はん")
}

/// 受控文言形容词カリ活用词干映射表：(现代词典形, 古典终止形, 读法, 是否シク活用)。
fn classical_kari_stem(
    stem: &str,
    is_shiku: bool,
) -> Option<(&'static str, &'static str, &'static str)> {
    if is_shiku {
        match stem {
            "険" => Some(("険しい", "険し", "ケワシイ")),
            "悲" => Some(("悲しい", "悲し", "カナシイ")),
            "優" => Some(("優しい", "優し", "ヤサシイ")),
            "激" => Some(("激しい", "激し", "ハゲシイ")),
            "烈" => Some(("烈しい", "烈し", "ハゲシイ")),
            "楽" => Some(("楽しい", "楽し", "タノシイ")),
            "寂" => Some(("寂しい", "寂し", "サビシイ")),
            "淋" => Some(("淋しい", "淋し", "サビシイ")),
            "苦" => Some(("苦しい", "苦し", "クルシイ")),
            "嬉" => Some(("嬉しい", "嬉し", "ウレシイ")),
            "恐ろ" => Some(("恐ろしい", "恐ろし", "オソロシイ")),
            "珍" => Some(("珍しい", "珍し", "メズラシイ")),
            "親" => Some(("親しい", "親し", "シタシイ")),
            "新" => Some(("新しい", "新し", "アタラシイ")),
            "正" => Some(("正しい", "正し", "タダシイ")),
            "厳" => Some(("厳しい", "厳し", "キビシイ")),
            "怪" => Some(("怪しい", "怪し", "アヤシイ")),
            "妖" => Some(("妖しい", "妖し", "アヤシイ")),
            "恥ずか" => Some(("恥ずかしい", "恥ずかし", "ハズカシイ")),
            "懐か" => Some(("懐かしい", "懐かし", "ナツカシイ")),
            "恋" => Some(("恋しい", "恋し", "コイシイ")),
            "惜" => Some(("惜しい", "惜し", "オシイ")),
            "欲" => Some(("欲しい", "欲し", "ホシイ")),
            "涼" => Some(("涼しい", "涼し", "スズシイ")),
            "貧" => Some(("貧しい", "貧し", "マズシイ")),
            "忙" => Some(("忙しい", "忙し", "イソガシイ")),
            "等" => Some(("等しい", "等し", "ヒトシイ")),
            "詳" => Some(("詳しい", "詳し", "クワシイ")),
            "虚" => Some(("虚しい", "虚し", "ムナシイ")),
            "空" => Some(("空しい", "空し", "ムナシイ")),
            "乏" => Some(("乏しい", "乏し", "トボシイ")),
            "騒が" => Some(("騒がしい", "騒がし", "サワガシイ")),
            "輝か" => Some(("輝かしい", "輝かし", "カガヤカシイ")),
            "素晴ら" => Some(("素晴らしい", "素晴らし", "スバラシイ")),
            "勇ま" => Some(("勇ましい", "勇まし", "イサマシイ")),
            "痛ま" => Some(("痛ましい", "痛まし", "イタマシイ")),
            "久" => Some(("久しい", "久し", "ヒサシイ")),
            "卑" => Some(("卑しい", "卑し", "イヤシイ")),
            "賤" => Some(("賤しい", "賤し", "イヤシイ")),
            "著" => Some(("著しい", "著し", "イチジルシイ")),
            "夥" => Some(("夥しい", "夥し", "オビタダシイ")),
            "美" => Some(("美しい", "美し", "ウツクシイ")),
            "悪" => Some(("悪しい", "悪し", "アシイ")),
            _ => None,
        }
    } else {
        match stem {
            "多" => Some(("多い", "多し", "オオイ")),
            "少な" => Some(("少ない", "少なし", "スクナイ")),
            "大き" => Some(("大きい", "大きし", "オオキイ")),
            "小さ" => Some(("小さい", "小さし", "チイサイ")),
            "若" => Some(("若い", "若し", "ワカイ")),
            "古" => Some(("古い", "古し", "フルイ")),
            "早" => Some(("早い", "早し", "ハヤイ")),
            "速" => Some(("速い", "速し", "ハヤイ")),
            "遅" => Some(("遅い", "遅し", "オソイ")),
            "強" => Some(("強い", "強し", "ツヨイ")),
            "弱" => Some(("弱い", "弱し", "ヨワイ")),
            "広" => Some(("広い", "広し", "ヒロイ")),
            "狭" => Some(("狭い", "狭し", "セマイ")),
            "厚" => Some(("厚い", "厚し", "アツイ")),
            "薄" => Some(("薄い", "薄し", "ウスイ")),
            "硬" => Some(("硬い", "硬し", "カタイ")),
            "固" => Some(("固い", "固し", "カタイ")),
            "明る" => Some(("明るい", "明るし", "アカルイ")),
            "暗" => Some(("暗い", "暗し", "クライ")),
            "冷た" => Some(("冷たい", "冷たし", "ツメタイ")),
            "熱" => Some(("熱い", "熱し", "アツイ")),
            "暑" => Some(("暑い", "暑し", "アツイ")),
            "寒" => Some(("寒い", "寒し", "サムイ")),
            "痛" => Some(("痛い", "痛し", "イタイ")),
            "甘" => Some(("甘い", "甘し", "アマイ")),
            "辛" => Some(("辛い", "辛し", "カライ")),
            "苦" => Some(("苦い", "苦し", "ニガイ")),
            "濃" => Some(("濃い", "濃し", "コイ")),
            "淡" => Some(("淡い", "淡し", "アワイ")),
            "近" => Some(("近い", "近し", "チカイ")),
            "遠" => Some(("遠い", "遠し", "トオイ")),
            "軽" => Some(("軽い", "軽し", "カルイ")),
            "重" => Some(("重い", "重し", "オモイ")),
            "高" => Some(("高い", "高し", "タカイ")),
            "低" => Some(("低い", "低し", "ヒクイ")),
            "深" => Some(("深い", "深し", "フカイ")),
            "浅" => Some(("浅い", "浅し", "アサイ")),
            "太" => Some(("太い", "太し", "フトイ")),
            "細" => Some(("細い", "細し", "ホソイ")),
            "長" => Some(("長い", "長し", "ナガイ")),
            "短" => Some(("短い", "短し", "ミジカイ")),
            "丸" => Some(("丸い", "丸し", "マルイ")),
            "鋭" => Some(("鋭い", "鋭し", "スルドイ")),
            "鈍" => Some(("鈍い", "鈍し", "ニブイ")),
            "凄" => Some(("凄い", "凄し", "スゴイ")),
            "酷" => Some(("酷い", "酷し", "ヒドイ")),
            "幼" => Some(("幼い", "幼し", "オサナイ")),
            "潔" => Some(("潔い", "潔し", "イサギヨイ")),
            "賢" => Some(("賢い", "賢し", "カシコイ")),
            "尊" => Some(("尊い", "尊し", "トウトイ")),
            "貴" => Some(("貴い", "貴し", "タットイ")),
            "儚" => Some(("儚い", "儚し", "ハカナイ")),
            "良" => Some(("良い", "良し", "ヨイ")),
            "悪" => Some(("悪い", "悪し", "ワルイ")),
            "白" => Some(("白い", "白し", "シロイ")),
            "黒" => Some(("黒い", "黒し", "クロイ")),
            "赤" => Some(("赤い", "赤し", "アカイ")),
            "青" => Some(("青い", "青し", "アオイ")),
            "清" => Some(("清い", "清し", "キヨイ")),
            "荒" => Some(("荒い", "荒し", "アライ")),
            _ => None,
        }
    }
}

/// 受控历史假名遣いハ行四段动词汉字词干映射表：(现代原型, 历史原型, 读法干)。
fn yodan_ha_stem(stem: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match stem {
        "戦" => Some(("戦う", "戦ふ", "タタカ")),
        "願" => Some(("願う", "願ふ", "ネガ")),
        "疑" => Some(("疑う", "疑ふ", "ウタガ")),
        "償" => Some(("償う", "償ふ", "ツグナ")),
        "狙" => Some(("狙う", "狙ふ", "ネラ")),
        "嫌" => Some(("嫌う", "嫌ふ", "キラ")),
        "伴" => Some(("伴う", "伴ふ", "トモナ")),
        "補" => Some(("補う", "補ふ", "オギナ")),
        "覆" => Some(("覆う", "覆ふ", "オオ")),
        "担" => Some(("担う", "担ふ", "ニナ")),
        "賄" => Some(("賄う", "賄ふ", "マカナ")),
        "添" => Some(("添う", "添ふ", "ソ")),
        "厭" => Some(("厭う", "厭ふ", "イト")),
        "振る" => Some(("振るう", "振るふ", "フル")),
        "震" => Some(("震う", "震ふ", "フル")),
        "集" => Some(("集う", "集ふ", "ツド")),
        "競" => Some(("競う", "競ふ", "キソ")),
        "雇" => Some(("雇う", "雇ふ", "ヤト")),
        "装" => Some(("装う", "装ふ", "ヨソオ")),
        "潤" => Some(("潤う", "潤ふ", "ウルオ")),
        "庇" => Some(("庇う", "庇ふ", "カバ")),
        "逆ら" => Some(("逆らう", "逆らふ", "サカラ")),
        "適" => Some(("適う", "適ふ", "カナ")),
        "敵" => Some(("敵う", "敵ふ", "カナ")),
        "食" | "喰" => Some(("食う", "食ふ", "ク")),
        "酔" => Some(("酔う", "酔ふ", "ヨ")),
        "請" => Some(("請う", "請ふ", "コ")),
        "乞" => Some(("乞う", "乞ふ", "コ")),
        "恋" => Some(("恋う", "恋ふ", "コ")),
        "纏" => Some(("纏う", "纏ふ", "マト")),
        "患" => Some(("患う", "患ふ", "ワズラ")),
        "労" => Some(("労う", "労ふ", "ネギラ")),
        "占" => Some(("占う", "占ふ", "ウラナ")),
        "行" => Some(("行う", "行ふ", "オコナ")),
        "言" => Some(("言う", "言ふ", "イ")),
        "思" => Some(("思う", "思ふ", "オモ")),
        "笑" => Some(("笑う", "笑ふ", "ワラ")),
        "買" => Some(("買う", "買ふ", "カ")),
        "会" => Some(("会う", "会ふ", "ア")),
        "合" => Some(("合う", "合ふ", "ア")),
        "使" => Some(("使う", "使ふ", "ツカ")),
        "歌" => Some(("歌う", "歌ふ", "ウタ")),
        "洗" => Some(("洗う", "洗ふ", "アラ")),
        "払" => Some(("払う", "払ふ", "ハラ")),
        "拾" => Some(("拾う", "拾ふ", "ヒロ")),
        "救" => Some(("救う", "救ふ", "スク")),
        "追" => Some(("追う", "追ふ", "オ")),
        "問" => Some(("問う", "問ふ", "ト")),
        "違" => Some(("違う", "違ふ", "チガ")),
        "失" => Some(("失う", "失ふ", "ウシナ")),
        "従" => Some(("従う", "従ふ", "シタガ")),
        "負" => Some(("負う", "負ふ", "オ")),
        "吸" => Some(("吸う", "吸ふ", "ス")),
        "習" => Some(("習う", "習ふ", "ナラ")),
        "奪" => Some(("奪う", "奪ふ", "ウバ")),
        "祝" => Some(("祝う", "祝ふ", "イワ")),
        "呪" => Some(("呪う", "呪ふ", "ノロ")),
        "舞" => Some(("舞う", "舞ふ", "マ")),
        "迷" => Some(("迷う", "迷ふ", "マヨ")),
        "通" => Some(("通う", "通ふ", "カヨ")),
        "向" => Some(("向かう", "向かふ", "ムカ")),
        "構" => Some(("構う", "構ふ", "カマ")),
        "争" => Some(("争う", "争ふ", "アラソ")),
        "誘" => Some(("誘う", "誘ふ", "サソ")),
        "養" => Some(("養う", "養ふ", "ヤシナ")),
        "敬" => Some(("敬う", "敬ふ", "ウヤマ")),
        "慕" => Some(("慕う", "慕ふ", "シタ")),
        "誓" => Some(("誓う", "誓ふ", "チカ")),
        "揃" => Some(("揃う", "揃ふ", "ソロ")),
        "扱" => Some(("扱う", "扱ふ", "アツカ")),
        "語ら" => Some(("語らう", "語らふ", "カタラ")),
        "叶" => Some(("叶う", "叶ふ", "カナ")),
        "縫" => Some(("縫う", "縫ふ", "ヌ")),
        "狂" => Some(("狂う", "狂ふ", "クル")),
        "沿" => Some(("沿う", "沿ふ", "ソ")),
        "繕" => Some(("繕う", "繕ふ", "ツクロ")),
        _ => None,
    }
}

fn is_classical_kari_follower(tok: &ProviderToken) -> bool {
    f(tok, 4).starts_with("文語助動詞")
        || (f(tok, 0) == "助動詞"
            && matches!(
                tok.surface.as_str(),
                "き" | "し"
                    | "しか"
                    | "けり"
                    | "けれ"
                    | "べし"
                    | "べき"
                    | "べく"
                    | "む"
                    | "ん"
                    | "ず"
                    | "ざり"
                    | "ざる"
                    | "ざれ"
                    | "ぬ"
                    | "ね"
                    | "まじ"
                    | "らむ"
                    | "らん"
                    | "らし"
                    | "めり"
            ))
}

fn kari_cform(kari: &str) -> &'static str {
    if kari.ends_with("かり") {
        "連用形-補助"
    } else if kari.ends_with("から") {
        "未然形-補助"
    } else if kari.ends_with("かる") {
        "連体形-補助"
    } else {
        "命令形-補助"
    }
}

fn build_classical_adj_token(
    first: &ProviderToken,
    kari_tok: &ProviderToken,
    surface: &str,
    modern_lemma: &str,
    classical_lemma: &str,
    reading: &str,
    is_shiku: bool,
) -> ProviderToken {
    let ctype = if is_shiku {
        "文語形容詞-シク"
    } else {
        "文語形容詞-ク"
    };
    let mut tok = build_token(
        first,
        surface,
        [first.char_range[0], kari_tok.char_range[1]],
        [first.byte_range[0], kari_tok.byte_range[1]],
        "形容詞",
        "一般",
        ctype,
        kari_cform(&kari_tok.surface),
        reading,
        modern_lemma,
        classical_lemma,
        reading,
        reading,
    );
    set_f(&mut tok, 8, surface);
    tok
}

/// 在 Pass 1 重切分循环中尝试应用文言/强调否定结构修复；返回消耗的输入 token 数。
pub(crate) fn try_rewrite_step(
    tokens: &[ProviderToken],
    i: usize,
    out: &mut Vec<ProviderToken>,
) -> Option<usize> {
    let len = tokens.len();
    let cur = &tokens[i];

    // 1. 「動詞連用形＋やし[助動詞/やんす]＋ませ[ます]」-> 「や[係助詞/は] + し[サ変/連用形]」
    if i > 0
        && i + 1 < len
        && cur.surface == "やし"
        && f(cur, 0) == "助動詞"
        && f(cur, 7) == "やんす"
        && contiguous(&tokens[i - 1], cur)
        && contiguous(cur, &tokens[i + 1])
        && f(&tokens[i - 1], 0) == "動詞"
        && (f(&tokens[i - 1], 5).starts_with("連用形")
            || (f(&tokens[i - 1], 5) == "未然形-一般"
                && (f(&tokens[i - 1], 4).starts_with("上一段")
                    || f(&tokens[i - 1], 4).starts_with("下一段")
                    || matches!(f(&tokens[i - 1], 4), "サ行変格" | "カ行変格"))))
        && f(&tokens[i + 1], 0) == "助動詞"
        && f(&tokens[i + 1], 7) == "ます"
    {
        let mid_char = cur.char_range[0] + 1;
        let mid_byte = cur.byte_range[0] + 'や'.len_utf8();
        out.push(build_token(
            cur,
            "や",
            [cur.char_range[0], mid_char],
            [cur.byte_range[0], mid_byte],
            "助詞",
            "係助詞",
            "",
            "",
            "ハ",
            "は",
            "や",
            "ヤ",
            "ハ",
        ));
        out.push(build_token(
            cur,
            "し",
            [mid_char, cur.char_range[1]],
            [mid_byte, cur.byte_range[1]],
            "動詞",
            "非自立可能",
            "サ行変格",
            "連用形-一般",
            "スル",
            "為る",
            "する",
            "シ",
            "スル",
        ));
        return Some(1);
    }

    // 2. 文言形容词カリ活用：<stem(1..=2)> + (し)かり/から/かる/かれ + <文語助動詞>
    for stem_len in [2usize, 1usize] {
        if i + stem_len + 1 >= len {
            continue;
        }
        let kari_idx = i + stem_len;
        let kari_tok = &tokens[kari_idx];
        let follower = &tokens[kari_idx + 1];
        if !(contiguous(&tokens[kari_idx - 1], kari_tok) && contiguous(kari_tok, follower)) {
            continue;
        }
        if stem_len == 2 && !contiguous(&tokens[i], &tokens[i + 1]) {
            continue;
        }
        if !is_classical_kari_follower(follower) {
            continue;
        }
        let is_shiku = matches!(
            kari_tok.surface.as_str(),
            "しかり" | "しから" | "しかる" | "しかれ"
        ) && f(kari_tok, 0) == "動詞"
            && f(kari_tok, 7) == "然る";
        let is_ku = matches!(kari_tok.surface.as_str(), "かり" | "から" | "かる" | "かれ")
            && f(kari_tok, 0) == "動詞"
            && f(kari_tok, 7) == "借りる";
        if !(is_shiku || is_ku) {
            continue;
        }
        let stem_surface = if stem_len == 2 {
            format!("{}{}", tokens[i].surface, tokens[i + 1].surface)
        } else {
            tokens[i].surface.clone()
        };
        if let Some((modern, classical, reading)) = classical_kari_stem(&stem_surface, is_shiku) {
            let full_surface = format!("{stem_surface}{}", kari_tok.surface);
            out.push(build_classical_adj_token(
                &tokens[i],
                kari_tok,
                &full_surface,
                modern,
                classical,
                reading,
                is_shiku,
            ));
            return Some(stem_len + 1);
        }
    }

    // 3. 历史假名遣いハ行四段未然形：
    // 3a. <stem> + は[係助詞] + ん[感動詞|助動詞] / む[助動詞]
    if i + 2 < len
        && f(cur, 1) != "固有名詞"
        && contiguous(cur, &tokens[i + 1])
        && contiguous(&tokens[i + 1], &tokens[i + 2])
        && tokens[i + 1].surface == "は"
        && f(&tokens[i + 1], 0) == "助詞"
        && f(&tokens[i + 1], 1) == "係助詞"
        && ((tokens[i + 2].surface == "ん" && matches!(f(&tokens[i + 2], 0), "感動詞" | "助動詞"))
            || (tokens[i + 2].surface == "む" && f(&tokens[i + 2], 0) == "助動詞"))
    {
        if let Some((modern, classical, kana_stem)) = yodan_ha_stem(&cur.surface) {
            let ha_tok = &tokens[i + 1];
            let aux_tok = &tokens[i + 2];
            let surface = format!("{}は", cur.surface);
            let kana = format!("{kana_stem}ワ");
            let lform = format!("{kana_stem}ウ");
            out.push(build_token(
                cur,
                &surface,
                [cur.char_range[0], ha_tok.char_range[1]],
                [cur.byte_range[0], ha_tok.byte_range[1]],
                "動詞",
                "一般",
                "五段-ワア行",
                "未然形-一般",
                &lform,
                modern,
                classical,
                &kana,
                &lform,
            ));
            let is_n = aux_tok.surface == "ん";
            out.push(build_token(
                aux_tok,
                &aux_tok.surface,
                aux_tok.char_range,
                aux_tok.byte_range,
                "助動詞",
                "",
                "文語助動詞-ム",
                if is_n {
                    "終止形-撥音便"
                } else {
                    "終止形-一般"
                },
                "ム",
                "む",
                "む",
                if is_n { "ン" } else { "ム" },
                "ム",
            ));
            return Some(3);
        }
    }

    // 3b. <stem> + はむ[名詞] / はず[名詞] / はん[名詞|接尾辞|助動詞(はる)]
    if i + 1 < len
        && f(cur, 1) != "固有名詞"
        && contiguous(cur, &tokens[i + 1])
        && matches!(tokens[i + 1].surface.as_str(), "はむ" | "はず" | "はん")
        && (matches!(f(&tokens[i + 1], 0), "名詞" | "接尾辞")
            || (f(&tokens[i + 1], 0) == "助動詞"
                && f(&tokens[i + 1], 7) == "はる"
                && (f(cur, 0) != "動詞" || !f(cur, 5).starts_with("連用形"))))
    {
        if let Some((modern, classical, kana_stem)) = yodan_ha_stem(&cur.surface) {
            let next = &tokens[i + 1];
            let mid_char = next.char_range[0] + 1;
            let mid_byte = next.byte_range[0] + 'は'.len_utf8();
            let surface = format!("{}は", cur.surface);
            let kana = format!("{kana_stem}ワ");
            let lform = format!("{kana_stem}ウ");
            out.push(build_token(
                cur,
                &surface,
                [cur.char_range[0], mid_char],
                [cur.byte_range[0], mid_byte],
                "動詞",
                "一般",
                "五段-ワア行",
                "未然形-一般",
                &lform,
                modern,
                classical,
                &kana,
                &lform,
            ));
            let tail = &next.surface['は'.len_utf8()..];
            let (ctype, cform, lform_aux, lemma_aux, kana_aux) = match tail {
                "ず" => ("助動詞-ヌ", "終止形-一般", "ズ", "ず", "ズ"),
                "む" => ("文語助動詞-ム", "終止形-一般", "ム", "む", "ム"),
                _ => ("文語助動詞-ム", "終止形-撥音便", "ム", "む", "ン"),
            };
            out.push(build_token(
                next,
                tail,
                [mid_char, next.char_range[1]],
                [mid_byte, next.byte_range[1]],
                "助動詞",
                "",
                ctype,
                cform,
                lform_aux,
                lemma_aux,
                lemma_aux,
                kana_aux,
                lform_aux,
            ));
            return Some(2);
        }
    }

    // 3c. 单 token 合切形：<stem>はん（如 償はん / 賄はん / 添はん）
    if cur.surface.ends_with("はん") && f(cur, 1) != "固有名詞" {
        let stem = &cur.surface[..cur.surface.len() - "はん".len()];
        if let Some((modern, classical, kana_stem)) = yodan_ha_stem(stem) {
            let split_chars = stem.chars().count() + 1;
            let split_bytes = stem.len() + 'は'.len_utf8();
            let mid_char = cur.char_range[0] + split_chars;
            let mid_byte = cur.byte_range[0] + split_bytes;
            let surface = format!("{stem}は");
            let kana = format!("{kana_stem}ワ");
            let lform = format!("{kana_stem}ウ");
            out.push(build_token(
                cur,
                &surface,
                [cur.char_range[0], mid_char],
                [cur.byte_range[0], mid_byte],
                "動詞",
                "一般",
                "五段-ワア行",
                "未然形-一般",
                &lform,
                modern,
                classical,
                &kana,
                &lform,
            ));
            out.push(build_token(
                cur,
                "ん",
                [mid_char, cur.char_range[1]],
                [mid_byte, cur.byte_range[1]],
                "助動詞",
                "",
                "文語助動詞-ム",
                "終止形-撥音便",
                "ム",
                "む",
                "む",
                "ン",
                "ム",
            ));
            return Some(1);
        }
    }

    None
}

/// Pass 2 字段修正：确保「信じ[未然形] + や[は] + し[為る]」中的前项统一为連用形。
pub(crate) fn normalize_pass2_fields(out: &mut [ProviderToken]) -> bool {
    let mut changed = false;
    let n = out.len();
    for idx in 0..n.saturating_sub(2) {
        if f(&out[idx], 0) == "動詞"
            && f(&out[idx], 5) == "未然形-一般"
            && (f(&out[idx], 4).starts_with("上一段")
                || f(&out[idx], 4).starts_with("下一段")
                || matches!(f(&out[idx], 4), "サ行変格" | "カ行変格"))
            && contiguous(&out[idx], &out[idx + 1])
            && contiguous(&out[idx + 1], &out[idx + 2])
            && out[idx + 1].surface == "や"
            && f(&out[idx + 1], 0) == "助詞"
            && f(&out[idx + 1], 1) == "係助詞"
            && f(&out[idx + 1], 7) == "は"
            && out[idx + 2].surface == "し"
            && f(&out[idx + 2], 0) == "動詞"
            && f(&out[idx + 2], 7) == "為る"
        {
            set_f(&mut out[idx], 5, "連用形-一般");
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::super::dialect_preprocess::normalize_source_tokens;
    use super::*;
    use std::borrow::Cow;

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
    fn splits_yashimasen_and_normalizes_preceding_mizenkei() {
        let tokens = vec![
            mk(
                0,
                "信じ",
                [0, 2],
                [0, 6],
                "動詞",
                "一般",
                "サ行変格",
                "未然形-一般",
                "信ずる",
                "信ずる",
            ),
            mk(
                1,
                "やし",
                [2, 4],
                [6, 12],
                "助動詞",
                "",
                "助動詞-ヤス",
                "連用形-一般",
                "やんす",
                "やんす",
            ),
            mk(
                2,
                "ませ",
                [4, 6],
                [12, 18],
                "助動詞",
                "",
                "助動詞-マス",
                "未然形-一般",
                "ます",
                "ます",
            ),
        ];
        let once = normalize_source_tokens(&tokens);
        assert_eq!(once.len(), 4);
        assert_eq!(f(&once[0], 5), "連用形-一般");
        assert_eq!(once[1].surface, "や");
        assert_eq!(f(&once[1], 7), "は");
        assert_eq!(once[2].surface, "し");
        assert_eq!(f(&once[2], 7), "為る");
        assert!(matches!(normalize_source_tokens(&once), Cow::Borrowed(_)));
    }

    #[test]
    fn reconstructs_classical_kari_adjectives() {
        let tokens = vec![
            mk(
                0,
                "険",
                [0, 1],
                [0, 3],
                "名詞",
                "普通名詞",
                "",
                "",
                "険",
                "険",
            ),
            mk(
                1,
                "しかり",
                [1, 4],
                [3, 12],
                "動詞",
                "一般",
                "文語ラ行変格",
                "連用形-一般",
                "然る",
                "しかる",
            ),
            mk(
                2,
                "き",
                [4, 5],
                [12, 15],
                "助動詞",
                "",
                "文語助動詞-キ",
                "終止形-一般",
                "き",
                "き",
            ),
        ];
        let once = normalize_source_tokens(&tokens);
        assert_eq!(once.len(), 2);
        assert_eq!(once[0].surface, "険しかり");
        assert_eq!(f(&once[0], 4), "文語形容詞-シク");
        assert_eq!(f(&once[0], 7), "険しい");
        assert_eq!(f(&once[0], 10), "険し");
        assert!(matches!(normalize_source_tokens(&once), Cow::Borrowed(_)));
    }

    #[test]
    fn reconstructs_historical_yodan_ha_and_protects_proper_noun() {
        let tokens = vec![
            mk(
                0,
                "戦",
                [0, 1],
                [0, 3],
                "接尾辞",
                "名詞的",
                "",
                "",
                "戦",
                "戦",
            ),
            mk(
                1,
                "は",
                [1, 2],
                [3, 6],
                "助詞",
                "係助詞",
                "",
                "",
                "は",
                "は",
            ),
            mk(
                2,
                "ん",
                [2, 3],
                [6, 9],
                "感動詞",
                "一般",
                "",
                "",
                "ん",
                "ん",
            ),
        ];
        let once = normalize_source_tokens(&tokens);
        assert_eq!(once.len(), 2);
        assert_eq!(once[0].surface, "戦は");
        assert_eq!(f(&once[0], 4), "五段-ワア行");
        assert_eq!(f(&once[0], 7), "戦う");
        assert_eq!(f(&once[0], 10), "戦ふ");
        assert_eq!(once[1].surface, "ん");
        assert_eq!(f(&once[1], 4), "文語助動詞-ム");

        let propn = vec![
            mk(
                0,
                "伴",
                [0, 1],
                [0, 3],
                "名詞",
                "固有名詞",
                "",
                "",
                "伴",
                "伴",
            ),
            mk(
                1,
                "はん",
                [1, 3],
                [3, 9],
                "接尾辞",
                "名詞的",
                "",
                "",
                "さん",
                "はん",
            ),
        ];
        assert!(matches!(normalize_source_tokens(&propn), Cow::Borrowed(_)));
    }
}
