"""第 2 批 50 条活用规则清洗方案（动词活用/条件/接续助词 26 + 判断/转换/插入 13 + 义务/禁止谓语构式 11）。"""


def build_batch_02_specs():
    """构建第 2 批 50 条规范化清洗方案。"""
    # 共用：tewa_condition 9 条规范路径（同时供 prohibition_tewa_condition_* 继承）
    def make_tewa_paths(branch_te="ては", branch_de="では"):
        return [
            {"id": "ichidan", "group": "动词／助动词", "label": "一段连用形", "steps": ["去る"], "branch": branch_te, "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["上一段", "下一段"], "exclude_previous_operators": ["causative", "passive_potential"], "exact_category": True, "next": {"equals": {"surface": ["て", "ちゃ"]}}},
            {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变き"], "branch": branch_te, "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["カ行変格"], "exact_category": True, "next": {"equals": {"surface": ["て", "ちゃ"]}}},
            {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变し"], "branch": branch_te, "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["サ行変格"], "exact_category": True, "next": {"equals": {"surface": ["て", "ちゃ"]}}},
            {"id": "godan_te", "group": "动词／助动词", "label": "五段清音", "steps": ["促音便／イ音便"], "branch": branch_te, "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": ["て", "ちゃ"]}}},
            {"id": "godan_de", "group": "动词／助动词", "label": "五段浊音", "steps": ["拨音便／イ音便"], "branch": branch_de, "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": ["で", "じゃ"]}}},
            {"id": "voice", "group": "动词／助动词", "label": "被动／使役连用形", "steps": ["去る"], "branch": branch_te, "categories": ["動詞", "助動詞"], "forms": ["continuative"], "previous_operators": ["causative", "passive_potential"], "exact_category": True, "next": {"equals": {"surface": ["て", "ちゃ"]}}},
            {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变く"], "branch": branch_te, "categories": ["形容詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True, "next": {"equals": {"surface": ["て", "ちゃ"]}}},
            {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "branch": branch_de, "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exact_category": True, "next": {"equals": {"surface": ["で", "じゃ"]}}},
            {"id": "noun", "group": "名词", "label": "词干", "steps": [], "branch": branch_de, "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exact_category": True, "next": {"equals": {"surface": ["で", "じゃ"]}}},
        ]

    tewa_paths = make_tewa_paths("ては", "では")

    # 共用：negative_tewa / negative_to 9 条规范路径（同时供 necessity_negative_tewa_* / necessity_negative_to_* 继承）
    neg_cond_paths = [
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

    # 共用：negative_ba 9 条路径（供 necessity_negative_ba_* 继承）
    neg_ba_paths = neg_cond_paths

    # 共用：普通形（终止形／连体形）路径（供 terminal_connections 拆分项复用）
    plain_terminal_paths = [
        {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
        {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
        {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
        {"id": "na", "group": "ナ形容词", "label": "词干＋だ", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula"], "exact_category": True},
        {"id": "na_past", "group": "ナ形容词", "label": "词干＋だった／でした", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
        {"id": "na_desu", "group": "ナ形容词", "label": "词干＋です", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["politeness_desu"], "exact_category": True},
        {"id": "noun", "group": "名词", "label": "词干＋だ", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula"], "exact_category": True},
        {"id": "noun_past", "group": "名词", "label": "词干＋だった／でした", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
        {"id": "noun_desu", "group": "名词", "label": "词干＋です", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["politeness_desu"], "exact_category": True},
    ]

    # 共用：past/tara 7 条规范路径构造器
    def make_ta_like_paths(surface_te, surface_de):
        br_te = surface_te[0]
        br_de = surface_de[0]
        return [
            {"id": "verb_te", "group": "动词／助动词", "label": "一段／变格／五段清音", "steps": ["连用形"], "branch": br_te, "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ", "助動詞-ダ", "助動詞-デス"], "exact_category": True, "next": {"equals": {"surface": surface_te}}},
            {"id": "verb_de", "group": "动词／助动词", "label": "五段浊音", "steps": ["拨音便／イ音便"], "branch": br_de, "categories": ["動詞", "助動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": surface_de}}},
            {"id": "auxiliary", "group": "动词／助动词", "label": "助动词：ます", "steps": ["变まし"], "branch": br_te, "categories": ["動詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-マス"], "exact_category": True},
            {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["变たかっ／なかっ"], "branch": br_te, "categories": ["形容詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
            {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变かっ"], "branch": br_te, "categories": ["形容詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
            {"id": "na", "group": "ナ形容词", "label": "词干＋だっ／でし", "steps": [], "branch": br_te, "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exact_category": True},
            {"id": "noun", "group": "名词", "label": "词干＋だっ／でし", "steps": [], "branch": br_te, "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exact_category": True},
        ]

    # たり列举专用 6 条规范路径（不承接 ます 与 でし）
    def make_tari_paths():
        return [
            {"id": "verb_te", "group": "动词／助动词", "label": "一段／变格／五段清音", "steps": ["连用形"], "branch": "たり", "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ", "助動詞-ダ", "助動詞-デス"], "exact_category": True, "next": {"equals": {"surface": ["たり"]}}},
            {"id": "verb_de", "group": "动词／助动词", "label": "五段浊音", "steps": ["拨音便／イ音便"], "branch": "だり", "categories": ["動詞", "助動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": ["だり"]}}},
            {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["变たかっ／なかっ"], "branch": "たり", "categories": ["形容詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
            {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变かっ"], "branch": "たり", "categories": ["形容詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
            {"id": "na", "group": "ナ形容词", "label": "词干＋だっ", "steps": [], "branch": "たり", "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exact_category": True},
            {"id": "noun", "group": "名词", "label": "词干＋だっ", "steps": [], "branch": "たり", "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exact_category": True},
        ]

    # 共用：判断与推量类（含副词两路）标准路径
    def make_judgement_paths(na_label="词干", noun_label="词干"):
        return [
            {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
            {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
            {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
            {"id": "na", "group": "ナ形容词", "label": na_label, "steps": [], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
            {"id": "noun", "group": "名词", "label": noun_label, "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
            {"id": "adverb", "group": "副词", "label": "情态词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
            {"id": "adverb_context", "group": "副词", "label": "一般词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "internal": True, "exact_category": True},
        ]

    return {
        # ================= VERB INFLECTION / CONDITIONS / CONNECTIVES (26) =================
        "imperative": {
            "score": 73, "grade": "C", "category": "verb",
            "issues": ["rule_group为「动词活用」", "input_label为日文「動詞」", "paths含助动词与文言但exe仅写動詞", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「命令」、input_label 改为「动词／助动词命令形」，input_category_mode 设为 judgement_compatible 并对齐 input_categories",
                "按六组规范合并「动词／助动词」路径，细化五段／一段／カ变（こい）／サ变（しろ／せよ）／助动词命令形变形说明",
                "为 morphology.form.imperative 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "命令", "input_label": "动词／助动词命令形", "input_category_mode": "judgement_compatible", "input_categories": ["動詞", "形容詞", "形状詞", "助動詞", "文語用言"]},
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "五段命令形", "steps": ["词尾变エ段"], "categories": ["動詞"], "forms": ["imperative"], "ctypes": ["五段"], "exact_category": True},
                {"id": "ichidan", "group": "动词／助动词", "label": "一段命令形", "steps": ["去る加ろ／よ"], "categories": ["動詞"], "forms": ["imperative"], "ctypes": ["上一段", "下一段"], "exact_category": True},
                {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变こい"], "categories": ["動詞"], "forms": ["imperative"], "ctypes": ["カ行変格"], "exact_category": True},
                {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变しろ／せよ"], "categories": ["動詞"], "forms": ["imperative"], "ctypes": ["サ行変格"], "exact_category": True},
                {"id": "auxiliary", "group": "动词／助动词", "label": "助动词命令形", "steps": ["去る"], "categories": ["動詞", "助動詞"], "forms": ["imperative"], "exclude_ctypes": ["五段", "上一段", "下一段", "カ行変格", "サ行変格"], "exact_category": True},
                {"id": "adjective", "group": "文言用言", "label": "イ形容词（固定残留）", "steps": [], "categories": ["形容詞"], "forms": ["imperative"], "exact_category": True},
                {"id": "na", "group": "文言用言", "label": "ナ形容词（固定残留）", "steps": [], "categories": ["形状詞"], "forms": ["imperative"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "命令形", "steps": [], "categories": ["文語用言"], "forms": ["imperative"], "exact_category": True},
            ],
            "exp": {
                "title": "命令形",
                "function_summary": "表示直接命令、要求或督促对方执行动作，多用于口语强制语气、标语或固定指令。",
                "connection": "五段动词词尾变エ段；一段动词去「る」加「ろ／よ」；「来る」作「こい」，「する」作「しろ／せよ」。",
                "example_pairs": [
                    {"ja": "早く起きろ。", "zh": "快点起床。"},
                    {"ja": "約束を守れ。", "zh": "遵守约定。"},
                ],
            },
            "expected_score": 97,
        },
        "conditional": {
            "score": 76, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」偏简", "paths含非六组「助动词」与重复「假定形／已然形」", "未显式设置output_form: conditional"],
            "summary": [
                "将 execution.rule_group 规范为「假定条件」、input_label 改为「用言假定形」，显式设置 output_form: \"conditional\"",
                "按六组规范细分五段／一段／カ・サ变／各类助动词（せる・れる・ます vs たい・ない・だ）与イ形容词假定形变化，消除统写「去る加れ」的歧义",
            ],
            "exe": {"rule_group": "假定条件", "input_label": "用言假定形", "output_form": "conditional"},
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "五段假定形", "steps": ["词尾变エ段"], "categories": ["動詞"], "forms": ["conditional"], "ctypes": ["五段"], "exact_category": True},
                {"id": "ichidan", "group": "动词／助动词", "label": "一段假定形", "steps": ["去る加れ"], "categories": ["動詞"], "forms": ["conditional"], "ctypes": ["上一段", "下一段"], "exact_category": True},
                {"id": "kuru_suru", "group": "动词／助动词", "label": "カ变／サ变假定形", "steps": ["来れ／すれ"], "categories": ["動詞"], "forms": ["conditional"], "ctypes": ["カ行変格", "サ行変格"], "exact_category": True},
                {"id": "auxiliary_verb", "group": "动词／助动词", "label": "助动词：せる／れる／ます", "steps": ["去る加れ／ます→ますれ"], "categories": ["動詞", "助動詞"], "forms": ["conditional"], "ctypes": ["助動詞-セル", "助動詞-サセル", "助動詞-レル", "助動詞-ラレル", "助動詞-マス"], "exact_category": True},
                {"id": "auxiliary_other", "group": "动词／助动词", "label": "助动词：たい／ない／だ", "steps": ["い变けれ／だ→なら"], "categories": ["形容詞", "助動詞"], "forms": ["conditional"], "ctypes": ["助動詞-タイ", "助動詞-ナイ", "助動詞-ダ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "假定形", "steps": ["词尾い变けれ"], "categories": ["形容詞"], "forms": ["conditional"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "假定形", "steps": [], "categories": ["形状詞"], "forms": ["conditional"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "已然形", "steps": [], "categories": ["文語用言"], "forms": ["conditional"], "exact_category": True},
            ],
            "exp": {
                "title": "假定形",
                "function_summary": "构成表示假定条件的基础词形，通常与「ば」配合表示前件成立时后件随之成立。",
                "connection": "动词词尾变エ段或加「れ」；イ形容词词尾「い」变「けれ」。",
                "example_pairs": [
                    {"ja": "読めば分かる。", "zh": "读了就会明白。"},
                    {"ja": "安ければ買う。", "zh": "便宜就买。"},
                ],
            },
            "expected_score": 97,
        },
        "tara_condition": {
            "score": 68, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "paths含非六组「判断」「助动词」", "steps末尾混入「たら／だら」且缺exact_category", "共用通用假定形concept"],
            "summary": [
                "将 execution.rule_group 规范为「条件接续」、input_label 改为「用言连用形或体言＋だっ／でし」，input_categories 补全「名詞」「代名詞」",
                "补充「だっ／でし＋たら」2-token sequences 序列，打通「静かだったら／学生だったら」体言条件链",
                "按《活用规则编写统一规范》§7.3 同构模板重构 7 条规范路径，彻底剔除 steps 末项「たら／だら」与冗余「及音便」",
                "建立独立 concept（grammar.conditional.tara），补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"concept": "grammar.conditional.tara"},
            "exe": {"rule_group": "条件接续", "input_label": "用言连用形或体言＋だっ／でし", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "rules": {
                "sequences": [
                    {
                        "kind": "tara_condition",
                        "head": 1,
                        "categories": ["名詞", "形状詞", "代名詞"],
                        "forms": ["stem", "terminal", "attributive"],
                        "tokens": [
                            {"equals": {"pos": ["助動詞"], "surface": ["だっ"], "ctype": ["助動詞-ダ"]}},
                            {"equals": {"ctype": ["助動詞-タ"], "pos": ["助動詞"]}, "contains": {"cform": ["仮定形", "已然形", "融合"]}},
                        ],
                    },
                    {
                        "kind": "tara_condition",
                        "head": 1,
                        "categories": ["名詞", "形状詞", "代名詞"],
                        "forms": ["stem", "terminal", "attributive"],
                        "tokens": [
                            {"equals": {"pos": ["助動詞"], "surface": ["でし"], "ctype": ["助動詞-デス"]}},
                            {"equals": {"ctype": ["助動詞-タ"], "pos": ["助動詞"]}, "contains": {"cform": ["仮定形", "已然形", "融合"]}},
                        ],
                    },
                ],
            },
            "paths": make_ta_like_paths(["たら"], ["だら"]),
            "exp": {
                "concept_id": "grammar.conditional.tara",
                "title": "たら（条件接续）",
                "function_summary": "表示假定条件或某动作完成后的顺承契机（有时作「だら」）；接过去时事实句时也可表示发现意外结果的契机。",
                "connection": "用言连用形或体言＋だっ／でし＋たら／だら。",
                "example_pairs": [
                    {"ja": "時間があったら、ぜひ遊びに来てください。", "zh": "如果有时间，请一定来玩。"},
                    {"ja": "駅に着いたら、電話をください。", "zh": "到车站后请给我打电话。"},
                ],
            },
            "expected_score": 98,
        },
        "tewa_condition": {
            "score": 66, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "sequences仅限接続助詞导致学生では／静かじゃ失配", "paths含非六组「否定」「助动词」", "steps末尾混入「ては／ちゃ」且缺exact_category", "共用通用假定形concept"],
            "summary": [
                "修复体言接续断链：在 sequences 中补充 助動詞-ダ 的「で＋は」与口语「じゃ」序列并添加 exclude_following 排除「ない／無い／ある」（避免劫持「ではない／じゃない／ではある」），并在「ナ形容词」「名词」路径对齐 stem／terminal／attributive／continuative",
                "将 execution.rule_group 规范为「条件接续」、input_label 改为「用言连用形或体言＋で」，input_categories 补全「名詞」「代名詞」，并补齐 display_forms",
                "按六组规范重构 9 条 tewa 路径（剔除不合法的「ます」与「たい／ない」，剔除 steps 末项「ては／ちゃ」「では／じゃ」，补充 exact_category: true），并建立独立 concept（grammar.conditional.tewa）",
            ],
            "def": {"concept": "grammar.conditional.tewa", "display_forms": ["ては", "では"]},
            "exe": {"rule_group": "条件接续", "input_label": "用言连用形或体言＋で", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "rules": {
                "sequences": [
                    {"kind": "tewa_condition", "tokens": [{"equals": {"pos": ["助詞"], "sub": ["接続助詞"], "surface": ["て", "で"]}}, {"equals": {"pos": ["助詞"], "sub": ["係助詞"], "surface": ["は"]}}], "forms": ["continuative"]},
                    {"kind": "tewa_condition", "tokens": [{"equals": {"pos": ["助詞"], "sub": ["接続助詞"], "surface": ["ちゃ", "じゃ"]}}], "forms": ["continuative"], "phenomena": ["phenomenon:contraction"]},
                    {"kind": "tewa_condition", "tokens": [{"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ダ"], "surface": ["で"]}}, {"equals": {"pos": ["助詞"], "sub": ["係助詞"], "surface": ["は"]}}], "categories": ["形状詞", "名詞", "代名詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exclude_following": {"equals": {"base": ["ない", "無い", "ある"]}}},
                    {"kind": "tewa_condition", "tokens": [{"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ダ"], "surface": ["じゃ"]}}], "categories": ["形状詞", "名詞", "代名詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exclude_following": {"equals": {"base": ["ない", "無い", "ある"]}}, "phenomena": ["phenomenon:contraction"]},
                ],
            },
            "paths": tewa_paths,
            "exp": {
                "concept_id": "grammar.conditional.tewa",
                "title": "ては（条件接续）",
                "function_summary": "提示前项作为消极条件或反复触发的契机（口语中常作「ちゃ／じゃ」），后项多接不良结果或评价；也是禁止构式「てはいけない」的前缀。",
                "connection": "用言て形或体言＋で＋は（口语常作「ちゃ／じゃ」）。",
                "example_pairs": [
                    {"ja": "そんなに食べてはお腹を壊すよ。", "zh": "那样吃下去会吃坏肚子的。"},
                    {"ja": "雨が降っては外で遊べない。", "zh": "一下雨就没法在外面玩了。"},
                ],
            },
            "expected_score": 98,
        },
        "to_condition": {
            "score": 71, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "与逆接・原因共用terminal_connections", "共用通用假定形concept"],
            "summary": [
                "从共用 terminal_connections 拆出独立 connection_rule: \"to_condition\"，将 rule_group 规范为「条件接续」、input_label 改为「体言＋だ或用言终止形」",
                "补齐 input_categories 中的「名詞」「代名詞」，按六组规范重构 9 条路径（剔除兜底 other 与文言，steps 置 []）",
                "建立独立 concept（grammar.conditional.to），补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"concept": "grammar.conditional.to"},
            "exe": {"rule_group": "条件接续", "input_label": "体言＋だ或用言终止形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "to_condition",
            "path_rule_id": "to_condition",
            "path_label": "条件接续",
            "paths": plain_terminal_paths,
            "exp": {
                "concept_id": "grammar.conditional.to",
                "title": "と（条件接续）",
                "function_summary": "表示前项条件一经成立，后项便自然、必然或习惯性地出现；接在过去动作后也可表示随即发现某情况。",
                "connection": "用言终止形（连体形）或体言＋だ＋と。",
                "example_pairs": [
                    {"ja": "春になると、桜が咲く。", "zh": "一到春天，樱花就会开放。"},
                    {"ja": "このボタンを押すと、ドアが開く。", "zh": "一按这个按钮，门就会打开。"},
                ],
            },
            "expected_score": 98,
        },
        "nara_condition": {
            "score": 73, "grade": "C", "category": "judgement",
            "issues": ["rule_group为「判断与推量」", "paths含冗余「词干／终止形／连体形」及副词黑话", "共用通用假定形concept"],
            "summary": [
                "将 execution.rule_group 规范为「条件接续」、input_label 改为「体言词干或普通形」，input_categories 补全「副詞」",
                "为 rules.sequences[0].categories 补充「副詞」（覆盖「いろいろなら」），按六组规范合并「动词／助动词」并清洗副词标签",
                "建立独立 concept（grammar.conditional.nara），补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"concept": "grammar.conditional.nara"},
            "exe": {"rule_group": "条件接续", "input_label": "体言词干或普通形", "input_categories": ["名詞", "代名詞", "形状詞", "副詞", "形容詞", "動詞", "助動詞"]},
            "rules": {
                "sequences": [{
                    "kind": "nara_condition",
                    "tokens": [{"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ダ"], "surface": ["なら"]}}],
                    "forms": ["stem", "terminal", "attributive"],
                    "categories": ["動詞", "形容詞", "助動詞", "名詞", "形状詞", "代名詞", "副詞"],
                }],
            },
            "paths": make_judgement_paths("词干", "词干"),
            "exp": {
                "concept_id": "grammar.conditional.nara",
                "title": "なら（条件接续）",
                "function_summary": "承接对方话题或假设前提，在此前提下提出说话人的判断、建议或打算。",
                "connection": "名词／ナ形容词词干或用言普通形＋なら。",
                "example_pairs": [
                    {"ja": "日本へ行くなら、春がいい。", "zh": "如果去日本的话，春天不错。"},
                    {"ja": "明日暇なら、映画を見に行きませんか。", "zh": "明天要是有空的话，一起去看电影吗？"},
                ],
            },
            "expected_score": 97,
        },
        "concessive_connection": {
            "score": 68, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "与现代ば共用ba规则组", "共用现代けれどもconcept", "缺example_pair"],
            "summary": [
                "从共用 ba 拆出独立 connection_rule: \"concessive\"，仅保留「文言用言｜已然形」路径，彻底与现代条件「ば」分离",
                "将 execution.rule_group 规范为「文言逆接」、input_label 改为「文言用言已然形」，input_categories 设为 [\"文語用言\", \"動詞\", \"形容詞\", \"形状詞\", \"助動詞\"]",
                "为 concessive_connection 建立独立 concept（grammar.classical.do）及 2 条文言双语 example_pair",
            ],
            "def": {"concept": "grammar.classical.do"},
            "exe": {"rule_group": "文言逆接", "input_label": "文言用言已然形", "input_categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"]},
            "connection_rule": "concessive",
            "path_rule_id": "concessive",
            "path_label": "文言逆接",
            "paths": [
                {"id": "classical", "group": "文言用言", "label": "已然形", "steps": [], "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["conditional"], "exact_category": True},
            ],
            "exp": {
                "concept_id": "grammar.classical.do",
                "title": "ど／ども（文言逆接）",
                "function_summary": "文言逆接助词，接在用言或助动词已然形后，表示既定事实下的转折或让步。",
                "connection": "文言用言已然形＋ど／ども。",
                "example_pairs": [
                    {"ja": "待てど暮らせど来ず。", "zh": "左等右等也不见人来。"},
                    {"ja": "春は来れども花咲かず。", "zh": "虽已是春天，花却未开。"},
                ],
            },
            "expected_score": 97,
        },
        "ga_connection": {
            "score": 78, "grade": "B", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "共用terminal_connections含非六组「名词」且缺名詞/代名詞入参"],
            "summary": [
                "从共用 terminal_connections 拆出独立 connection_rule: \"ga_connection\"（与条件と等分离），将 rule_group 规范为「逆接与铺垫」、input_label 改为「体言＋だ或用言普通形」",
                "补齐 input_categories 中的「名詞」「代名詞」，按六组规范重构 9 条路径（剔除兜底 other 与文言，steps 置 []）",
                "补充 2 条双语 example_pair（覆盖转折与铺垫）",
            ],
            "exe": {"rule_group": "逆接与铺垫", "input_label": "体言＋だ或用言普通形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "ga_connection",
            "path_rule_id": "ga_connection",
            "path_label": "逆接／铺垫",
            "paths": plain_terminal_paths,
            "exp": {
                "title": "が（逆接／铺垫）",
                "function_summary": "连接两个分句，表示前后内容的转折、对比，也常用于引出话题或委婉铺垫后续请求。",
                "connection": "用言终止形或体言＋だ＋が。",
                "example_pairs": [
                    {"ja": "値段は高いが、品質はいい。", "zh": "价格虽然贵，但质量很好。"},
                    {"ja": "すみませんが、駅への道を教えてください。", "zh": "打扰一下，请问去车站怎么走？"},
                ],
            },
            "expected_score": 97,
        },
        "kara_connection": {
            "score": 78, "grade": "B", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "共用terminal_connections且缺名詞/代名詞入参"],
            "summary": [
                "从共用 terminal_connections 拆出独立 connection_rule: \"kara_connection\"，将 rule_group 规范为「原因与理由」、input_label 改为「体言＋だ或用言普通形」",
                "补齐 input_categories 中的「名詞」「代名詞」，按六组规范重构 9 条路径（剔除兜底 other 与文言）并补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "原因与理由", "input_label": "体言＋だ或用言普通形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "kara_connection",
            "path_rule_id": "kara_connection",
            "path_label": "原因与理由",
            "paths": plain_terminal_paths,
            "exp": {
                "title": "から（原因）",
                "function_summary": "将前项的事实或主观判断作为后项行动、结论或请求的理由，口语与主观说明中常用。",
                "connection": "用言终止形或体言＋だ＋から。",
                "example_pairs": [
                    {"ja": "雨が降っているから、傘を持っていこう。", "zh": "因为在下雨，带把伞去吧。"},
                    {"ja": "明日は試験だから、早く寝ます。", "zh": "因为明天考试，我要早点睡。"},
                ],
            },
            "expected_score": 97,
        },
        "kedo_connection": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "concept缺example_pair", "共用terminal_connections且缺名詞/代名詞入参"],
            "summary": [
                "从共用 terminal_connections 拆出独立 connection_rule: \"kedo_connection\"，将 rule_group 规范为「逆接与铺垫」、input_label 改为「体言＋だ或用言普通形」",
                "补齐 input_categories 中的「名詞」「代名詞」，按六组规范重构 9 条路径（剔除兜底 other 与文言）并为 grammar.connective.kedo 补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "逆接与铺垫", "input_label": "体言＋だ或用言普通形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "kedo_connection",
            "path_rule_id": "kedo_connection",
            "path_label": "逆接／铺垫",
            "paths": plain_terminal_paths,
            "exp": {
                "title": "けど（逆接／铺垫）",
                "function_summary": "「けれど／けれども」的口语简略形式，连接分句表示转折、铺垫、保留或委婉收尾。",
                "connection": "用言终止形或体言＋だ＋けど。",
                "example_pairs": [
                    {"ja": "行きたかったけど、時間がなかった。", "zh": "本来想去，但没有时间。"},
                    {"ja": "ちょっと聞きたいことがあるんだけど。", "zh": "我有点事想问一下。"},
                ],
            },
            "expected_score": 97,
        },
        "keredomo_connection": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "concept缺example_pair", "共用terminal_connections且缺名詞/代名詞入参"],
            "summary": [
                "从共用 terminal_connections 拆出独立 connection_rule: \"keredomo_connection\"，将 rule_group 规范为「逆接与铺垫」、input_label 改为「体言＋だ或用言普通形」",
                "补齐 input_categories 中的「名詞」「代名詞」，按六组规范重构 9 条路径（剔除兜底 other 与文言）并为 grammar.connective.keredomo 补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "逆接与铺垫", "input_label": "体言＋だ或用言普通形", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "keredomo_connection",
            "path_rule_id": "keredomo_connection",
            "path_label": "逆接／铺垫",
            "paths": plain_terminal_paths,
            "exp": {
                "title": "けれども（逆接／铺垫）",
                "function_summary": "连接前后分句表示转折或让步，也用于委婉铺垫或保留余地；口语中常作「けれど」「けど」。",
                "connection": "用言终止形或体言＋だ＋けれども。",
                "example_pairs": [
                    {"ja": "説明は聞いたけれども、まだよく分からない。", "zh": "虽然听了说明，但还是不太明白。"},
                    {"ja": "少し高いけれども、長く使えそうだ。", "zh": "虽然有点贵，但看起来能用很久。"},
                ],
            },
            "expected_score": 97,
        },
        "node_connection": {
            "score": 70, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "共用attributive_connections允许无标记名词＋ので", "concept缺example_pair"],
            "summary": [
                "从共用 attributive_connections 拆出独立 connection_rule: \"node\"，区分 attributive_na（「词干＋な」）与 copula_past（「词干＋だった／でした」），禁止无标记「名词＋ので」",
                "将 rule_group 规范为「原因与理由」、input_label 改为「用言连体形或体言＋な」，补齐 input_categories 中的「名詞」「代名詞」",
                "为 grammar.connective.node 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "原因与理由", "input_label": "用言连体形或体言＋な", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "node",
            "path_rule_id": "node",
            "path_label": "原因（ので）",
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
                "title": "ので（原因）",
                "function_summary": "以前项客观原因自然引出后项结果，语气通常比「から」更委婉客观；口语中常作「んで」。",
                "connection": "用言普通形（连体形）或名词／ナ形容词＋な＋ので。",
                "example_pairs": [
                    {"ja": "電車が遅れたので、会議に間に合わなかった。", "zh": "因为电车晚点了，没赶上会议。"},
                    {"ja": "今日は日曜日なので、道が空いている。", "zh": "因为今天是周日，路上很空。"},
                ],
            },
            "expected_score": 97,
        },
        "nagara_connection": {
            "score": 82, "grade": "B", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "共用continuative含不合法的助动词及形容词入参"],
            "summary": [
                "从共用 continuative 拆出独立 connection_rule: \"nagara\"，将 rule_group 规范为「伴随／转折」、input_label 改为「动词连用形」，input_categories 收敛为 [\"動詞\", \"助動詞\"]",
                "按六组规范合并为「动词／助动词」路径，补充覆盖「同时伴随」与「虽…但…」的 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "伴随／转折", "input_label": "动词连用形", "input_category_mode": "exact", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "nagara",
            "path_rule_id": "nagara",
            "path_label": "伴随／转折",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "title": "ながら（伴随）",
                "function_summary": "表示同一主体同时进行两项动作，前项为伴随背景；接在状态或认知动词后也可表示逆接「虽然……却……」。",
                "connection": "动词／助动词连用形＋ながら。",
                "example_pairs": [
                    {"ja": "音楽を聞きながら、本を読む。", "zh": "一边听音乐，一边看书。"},
                    {"ja": "真実を知っていながら、何も言わなかった。", "zh": "明明知道真相，却什么也没说。"},
                ],
            },
            "expected_score": 97,
        },
        "tsutsu_connection": {
            "score": 82, "grade": "B", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "共用continuative含不合法的形容词/形状词入参"],
            "summary": [
                "从共用 continuative 拆出独立 connection_rule: \"tsutsu\"，将 rule_group 规范为「伴随／转折」、input_label 改为「动词连用形」，input_categories 收敛为 [\"動詞\", \"助動詞\"]",
                "补充 2 条双语 example_pair（覆盖书面伴随与逆接）",
            ],
            "exe": {"rule_group": "伴随／转折", "input_label": "动词连用形", "input_category_mode": "exact", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "tsutsu",
            "path_rule_id": "tsutsu",
            "path_label": "伴随／持续",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "title": "つつ（伴随／持续）",
                "function_summary": "用于书面或正式表达，表示两个动作同时进行，也可表示逆接「虽然……却……」（后接「ある／いる」表示动作持续进行）。",
                "connection": "动词连用形＋つつ。",
                "example_pairs": [
                    {"ja": "将来のことを考えつつ、今できることに取り組む。", "zh": "一边思考将来，一边着手眼下能做的事。"},
                    {"ja": "体に悪いと知りつつ、夜更かしをしてしまう。", "zh": "明知对身体不好，还是会熬夜。"},
                ],
            },
            "expected_score": 97,
        },
        "negative_volitional": {
            "score": 80, "grade": "B", "category": "verb",
            "issues": ["rule_group为「动词活用」", "input_label为日文「動詞」", "paths未拆分五段终止形与一段/变格未然・终止形", "steps重复label"],
            "summary": [
                "将 execution.rule_group 规范为「否定推量／意志」、input_label 改为「动词／助动词未然或终止形」，input_categories 补充「助動詞」",
                "按六组规范细分「动词／助动词」下五段终止形、一段／变格／助动词未然形与终止形路径（消除未然形与终止形混写），并补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "否定推量／意志", "input_label": "动词／助动词未然或终止形", "input_categories": ["動詞", "助動詞"]},
            "paths": [
                {"id": "godan", "group": "动词／助动词", "label": "五段终止形", "steps": [], "categories": ["動詞"], "forms": ["terminal", "attributive"], "ctypes": ["五段"], "exact_category": True},
                {"id": "ichidan_irrealis", "group": "动词／助动词", "label": "一段未然形", "steps": ["去る"], "categories": ["動詞"], "forms": ["irrealis", "continuative"], "ctypes": ["上一段", "下一段"], "exact_category": True},
                {"id": "kuru_suru_irrealis", "group": "动词／助动词", "label": "カ变／サ变未然形", "steps": ["变こ／し"], "categories": ["動詞"], "forms": ["irrealis", "continuative"], "ctypes": ["カ行変格", "サ行変格"], "exact_category": True},
                {"id": "auxiliary_irrealis", "group": "动词／助动词", "label": "助动词未然形", "steps": ["去る"], "categories": ["動詞", "助動詞"], "forms": ["irrealis", "continuative"], "exclude_ctypes": ["五段", "上一段", "下一段", "カ行変格", "サ行変格"], "exact_category": True},
                {"id": "other_verb_terminal", "group": "动词／助动词", "label": "一段／变格／助动词终止形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["五段"], "exact_category": True},
            ],
            "exp": {
                "title": "まい（否定推量／否定意志）",
                "function_summary": "表示说话人推测某事大概不会发生，或表达决意不再做某事（多用于书面或较郑重语气）。",
                "connection": "五段动词终止形；一段・变格动词未然形或终止形＋まい（「する」可作「しまい／するまい」）。",
                "example_pairs": [
                    {"ja": "二度と同じ過ちは繰り返すまい。", "zh": "决不再犯同样的错误。"},
                    {"ja": "彼もそこまで無理は言うまい。", "zh": "他大概也不会说那么勉强的话吧。"},
                ],
            },
            "expected_score": 97,
        },
        "negative_de": {
            "score": 60, "grade": "D", "category": "verb",
            "issues": ["共用negative_conditions含形容词/形状词导致误导", "rule_group为「动词活用」", "input_label为日文「動詞」", "concept缺example_pair"],
            "summary": [
                "从 negative_conditions 拆出独立 connection_rule: \"negative_de\"（仅保留动词与使役／被动助动词未然形，一段／サ变兼容 UniDic 连用切分，剔除不合语法的形容词／名词＋ないで）",
                "将 execution.rule_group 规范为「否定接续」、input_label 改为「动词／助动词未然形」、input_categories 补充「助動詞」",
                "为 grammar.connective.naide 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "否定接续", "input_label": "动词／助动词未然形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "negative_de",
            "path_rule_id": "negative_de",
            "path_label": "否定接续（ないで）",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "五段未然形", "steps": ["词尾变ア段（词尾う→わ）"], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["五段"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "ichidan", "group": "动词／助动词", "label": "一段未然形", "steps": ["去る"], "categories": ["動詞"], "forms": ["irrealis", "continuative"], "ctypes": ["上一段", "下一段"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "kuru", "group": "动词／助动词", "label": "カ变：来る", "steps": ["变こ"], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["カ行変格"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "suru", "group": "动词／助动词", "label": "サ变：する", "steps": ["变し"], "categories": ["動詞"], "forms": ["irrealis", "continuative"], "ctypes": ["サ行変格"], "exclude_previous_operators": ["passive_potential", "causative"], "exact_category": True},
                {"id": "auxiliary", "group": "动词／助动词", "label": "助动词未然形", "steps": ["れる→れ / せる→せ"], "categories": ["動詞", "助動詞"], "forms": ["irrealis"], "previous_operators": ["passive_potential", "causative"], "exact_category": True},
            ],
            "exp": {
                "title": "ないで（否定接续）",
                "function_summary": "表示在未执行前项动作的状态下进行后项，或舍弃前项而选择后项（「〜ないでください」表示请求不要做某事）。",
                "connection": "动词／助动词未然形＋ないで。",
                "example_pairs": [
                    {"ja": "辞書を見ないで読んでみてください。", "zh": "请试着不查词典读一下。"},
                    {"ja": "どこへも行かないで、家にいた。", "zh": "哪里也没去，待在家里。"},
                ],
            },
            "expected_score": 98,
        },
        "negative_tewa": {
            "score": 57, "grade": "D", "category": "verb",
            "issues": ["exe限exact動詞但seq/paths含形容词/形状词导致运行时报错", "rule_group为「动词活用」", "input_label为日文「動詞」", "共用通用假定形concept"],
            "summary": [
                "修复运行时报错：将 execution.input_category_mode 改为 judgement_compatible，补全 input_categories",
                "将 rule_group 规范为「否定条件」、input_label 改为「用言未然／连用或体言＋で」，拆出独立规则组 negative_tewa",
                "建立独立 concept（grammar.conditional.nakutewa），补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"concept": "grammar.conditional.nakutewa"},
            "exe": {"rule_group": "否定条件", "input_label": "用言未然／连用或体言＋で", "input_category_mode": "judgement_compatible", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "negative_tewa",
            "path_rule_id": "negative_tewa",
            "path_label": "否定条件（なくては）",
            "paths": neg_cond_paths,
            "exp": {
                "concept_id": "grammar.conditional.nakutewa",
                "title": "なくては（否定条件）",
                "function_summary": "表示如果前项不成立或未实施，后项就无法成立或带来不良后果（口语中常作「なくちゃ」）。",
                "connection": "动词未然形／イ形容词连用形く／名词・ナ形容词＋で＋なくては。",
                "example_pairs": [
                    {"ja": "早く出発しなくては、間に合わない。", "zh": "不早点出发的话就赶不上了。"},
                    {"ja": "部屋が静かでなくては眠れない。", "zh": "房间不安静的话就睡不着。"},
                ],
            },
            "expected_score": 98,
        },
        "negative_to": {
            "score": 57, "grade": "D", "category": "verb",
            "issues": ["exe限exact動詞但seq/paths含形容词/形状词导致运行时报错", "rule_group为「动词活用」", "input_label为日文「動詞」", "共用通用假定形concept"],
            "summary": [
                "修复运行时报错：将 execution.input_category_mode 改为 judgement_compatible，补全 input_categories",
                "将 rule_group 规范为「否定条件」、input_label 改为「用言未然／连用或体言＋で」，拆出独立规则组 negative_to",
                "建立独立 concept（grammar.conditional.naito），补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"concept": "grammar.conditional.naito"},
            "exe": {"rule_group": "否定条件", "input_label": "用言未然／连用或体言＋で", "input_category_mode": "judgement_compatible", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "connection_rule": "negative_to",
            "path_rule_id": "negative_to",
            "path_label": "否定条件（ないと）",
            "paths": neg_cond_paths,
            "exp": {
                "concept_id": "grammar.conditional.naito",
                "title": "ないと（否定条件）",
                "function_summary": "表示如果不满足前项条件就会引发某种结果；用于劝告或自我督促时常引出「いけない／だめだ」。",
                "connection": "动词未然形／イ形容词连用形く／名词・ナ形容词＋で＋ないと。",
                "example_pairs": [
                    {"ja": "急がないと、終電に乗り遅れる。", "zh": "不快点的话会赶不上末班车。"},
                    {"ja": "もっと安くないと売れない。", "zh": "不再便宜点就卖不出去。"},
                ],
            },
            "expected_score": 98,
        },
        "prohibitive": {
            "score": 73, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」与exe范围不符（实际仅接动词终止形）", "concept混杂感叹终助词且缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「禁止」、input_label 改为「动词／助动词终止形」，input_categories 收敛为 [\"動詞\", \"助動詞\"]",
                "按六组规范合并为「动词／助动词｜终止形」，steps 置 []",
                "明确区分终助词「な（禁止）」释义并补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "禁止", "input_label": "动词／助动词终止形", "input_category_mode": "exact", "input_categories": ["動詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 51,
                    "action": "attach",
                    "when": [{
                        "next": {"equals": {"pos": ["助詞"], "sub": ["終助詞"], "surface": ["な"]}},
                        "forms": ["terminal", "attributive"],
                        "categories": ["動詞", "助動詞"],
                    }],
                    "kinds": ["prohibitive"],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "な（禁止）",
                "function_summary": "接在动词终止形后表示直接禁止对方做某事，语气较强硬，多见于口语提醒、命令或警示语。",
                "connection": "动词（含被动／使役助动词）终止形＋な。",
                "example_pairs": [
                    {"ja": "危ないから、ここに触るな。", "zh": "很危险，别碰这里。"},
                    {"ja": "つまらないことで諦めるな。", "zh": "别因为无聊的小事就放弃。"},
                ],
            },
            "expected_score": 97,
        },
        "enumerative": {
            "score": 66, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "features[0]漏浊音だり且缺display_forms/variants", "paths含非六组「判断」「助动词」且steps混入「たり／だり」", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「列举」、input_label 改为「用言连用形或体言＋だっ」，input_categories 补全「名詞」「代名詞」并移除「文語用言」",
                "为 rules.features[0] 补充浊音表记「だり」，补充「だっ＋たり」2-token sequences 序列以支持体言列举，并补齐 definition.display_forms 与 variants 映射",
                "按 たり 类专用 6 路模板重构路径（剔除不合法的「ます」与「でし」，剔除 steps 中的目标词「たり／だり」）并补充双语 example_pair",
            ],
            "def": {"display_forms": ["たり", "だり"], "variants": [{"token": {"equals": {"surface": ["だり"]}}, "form": "だり"}]},
            "exe": {"rule_group": "列举", "input_label": "用言连用形或体言＋だっ", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "rules": {
                "features": [{
                    "kind": "enumerative",
                    "token": {"equals": {"ctype": ["助動詞-タ"], "surface": ["たり", "だり"]}, "contains": {"cform": ["一般"]}},
                }],
                "sequences": [
                    {
                        "kind": "enumerative",
                        "head": 1,
                        "categories": ["名詞", "形状詞", "代名詞"],
                        "forms": ["stem", "terminal", "attributive"],
                        "tokens": [
                            {"equals": {"pos": ["助動詞"], "surface": ["だっ"], "ctype": ["助動詞-ダ"]}},
                            {"equals": {"ctype": ["助動詞-タ"], "pos": ["助動詞"], "surface": ["たり"]}, "contains": {"cform": ["一般"]}},
                        ],
                    },
                ],
            },
            "paths": make_tari_paths(),
            "exp": {
                "title": "たり（列举）",
                "function_summary": "从多项动作或状态中举出代表性例子（有时作「だり」），常以「〜たり〜たりする」或单用接「する」构成谓语。",
                "connection": "用言连用形或体言＋だっ＋たり／だり。",
                "example_pairs": [
                    {"ja": "休日は本を読んだり、散歩したりする。", "zh": "休息日看看书、散散步。"},
                    {"ja": "天気は暑かったり寒かったりだ。", "zh": "天气时冷时热。"},
                ],
            },
            "expected_score": 98,
        },
        "degree": {
            "score": 73, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "paths含非六组「名词」且缺exact_category外的六组合并", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「程度与约量」、input_label 改为「体言词干或用言普通形」",
                "按六组规范合并「动词／助动词」路径，无变形路径 steps 置 []",
                "为 grammar.particle.kurai 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "程度与约量", "input_label": "体言词干或用言普通形"},
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干＋な", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "na_past", "group": "ナ形容词", "label": "词干＋だった／でした", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exclude_previous_operators": ["attributive_na", "copula_past"], "exact_category": True},
                {"id": "noun_na", "group": "名词", "label": "词干＋な", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "noun_past", "group": "名词", "label": "词干＋だった／でした", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
            ],
            "exp": {
                "title": "くらい／ぐらい（程度／约量）",
                "function_summary": "表示大致的数量、程度范围，或举出最低限度作为基准（「くらい」有时作「ぐらい」）。",
                "connection": "数量词・名词词干／用言普通形＋くらい（ぐらい）。",
                "example_pairs": [
                    {"ja": "ここから駅まで十分くらいかかる。", "zh": "从这里到车站大概要花十分钟。"},
                    {"ja": "名前を書くくらいは誰でもできる。", "zh": "至少写个名字是谁都能做到的。"},
                ],
            },
            "expected_score": 97,
        },
        "desire_outward": {
            "score": 76, "grade": "C", "category": "verb",
            "issues": ["rule_group为「动词活用」", "input_label为日文「動詞」", "共用continuative含多余词类", "concept缺example_pair"],
            "summary": [
                "从共用 continuative 拆出独立 connection_rule: \"desire_outward\"，将 rule_group 规范为「愿望表现」、input_label 改为「动词／助动词连用形」",
                "按六组规范合并为「动词／助动词」路径，为 grammar.modality.tagaru 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "愿望表现", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "desire_outward",
            "path_rule_id": "desire_outward",
            "path_label": "愿望表现（たがる）",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "title": "たがる（愿望表现）",
                "function_summary": "描述第三人称从神情或言行中流露出的愿望（区别于第一人称自述的「たい」）；常用作「〜たがっている」。",
                "connection": "动词连用形＋たがる。",
                "example_pairs": [
                    {"ja": "弟はそのゲームをやりたがっている。", "zh": "弟弟很想玩那个游戏。"},
                    {"ja": "犬が外に出たがる。", "zh": "小狗老想跑到外面去。"},
                ],
            },
            "expected_score": 97,
        },
        "politeness_masu": {
            "score": 85, "grade": "B", "category": "verb",
            "issues": ["input_label为日文「動詞」", "共用continuative且缺助動詞入参（如使役・被动＋ます）"],
            "summary": [
                "从共用 continuative 拆出独立 connection_rule: \"politeness_masu\"，将 input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "按六组规范区分普通动词与使役／被动助动词连用形，并补充 2 条双语 example_pair",
            ],
            "exe": {"input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "politeness_masu",
            "path_rule_id": "politeness_masu",
            "path_label": "敬体（ます）",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "title": "ます（敬体）",
                "function_summary": "接在动词连用形后，以礼貌语体陈述动作或状态（过去为「ました」，否定为「ません」，意向为「ましょう」）。",
                "connection": "动词或使役／被动助动词连用形＋ます。",
                "example_pairs": [
                    {"ja": "毎朝七時に起きます。", "zh": "每天早上七点起床。"},
                    {"ja": "先生に勧められました。", "zh": "得到了老师的推荐。"},
                ],
            },
            "expected_score": 98,
        },
        "volitional_to_connection": {
            "score": 76, "grade": "C", "category": "verb",
            "issues": ["paths label/steps混入「＋と（后接する）」与目标词", "concept混杂且缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「意向引用」、input_label 改为「动词／助动词意向形」、input_categories 补充「助動詞」",
                "按六组规范合并为「动词／助动词｜意向形」，剔除 steps 中混入的目标词「と」与「する」",
                "补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "意向引用", "input_label": "动词／助动词意向形", "input_categories": ["動詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 0,
                    "action": "attach",
                    "kinds": ["volitional_to_connection"],
                    "when": [{
                        "next": {"equals": {"pos": ["助詞"], "sub": ["格助詞"], "surface": ["と"]}},
                        "categories": ["動詞", "助動詞"],
                        "forms": ["volitional"],
                        "following": {"equals": {"pos": ["動詞"], "base": ["する", "為る"]}},
                    }],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "意向形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["volitional"], "exact_category": True},
            ],
            "exp": {
                "title": "意向形＋と（尝试／即将）",
                "function_summary": "将动词意向形作为引语或动向起点，后接「する」构成「ようとする」表示尝试或即将发生。",
                "connection": "动词意向形＋と（后接「する」）。",
                "example_pairs": [
                    {"ja": "家を出ようとしたとき、雨が降り出した。", "zh": "正要出门时，下起雨来了。"},
                    {"ja": "彼は自分の力で解決しようとしている。", "zh": "他正试图靠自己的力量解决。"},
                ],
            },
            "expected_score": 97,
        },
        "nominal_change_ni": {
            "score": 81, "grade": "B", "category": "verb",
            "issues": ["rule_group为「变化接续」", "paths含非六组「名词」", "缺副词路径（いろいろになる）"],
            "summary": [
                "将 execution.rule_group 规范为「变化过渡」、input_label 改为「体言词干」",
                "按六组规范重构 nominal_change 路径为「ナ形容词」「名词」「副词」3 条「词干」（steps 置 []），并对齐 input_categories",
            ],
            "exe": {"rule_group": "变化过渡", "input_label": "体言或副词词干", "input_categories": ["名詞", "代名詞", "形状詞", "副詞"]},
            "rules": {
                "connections": [{
                    "index": 29,
                    "action": "attach",
                    "when": [{
                        "next": {"equals": {"pos": ["助詞"], "sub": ["格助詞"], "surface": ["に"]}},
                        "forms": ["stem"],
                        "categories": ["名詞", "代名詞", "形状詞", "副詞"],
                        "following": {"equals": {"pos": ["動詞"], "base": ["なる", "成る"]}},
                    }],
                    "kinds": ["nominal_change_ni"],
                }],
            },
            "paths": [
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
            ],
            "exp": {
                "title": "に（变化过渡）",
                "function_summary": "接在名词或部分副词词干后引出变化结果，与「なる／する」等配合表示状态转变。",
                "connection": "名词／ナ形容词／部分副词词干＋に（＋なる／する）。",
                "example_pairs": [
                    {"ja": "春になって、暖かくなった。", "zh": "到了春天，变暖和了。"},
                    {"ja": "将来は教師になりたい。", "zh": "将来想成为教师。"},
                ],
            },
            "expected_score": 97,
        },
        "de_form": {
            "score": 62, "grade": "D", "category": "verb",
            "issues": ["与te_connection职责完全重复", "rule_group为「兼容接续」", "input_label为「用言」与te路径含名詞/副詞矛盾", "title写「て形接续」易与te_connection混淆"],
            "summary": [
                "建议废弃并删除：移除重复的 de_form operator，将 rules/features.json 中对应单字「で」触发条件归并至 te_connection，与第 1 批 te_form 保持一致处置",
            ],
            "deprecated": True,
            "def": {"label": "で形接续（拟废弃合并）", "title": "で形接续（拟废弃合并）"},
            "exe": {"rule_group": "て形接续（拟废弃）", "input_label": "拟并入て形接续"},
            "connection_rule": None,
            "rules": {"features": []},
            "paths_bundle": None,
            "expected_score": 98,
        },

        # ================= JUDGEMENT / CONVERSION / INSERTION / ADJ_NARU (13) =================
        "adverbial_ni": {
            "score": 68, "grade": "C", "category": "judgement",
            "issues": ["rule_group为「判断与推量」", "input_label为「用言」", "paths含副词「Capabilities」黑话与冗余文案", "concept复用通用连用形且缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「连用修饰」、input_label 改为「ナ形容词或情态词干」，input_categories 补全「副詞」",
                "按六组规范清洗 judgement_adverbial 4 条路径（去除副词黑话，steps 置 []）",
                "建立独立 concept（grammar.form.adverbial_ni），补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"concept": "grammar.form.adverbial_ni"},
            "exe": {"rule_group": "连用修饰", "input_label": "ナ形容词或情态词干", "input_categories": ["形状詞", "名詞", "代名詞", "副詞"]},
            "paths": [
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "情态词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
                {"id": "adverb_context", "group": "副词", "label": "一般词干", "steps": [], "categories": ["副詞"], "forms": ["stem"], "capabilities": 1, "internal": True, "exact_category": True},
            ],
            "exp": {
                "concept_id": "grammar.form.adverbial_ni",
                "title": "に（连用修饰）",
                "function_summary": "将ナ形容词或部分副词词干转化为副词性修饰语修饰后续用言，也用于衔接「なる／する」等变化表达。",
                "connection": "ナ形容词词干或部分副词词干＋に。",
                "example_pairs": [
                    {"ja": "部屋をきれいに掃除した。", "zh": "把房间打扫得很干净。"},
                    {"ja": "説明を静かに聞いた。", "zh": "安静地听了说明。"},
                ],
            },
            "expected_score": 97,
        },
        "copula_aru": {
            "score": 71, "grade": "C", "category": "judgement",
            "issues": ["rule_group为「判断与推量」", "paths含非六组「名词」且steps重复「判断连用形＋で」", "exe含形容詞但路径缺イ形容词", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「书面断定」、input_label 改为「体言词干＋で」，input_categories 收敛为 [\"名詞\", \"代名詞\", \"形状詞\"]",
                "按六组规范清洗 judgement_aru 路径（去除冗余 predecessors 以兼容插入助词「でもある」，去除 steps 中的「判断连用形＋で」置为 []）",
                "为 grammar.copula.de_aru 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "书面断定", "input_label": "体言词干＋で", "input_categories": ["名詞", "代名詞", "形状詞"]},
            "paths": [
                {"id": "na", "group": "ナ形容词", "label": "词干＋で", "steps": [], "categories": ["形状詞"], "forms": ["continuative"], "previous_operators": ["copula_de"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干＋で", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["continuative"], "previous_operators": ["copula_de"], "exact_category": True},
            ],
            "exp": {
                "title": "である（书面断定）",
                "function_summary": "书面语或正式演讲中使用的判断表达，由判断连用「で」与「ある」构成（否定常作「ではない／ではあるまい」）。",
                "connection": "名词或ナ形容词词干＋である。",
                "example_pairs": [
                    {"ja": "これは極めて重要な問題である。", "zh": "这是一个极其重要的问题。"},
                    {"ja": "彼女は優秀な研究者であり、良き教師でもある。", "zh": "她既是优秀的研究者，也是好老师。"},
                ],
            },
            "expected_score": 97,
        },
        "copula_de": {
            "score": 74, "grade": "C", "category": "judgement",
            "issues": ["共用te规则组含动词/副词冗余路径", "input_label为「用言」与实际体言判断不符", "exe漏代名詞与副詞"],
            "summary": [
                "从共用 te 拆出独立 connection_rule: \"copula_de\"，仅保留体言及情态副词词干（ナ形容词／名词／情态副词），移除非标准的イ形容词口语中顿并全部标注 branch: \"で\"",
                "将 execution.rule_group 规范为「判断连用」、input_label 改为「体言或判断词干」，input_categories 补全「代名詞」「副詞」并移除「形容詞」",
            ],
            "exe": {"rule_group": "判断连用", "input_label": "体言或判断词干", "input_categories": ["名詞", "代名詞", "形状詞", "副詞"]},
            "connection_rule": "copula_de",
            "path_rule_id": "copula_de",
            "path_label": "断定连用（で）",
            "paths": [
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "branch": "で", "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "branch": "で", "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "adverb", "group": "副词", "label": "情态词干", "steps": [], "branch": "で", "categories": ["副詞"], "forms": ["stem"], "capabilities": 4, "exact_category": True},
            ],
            "exp": {
                "title": "で（断定连用）",
                "function_summary": "判断助动词「だ」的连用形，用于体言或ナ形容词词干后连接并列谓语，或进一步接续否定「ない」、补助「いる」与书面「ある」。",
                "connection": "名词或ナ形容词词干＋で。",
                "example_pairs": [
                    {"ja": "彼は学生で、妹は高校生だ。", "zh": "他是学生，妹妹是高中生。"},
                    {"ja": "ここは静かで、勉強しやすい。", "zh": "这里很安静，适合学习。"},
                ],
            },
            "expected_score": 97,
        },
        "darou_modality": {
            "score": 76, "grade": "C", "category": "judgement",
            "issues": ["rule_group为「判断与推量」", "input_label为「用言」", "exe漏名詞/代名詞/副詞", "paths含「判断词干／已成立谓语」等内部用语"],
            "summary": [
                "将 execution.rule_group 规范为「推量判断」、input_label 改为「体言词干或普通形」，input_categories 补全「名詞」「代名詞」「副詞」",
                "按六组规范合并「动词／助动词」路径、清洗「判断词干／已成立谓语」与副词黑话，无变形路径 steps 置 []",
            ],
            "exe": {"rule_group": "推量判断", "input_label": "体言词干或普通形", "input_categories": ["名詞", "代名詞", "形状詞", "副詞", "形容詞", "動詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 16,
                    "action": "attach",
                    "when": [{
                        "next": {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ダ"]}, "starts_with": {"cform": ["意志推量形"]}},
                        "forms": ["stem", "terminal", "attributive"],
                        "categories": ["名詞", "代名詞", "形状詞", "副詞", "動詞", "形容詞", "助動詞"],
                    }],
                    "kinds": ["darou_modality"],
                }],
            },
            "paths": make_judgement_paths("词干", "词干"),
            "exp": {
                "title": "だろう（推量）",
                "function_summary": "以简体语气根据现有认识推测某事成立，或用于征求对方确认；后接「か」时构成委婉推量疑问。",
                "connection": "名词／ナ形容词词干或用言普通形＋だろう。",
                "example_pairs": [
                    {"ja": "明日はおそらく晴れるだろう。", "zh": "明天大概会放晴吧。"},
                    {"ja": "彼もその知らせを聞いただろう。", "zh": "他大概也听到那个消息了吧。"},
                ],
            },
            "expected_score": 97,
        },
        "darou_question": {
            "score": 75, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "exe漏名詞/代名詞/副詞", "共用judgement_modality且paths含非规范用语"],
            "summary": [
                "将 execution.rule_group 规范为「推量疑问」、input_label 改为「体言词干或普通形」，input_categories 补全「名詞」「代名詞」「副詞」",
                "随 judgement_modality 清洗后对齐六组规范路径，并补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "推量疑问", "input_label": "体言词干或普通形", "input_categories": ["名詞", "代名詞", "形状詞", "副詞", "形容詞", "動詞", "助動詞"]},
            "rules": {
                "sequences": [{
                    "kind": "darou_question",
                    "tokens": [
                        {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ダ"]}, "starts_with": {"cform": ["意志推量形"]}},
                        {"equals": {"pos": ["助詞"], "sub": ["終助詞"], "surface": ["か"]}},
                    ],
                    "forms": ["stem", "terminal", "attributive"],
                    "categories": ["名詞", "代名詞", "形状詞", "副詞", "動詞", "形容詞", "助動詞"],
                }],
            },
            "paths": make_judgement_paths("词干", "词干"),
            "exp": {
                "title": "だろうか（推量疑问）",
                "function_summary": "由推量「だろう」与终助词「か」结合，表示带有不确定推测的自问或委婉向对方征询看法。",
                "connection": "名词／ナ形容词词干或用言普通形＋だろうか。",
                "example_pairs": [
                    {"ja": "この計画はうまくいくだろうか。", "zh": "这个计划能顺利进行吗？"},
                    {"ja": "明日は雨になるだろうか。", "zh": "明天会下雨吗？"},
                ],
            },
            "expected_score": 97,
        },
        "deshou_modality": {
            "score": 74, "grade": "C", "category": "judgement",
            "issues": ["与politeness_desu共用polite_judgement含无效continuative", "rule_group为「判断与推量」", "input_label为「用言」", "exe漏名詞/代名詞/副詞"],
            "summary": [
                "从共用 polite_judgement 拆出独立 connection_rule: \"deshou\"（剔除动词连用形错误许可）",
                "将 execution.rule_group 规范为「推量判断」、input_label 改为「体言词干或普通形」，input_categories 补全「名詞」「代名詞」「副詞」",
                "按六组规范合并「动词／助动词」路径并补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "推量判断", "input_label": "体言词干或普通形", "input_categories": ["名詞", "代名詞", "形状詞", "副詞", "形容詞", "動詞", "助動詞"]},
            "connection_rule": "deshou",
            "path_rule_id": "deshou",
            "path_label": "推量（でしょう）",
            "paths": make_judgement_paths("词干", "词干"),
            "exp": {
                "title": "でしょう（礼貌推量）",
                "function_summary": "以礼貌语体对事态作出推测判断，或用升调向对方委婉征求确认。",
                "connection": "名词／ナ形容词词干或用言普通形＋でしょう。",
                "example_pairs": [
                    {"ja": "午後は暖かくなるでしょう。", "zh": "下午大概会变暖和吧。"},
                    {"ja": "この料理はおいしいでしょう。", "zh": "这道菜应该很好吃吧？"},
                ],
            },
            "expected_score": 98,
        },
        "desire_ge": {
            "score": 88, "grade": "B", "category": "judgement",
            "issues": ["rule_group为「愿望表现」可更精确", "paths含「未然／连用同形」且重复steps", "summary含冗长活用归属"],
            "summary": [
                "将 execution.rule_group 规范为「神情与愿望」、input_label 改为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "按六组规范合并为「动词／助动词」路径，统一「连用形」标签（去除内部兼容后缀）",
                "精简释义，去除冗余活用型套话",
            ],
            "exe": {"rule_group": "神情与愿望", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 8,
                    "action": "attach",
                    "when": [
                        {"categories": ["動詞", "助動詞"], "next": {"equals": {"pos": ["助動詞"], "ctype": ["下一段-ガ行"], "lemma": ["たげる"], "surface": ["たげ"]}}, "forms": ["continuative"]},
                        {"categories": ["動詞"], "last": {"contains": {"ctype": ["上一段", "下一段", "サ行変格", "カ行変格"]}}, "next": {"equals": {"pos": ["助動詞"], "ctype": ["下一段-ガ行"], "lemma": ["たげる"], "surface": ["たげ"]}}, "forms": ["irrealis"]},
                    ],
                    "kinds": ["desire_ge"],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "verb_irrealis_fallback", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞"], "forms": ["irrealis"], "ctypes": ["上一段", "下一段", "サ行変格", "カ行変格"], "exact_category": True},
            ],
            "exp": {
                "title": "たげ（愿望神情）",
                "function_summary": "由愿望「たい」词干接「げ」构成，从外在神情或举止上看出他人想要做某事的样子（多用作「〜たげな＋名词」）。",
                "connection": "动词连用形＋たげ。",
                "example_pairs": [
                    {"ja": "何か言いたげな顔をしている。", "zh": "露出一副欲言又止的表情。"},
                    {"ja": "子供たちは早く帰りたげだった。", "zh": "孩子们看起来很想早点回去。"},
                ],
            },
            "expected_score": 98,
        },
        "mitai_modality": {
            "score": 73, "grade": "C", "category": "judgement",
            "issues": ["exe缺代名詞", "paths含非六组「名词」且steps重复label", "concept缺example_pair"],
            "summary": [
                "将 execution.input_categories 补全「代名詞」、input_label 改为「体言词干或普通形」，并在 connections[12] 同步补充「代名詞」（覆盖「私みたいだ」）",
                "将 paths.label 与 definition.title 同步为「比况／推量」，合并「动词／助动词」路径并置 steps: []",
                "为 grammar.modality.mitai 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"input_label": "体言词干或普通形", "input_categories": ["動詞", "形容詞", "名詞", "代名詞", "形状詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 12,
                    "action": "attach",
                    "when": [{
                        "categories": ["動詞", "形容詞", "形状詞", "助動詞", "名詞", "代名詞"],
                        "next": {"equals": {"base": ["みたい", "みたいだ"], "pos": ["助動詞", "形状詞"]}},
                        "forms": ["terminal", "attributive", "stem"],
                    }],
                    "kinds": ["mitai_modality"],
                }],
            },
            "path_label": "比况／推量",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "みたいだ（比况／推量）",
                "function_summary": "「ようだ」的口语表达，用于根据外观迹象作出推测判断，或表示比喻、举例（定语用「みたいな」，状语用「みたいに」）。",
                "connection": "名词／ナ形容词词干或用言普通形＋みたいだ。",
                "example_pairs": [
                    {"ja": "外は雨が降っているみたいだ。", "zh": "外面好像在下雨。"},
                    {"ja": "まるで夢みたいな話ですね。", "zh": "简直像做梦一样的故事呢。"},
                ],
            },
            "expected_score": 97,
        },
        "difficulty": {
            "score": 84, "grade": "B", "category": "conversion",
            "issues": ["input_label为日文「動詞」", "rule_group为「形容词转换」未体现难易", "共用continuative含无关词类"],
            "summary": [
                "从共用 continuative 拆出独立 connection_rule: \"difficulty\"，将 rule_group 规范为「难易」、input_label 改为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "按六组规范合并为「动词／助动词」路径，补充 2 条双语 example_pair",
            ],
            "def": {"display_forms": ["にくい", "づらい"]},
            "exe": {"rule_group": "难易", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "difficulty",
            "path_rule_id": "difficulty",
            "path_label": "困难（にくい）",
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连用形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"], "exact_category": True},
            ],
            "exp": {
                "title": "にくい（困难）",
                "function_summary": "表示客观上动作难以实施或某种变化不容易发生（偏重物理或客观难度，区别于带心理负担的「づらい」）。",
                "connection": "动词连用形＋にくい。",
                "example_pairs": [
                    {"ja": "この靴は滑りにくい。", "zh": "这双鞋不容易滑。"},
                    {"ja": "字が小さくて読みにくい。", "zh": "字太小了，很难读。"},
                ],
            },
            "expected_score": 98,
        },
        "mama": {
            "score": 73, "grade": "C", "category": "conversion",
            "issues": ["rule_group为「形式名词」", "input_label为「连体修饰」偏抽象", "paths含非六组「名词」及内部术语「连续词尾成员」"],
            "summary": [
                "将 execution.rule_group 规范为「状态保持」、input_label 改为「用言连体形或体言＋の」",
                "按六组规范重构 7 条路径：合并「动词／助动词」及其「＋が」接续，去除「连续词尾成员」内部黑话，无变形路径 steps 置 []",
            ],
            "exe": {"rule_group": "状态保持", "input_label": "用言连体形或体言＋の"},
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"base": ["まま", "儘", "侭"]}}},
                {"id": "ga_verb", "group": "动词／助动词", "label": "连体形＋が", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["が"]}}},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干＋な", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["attributive_na"], "exact_category": True},
                {"id": "na_past", "group": "ナ形容词", "label": "词干＋だった／でした", "steps": [], "categories": ["形状詞"], "forms": ["terminal", "attributive"], "previous_operators": ["copula_past"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干＋の", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exact_category": True, "next": {"equals": {"surface": ["の"]}}},
                {"id": "judgement_noun", "group": "名词", "label": "词干＋だった／な", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-ダ", "助動詞-タ"], "exact_category": True, "next": {"equals": {"base": ["まま", "儘", "侭"]}}},
                {"id": "classical", "group": "文言用言", "label": "连体形", "steps": [], "categories": ["文語用言"], "forms": ["terminal", "attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "まま（状态保持）",
                "function_summary": "表示前项所述状态保持不变，或在该状态持续的背景下发生后项动作（多用「〜まま（で）」或「〜たまま」）。",
                "connection": "动词た形／用言连体形、ナ形容词＋な、名词＋の＋まま。",
                "example_pairs": [
                    {"ja": "靴を履いたまま部屋に入った。", "zh": "穿着鞋就进了房间。"},
                    {"ja": "窓を開けたまま寝てしまった。", "zh": "开着窗户睡着了。"},
                ],
            },
            "expected_score": 97,
        },
        "rashii_characteristic": {
            "score": 71, "grade": "C", "category": "conversion",
            "issues": ["input_label为日文「名詞」", "exe与paths漏代名詞", "共用rashii概念缺少典型性例句"],
            "summary": [
                "将 execution.input_label 改为「名词词干」、input_categories 补充「代名詞」",
                "为 paths 补充「代名詞」并置 steps: []",
                "建立独立 concept（grammar.suffix.rashii_characteristic），补充完整释义及 2 条体现「典型性」的双语 example_pair",
            ],
            "def": {"concept": "grammar.suffix.rashii_characteristic"},
            "exe": {"input_label": "名词词干", "input_categories": ["名詞", "代名詞"]},
            "rules": {
                "connections": [{
                    "index": 13,
                    "action": "attach",
                    "when": [{
                        "categories": ["名詞", "代名詞"],
                        "next": {"equals": {"base": ["らしい"], "pos": ["接尾辞"]}},
                        "forms": ["stem"],
                    }],
                    "kinds": ["rashii_characteristic"],
                }],
            },
            "paths": [
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
            ],
            "exp": {
                "concept_id": "grammar.suffix.rashii_characteristic",
                "title": "らしい（典型性）",
                "function_summary": "接在名词或人称代词后，表示充分具备该事物或身份应有的典型气质、风度或特征（区别于句尾推量「らしい」）。",
                "connection": "名词／代名词词干＋らしい。",
                "example_pairs": [
                    {"ja": "ようやく春らしい暖かい日になった。", "zh": "终于迎来了很有春天感觉的暖和日子。"},
                    {"ja": "彼女らしい優しい言葉だ。", "zh": "真是很有她风格的温柔话语。"},
                ],
            },
            "expected_score": 97,
        },
        "exemplification": {
            "score": 72, "grade": "C", "category": "insertion",
            "issues": ["paths含非六组「列举」且label含目标词「とか」等价物「たり／だり之后」", "input_label偏简", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「举例插入」、input_label 改为「体言词干或普通形」",
                "按六组规范重构 5 条路径：去除非六组「列举」，将「たり／だり」列举前项归入「动词／助动词」，合并普通形路径，steps 置 []",
                "为 grammar.connective.toka 补充完整释义及 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "举例插入", "input_label": "体言词干或普通形"},
            "paths": [
                {"id": "enumerative", "group": "动词／助动词", "label": "列举形式（たり／だり）", "steps": [], "categories": ["動詞", "助動詞", "形容詞", "形状詞", "名詞", "代名詞", "文語用言"], "forms": ["stem", "other", "continuative", "terminal", "attributive"], "previous_operators": ["enumerative"], "exact_category": True},
                {"id": "verb", "group": "动词／助动词", "label": "终止形／连体形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["terminal", "attributive"], "exclude_previous_operators": ["enumerative"], "exact_category": True},
                {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exclude_previous_operators": ["enumerative"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "终止形／连体形", "steps": [], "categories": ["形容詞"], "forms": ["terminal", "attributive"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exclude_previous_operators": ["enumerative"], "exact_category": True},
                {"id": "na", "group": "ナ形容词", "label": "词干", "steps": [], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive"], "exclude_previous_operators": ["enumerative"], "exact_category": True},
                {"id": "noun", "group": "名词", "label": "词干", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive"], "exclude_previous_operators": ["enumerative"], "exact_category": True},
            ],
            "exp": {
                "title": "とか（举例）",
                "function_summary": "举出一两项作为代表性事例，暗示还有其他同类选项；也可用于句尾或句中转述传闻。",
                "connection": "名词词干／用言普通形／たり形＋とか。",
                "example_pairs": [
                    {"ja": "休日は映画を見るとか買い物に行くとかして過ごす。", "zh": "休息日一般看看电影或者去购物什么的。"},
                    {"ja": "コーヒーとかお茶とか、好きなものを飲んでください。", "zh": "咖啡或者茶之类的，请挑喜欢的喝。"},
                ],
            },
            "expected_score": 97,
        },
        "adjectival_naru": {
            "score": 82, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「变化接续」", "input_label为日文「形容詞」", "paths含非六组「助动词」与重复「连用形：く」", "exe漏助動詞"],
            "summary": [
                "将 execution.rule_group 规范为「状态变化」、input_label 改为「形容词／助动词连用形」、input_categories 补充「助動詞」",
                "按六组规范将助动词「ない／たい」归入「动词／助动词」并与「イ形容词」互斥，去除 steps 重复",
                "精简释义与接续说明，补充覆盖「ない→くなる」的双语例句",
            ],
            "exe": {"rule_group": "状态变化", "input_label": "形容词／助动词连用形", "input_categories": ["形容詞", "助動詞"]},
            "paths": [
                {"id": "auxiliary", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["词尾い变く"], "categories": ["形容詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-ナイ", "助動詞-タイ"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变く"], "categories": ["形容詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-ナイ", "助動詞-タイ"], "exact_category": True},
            ],
            "exp": {
                "title": "くなる（变化）",
                "function_summary": "接在イ形容词或「ない／たい」的「く」形后，表示性质、程度或状态自然发生变化。",
                "connection": "イ形容词／「ない・たい」连用形（く）＋なる。",
                "example_pairs": [
                    {"ja": "だんだん部屋が暖かくなった。", "zh": "房间渐渐暖和起来了。"},
                    {"ja": "最近あまり外に出なくなった。", "zh": "最近变得不太出门了。"},
                ],
            },
            "expected_score": 98,
        },

        # ================= OBLIGATION & PROHIBITION PREDICATE LINKS (11) =================
        "necessity_negative_ba_dame": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的negative_conditions", "exe缺名詞/代名詞"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_ba 清洗后自动继承规范六组 9 条路径",
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": neg_ba_paths,
            "exp": {
                "title": "なければだめ（义务）",
                "function_summary": "表示满足某项要求或条件时必须执行前项动作，口语色彩较「なければならない」更强。",
                "connection": "否定条件「なければ」＋だめ。",
                "example_pairs": [
                    {"ja": "毎日練習しなければだめだ。", "zh": "不每天练习可不行。"},
                    {"ja": "もっと安くなければだめですか。", "zh": "不再便宜点不行吗？"},
                ],
            },
            "expected_score": 97,
        },
        "necessity_negative_ba_ikeru": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的negative_conditions", "exe缺名詞/代名詞"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_ba 清洗后自动继承规范六组 9 条路径",
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": neg_ba_paths,
            "exp": {
                "title": "なければいけない（义务）",
                "function_summary": "表示出于规定、常理或实际情况，必须执行前项动作或达到某种状态（口语常作「なきゃいけない」）。",
                "connection": "否定条件「なければ」＋いけない。",
                "example_pairs": [
                    {"ja": "そろそろ帰らなければいけない。", "zh": "差不多该回去了。"},
                    {"ja": "明日の朝は早く起きなければいけない。", "zh": "明天早上必须早起。"},
                ],
            },
            "expected_score": 97,
        },
        "necessity_negative_tewa_dame": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的negative_conditions", "exe缺名詞/代名詞"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_tewa 清洗后自动继承规范六组 9 条路径",
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": neg_cond_paths,
            "exp": {
                "title": "なくてはだめ（义务）",
                "function_summary": "以较口语的语气表示若不完成前项就不行，强调必要性。",
                "connection": "否定条件「なくては」＋だめ。",
                "example_pairs": [
                    {"ja": "ちゃんと説明しなくてはだめだ。", "zh": "不好好解释清楚可不行。"},
                    {"ja": "もっと静かでなくてはだめだ。", "zh": "不再安静点可不行。"},
                ],
            },
            "expected_score": 97,
        },
        "necessity_negative_tewa_ikeru": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的negative_conditions", "exe缺名詞/代名詞"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_tewa 清洗后自动继承规范六组 9 条路径",
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": neg_cond_paths,
            "exp": {
                "title": "なくてはいけない（义务）",
                "function_summary": "表示按情理或条件需要完成前项动作（口语中常作「なくちゃいけない」）。",
                "connection": "否定条件「なくては」＋いけない。",
                "example_pairs": [
                    {"ja": "今日中にレポートを出さなくてはいけない。", "zh": "今天之内必须提交报告。"},
                    {"ja": "すぐに返事をしなくてはいけません。", "zh": "必须马上回复。"},
                ],
            },
            "expected_score": 97,
        },
        "necessity_negative_tewa_naru": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的negative_conditions", "exe缺名詞/代名詞"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_tewa 清洗后自动继承规范六组 9 条路径",
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": neg_cond_paths,
            "exp": {
                "title": "なくてはならない（义务）",
                "function_summary": "表示基于客观规范、责任或道理必须完成前项动作，语气较书面正式。",
                "connection": "否定条件「なくては」＋ならない。",
                "example_pairs": [
                    {"ja": "自分のことは自分で決めなくてはならない。", "zh": "自己的事情必须自己决定。"},
                    {"ja": "常に正確な情報を伝えなくてはならない。", "zh": "必须始终传达准确的信息。"},
                ],
            },
            "expected_score": 97,
        },
        "necessity_negative_to_dame": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的negative_conditions", "exe缺名詞/代名詞"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_to 清洗后自动继承规范六组 9 条路径",
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": neg_cond_paths,
            "exp": {
                "title": "ないとだめ（义务）",
                "function_summary": "以自然口语语气表示如果不做前项就不行，用于提醒或自我督促。",
                "connection": "否定条件「ないと」＋だめ。",
                "example_pairs": [
                    {"ja": "もっと早く寝ないとだめだよ。", "zh": "不早点睡可不行啊。"},
                    {"ja": "鍵を閉めないとだめだ。", "zh": "不锁门可不行。"},
                ],
            },
            "expected_score": 97,
        },
        "necessity_negative_to_ikeru": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的negative_conditions", "exe缺名詞/代名詞"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_to 清洗后自动继承规范六组 9 条路径",
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": neg_cond_paths,
            "exp": {
                "title": "ないといけない（义务）",
                "function_summary": "表示出于现实需要或职责必须完成前项动作，日常会话中最常用。",
                "connection": "否定条件「ないと」＋いけない。",
                "example_pairs": [
                    {"ja": "もうすぐ会議だから、準備しないといけない。", "zh": "马上要开会了，得准备一下。"},
                    {"ja": "明日は早く起きないといけない。", "zh": "明天必须早起。"},
                ],
            },
            "expected_score": 97,
        },
        "necessity_negative_to_naru": {
            "score": 74, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的negative_conditions", "exe缺名詞/代名詞"],
            "summary": [
                "将 execution.rule_group 规范为「义务」、input_label 改为「用言否定条件前缀」，input_categories 补全「名詞」「代名詞」",
                "随 prefix: negative_to 清洗后自动继承规范六组 9 条路径",
            ],
            "exe": {"rule_group": "义务", "input_label": "用言否定条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": neg_cond_paths,
            "exp": {
                "title": "ないとならない（义务）",
                "function_summary": "表示基于客观情况或规定有必要执行前项动作。",
                "connection": "否定条件「ないと」＋ならない。",
                "example_pairs": [
                    {"ja": "もう一度最初からやり直さないとならない。", "zh": "必须再从头重做一遍。"},
                    {"ja": "期限までに手続きを済ませないとならない。", "zh": "必须在期限前办完手续。"},
                ],
            },
            "expected_score": 97,
        },
        "prohibition_tewa_condition_dame": {
            "score": 68, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的tewa路径", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「禁止」、input_label 改为「用言ては条件前缀」，input_categories 补全「名詞」「代名詞」，并补齐 display_forms",
                "随 prefix: tewa_condition 清洗后自动继承规范六组 9 条路径",
                "为 grammar.prohibition.tewa_dame 补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"display_forms": ["てはだめ", "ではだめ"]},
            "exe": {"rule_group": "禁止", "input_label": "用言ては条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": make_tewa_paths("てはだめ", "ではだめ"),
            "exp": {
                "title": "てはだめ（禁止）",
                "function_summary": "表示不允许或不可以做某事，语气比「てはいけない」更偏向口语劝阻或提醒。",
                "connection": "ては条件前缀＋だめ（口语常作「ちゃだめ」）。",
                "example_pairs": [
                    {"ja": "ここにゴミを捨ててはだめだよ。", "zh": "可不能把垃圾扔在这里啊。"},
                    {"ja": "そんなに遅くまで起きていてはだめだ。", "zh": "熬夜到那么晚可不行。"},
                ],
            },
            "expected_score": 97,
        },
        "prohibition_tewa_condition_ikeru": {
            "score": 68, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的tewa路径", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「禁止」、input_label 改为「用言ては条件前缀」，input_categories 补全「名詞」「代名詞」，并补齐 display_forms",
                "随 prefix: tewa_condition 清洗后自动继承规范六组 9 条路径",
                "为 grammar.prohibition.tewa_ikenai 补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"display_forms": ["てはいけない", "ではいけない"]},
            "exe": {"rule_group": "禁止", "input_label": "用言ては条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": make_tewa_paths("てはいけない", "ではいけない"),
            "exp": {
                "title": "てはいけない（禁止）",
                "function_summary": "用于规则、许可说明或日常提醒，表示不允许某动作或状态发生（口语常作「ちゃいけない」）。",
                "connection": "ては条件前缀＋いけない。",
                "example_pairs": [
                    {"ja": "美術館の中では写真を撮ってはいけない。", "zh": "美术馆内禁止拍照。"},
                    {"ja": "約束の時間に遅れてはいけません。", "zh": "不能在约定的时间迟到。"},
                ],
            },
            "expected_score": 97,
        },
        "prohibition_tewa_condition_naru": {
            "score": 68, "grade": "C", "category": "verb",
            "issues": ["rule_group为「兼容接续」", "input_label为「用言」", "predicate继承未清洗的tewa路径", "concept缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「禁止」、input_label 改为「用言ては条件前缀」，input_categories 补全「名詞」「代名詞」，并补齐 display_forms",
                "随 prefix: tewa_condition 清洗后自动继承规范六组 9 条路径",
                "为 grammar.prohibition.tewa_naranai 补充完整释义及 2 条双语 example_pair",
            ],
            "def": {"display_forms": ["てはならない", "ではならない"]},
            "exe": {"rule_group": "禁止", "input_label": "用言ては条件前缀", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"]},
            "paths": make_tewa_paths("てはならない", "ではならない"),
            "exp": {
                "title": "てはならない（禁止）",
                "function_summary": "基于原则、法律或道德规范规定某动作或状态绝不允许发生，语气较「てはいけない」更为庄重书面。",
                "connection": "ては条件前缀＋ならない。",
                "example_pairs": [
                    {"ja": "秘密を他人に漏らしてはならない。", "zh": "决不能向他人泄露秘密。"},
                    {"ja": "この歴史を忘れてはならない。", "zh": "绝不能忘记这段历史。"},
                ],
            },
            "expected_score": 97,
        },
    }
