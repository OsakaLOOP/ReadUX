import type {
  AnalysisStatus,
  BasicCaseRelation,
  ModificationRelation,
  PhraseUnit,
  QuoteScope,
  SyntacticClause,
  UdPos,
  WordFormationUnit,
} from "../../types/nlp";

export type BasicArgumentRole = BasicCaseRelation["role"];
export type BasicCaseMarkerKind = BasicCaseRelation["marker_kind"];
export type ClauseKind = SyntacticClause["kind"];
export type ModificationMethod = ModificationRelation["method"];
export type PhraseKind = PhraseUnit["kind"];
export type QuoteScopeKind = QuoteScope["kind"];
export type WordFormationKind = WordFormationUnit["kind"];

export interface LabelMeta {
  label: string;
  short: string;
  color: string;
  softBg: string;
  border: string;
}

/** UD 主词类中文标签与柔和配色（协调 ReadUX 纸感底色）。 */
export const UD_POS_META: Record<UdPos, LabelMeta> = {
  NOUN: { label: "名词", short: "名", color: "#2b4c7e", softBg: "rgba(43, 76, 126, 0.09)", border: "rgba(43, 76, 126, 0.28)" },
  PROPN: { label: "专有名词", short: "专名", color: "#1d4ed8", softBg: "rgba(29, 78, 216, 0.10)", border: "rgba(29, 78, 216, 0.30)" },
  PRON: { label: "代名词", short: "代", color: "#0369a1", softBg: "rgba(3, 105, 161, 0.09)", border: "rgba(3, 105, 161, 0.28)" },
  NUM: { label: "数词", short: "数", color: "#0e7490", softBg: "rgba(14, 116, 144, 0.09)", border: "rgba(14, 116, 144, 0.28)" },
  VERB: { label: "动词", short: "动", color: "#0f766e", softBg: "rgba(15, 118, 110, 0.10)", border: "rgba(15, 118, 110, 0.30)" },
  ADJ: { label: "形容词", short: "形", color: "#6d28d9", softBg: "rgba(109, 40, 217, 0.09)", border: "rgba(109, 40, 217, 0.28)" },
  ADV: { label: "副词", short: "副", color: "#047857", softBg: "rgba(4, 120, 87, 0.09)", border: "rgba(4, 120, 87, 0.28)" },
  DET: { label: "连体词", short: "连体", color: "#7e22ce", softBg: "rgba(126, 34, 206, 0.09)", border: "rgba(126, 34, 206, 0.26)" },
  ADP: { label: "助词", short: "助", color: "#b45309", softBg: "rgba(180, 83, 9, 0.10)", border: "rgba(180, 83, 9, 0.28)" },
  SCONJ: { label: "接续助词", short: "接助", color: "#be123c", softBg: "rgba(190, 18, 60, 0.09)", border: "rgba(190, 18, 60, 0.28)" },
  CCONJ: { label: "接续词", short: "连词", color: "#0284c7", softBg: "rgba(2, 132, 199, 0.10)", border: "rgba(2, 132, 199, 0.30)" },
  AUX: { label: "助动词", short: "助动", color: "#c2410c", softBg: "rgba(194, 65, 12, 0.09)", border: "rgba(194, 65, 12, 0.28)" },
  PART: { label: "终助词", short: "终助", color: "#a16207", softBg: "rgba(161, 98, 7, 0.09)", border: "rgba(161, 98, 7, 0.28)" },
  INTJ: { label: "感叹词", short: "叹", color: "#9333ea", softBg: "rgba(147, 51, 234, 0.09)", border: "rgba(147, 51, 234, 0.26)" },
  PUNCT: { label: "标点", short: "标点", color: "#64748b", softBg: "rgba(100, 116, 139, 0.08)", border: "rgba(100, 116, 139, 0.22)" },
  SYM: { label: "符号", short: "符号", color: "#64748b", softBg: "rgba(100, 116, 139, 0.08)", border: "rgba(100, 116, 139, 0.22)" },
};

/** L7.1 功能子类中文映射。 */
export const SUBKIND_LABELS: Record<string, string> = {
  common: "普通名词",
  formal: "形式名词",
  adverbial: "时间/副词性名词",
  main: "独立动词",
  sahen: "サ变动词",
  auxiliary_verb: "补助动词",
  i_adjective: "イ形容词",
  na_adjective: "形容动词",
  adnominal: "连体修饰词",
  general: "一般副词",
  case: "格助词",
  topic_focus: "提示/副助词",
  parallel: "并列助词",
  appositive_tte: "同位/引用「って」",
  compound_case_head: "复合助词首词",
  connective: "接续助词",
  nominalizer: "准体助词",
  compound_connective_head: "复合接续首词",
  coordinating: "并列连词",
  discourse: "话语接续词",
  tense_modal: "时态/情态助动词",
  copula: "判断系词",
  na_inflection: "形动/断定连用词尾",
  compound_ending_head: "句末固定首词",
  final: "终助词",
  filler: "填充感叹词",
  suffix_nominalizer: "名词化接尾辞",
  suffix_other: "功能性接尾辞",
  fixed_member: "固定表达成员",
  prefix_component: "接头成分",
  period: "句末标点",
  comma: "句中顿号",
  quote_open: "开引号",
  quote_close: "闭引号",
  paren_open: "开括号",
  paren_close: "闭括号",
  other: "其他",
};

/** ENE / GiNZA 命名实体全中文映射（用于面向用户的词典表头与语法面板，不暴露英文标签）。 */
export const ENTITY_LABELS: Record<string, string> = {
  Person: "人名",
  God: "神明",
  Organization: "机构",
  Company: "公司",
  School: "学校",
  Corporation_Other: "法人机构",
  Political_Organization: "政治组织",
  International_Organization: "国际组织",
  Show_Organization: "团体/组合",
  Sports_Organization: "体育团体",
  Location: "地名",
  Location_Other: "地点",
  City: "城市",
  Province: "地区/省县",
  Country: "国家",
  Continent: "大洲",
  Domestic_Region: "地域",
  GPE_Other: "行政区",
  Facility: "设施",
  Facility_Part: "设施部位",
  Archaeological_Place_Other: "遗迹",
  GOE_Other: "设施场所",
  Line_Other: "线路",
  Station: "车站",
  Date: "日期",
  Time: "时间",
  Period_Time: "时段",
  Period_Day: "日数",
  Period_Week: "周数",
  Period_Month: "月数",
  Period_Year: "年数",
  Age: "年龄",
  Era: "时代",
  Timex_Other: "时间表达",
  Day_Of_Week: "星期",
  Percent: "百分比",
  Money: "金额",
  Rank: "名次",
  Ordinal_Number: "序数",
  Frequency: "频次",
  N_Person: "人数",
  N_Organization: "机构数",
  N_Location: "地点数",
  N_Facility: "设施数",
  N_Product: "物品数",
  N_Event: "事件数",
  N_Natural_Object: "自然物数",
  N_Animal: "动物数",
  N_Flora: "植物数",
  Numex_Other: "数量",
  Product: "事物/制品",
  Product_Other: "事物",
  Title_Other: "称谓/头衔",
  Position_Vocation: "职业/身份",
  Book: "书籍",
  Newspaper: "报刊",
  Music: "音乐",
  Movie: "影视",
  Broadcast_Program: "节目",
  Game: "游戏",
  Art_Other: "艺术作品",
  Clothing: "服饰",
  Dish: "料理",
  Food_Other: "食物",
  Drink: "饮品",
  Drug: "药物",
  Weapon: "武器",
  Vehicle: "交通工具",
  Currency: "货币",
  Language: "语言",
  Color: "颜色",
  Event: "事件",
  Event_Other: "事件",
  Occasion_Other: "活动",
  Festival: "节日/庆典",
  Competition: "竞赛",
  Incident_Other: "事故/事件",
  Natural_Phenomenon: "自然现象",
  Disease_Other: "疾病",
  Animal: "动物",
  Animal_Part: "身体部位",
  Flora: "植物",
  Flora_Part: "植物部位",
  Natural_Object_Other: "自然物",
  Material: "材料",
  Unit_Other: "单位",
  Doctrine_Method_Other: "主义/方法",
  Academic: "学科",
  Sports: "体育",
  Culture: "文化",
  Religion: "宗教",
  Law: "法规",
  Rule_Other: "规则",
  Plan: "计划",
  Name_Other: "专名",
};

/** 将 GiNZA / ENE 实体标签转换为全中文可读名称。 */
export function formatEntityChinese(entityLabel: string | null | undefined): string | null {
  if (!entityLabel) return null;
  const trimmed = entityLabel.trim();
  if (!trimmed) return null;
  if (ENTITY_LABELS[trimmed]) return ENTITY_LABELS[trimmed];
  const prefix = trimmed.split("_")[0];
  if (prefix && ENTITY_LABELS[prefix]) return ENTITY_LABELS[prefix];
  if (/^N_/u.test(trimmed)) return "数量";
  if (/^Period_/u.test(trimmed)) return "时段";
  if (/Time|Date|Year|Month|Day/iu.test(trimmed)) return "时间";
  if (/Person|Human/iu.test(trimmed)) return "人物";
  if (/Org|Company|School/iu.test(trimmed)) return "机构";
  if (/Loc|City|Country|Region|Place|Facility/iu.test(trimmed)) return "地点";
  if (/Event|Festival|Game|Comp/iu.test(trimmed)) return "事件";
  if (/Product|Book|Art|Food|Cloth/iu.test(trimmed)) return "事物";
  return "专有实体";
}

/** 词级构词类型。 */
export const WORD_FORMATION_META: Record<WordFormationKind, LabelMeta> = {
  prefixed_word: { label: "接头构词", short: "接头", color: "#0369a1", softBg: "rgba(3, 105, 161, 0.09)", border: "rgba(3, 105, 161, 0.30)" },
  suffixed_word: { label: "接尾派生", short: "接尾", color: "#0f766e", softBg: "rgba(15, 118, 110, 0.09)", border: "rgba(15, 118, 110, 0.30)" },
  compound_nominal: { label: "复合名词", short: "复合名", color: "#4338ca", softBg: "rgba(67, 56, 202, 0.09)", border: "rgba(67, 56, 202, 0.30)" },
};

/** 固定功能表达群组类别（语法活用串连由 L4 活用链承载，此处仅保留非活用固定表达）。 */
export const FIXED_GROUP_LABELS: Record<string, { label: string; color: string }> = {
  compound_case: { label: "复合助词", color: "#b45309" },
  compound_connective: { label: "复合接续", color: "#0f766e" },
  discourse_conjunction: { label: "话语接续词", color: "#0284c7" },
  compound_ending: { label: "句末固定表达", color: "#64748b" },
};

/** 嵌套范围类型。 */
export const QUOTE_SCOPE_META: Record<QuoteScopeKind, LabelMeta> = {
  quote: { label: "对话引号「」", short: "引语", color: "#64748b", softBg: "rgba(100, 116, 139, 0.07)", border: "rgba(100, 116, 139, 0.35)" },
  book_quote: { label: "内嵌引号『』", short: "内引", color: "#475569", softBg: "rgba(71, 85, 105, 0.08)", border: "rgba(71, 85, 105, 0.38)" },
  parenthesis: { label: "括号插入（）", short: "括号", color: "#7c3aed", softBg: "rgba(124, 58, 237, 0.06)", border: "rgba(124, 58, 237, 0.32)" },
  dash_insertion: { label: "破折号插入――", short: "插入", color: "#b45309", softBg: "rgba(180, 83, 9, 0.06)", border: "rgba(180, 83, 9, 0.32)" },
};

/** 句法小句类型。 */
export const CLAUSE_KIND_META: Record<ClauseKind, LabelMeta> = {
  main: { label: "主句", short: "主句", color: "#2b4c7e", softBg: "rgba(43, 76, 126, 0.08)", border: "rgba(43, 76, 126, 0.34)" },
  adnominal: { label: "连体修饰从句", short: "连体", color: "#7c3aed", softBg: "rgba(124, 58, 237, 0.08)", border: "rgba(124, 58, 237, 0.34)" },
  adverbial: { label: "状语/接续从句", short: "状语", color: "#0f766e", softBg: "rgba(15, 118, 110, 0.08)", border: "rgba(15, 118, 110, 0.34)" },
  complement_quote: { label: "引用/补语从句", short: "引用", color: "#b45309", softBg: "rgba(180, 83, 9, 0.08)", border: "rgba(180, 83, 9, 0.34)" },
  subject_clause: { label: "主语从句", short: "主从", color: "#0284c7", softBg: "rgba(2, 132, 199, 0.08)", border: "rgba(2, 132, 199, 0.34)" },
};

/** 闭合词组类型。 */
export const PHRASE_KIND_META: Record<PhraseKind, LabelMeta> = {
  nominal_phrase: { label: "名词词组", short: "名组", color: "#2563eb", softBg: "rgba(37, 99, 235, 0.08)", border: "rgba(37, 99, 235, 0.32)" },
  compound_nominal: { label: "复合名词", short: "复合名", color: "#4338ca", softBg: "rgba(67, 56, 202, 0.08)", border: "rgba(67, 56, 202, 0.32)" },
  nominalized_phrase: { label: "名词化词组", short: "名化", color: "#0284c7", softBg: "rgba(2, 132, 199, 0.08)", border: "rgba(2, 132, 199, 0.32)" },
  coordination_phrase: { label: "并列词组", short: "并列", color: "#0891b2", softBg: "rgba(8, 145, 178, 0.08)", border: "rgba(8, 145, 178, 0.32)" },
  adverbial_phrase: { label: "副词词组", short: "副组", color: "#059669", softBg: "rgba(5, 150, 105, 0.08)", border: "rgba(5, 150, 105, 0.32)" },
  predicate_phrase: { label: "谓语词组", short: "谓组", color: "#0f766e", softBg: "rgba(15, 118, 110, 0.08)", border: "rgba(15, 118, 110, 0.32)" },
  clausal_modifier: { label: "状语从句修饰", short: "从修", color: "#b45309", softBg: "rgba(180, 83, 9, 0.08)", border: "rgba(180, 83, 9, 0.32)" },
};

/** 九类基础修饰关系（含复合连体格修饰）。 */
export const MODIFICATION_META: Record<ModificationMethod, LabelMeta> = {
  no_attributive: { label: "の连体修饰", short: "の连体", color: "#7c3aed", softBg: "rgba(124, 58, 237, 0.10)", border: "rgba(124, 58, 237, 0.36)" },
  case_attributive: { label: "格连体修饰", short: "格连体", color: "#7c3aed", softBg: "rgba(124, 58, 237, 0.10)", border: "rgba(124, 58, 237, 0.36)" },
  adnominal_clause: { label: "连体修饰小句", short: "连体句", color: "#6d28d9", softBg: "rgba(109, 40, 217, 0.10)", border: "rgba(109, 40, 217, 0.36)" },
  copula_attributive: { label: "な/である连体", short: "な连体", color: "#9333ea", softBg: "rgba(147, 51, 234, 0.10)", border: "rgba(147, 51, 234, 0.36)" },
  appositive_toiu: { label: "という同位修饰", short: "同位", color: "#a21caf", softBg: "rgba(162, 28, 175, 0.10)", border: "rgba(162, 28, 175, 0.36)" },
  determiner: { label: "指示/连体限定", short: "限定", color: "#8b5cf6", softBg: "rgba(139, 92, 246, 0.10)", border: "rgba(139, 92, 246, 0.36)" },
  adverbial_direct: { label: "副词直接修饰", short: "副修", color: "#059669", softBg: "rgba(5, 150, 105, 0.10)", border: "rgba(5, 150, 105, 0.36)" },
  adjectival_continuative: { label: "形容词/形动连用", short: "连用", color: "#0d9488", softBg: "rgba(13, 148, 136, 0.10)", border: "rgba(13, 148, 136, 0.36)" },
  clausal_adverbial: { label: "状语/接续修饰", short: "状修", color: "#0f766e", softBg: "rgba(15, 118, 110, 0.10)", border: "rgba(15, 118, 110, 0.36)" },
};

/** 相邻体言并列关系箭头配色。 */
export const COORDINATION_EDGE_META: LabelMeta = {
  label: "并列关系",
  short: "并列",
  color: "#0284c7",
  softBg: "rgba(2, 132, 199, 0.10)",
  border: "rgba(2, 132, 199, 0.36)",
};

/** 基础格依存论元角色。 */
export const CASE_ROLE_META: Record<BasicArgumentRole, LabelMeta> = {
  subject: { label: "主语", short: "主语", color: "#1d4ed8", softBg: "rgba(29, 78, 216, 0.11)", border: "rgba(29, 78, 216, 0.38)" },
  topic: { label: "主题/提示", short: "主题", color: "#2563eb", softBg: "rgba(37, 99, 235, 0.10)", border: "rgba(37, 99, 235, 0.35)" },
  direct_object: { label: "直接宾语", short: "直宾", color: "#0284c7", softBg: "rgba(2, 132, 199, 0.11)", border: "rgba(2, 132, 199, 0.38)" },
  indirect_target: { label: "对象/着点", short: "对象", color: "#0d9488", softBg: "rgba(13, 148, 136, 0.11)", border: "rgba(13, 148, 136, 0.38)" },
  oblique: { label: "场所/手段/斜格", short: "斜格", color: "#0f766e", softBg: "rgba(15, 118, 110, 0.10)", border: "rgba(15, 118, 110, 0.36)" },
  quote_complement: { label: "引用/内容补语", short: "引用", color: "#9333ea", softBg: "rgba(147, 51, 234, 0.10)", border: "rgba(147, 51, 234, 0.36)" },
  compound_oblique: { label: "复合助词成分", short: "复合格", color: "#b45309", softBg: "rgba(180, 83, 9, 0.11)", border: "rgba(180, 83, 9, 0.40)" },
};

/** 格标记类型中文名。 */
export const CASE_MARKER_KIND_LABELS: Record<BasicCaseMarkerKind, string> = {
  simple_case: "单格助词",
  topic_focus: "提示/焦点助词",
  compound_case: "复合助词",
  zero_marked: "零标记",
};

/** 状态标签。 */
export const STATUS_LABELS: Record<AnalysisStatus, { label: string; color: string }> = {
  observed: { label: "确定", color: "#0f766e" },
  candidate: { label: "多义候选", color: "#b45309" },
  pending: { label: "待补全", color: "#64748b" },
};

/** 文节边界调整标签。 */
export const ADJUSTMENT_LABELS: Record<string, string> = {
  split_after_punctuation: "句中标点切分（左段）",
  split_after_punctuation_rhs: "句中标点切分（右段）",
  split_verb_compound_formal_noun: "动词+形式名词复合切分",
  merge_split_compound_function: "跨文节复合助词合并",
  merge_auxiliary_verb_chain: "补助用言合并",
  retarget_adnominal_compound_case: "连体复合助词目标纠偏",
  reclassify_ku_acl_to_advcl: "形容词连用中止纠偏",
  reclassify_continuative_acl_to_advcl: "判断连用中止纠偏",
  promote_ku_continuative_predicate: "形容词连用中止谓语补全",
  reattach_topic_out_of_acl: "外层话题「は」归位",
  repaired_broken_connective_predicate: "接续悬垂谓语补全",
  promote_trailing_predicate_root: "句末悬垂谓语补全",
  promote_sentence_root: "句根谓语补全",
  cleared_cross_sentence_dep: "跨句无效依存清理",
};

/** 逻辑句诊断标签。 */
export const DIAGNOSTIC_LABELS: Record<string, string> = {
  merged_fragmented_outer_sentence: "跨引号/括号重整外层句",
  split_adjacent_dialogue_quotes: "相邻对话「」「」断开",
  split_dialogue_utterance: "引号内独立话语断句",
};

/** GiNZA 文节位置标签。 */
export const BUNSETSU_POSITION_LABELS: Record<string, string> = {
  SEM_HEAD: "语义中心",
  SYN_HEAD: "句法中心",
  CONT: "内容成分",
  FUNC: "功能成分",
  ROOT: "句根",
};

/** 句根（ROOT）统一视觉配色：柔和红色，正文叠加与结构图保持一致。 */
export const ROOT_ROLE_META: LabelMeta = {
  label: "句根谓语",
  short: "句根",
  color: "#c83e3e",
  softBg: "rgba(200, 62, 62, 0.095)",
  border: "rgba(200, 62, 62, 0.42)",
};

/** L7.2 文节级 UD 依存标签中文说明与配色（对外仅展示中文名称）。 */
export const BUNSETSU_DEP_LABELS: Record<string, { name: string; color: string; softBg: string; border: string }> = {
  ROOT: { name: "句根", color: ROOT_ROLE_META.color, softBg: ROOT_ROLE_META.softBg, border: ROOT_ROLE_META.border },
  nsubj: { name: "主语", color: "#1d4ed8", softBg: "rgba(29, 78, 216, 0.11)", border: "rgba(29, 78, 216, 0.38)" },
  csubj: { name: "主语从句", color: "#1d4ed8", softBg: "rgba(29, 78, 216, 0.10)", border: "rgba(29, 78, 216, 0.36)" },
  obj: { name: "直宾", color: "#0284c7", softBg: "rgba(2, 132, 199, 0.11)", border: "rgba(2, 132, 199, 0.38)" },
  ccomp: { name: "补语从句", color: "#0369a1", softBg: "rgba(3, 105, 161, 0.10)", border: "rgba(3, 105, 161, 0.36)" },
  obl: { name: "斜格", color: "#0f766e", softBg: "rgba(15, 118, 110, 0.10)", border: "rgba(15, 118, 110, 0.36)" },
  advcl: { name: "状语", color: "#0f766e", softBg: "rgba(15, 118, 110, 0.10)", border: "rgba(15, 118, 110, 0.36)" },
  advmod: { name: "副修", color: "#059669", softBg: "rgba(5, 150, 105, 0.10)", border: "rgba(5, 150, 105, 0.36)" },
  acl: { name: "连体", color: "#6d28d9", softBg: "rgba(109, 40, 217, 0.10)", border: "rgba(109, 40, 217, 0.36)" },
  nmod: { name: "名修", color: "#7c3aed", softBg: "rgba(124, 58, 237, 0.10)", border: "rgba(124, 58, 237, 0.36)" },
  amod: { name: "形修", color: "#9333ea", softBg: "rgba(147, 51, 234, 0.10)", border: "rgba(147, 51, 234, 0.36)" },
  det: { name: "限定", color: "#8b5cf6", softBg: "rgba(139, 92, 246, 0.10)", border: "rgba(139, 92, 246, 0.36)" },
  cc: { name: "并列", color: "#0284c7", softBg: "rgba(2, 132, 199, 0.10)", border: "rgba(2, 132, 199, 0.36)" },
  compound: { name: "复合", color: "#4338ca", softBg: "rgba(67, 56, 202, 0.10)", border: "rgba(67, 56, 202, 0.36)" },
  aux: { name: "助动", color: "#c2410c", softBg: "rgba(194, 65, 12, 0.09)", border: "rgba(194, 65, 12, 0.32)" },
  dislocated: { name: "外置", color: "#b45309", softBg: "rgba(180, 83, 9, 0.10)", border: "rgba(180, 83, 9, 0.36)" },
  discourse: { name: "话语", color: "#64748b", softBg: "rgba(100, 116, 139, 0.09)", border: "rgba(100, 116, 139, 0.32)" },
  dep: { name: "未知关联", color: "#64748b", softBg: "rgba(100, 116, 139, 0.09)", border: "rgba(100, 116, 139, 0.32)" },
  punct: { name: "标点", color: "#94a3b8", softBg: "rgba(148, 163, 184, 0.08)", border: "rgba(148, 163, 184, 0.28)" },
};

export type IndependentMarkerKind =
  | "interjection"
  | "filler"
  | "parenthetical"
  | "vocative"
  | "discourse_standalone";

/** 感叹、填充与插入语等独立成分中文标签与配色（不向其他语素连线，仅展示标签与指向自身的插入箭头）。 */
export const INDEPENDENT_ROLE_META: Record<IndependentMarkerKind, LabelMeta> = {
  interjection: { label: "感叹独立语", short: "感叹", color: "#8b549c", softBg: "rgba(139, 84, 156, 0.095)", border: "rgba(139, 84, 156, 0.34)" },
  filler: { label: "话语填充语", short: "填充", color: "#8b549c", softBg: "rgba(139, 84, 156, 0.095)", border: "rgba(139, 84, 156, 0.34)" },
  parenthetical: { label: "插入语", short: "插入", color: "#9c6230", softBg: "rgba(156, 98, 48, 0.09)", border: "rgba(156, 98, 48, 0.34)" },
  vocative: { label: "独立呼语", short: "呼语", color: "#8b549c", softBg: "rgba(139, 84, 156, 0.095)", border: "rgba(139, 84, 156, 0.34)" },
  discourse_standalone: { label: "独立话语", short: "话语", color: "#78629c", softBg: "rgba(120, 98, 156, 0.09)", border: "rgba(120, 98, 156, 0.32)" },
};

export function resolveDepLabelMeta(depLabel: string | null | undefined): {
  name: string;
  color: string;
  softBg: string;
  border: string;
} {
  if (depLabel && BUNSETSU_DEP_LABELS[depLabel]) {
    return BUNSETSU_DEP_LABELS[depLabel];
  }
  return {
    name: "未知关联",
    color: "#64748b",
    softBg: "rgba(100, 116, 139, 0.09)",
    border: "rgba(100, 116, 139, 0.32)",
  };
}

/** 紧凑中文词性名（用于结构图卡片、侧栏与提示，不暴露 NOUN/VERB 等内部标签）。 */
export function formatPosChinese(udPos: UdPos, subkind: string | null): string {
  switch (udPos) {
    case "NOUN":
      if (subkind === "formal") return "形式名词";
      if (subkind === "adverbial") return "副词性名词";
      return "名词";
    case "PROPN":
      return "专有名词";
    case "PRON":
      return "代名词";
    case "NUM":
      return "数词";
    case "VERB":
      if (subkind === "sahen") return "サ变动词";
      if (subkind === "auxiliary_verb") return "补助动词";
      return "动词";
    case "ADJ":
      if (subkind === "i_adjective") return "イ形容词";
      if (subkind === "na_adjective") return "形容动词";
      if (subkind === "adnominal") return "连体词";
      return "形容词";
    case "ADV":
      return "副词";
    case "DET":
      return "连体词";
    case "ADP":
      if (subkind && SUBKIND_LABELS[subkind]) return SUBKIND_LABELS[subkind];
      return "助词";
    case "SCONJ":
      return "接续助词";
    case "CCONJ":
      return "接续词";
    case "AUX":
      if (subkind === "copula") return "判断词";
      return "助动词";
    case "PART":
      if (subkind && SUBKIND_LABELS[subkind]) return SUBKIND_LABELS[subkind];
      return "终助词";
    case "INTJ":
      return subkind === "filler" ? "填充词" : "感叹词";
    case "PUNCT":
      if (subkind && SUBKIND_LABELS[subkind]) return SUBKIND_LABELS[subkind];
      return "标点";
    case "SYM":
      return "符号";
    default:
      return "成分";
  }
}

/** 语法身份纯中文展示（词典表头第三栏与语法面板复用）。 */
export function formatIdentityShort(udPos: UdPos, subkind: string | null): string {
  const posLabel = UD_POS_META[udPos]?.label ?? "成分";
  if (!subkind) return posLabel;
  const sub = SUBKIND_LABELS[subkind];
  if (!sub || sub === posLabel) return posLabel;
  if (udPos === "PUNCT" || udPos === "ADP" || udPos === "ADJ" || udPos === "VERB" || udPos === "NOUN") {
    return sub;
  }
  return `${posLabel} · ${sub}`;
}

export function formatEvidence(code: string): string {
  if (code.startsWith("entity:")) {
    const label = formatEntityChinese(code.slice(7));
    return label ? `命名实体（${label}）` : "命名实体";
  }
  if (code.startsWith("ginza_diff:")) return `句法词类分歧`;
  if (code.startsWith("repaired_by:")) return `结构修正`;
  const map: Record<string, string> = {
    ginza_unidic_agreed: "词形与句法一致",
    unidic_case_particle: "格助词",
    particle_topic_focus: "提示/副助词规则",
    unidic_aux: "助动词",
    l4_na_inflection: "形动/断定词尾",
    l4_auxiliary_verb: "补助动词",
    l4_sahen_verb: "サ变动词",
    l4_verb_chain: "动词活用链",
    l4_nominalizer: "名词化成分",
    formal_noun_context: "形式名词上下文",
    contextual_na_adjective: "上下文形动判定",
    ginza_basic_phrase: "基础文节",
    ginza_compound_dep: "复合依存",
    ginza_entity_boundary: "命名实体边界",
    prefixed_word: "接头构词",
    prefixed_word_inherits_stem: "继承右侧主干词类",
    suffixed_word: "接尾派生",
    suffix_derives_noun: "接尾辞派生为名词",
    suffix_derives_na_adj: "接尾辞派生为形容动词",
    compound_nominal: "复合名词链",
    compound_nominal_head: "继承末位主辞词类",
    ginza_dep: "句法依存",
    ginza_acl_clause: "连体从句",
    ginza_acl_copula: "な/である 连体",
    ginza_advcl_clause: "状语从句",
    ginza_advcl_adjectival: "形容/形动连用",
    ginza_advmod: "副词修饰",
    ginza_amod: "形容修饰",
    ginza_det: "指示限定",
    ginza_cc: "接续词",
    colloquial_inversion_exception: "口语倒装例外",
    repaired_dep_connective_clausal: "接续悬垂从句恢复",
    zero_marked_nsubj: "零标记主语",
    zero_marked_obj: "零标记直宾",
    zero_marked_dislocated: "零标记外置主题",
    zero_marked_adverbial: "零标记时间/副词性斜格",
    zero_marked_quantifier: "零标记数量斜格",
    zero_marked_bare_nominal_subject: "裸体言主语候选",
    zero_marked_bare_nominal_topic: "裸体言主题候选",
    zero_marked_bare_nominal_obj: "裸体言直宾候选",
    zero_marked_bare_nominal_target: "裸体言对象候选",
    zero_marked_bare_nominal_oblique: "裸体言斜格候选",
  };
  return map[code] ?? code;
}
