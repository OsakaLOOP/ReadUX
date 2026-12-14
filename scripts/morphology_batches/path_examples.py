"""为 morphology-review 第 1～4 批清洗后（after）各条接续路径提供审阅与内置保留用的预置例句。"""


def _neg_cond_examples(te_suffix: str, de_suffix: str) -> dict[str, list[str]]:
    """构造以「ない」系列接续条件为前导的 9 路标准例句。"""
    return {
        "verb": [f"書く → 書か{te_suffix}", f"言う → 言わ{te_suffix}"],
        "ichidan": [f"食べる → 食べ{te_suffix}", f"見る → 見{te_suffix}"],
        "kuru": [f"来る → 来（こ）{te_suffix}"],
        "suru": [f"する → し{te_suffix}"],
        "auxiliary": [f"書かれる → 書かれ{te_suffix}", f"見せる → 見せ{te_suffix}"],
        "auxiliary_tai": [f"行きたい → 行きたく{te_suffix}", f"見たい → 見たく{te_suffix}"],
        "adjective": [f"高い → 高く{te_suffix}", f"良い → よく{te_suffix}"],
        "judgement": [f"静か → 静かで{te_suffix}"],
        "noun": [f"学生 → 学生で{te_suffix}"],
    }


def _tewa_like_examples(te_suffix: str, de_suffix: str) -> dict[str, list[str]]:
    """构造 ては / てはだめ / てはいけない / てはならない 的 9 路标准例句。"""
    return {
        "ichidan": [f"食べる → 食べ{te_suffix}", f"見る → 見{te_suffix}"],
        "kuru": [f"来る → 来{te_suffix}"],
        "suru": [f"する → し{te_suffix}"],
        "godan_te": [f"書く → 書い{te_suffix}", f"待つ → 待っ{te_suffix}"],
        "godan_de": [f"読む → 読ん{de_suffix}", f"泳ぐ → 泳い{de_suffix}"],
        "voice": [f"見られる → 見られ{te_suffix}", f"書かせる → 書かせ{te_suffix}"],
        "adjective": [f"高い → 高く{te_suffix}", f"暗い → 暗く{te_suffix}"],
        "na": [f"静か → 静か{de_suffix}"],
        "noun": [f"嘘 → 嘘{de_suffix}"],
    }


def _plain_terminal_examples(suffix: str) -> dict[str, list[str]]:
    """构造普通形（终止形／连体形）+ だ/だった/です 接续助词例句。"""
    return {
        "verb": [f"行く → 行く{suffix}", f"食べた → 食べた{suffix}"],
        "auxiliary_tai_nai": [f"行きたい → 行きたい{suffix}", f"来ない → 来ない{suffix}"],
        "adjective": [f"高い → 高い{suffix}", f"面白かった → 面白かった{suffix}"],
        "na": [f"静かだ → 静かだ{suffix}"],
        "na_past": [f"静かだった → 静かだった{suffix}", f"静かでした → 静かでした{suffix}"],
        "na_desu": [f"静かです → 静かです{suffix}"],
        "noun": [f"雨だ → 雨だ{suffix}"],
        "noun_past": [f"雨だった → 雨だった{suffix}", f"学生でした → 学生でした{suffix}"],
        "noun_desu": [f"雨です → 雨です{suffix}"],
    }


def _noni_node_examples(suffix: str) -> dict[str, list[str]]:
    """构造 のに / ので 的 7 路标准例句。"""
    return {
        "verb": [f"降る → 降る{suffix}", f"来た → 来た{suffix}"],
        "auxiliary_tai_nai": [f"見たい → 見たい{suffix}", f"知らない → 知らない{suffix}"],
        "adjective": [f"高い → 高い{suffix}", f"寒かった → 寒かった{suffix}"],
        "na": [f"静か → 静かな{suffix}"],
        "na_past": [f"静かだった → 静かだった{suffix}", f"静かでした → 静かでした{suffix}"],
        "noun_na": [f"雨 → 雨な{suffix}", f"学生 → 学生な{suffix}"],
        "noun_past": [f"雨だった → 雨だった{suffix}", f"学生でした → 学生でした{suffix}"],
    }


def _ta_like_examples(te_sfx: str, de_sfx: str) -> dict[str, list[str]]:
    """构造 た / たら 类 7 路标准例句。"""
    return {
        "verb_te": [f"食べる → 食べ{te_sfx}", f"書く → 書い{te_sfx}", f"来る → 来{te_sfx}"],
        "verb_de": [f"読む → 読ん{de_sfx}", f"泳ぐ → 泳い{de_sfx}"],
        "auxiliary": [f"書きます → 書きまし{te_sfx}"],
        "auxiliary_tai_nai": [f"見たい → 見たかっ{te_sfx}", f"来ない → 来なかっ{te_sfx}"],
        "adjective": [f"高い → 高かっ{te_sfx}", f"良い → よかっ{te_sfx}"],
        "na": [f"静か → 静かだっ{te_sfx}", f"静か → 静かでし{te_sfx}"],
        "noun": [f"学生 → 学生だっ{te_sfx}", f"雨 → 雨でし{te_sfx}"],
    }


def _tari_examples(te_sfx: str, de_sfx: str) -> dict[str, list[str]]:
    """构造 たり / たりできる / たりする 类 6 路标准例句（不含 ます 与 でし）。"""
    return {
        "verb_te": [f"食べる → 食べ{te_sfx}", f"書く → 書い{te_sfx}", f"来る → 来{te_sfx}"],
        "verb_de": [f"読む → 読ん{de_sfx}", f"泳ぐ → 泳い{de_sfx}"],
        "auxiliary_tai_nai": [f"見たい → 見たかっ{te_sfx}", f"来ない → 来なかっ{te_sfx}"],
        "adjective": [f"高い → 高かっ{te_sfx}", f"良い → よかっ{te_sfx}"],
        "na": [f"静か → 静かだっ{te_sfx}", f"元気 → 元気だっ{te_sfx}"],
        "noun": [f"学生 → 学生だっ{te_sfx}", f"雨 → 雨だっ{te_sfx}"],
    }


def _judgement_examples(suffix: str) -> dict[str, list[str]]:
    """构造 だろう / だろうか / でしょう / なら 的标准例句（adverb_context 为内部容错不展示）。"""
    return {
        "verb": [f"降る → 降る{suffix}", f"来た → 来た{suffix}"],
        "auxiliary_tai_nai": [f"行きたい → 行きたい{suffix}", f"来ない → 来ない{suffix}"],
        "adjective": [f"高い → 高い{suffix}", f"寒かった → 寒かった{suffix}"],
        "na": [f"静か → 静か{suffix}"],
        "noun": [f"雨 → 雨{suffix}", f"学生 → 学生{suffix}"],
        "adverb": [f"生憎 → 生憎{suffix}", f"色々 → 色々{suffix}"],
    }


def _te_aux_examples(
    aux: str,
    *,
    include_voice_neg: bool = False,
    voice_examples: list[str] | None = None,
    include_adj: bool = False,
    include_na_noun: bool = False,
) -> dict[str, list[str]]:
    """构造 て形补助动词的标准例句。"""
    data = {
        "te": [f"書いて → 書いて{aux}", f"食べて → 食べて{aux}"],
        "de": [f"読んで → 読んで{aux}", f"泳いで → 泳いで{aux}"],
    }
    if include_voice_neg:
        data["voice_negative"] = voice_examples or [f"行かせて → 行かせて{aux}", f"待たせて → 待たせて{aux}"]
        data["negative_de"] = [f"書かないで → 書かないで{aux}", f"言わないで → 言わないで{aux}"]
    if include_adj:
        data["desire_negative"] = [f"見たくて → 見たくて{aux}", f"食べなくて → 食べなくて{aux}"]
        data["adjective"] = [f"高くて → 高くて{aux}", f"広くて → 広くて{aux}"]
    if include_na_noun:
        data["na"] = [f"静かで → 静かで{aux}"]
        data["noun"] = [f"学生で → 学生で{aux}"]
    return data


def _contracted_te_examples(te_sfx: str, de_sfx: str) -> dict[str, list[str]]:
    """构造 てしまう／ている／ていく／ておく 口语缩约例句。"""
    return {
        "te": [f"書いて → 書い{te_sfx}", f"食べて → 食べ{te_sfx}"],
        "de": [f"読んで → 読ん{de_sfx}", f"泳いで → 泳い{de_sfx}"],
    }


def _continuative_verb_examples(aux: str) -> dict[str, list[str]]:
    """构造连用形复合补助动词的单路例句。"""
    return {
        "verb": [f"書く → 書き{aux}", f"食べる → 食べ{aux}"],
    }


def _terminal_raben_examples(suffix: str, *, include_ichidan_compat: bool = False) -> dict[str, list[str]]:
    """构造文言 终止形＋ラ变连体形＋ずざる 3 路（或 4 路）例句。"""
    data = {
        "input0": [f"行く → 行く{suffix}", f"美し → 美し{suffix}"],
        "input1": [f"あり → ある{suffix}", f"けり → ける{suffix}"],
        "input2": [f"見ず → 見ざる{suffix}", f"知らず → 知らざる{suffix}"],
    }
    if include_ichidan_compat:
        data["input3"] = [f"見る → 見{suffix}", f"来る → 来（こ）{suffix}"]
    return data


PATH_EXAMPLES: dict[str, dict[str, list[str]]] = {
    # ================= BATCH 1 =================
    "causative": {
        "godan": ["書く → 書かせる", "読む → 読ませる"],
        "ichidan": ["食べる → 食べさせる", "見る → 見させる"],
        "kuru": ["来る → 来（こ）させる"],
        "suru": ["する → させる", "勉強する → 勉強させる"],
        "suru_continuative": ["勉強する → 勉強し＋させる（分词边界）"],
    },
    "passive_potential": {
        "godan": ["書く → 書かれる", "読む → 読まれる"],
        "ichidan": ["食べる → 食べられる", "見る → 見られる"],
        "kuru": ["来る → 来（こ）られる"],
        "suru": ["する → される"],
        "causative": ["書かせる → 書かせられる", "食べさせる → 食べさせられる"],
    },
    "negative": _neg_cond_examples("ない", "ない"),
    "past": {
        "ichidan": ["食べる → 食べた", "見る → 見た"],
        "kuru": ["来る → 来（き）た"],
        "suru": ["する → した"],
        "godan_te": ["書く → 書いた", "待つ → 待った"],
        "godan_de": ["読む → 読んだ", "泳ぐ → 泳いだ"],
        "auxiliary": ["書きます → 書きました"],
        "auxiliary_tai_nai": ["見たい → 見たかった", "来ない → 来なかった"],
        "voice": ["見られる → 見られた", "書かせる → 書かせた"],
        "adjective": ["高い → 高かった", "良い → よかった"],
        "na": ["静か → 静かだった", "静か → 静かでした"],
        "noun": ["学生 → 学生だった", "雨 → 雨でした"],
    },
    "polite_negative": {
        "verb": ["書く → 書きません", "食べる → 食べません"],
    },
    "volitional": {
        "verb": ["書く → 書こう", "読む → 読もう"],
        "ichidan": ["食べる → 食べよう", "見られる → 見られよう"],
        "kuru": ["来る → 来（こ）よう"],
        "suru": ["する → しよう"],
        "masu": ["書きます → 書きましょう"],
        "adjective": ["高い → 高かろう", "良い → よかろう"],
    },
    "ba_connection": {
        "verb": ["書く → 書けば", "食べる → 食べれば"],
        "verb_nara": ["行く → 行くならば"],
        "auxiliary_tai_nai": ["見たい → 見たければ", "来ない → 来なければ"],
        "auxiliary_tai_nai_nara": ["行きたい → 行きたいならば"],
        "adjective": ["高い → 高ければ", "良い → よければ"],
        "adjective_nara": ["高い → 高いならば"],
        "na": ["静か → 静かならば"],
        "noun": ["雨 → 雨ならば", "学生 → 学生ならば"],
        "classical": ["咲け → 咲けば（已然形）", "あれ → あれば"],
    },
    "noni_connection": _noni_node_examples("のに"),
    "negative_ba": _neg_cond_examples("なければ", "なければ"),
    "necessity_negative_ba_naru": _neg_cond_examples("なければならない", "なければならない"),
    "te_connection": {
        "ichidan": ["食べる → 食べて", "見る → 見て"],
        "kuru": ["来る → 来（き）て"],
        "suru": ["する → して"],
        "godan_te": ["書く → 書いて", "待つ → 待って"],
        "godan_de": ["読む → 読んで", "泳ぐ → 泳いで"],
        "masu": ["書きます → 書きまして"],
        "desire_negative": ["見たい → 見たくて", "書かない → 書かなくて"],
        "voice": ["見られる → 見られて", "書かせる → 書かせて"],
        "adjective": ["高い → 高くて", "良い → よくて"],
        "na": ["静か → 静かで"],
        "noun": ["学生 → 学生で", "雨 → 雨で"],
    },
    "te_iru": _te_aux_examples(
        "いる",
        include_voice_neg=True,
        voice_examples=["褒められて → 褒められている", "待たせて → 待たせている"],
        include_na_noun=True,
    ),
    "te_kureru": _te_aux_examples(
        "くれる",
        include_voice_neg=True,
        voice_examples=["行かせて → 行かせてくれる", "待たせて → 待たせてくれる"],
    ),
    "te_ii": _te_aux_examples("いい", include_adj=True, include_na_noun=True),
    "te_tamaranai": {
        "te": ["会って → 会ってたまらない", "食べて → 食べてたまらない"],
        "de": ["飲んで → 飲んでたまらない"],
        "desire": ["会いたい → 会いたくてたまらない"],
        "adjective": ["暑い → 暑くてたまらない", "眠い → 眠くてたまらない"],
        "na": ["心配 → 心配でたまらない"],
    },
    "contracted_te_shimau": _contracted_te_examples("ちゃう", "じゃう"),
    "inceptive": _continuative_verb_examples("始める"),
    "excessive": {
        "verb": ["飲む → 飲みすぎる", "食べる → 食べすぎる"],
        "auxiliary_tai": ["見たい → 見たすぎる"],
        "auxiliary_nai": ["来ない → 来なさすぎる"],
        "adjective": ["高い → 高すぎる", "良い → よさすぎる"],
        "na": ["静か → 静かすぎる"],
        "noun_sa": ["寂しさ → 寂しさすぎる"],
    },
    "ni_naru": {
        "na": ["静か → 静かになる", "きれい → きれいになる"],
        "noun": ["医者 → 医者になる", "春 → 春になる"],
        "adverb": ["色々 → 色々になる", "大変 → 大変になる"],
    },
    "copula": {
        "colloquial_predicate_janai_verb": ["行く → 行くじゃない"],
        "colloquial_predicate_janai_tai_nai": ["行きたい → 行きたいじゃない", "ない → ないじゃない"],
        "colloquial_predicate_janai_adj": ["高い → 高いじゃない"],
        "na": ["静か → 静かだ"],
        "noun": ["学生 → 学生だ", "雨 → 雨だ"],
        "adverb": ["生憎 → 生憎だ", "色々 → 色々だ"],
    },
    "attributive_na": {
        "restriction_nominalization": ["行く → 行くだけなの"],
        "restriction_nominalization_tai_nai": ["見たい → 見たいだけなの"],
        "restriction_nominalization_adj": ["高い → 高いだけなの"],
        "na": ["静か → 静かな部屋"],
        "noun": ["色々 → 色々な人", "同じ → 同じような"],
        "noun_nominalization": ["学生 → 学生なの（です）"],
        "adverb": ["生憎 → 生憎な天気", "別 → 別な話"],
    },
    "copula_past": {
        "verb_polite_neg": ["行きません → 行きませんでした"],
        "auxiliary_nai": ["来ない → 来ないでした", "行かない → 行かないでした"],
        "na": ["静か → 静かだった", "静か → 静かでした"],
        "noun": ["学生 → 学生だった", "雨 → 雨でした"],
        "adverb": ["生憎 → 生憎だった", "色々 → 色々でした"],
    },
    "politeness_desu": {
        "auxiliary_tai_nai": ["行きたい → 行きたいです", "来ない → 来ないです"],
        "adjective": ["高い → 高いです", "寒かった → 寒かったです"],
        "na": ["静か → 静かです"],
        "noun": ["雨 → 雨です", "学生 → 学生です"],
        "adverb": ["生憎 → 生憎です", "色々 → 色々です"],
    },
    "sou_modality": {
        "appearance_verb": ["降る → 降りそうだ", "落ちる → 落ちそうだ"],
        "appearance_tai": ["泣きたい → 泣きたそうだ"],
        "appearance_nai": ["降らない → 降らなさそうだ"],
        "hearsay_verb": ["来る → 来るそうだ", "行った → 行ったそうだ"],
        "hearsay_tai_nai": ["行きたい → 行きたいそうだ", "来ない → 来ないそうだ"],
        "appearance_adjective": ["美味しい → 美味しそうだ", "良い → よさそうだ"],
        "hearsay_adjective": ["高い → 高いそうだ", "安かった → 安かったそうだ"],
        "appearance_na": ["元気 → 元気そうだ", "暇 → 暇そうだ"],
        "hearsay_na": ["静かだ → 静かだそうだ", "静かだった → 静かだったそうだ"],
        "noun": ["雨だ → 雨だそうだ", "学生だった → 学生だったそうだ"],
    },
    "ge_appearance": {
        "verb": ["ある → ありげ", "知りたがる → 知りたがりげ"],
        "auxiliary_tai": ["言いたい → 言いたげ"],
        "auxiliary_nai": ["知らぬ → 知らなさげ"],
        "adjective": ["寂しい → 寂しげ", "惜しい → 惜しげ"],
        "na": ["得意 → 得意げ", "不安 → 不安げ"],
        "noun_keiyoudoushi": ["自慢 → 自慢げ", "意味あり → 意味ありげ"],
        "noun_sa": ["悲しさ → 悲しさげ"],
    },
    "you_modality": {
        "verb": ["降る → 降るようだ", "来た → 来たようだ"],
        "auxiliary_tai_nai": ["行きたい → 行きたいようだ", "知らない → 知らないようだ"],
        "adjective": ["高い → 高いようだ", "寒かった → 寒かったようだ"],
        "na": ["静か → 静かなようだ"],
        "na_past": ["静かだった → 静かだったようだ"],
        "noun": ["夢 → 夢のようだ", "子供 → 子供のようだ"],
        "noun_past": ["学生だった → 学生だったようだ"],
    },
    "rashii_modality": {
        "verb": ["来る → 来るらしい", "行った → 行ったらしい"],
        "auxiliary_tai_nai": ["行きたい → 行きたいらしい", "来ない → 来ないらしい"],
        "adjective": ["高い → 高いらしい", "寒かった → 寒かったらしい"],
        "na": ["静か → 静からしい", "本当 → 本当らしい"],
        "noun": ["雨 → 雨らしい", "学生 → 学生らしい"],
    },
    "hazu_modality": {
        "verb": ["来る → 来るはずだ", "終わった → 終わったはずだ"],
        "auxiliary_tai_nai": ["行きたい → 行きたいはずだ", "来ない → 来ないはずだ"],
        "adjective": ["高い → 高いはずだ", "安かった → 安かったはずだ"],
        "na": ["静か → 静かなはずだ"],
        "noun": ["今日 → 今日のはずだ", "学生 → 学生のはずだ"],
    },
    "obligation": {
        "verb": ["守る → 守るべきだ", "する → すべきだ"],
        "classical": ["あり → あるべきだ", "読む → 読むべきだ"],
    },
    "classical_adjective": {
        "classical_paradigm": ["美し → 美しく／美しき", "堂々たり → 堂々たる"],
    },
    "classical_ru": {
        "input0": ["書く → 書かる", "死ぬ → 死なる", "あり → あらる"],
    },
    "classical_sasu": {
        "input0": ["見る → 見さす", "受く → 受けさす", "来る → 来（こ）さす"],
    },
    "classical_ki": {
        "input0": ["見る → 見き", "咲く → 咲きし"],
        "input1": ["来る → 来（こ）し", "す → せし", "あり → ありき"],
    },
    "classical_ri": {
        "input0": ["す → せり"],
        "input1": ["咲く → 咲けり", "読む → 読めり"],
    },
    "classical_classical_nu": {
        "input0": ["散る → 散りぬ", "咲く → 咲きぬ"],
    },
    "classical_beshi": _terminal_raben_examples("べし"),
    "classical_mu": {
        "input0": ["行く → 行かむ", "見る → 見む"],
    },
    "classical_nari_copula": {
        "input0_na": ["静か → 静かなり", "あはれ → あはれなり"],
        "input0_noun": ["山 → 山なり", "春 → 春なり"],
        "input1": ["見ゆ → 見ゆるなり", "美し → 美しきなり"],
    },
    "classical_gotoshi": {
        "input0_na": ["当然 → 当然のごとし", "同様 → 同様のごとし"],
        "input0_noun": ["雪 → 雪のごとし", "花 → 花のごとし"],
        "input1": ["行く → 行くがごとし", "流る → 流るるごとし"],
    },
    "desire": _continuative_verb_examples("たい"),
    "ease": _continuative_verb_examples("やすい"),
    "nominalization": {
        "no_verb": ["起きる → 起きるの", "書いた → 書いたの"],
        "no_auxiliary_tai_nai": ["行きたい → 行きたいの", "来ない → 来ないの"],
        "sa_auxiliary_tai": ["見たい → 見たさ"],
        "sa_auxiliary_nai": ["頼りない → 頼りなさ"],
        "sa_adjective": ["高い → 高さ", "良い → よさ"],
        "no_adjective": ["高い → 高いの", "寒かった → 寒かったの"],
        "sa_na": ["静か → 静かさ", "便利 → 便利さ"],
        "no_na_attributive": ["静か → 静かなの"],
        "no_na_past": ["静かだった → 静かだったの"],
        "no_noun_na": ["学生 → 学生なの"],
        "no_noun_past": ["学生だった → 学生だったの"],
    },
    "koto_nominalization": {
        "verb": ["読む → 読むこと", "行った → 行ったこと"],
        "auxiliary_tai_nai": ["行きたい → 行きたいこと", "知らない → 知らないこと"],
        "adjective": ["高い → 高いこと", "良かった → 良かったこと"],
        "na": ["静か → 静かなこと"],
        "na_past": ["静かだった → 静かだったこと"],
        "noun_past": ["学生だった → 学生だったこと"],
    },
    "kamoshirenai": {
        "verb": ["降る → 降るかもしれない", "行った → 行ったかもしれない"],
        "auxiliary_tai_nai": ["行きたい → 行きたいかもしれない", "来ない → 来ないかもしれない"],
        "adjective": ["高い → 高いかもしれない", "寒かった → 寒かったかもしれない"],
        "na": ["本当 → 本当かもしれない", "静か → 静かかもしれない"],
        "noun": ["雨 → 雨かもしれない", "学生 → 学生かもしれない"],
    },
    "shika_nai": {
        "verb": ["行く → 行くしかない", "諦める → 諦めるしかない"],
        "noun": ["これ → これしかない", "今日 → 今日しかない"],
    },
    "adverb_suru": {
        "suru_na": ["のんびり → のんびりする"],
        "suru": ["あたふた → あたふたする", "あっさり → あっさりする"],
    },
    "adverb_to": {
        "to_na": ["堂々 → 堂々と", "茫然 → 茫然と"],
        "to": ["青々 → 青々と", "ありあり → ありありと"],
    },
    "adverb_to_suru": {
        "to_suru_na": ["茫然 → 茫然とする", "毅然 → 毅然とする"],
        "to_suru": ["青々 → 青々としている", "あっさり → あっさりとした"],
    },
    "insertion": {
        "te_support_verb": ["言っては → 言ってはいけない", "見ても → 見てもいい"],
        "te_support_tai_nai": ["行きたくは → 行きたくはない"],
        "predicate_suffix_verb": ["行くだけ → 行くだけだ", "読むばかり → 読むばかりだ"],
        "predicate_suffix_tai_nai": ["見たいだけ → 見たいだけだ"],
        "continuative_focus_verb": ["行きは → 行きはする", "食べも → 食べもしない"],
        "continuative_focus_tai_nai": ["行きたくも → 行きたくもない"],
        "te_support_adjective": ["高くは → 高くはない", "安くても → 安くてもいい"],
        "predicate_suffix_adjective": ["高いだけ → 高いだけだ"],
        "continuative_focus_adjective": ["高くも → 高くもない"],
        "te_support_na": ["静かでは → 静かではない", "静かでも → 静かでもいい"],
        "predicate_suffix_na": ["静かなだけ → 静かなだけだ"],
        "nominal_suffix_na": ["静かだけ → 静かだけは"],
        "te_support_noun": ["学生では → 学生ではない", "雨でも → 雨でもいい"],
        "nominal_suffix_noun": ["名前だけ → 名前だけは覚えている"],
        "te_support_classical": ["ありては → ありてはならぬ"],
        "predicate_suffix_classical": ["あるのみ → あるのみなり"],
    },

    # ================= BATCH 2 =================
    "imperative": {
        "verb": ["書く → 書け", "読む → 読め"],
        "ichidan": ["食べる → 食べろ／食べよ", "見る → 見ろ／見よ"],
        "kuru": ["来る → 来（こ）い"],
        "suru": ["する → しろ／せよ"],
        "auxiliary": ["書かせる → 書かせろ", "食べられる → 食べられろ"],
        "adjective": ["良い → よかれ（固定残留）"],
        "na": ["静か → 静かなれ（固定残留）"],
        "classical": ["咲く → 咲け", "見る → 見よ"],
    },
    "conditional": {
        "verb": ["書く → 書けば", "読む → 読めば"],
        "ichidan": ["食べる → 食べれば", "見る → 見れば"],
        "kuru_suru": ["来る → 来（く）れば", "する → すれば"],
        "auxiliary_verb": ["書かせる → 書かせれば", "書かれる → 書かれれば"],
        "auxiliary_other": ["見たい → 見たければ", "来ない → 来なければ"],
        "adjective": ["高い → 高ければ", "良い → よければ"],
        "na": ["静か → 静かなら（ば）"],
        "classical": ["咲く → 咲けば（已然形）"],
    },
    "tara_condition": _ta_like_examples("たら", "だら"),
    "tewa_condition": _tewa_like_examples("ては", "では"),
    "to_condition": _plain_terminal_examples("と"),
    "nara_condition": _judgement_examples("なら"),
    "concessive_connection": {
        "classical": ["咲く → 咲けど（も）", "あれ → あれど（も）"],
    },
    "ga_connection": _plain_terminal_examples("が"),
    "kara_connection": _plain_terminal_examples("から"),
    "kedo_connection": _plain_terminal_examples("けれど"),
    "keredomo_connection": _plain_terminal_examples("けれども"),
    "node_connection": _noni_node_examples("ので"),
    "nagara_connection": _continuative_verb_examples("ながら"),
    "tsutsu_connection": _continuative_verb_examples("つつ"),
    "negative_volitional": {
        "godan": ["書く → 書くまい", "行く → 行くまい"],
        "ichidan_irrealis": ["食べる → 食べまい", "見る → 見まい"],
        "kuru_suru_irrealis": ["来る → 来（こ）まい", "する → すまい／しまい"],
        "auxiliary_irrealis": ["見られる → 見られまい"],
        "other_verb_terminal": ["食べる → 食べるまい", "来る → 来るまい"],
    },
    "negative_de": {
        "verb": ["書く → 書かないで", "言う → 言わないで"],
        "ichidan": ["食べる → 食べないで", "見る → 見ないで"],
        "kuru": ["来る → 来（こ）ないで"],
        "suru": ["する → しないで"],
        "auxiliary": ["書かれる → 書かれないで", "見せる → 見せないで"],
    },
    "negative_tewa": _neg_cond_examples("なくては", "なくては"),
    "negative_to": _neg_cond_examples("ないと", "ないと"),
    "prohibitive": {
        "verb": ["書く → 書くな", "食べる → 食べるな"],
    },
    "enumerative": _tari_examples("たり", "だり"),
    "degree": {
        "verb": ["泣く → 泣くくらい", "死んだ → 死んだくらい"],
        "auxiliary_tai_nai": ["泣きたい → 泣きたいくらい", "見えない → 見えないくらい"],
        "adjective": ["痛い → 痛いくらい", "寒かった → 寒かったくらい"],
        "na": ["静か → 静かなくらい"],
        "na_past": ["静かだった → 静かだったくらい"],
        "noun": ["一時間 → 一時間くらい", "これ → これくらい"],
        "noun_na": ["馬鹿 → 馬鹿なくらい"],
        "noun_past": ["子供だった → 子供だったくらい"],
    },
    "desire_outward": _continuative_verb_examples("たがる"),
    "politeness_masu": _continuative_verb_examples("ます"),
    "volitional_to_connection": {
        "verb": ["書こう → 書こうと", "食べよう → 食べようと"],
    },
    "nominal_change_ni": {
        "na": ["静か → 静かに", "きれい → きれいに"],
        "noun": ["医者 → 医者に", "春 → 春に"],
        "adverb": ["色々 → 色々に"],
    },
    "adverbial_ni": {
        "na": ["静か → 静かに（歩く）", "丁寧 → 丁寧に（話す）"],
        "noun": ["本当 → 本当に", "自然 → 自然に"],
        "adverb": ["色々 → 色々に", "別 → 別に"],
    },
    "copula_aru": {
        "na": ["静か → 静かである", "重要 → 重要である"],
        "noun": ["学生 → 学生である", "事実 → 事実である"],
    },
    "copula_de": {
        "na": ["静か → 静かで"],
        "noun": ["学生 → 学生で", "雨 → 雨で"],
        "adverb": ["生憎 → 生憎で", "色々 → 色々で"],
    },
    "darou_modality": _judgement_examples("だろう"),
    "darou_question": _judgement_examples("だろうか"),
    "deshou_modality": _judgement_examples("でしょう"),
    "desire_ge": {
        "verb": ["言う → 言いたげ", "知る → 知りたげ"],
        "verb_irrealis_fallback": ["見る → 見たげ", "する → したげ"],
    },
    "mitai_modality": {
        "verb": ["降る → 降るみたいだ", "泣いた → 泣いたみたいだ"],
        "auxiliary_tai_nai": ["行きたい → 行きたいみたいだ", "来ない → 来ないみたいだ"],
        "adjective": ["高い → 高いみたいだ", "寒かった → 寒かったみたいだ"],
        "na": ["静か → 静かみたいだ", "好き → 好きみたいだ"],
        "noun": ["夢 → 夢みたいだ", "子供 → 子供みたいだ"],
    },
    "difficulty": _continuative_verb_examples("にくい"),
    "mama": {
        "verb": ["開ける → 開けたまま", "立つ → 立ったまま"],
        "ga_verb": ["ある → あるがまま"],
        "auxiliary_tai_nai": ["見たい → 見たいまま", "来ない → 来ないまま"],
        "adjective": ["古い → 古いまま", "若い → 若いまま"],
        "na": ["自由 → 自由なまま"],
        "na_past": ["静かだった → 静かだったまま"],
        "noun": ["靴 → 靴のまま", "昔 → 昔のまま"],
        "judgement_noun": ["学生だった → 学生だったまま"],
        "classical": ["ある → あるまま"],
    },
    "rashii_characteristic": {
        "noun": ["春 → 春らしい", "子供 → 子供らしい"],
    },
    "exemplification": {
        "enumerative": ["読んだり → 読んだりとか", "見たり → 見たりとか"],
        "verb": ["行く → 行くとか", "買った → 買ったとか"],
        "auxiliary_tai_nai": ["行きたい → 行きたいとか", "ない → ないとか"],
        "adjective": ["高い → 高いとか", "安い → 安いとか"],
        "na": ["静か → 静かとか", "暇 → 暇とか"],
        "noun": ["本 → 本とか", "映画 → 映画とか"],
    },
    "adjectival_naru": {
        "auxiliary": ["見たい → 見たくなる", "来ない → 来なくなる"],
        "adjective": ["高い → 高くなる", "良い → よくなる"],
    },
    "necessity_negative_ba_dame": _neg_cond_examples("なければだめ", "なければだめ"),
    "necessity_negative_ba_ikeru": _neg_cond_examples("なければいけない", "なければいけない"),
    "necessity_negative_tewa_dame": _neg_cond_examples("なくてはだめ", "なくてはだめ"),
    "necessity_negative_tewa_ikeru": _neg_cond_examples("なくてはいけない", "なくてはいけない"),
    "necessity_negative_tewa_naru": _neg_cond_examples("なくてはならない", "なくてはならない"),
    "necessity_negative_to_dame": _neg_cond_examples("ないとだめ", "ないとだめ"),
    "necessity_negative_to_ikeru": _neg_cond_examples("ないといけない", "ないといけない"),
    "necessity_negative_to_naru": _neg_cond_examples("ないとならない", "ないとならない"),
    "prohibition_tewa_condition_dame": _tewa_like_examples("てはだめ", "ではだめ"),
    "prohibition_tewa_condition_ikeru": _tewa_like_examples("てはいけない", "ではいけない"),
    "prohibition_tewa_condition_naru": _tewa_like_examples("てはならない", "ではならない"),

    # ================= BATCH 3 =================
    "completion": _continuative_verb_examples("切る"),
    "continuative_aspect": _continuative_verb_examples("続ける"),
    "corrective": _continuative_verb_examples("直す"),
    "failure": _continuative_verb_examples("損なう"),
    "inchoative": _continuative_verb_examples("出す"),
    "incomplete": _continuative_verb_examples("掛ける"),
    "iterative_aspect": _continuative_verb_examples("まくる"),
    "missed_opportunity": _continuative_verb_examples("そびれる"),
    "reluctance": _continuative_verb_examples("兼ねる"),
    "terminative": _continuative_verb_examples("終わる"),
    "contracted_te_iku": _contracted_te_examples("てく", "でく"),
    "contracted_te_iru": _contracted_te_examples("てる", "でる"),
    "contracted_te_oku": _contracted_te_examples("とく", "どく"),
    "te_ageru": _te_aux_examples(
        "あげる",
        include_voice_neg=True,
        voice_examples=["行かせて → 行かせてあげる", "休ませて → 休ませてあげる"],
    ),
    "te_aru": _te_aux_examples("ある"),
    "te_goran": _te_aux_examples("ごらん"),
    "te_hoshii": _te_aux_examples(
        "ほしい",
        include_voice_neg=True,
        voice_examples=["行かせて → 行かせてほしい", "読ませて → 読ませてほしい"],
    ),
    "te_iku": _te_aux_examples("いく"),
    "te_itadaku": _te_aux_examples(
        "いただく",
        include_voice_neg=True,
        voice_examples=["行かせて → 行かせていただく", "休ませて → 休ませていただく"],
    ),
    "te_kakaru": _te_aux_examples("かかる"),
    "te_kudasaru": _te_aux_examples(
        "くださる",
        include_voice_neg=True,
        voice_examples=["行かせて → 行かせてくださる", "休ませて → 休ませてくださる"],
    ),
    "te_kuru": _te_aux_examples(
        "くる",
        include_voice_neg=True,
        voice_examples=["呼ばれて → 呼ばれてくる", "任されて → 任されてくる"],
    ),
    "te_miru": _te_aux_examples("みる"),
    "te_miseru": _te_aux_examples("みせる"),
    "te_morau": _te_aux_examples(
        "もらう",
        include_voice_neg=True,
        voice_examples=["行かせて → 行かせてもらう", "休ませて → 休ませてもらう"],
    ),
    "te_naranai": _te_aux_examples("ならない", include_adj=True, include_na_noun=True),
    "te_oku": _te_aux_examples("おく"),
    "te_shimau": _te_aux_examples("しまう"),
    "te_yamanai": _te_aux_examples("やまない"),
    "te_yaru": _te_aux_examples(
        "やる",
        include_voice_neg=True,
        voice_examples=["行かせて → 行かせてやる", "遊ばせて → 遊ばせてやる"],
    ),
    "te_yuku": _te_aux_examples("ゆく"),
    "tari_dekiru": _tari_examples("たりできる", "だりできる"),
    "tari_suru": _tari_examples("たりする", "だりする"),
    "volitional_to_suru": {
        "verb": ["書こう → 書こうとする", "食べよう → 食べようとする"],
    },
    "negative_zuni": {
        "verb": ["書く → 書かず（に）", "来る → 来（こ）ず（に）"],
        "verb_ichidan_compat": ["見る → 見ず（に）", "食べる → 食べず（に）"],
        "adjective": ["美し → 美しからず", "良し → よからず"],
        "recovered_adjective": ["高い → 高からず"],
        "classical": ["あり → あらず", "す → せず"],
        "classical_ichidan_compat": ["見る → 見ず", "起く → 起きず"],
    },
    "classical_su": {
        "input0": ["書く → 書かす", "死ぬ → 死なす", "あり → あらす"],
    },
    "classical_raru": {
        "input0": ["見る → 見らる", "受く → 受けらる", "来る → 来（こ）らる"],
    },
    "classical_shimu": {
        "input0": ["行く → 行かしむ", "見る → 見しむ", "す → せしむ"],
    },
    "classical_keri": {
        "input0": ["咲く → 咲きけり", "見る → 見けり"],
        "input1": ["咲く → 咲きけり", "見る → 見けり"],
    },
    "classical_tsu": {
        "input0": ["見る → 見つ", "書く → 書きつ"],
    },
    "classical_tari_perfect": {
        "input0": ["咲く → 咲きたり", "見る → 見たり"],
    },
    "classical_ramu": _terminal_raben_examples("らむ"),
    "classical_kemu": {
        "input0": ["咲く → 咲きけむ", "見る → 見けむ"],
    },
    "classical_mashi": {
        "input0": ["咲く → 咲かまし", "見る → 見まし"],
    },
    "classical_ji": {
        "input0": ["行く → 行かじ", "見る → 見じ"],
    },
    "classical_maji": _terminal_raben_examples("まじ", include_ichidan_compat=True),
    "classical_mahoshi": {
        "input0": ["行く → 行かまほし", "見る → 見まほし"],
    },
    "classical_tashi": {
        "input0": ["聞く → 聞きたし", "見る → 見たし"],
    },
    "classical_meri": _terminal_raben_examples("めり"),
    "classical_rashi": _terminal_raben_examples("らし"),

    # ================= BATCH 4 =================
    "classical_kerashi": {
        "input0": ["来る → 来（き）にけらし", "咲く → 咲きけらし"],
    },
    "classical_muzu": {
        "input0": ["行く → 行かむず", "見る → 見むず"],
    },
    "classical_nari_hearsay": _terminal_raben_examples("なり"),
    "classical_tari_copula": {
        "input0_na": ["堂々 → 堂々たり", "悠然 → 悠然たり"],
        "input0_noun": ["君子 → 君子たり", "師 → 師たり"],
        "input0_adverb": ["青々 → 青々たり", "赤々 → 赤々たり"],
    },
    "classical_yaunari": {
        "input0_na": ["当然 → 当然のやうなり", "同様 → 同様のやうなり"],
        "input0_noun": ["花 → 花のやうなり", "雪 → 雪のやうなり"],
        "input1": ["咲く → 咲くやうなり", "流る → 流るるやうなり"],
    },
    "classical_gotokunari": {
        "input0_na": ["当然 → 当然のごとくなり", "同様 → 同様のごとくなり"],
        "input0_noun": ["花 → 花のごとくなり", "雪 → 雪のごとくなり"],
        "input1": ["行く → 行くがごとくなり", "流る → 流るるごとくなり"],
    },
    "classical_beranari": _terminal_raben_examples("べらなり"),
}


def attach_after_path_examples(kind: str, after: dict) -> None:
    """仅向清洗后（after）快照的常规接续路径附加临时审阅用 examples（跳过 internal 内部容错路径）。"""
    pb = after.get("paths")
    if not pb:
        return
    mapping = PATH_EXAMPLES.get(kind)
    if not mapping:
        raise KeyError(f"缺少算子 {kind!r} 的路径预置例句映射")
    for path in pb.get("paths", []):
        if path.get("internal"):
            path.pop("examples", None)
            continue
        pid = path.get("id")
        examples = mapping.get(pid)
        if not examples:
            raise KeyError(f"缺少算子 {kind!r} 路径 {pid!r} 的预置例句")
        path["examples"] = list(examples)
