import type { DictEntry } from './index';

export type Register = 'cwj' | 'csj';
export type RegisterPolicy = 'auto' | Register;
export interface RegisterRun { char_range: [number, number]; selected: Register; reason: string; }
export interface SourceRun { provider: { id: string; version: string; dictionary_sha256: string; field_schema: string }; char_range: [number, number]; token_range: [number, number]; }
export interface FeatureField { index: number; name: string; label: string; raw: string | null; value: string | null; }
export interface ProviderToken {
  index: number; surface: string; char_range: [number, number]; byte_range: [number, number];
  lexicon_type: string; left_id: number; right_id: number; word_cost: number; total_cost: number;
  raw_feature: string; fields: FeatureField[];
}
export interface QueryForm { kind: string; form: string; reading: string | null; reading_field: string | null; }
export interface RubyValidation {
  base: string; ruby_reading: string; expected_reading: string; char_range: [number, number];
  candidate_char_range: [number, number]; source_char_ranges: [number, number][];
  token_range: [number, number] | null; observed_reading: string | null;
  status: 'matched' | 'variant' | 'unavailable' | 'unmatched';
  reason: 'exact' | 'small_kana' | 'reading_difference' | 'missing_reading' | 'ambiguous_alignment' | 'source_gap';
}
export interface MorphemeToken {
  id: string; source_index: number; surface: string; char_range: [number, number];
  pos: (string | null)[]; lemma: string | null; reading: string | null; query_forms: QueryForm[];
}
export interface UnifiedDocument {
  schema: string; id: string; text: string; characters: number; elapsed_ms: number;
  preparation: { schema: string; source_text: string; source_sha256: string; text_sha256: string; origins: number[]; removed: { source_range: [number, number]; text_offset: number; kind: string }[] };
  author_ruby: { base: string; reading: string; char_range: [number, number] }[];
  source: { runs: SourceRun[]; tokens: ProviderToken[] };
  routing: { version: string; requested: RegisterPolicy; selected: Register | null; runs: RegisterRun[] };
  ruby_validations: RubyValidation[];
  morphemes: MorphemeToken[]; gaps: { char_range: [number, number]; surface: string }[];
  structure: {
    schema: string; provider: string; provider_version: string | null;
    paragraphs: StructureSpan[];
    sentences: StructureSpan[];
    clauses: StructureSpan[];
    bunsetsu: StructureSpan[];
    compounds: StructureSpan[];
  };
  structure_diagnostics: AlignmentDiagnostic[];
  formation: {
    schema: string;
    nodes: { id: string; kind: string; char_range: [number, number]; morpheme_indices: number[]; status: string; evidence: { provider: string; source_id: string | null; reason: string }[]; word: FormationWord | null }[];
    conflicts: { id: string; node_ids: string[]; char_range: [number, number]; reason: string }[];
  };
  bunsetsu: {
    schema: string;
    nodes: {
      id: string; char_range: [number, number]; morpheme_indices: number[]; formation_node_ids: string[];
      status: string; provider: string; source_id: string | null; head_char_range: [number, number] | null;
      head_morpheme_index: number | null; labels: string[];
    }[];
    conflict_groups: { id: string; node_ids: string[]; char_range: [number, number]; providers: string[]; reason: string }[];
  };
  clause: {
    schema: string;
    sentences: { id: string; char_range: [number, number]; status: string; provider: string; source_id: string | null; labels: string[] }[];
    clauses: { id: string; char_range: [number, number]; sentence_ids: string[]; morpheme_indices: number[]; status: string; provider: string; source_id: string | null; labels: string[] }[];
    conflicts: { id: string; node_ids: string[]; char_range: [number, number]; providers: string[]; reason: string }[];
  };
  dictionary_candidates: {
    schema: string;
    candidates: {
      id: string; kind: 'token' | 'compound' | 'morphology'; char_range: [number, number]; surface: string;
      morpheme_indices: number[]; query_forms: QueryForm[]; status: string; source_id: string;
    }[];
  };
  grammar: { schema: string; occurrences: GrammarOccurrence[] };
  expression: { schema: string; occurrences: ExpressionOccurrence[] };
  projection: { schema: string; targets: ProjectionTarget[] };
  morphology: MorphologyArtifact;
  phrase?: PhraseArtifact;
  construction?: ConstructionArtifact;
  application: ApplicationArtifact;
  external_sources: SourceArtifact[];
  structure_graph: StructureGraph;
  stage_timings: { stage: string; elapsed_ms: number }[];
  provider_token_alignments: { schema: string; source_id: string | null; unidic_provider: string; external_provider: string; groups: AlignmentGroup[]; alignments: TokenAlignment[] }[];
}

export interface TokenAlignment {
  provider: string; provider_token_id: string; provider_char_range: [number, number]; provider_surface: string | null;
  status: 'exact' | 'compound' | 'partial' | 'unmatched'; morpheme_indices: number[]; morpheme_ids: string[]; reason: string;
}
export interface AlignmentGroup {
  id: string; cardinality: '1:1' | '1:n' | 'n:1' | 'n:m' | 'unmatched'; status: 'complete' | 'partial' | 'unmatched';
  provider_tokens: { id: string; text_ranges: [number, number][]; source_ranges: [number, number][] | null }[];
  morpheme_ids: string[]; char_range: [number, number];
  intersections: { provider_token_id: string; morpheme_id: string; char_range: [number, number] }[];
  provider_gaps: [number, number][]; morpheme_gaps: [number, number][]; reason: string;
}
export interface SpanCoverage { morpheme_indices: number[]; intersections: [number, number][]; gaps: [number, number][]; complete: boolean; reason: string; }
export interface MappedEntity {
  id: string; provider: string; source_id: string; kind: SourceNode['kind']; text_ranges: [number, number][]; source_ranges: [number, number][];
  surface: string; coverage: SpanCoverage[]; alignment_group_ids: string[]; morpheme_ids: string[]; members: string[];
  head: string | null; head_morpheme_ids: string[]; complete: boolean; diagnostics: string[]; features: Record<string, unknown>;
}
export type MappedEndpoint = { kind: 'entity'; id: string } | { kind: 'root' } | { kind: 'exophora'; label: string };
export interface StructureGraph {
  schema: string; document_id: string; selection_version: string; entities: MappedEntity[];
  relations: { id: string; provider: string; source_id: string; kind: SourceRelation['kind']; source: MappedEndpoint; target: MappedEndpoint; label: string; complete: boolean; diagnostics: string[]; features: Record<string, unknown> }[];
  candidates: { id: string; kind: SourceNode['kind']; text_ranges: [number, number][]; evidence: string[]; preferred_entity: string | null; selected: boolean; reason: string; competing_ids: string[] }[];
}

export interface ProviderConfig { python: string; model: string; enabled: boolean; timeout_seconds: number; dictionary: string; }
export type SourcePolicy = 'prefer_frozen' | 'frozen_only' | 'live_only';
export interface ProviderSettings {
  ginza: ProviderConfig;
  analysis_timing_enabled: boolean;
  source_policy?: SourcePolicy;
  auto_freeze_sources?: boolean;
  preferred_models?: string[];
}
export interface ProviderManifest {
  id: string; version: string; model: string; model_version: string; versions: Record<string, string>; tasks: string[]; capabilities: string[]; coordinate_system: string;
  resources: { role: string; name: string; path: string | null; sha256: string; bytes: number }[];
  resource_digest: string; execution: Record<string, unknown>;
}
export interface ProviderCheck { id: string; status: string; error?: string; manifest?: ProviderManifest; pid?: number; }
export interface SourceNode {
  id: string; kind: 'token' | 'compound' | 'bunsetsu' | 'basic_phrase' | 'sentence' | 'clause' | 'predicate' | 'entity';
  source_ranges: [number, number][]; source_surface: string; text_ranges: [number, number][]; surface: string;
  head: string | null; members: string[]; features: Record<string, unknown>;
}
export type SourceEndpoint = { kind: 'node'; id: string } | { kind: 'root' } | { kind: 'exophora'; label: string };
export interface SourceRelation {
  id: string; kind: 'dependency' | 'predicate_argument' | 'coreference' | 'bridging' | 'discourse';
  source: SourceEndpoint; target: SourceEndpoint; label: string; features: Record<string, unknown>;
}
export interface SourceArtifact {
  schema: string; provider: ProviderManifest;
  text_sha256: string; text_characters: number; normalized_text: string; normalization_map: [number, number][];
  deleted_ranges: [number, number][]; nodes: SourceNode[]; relations: SourceRelation[]; diagnostics: string[];
  raw: string | null; elapsed_ms: number;
}
export interface GrammarOccurrence {
  id: string; concept_id: string | null; char_range: [number, number]; morpheme_indices: number[];
  status: 'observed' | 'candidate' | 'pending' | 'rejected'; provider: string; source_id: string | null;
  labels: string[]; evidence: string[];
}
export interface ExpressionOccurrence {
  id: string; rule_id: string | null; char_range: [number, number]; morpheme_indices: number[];
  status: 'observed' | 'candidate' | 'pending' | 'rejected'; provider: string; source_id: string | null;
  expression_type: string; labels: string[]; evidence: string[];
}
export interface ProjectionTarget { id: string; char_range: [number, number]; layer: string; source_id: string; status: string; }
export type SenseResolutionKind =
  | 'monosemous'
  | 'rule_deterministic'
  | 'model_high_confidence'
  | 'model_ambiguous'
  | 'unscored_ambiguous';
export interface SenseCandidateScore {
  sense_id: string;
  score?: number | null;
  is_rule_default?: boolean;
}
export interface MorphologyOperator {
  connection?: {
    rule: string; path: string | null; matched_paths: string[];
    predecessor_range: [number, number]; predecessor_surface: string;
    connector_operator_id: string | null; diagnostics: string[];
    dependency_type?: string; context_range?: [number, number]; context_surface?: string;
  } | null;
  operator_id: string; kind: string; source_morpheme_range: [number, number]; char_range: [number, number];
  input_state: string; output_state: string; concept_id: string; confidence: number; evidence: string[]; candidates: string[];
  label: string; description: string;
  state_before: MorphologyState; state_after: MorphologyState;
  normalized_form: string | null;
  stage?: string; executor?: string; rule_group?: string; input_category?: string; output_category?: string; terminal_mode?: string; order_rank?: number;
  resolution_kind?: SenseResolutionKind | null;
  resolved_sense_id?: string | null;
  sense_scores?: SenseCandidateScore[];
}
export interface SourceEvidence { provider: string; node_id: string | null; relation_id: string | null; reason: string; }
export interface MorphologyState {
  category: string; form: 'stem' | 'irrealis' | 'continuative' | 'terminal' | 'attributive' | 'conditional' | 'imperative' | 'volitional' | 'te' | 'other';
  conjugation_type: string; conjugation_form: string;
  entity_class?: string;
}
export interface MorphologyOccurrence {
  id: string; chain_id: string; operator_ids: string[]; kind: string; char_range: [number, number]; context_range: [number, number];
  morpheme_indices: number[]; candidates: string[]; status: string; source_evidence: SourceEvidence[];
  hit_ranges: [number, number][];
}
export interface FormationWord {
  surface: string; head_morpheme: number | null; output_pos: (string | null)[]; core_morpheme_indices: number[];
  chain_ids: string[]; source_token_ids: string[]; source_relation_ids: string[]; component_candidate_ids: string[];
  query_forms: QueryForm[]; dictionary_status: string; reason: string;
}
export interface MorphologyChain {
  adverb_capabilities?: number | null;
  chain_id: string; anchor_morpheme: number; anchor_range: [number, number]; morpheme_range: [number, number];
  char_range: [number, number]; role: 'lexical' | 'functional'; base_lexeme: string; surface_form: string;
  dictionary_form: string; lemma_form: string; lookup_form: string; display_form: string; parent_chain_id: string | null; source_ranges: [number, number][];
  operators: MorphologyOperator[]; connection_forms: string[]; evidence: string[];
  morpheme_indices: number[]; core_morpheme_indices: number[]; final_state: MorphologyState;
  query_forms: QueryForm[]; source_evidence: SourceEvidence[]; status: string;
  terminal: boolean;
}
export interface MorphologyArtifact { schema: string; chains: MorphologyChain[]; occurrences: MorphologyOccurrence[]; diagnostics: string[]; }
export type AnalysisStatus = 'observed' | 'candidate' | 'pending';
export type UdPos = 'NOUN' | 'PROPN' | 'PRON' | 'NUM' | 'VERB' | 'ADJ' | 'ADV' | 'DET' | 'ADP' | 'SCONJ' | 'CCONJ' | 'AUX' | 'PART' | 'PUNCT' | 'INTJ' | 'SYM';
export interface FixedGroupRef {
  head_morpheme_index: number; member_morpheme_indices: number[]; surface: string; group_kind: string;
}
export interface GrammaticalIdentity {
  ud_pos: UdPos; subkind: string | null; fixed_group: FixedGroupRef | null; entity_label: string | null;
  evidence: string[]; candidate_identities: [UdPos, string | null][]; status: AnalysisStatus;
}
export interface TokenIdentity {
  morpheme_index: number; ginza_token_id: string | null; char_range: [number, number];
  bunsetu_position: string | null; bunsetu_bi_label?: string | null; norm_form: string | null;
  identity: GrammaticalIdentity;
}
export interface WordFormationUnit {
  id: string; kind: 'prefixed_word' | 'suffixed_word' | 'compound_nominal';
  char_range: [number, number]; morpheme_indices: number[]; head_morpheme_index: number;
  sub_token_levels: [number, number][][]; overall_identity: GrammaticalIdentity;
  evidence: string[]; status: AnalysisStatus;
}
export interface BunsetsuAttachments {
  case_morpheme_indices: number[]; connective_morpheme_indices: number[];
  auxiliary_morpheme_indices: number[]; discourse_conjunction_indices: number[];
  final_particle_indices: number[]; punctuation_indices: number[];
}
export interface NormalizedBunsetsu {
  id: string; char_range: [number, number]; morpheme_indices: number[]; ginza_token_ids: string[];
  head_morpheme_range: [number, number]; head_morpheme_indices: number[]; head_chain_id: string | null;
  head_identity: GrammaticalIdentity; attachments: BunsetsuAttachments; is_predicate: boolean;
  dep_target_bunsetsu_id: string | null; dep_label: string | null; adjustments: string[]; status: AnalysisStatus;
}
export interface QuoteScope {
  id: string; kind: 'quote' | 'book_quote' | 'parenthesis' | 'dash_insertion';
  char_range: [number, number]; inner_range: [number, number]; parent_scope_id: string | null; depth: number;
}
export interface LogicalSentence {
  id: string; char_range: [number, number]; text_ranges: [number, number][];
  bunsetsu_ids: string[]; root_bunsetsu_id: string | null; reconstructed: boolean; diagnostics: string[];
}
export interface SyntacticClause {
  id: string; kind: 'main' | 'adnominal' | 'adverbial' | 'complement_quote' | 'subject_clause';
  logical_sentence_id: string | null; quote_scope_id: string | null; parent_clause_id: string | null;
  head_bunsetsu_id: string; member_bunsetsu_ids: string[]; text_ranges: [number, number][];
  connective_surface: string | null; status: AnalysisStatus;
}
export interface PhraseUnit {
  id: string;
  kind: 'compound_nominal' | 'nominal_phrase' | 'nominalized_phrase' | 'coordination_phrase' | 'adverbial_phrase' | 'predicate_phrase' | 'clausal_modifier';
  overall_identity: GrammaticalIdentity; head_bunsetsu_id: string; member_bunsetsu_ids: string[];
  child_phrase_ids: string[]; char_range: [number, number]; status: AnalysisStatus;
}
export interface ModificationRelation {
  id: string; modifier_id: string; head_id: string; modifier_range: [number, number];
  modifier_constituent_ranges?: [number, number][];
  head_range: [number, number];
  method: 'no_attributive' | 'case_attributive' | 'adnominal_clause' | 'copula_attributive' | 'appositive_toiu' | 'determiner' | 'adverbial_direct' | 'adjectival_continuative' | 'clausal_adverbial';
  marker_surface: string | null; evidence: string[]; status: AnalysisStatus;
}
export interface CoordinationLink {
  id: string; left_bunsetsu_id: string; right_bunsetsu_id: string;
  marker_surface: string | null; phrase_id: string | null;
  evidence: string[]; status: AnalysisStatus;
}
export interface BasicCaseRelation {
  id: string; argument_bunsetsu_id: string; argument_phrase_id: string | null; argument_char_range: [number, number];
  marker_kind: 'simple_case' | 'topic_focus' | 'compound_case' | 'zero_marked';
  marker_surface: string; marker_morpheme_indices: number[];
  role: 'subject' | 'topic' | 'direct_object' | 'indirect_target' | 'oblique' | 'quote_complement' | 'compound_oblique';
  predicate_bunsetsu_id: string | null; clause_id: string | null; entity_label: string | null;
  evidence: string[]; status: AnalysisStatus;
}
export interface PhraseArtifact {
  schema: string;
  token_identities: TokenIdentity[];
  word_formations: WordFormationUnit[];
  quote_scopes: QuoteScope[];
  logical_sentences: LogicalSentence[];
  bunsetsu: NormalizedBunsetsu[];
  clauses: SyntacticClause[];
  phrases: PhraseUnit[];
  modifications: ModificationRelation[];
  case_relations: BasicCaseRelation[];
  coordinations?: CoordinationLink[];
}
export type ConstructionCategory =
  | 'compound_postposition'
  | 'clausal_connective'
  | 'functional_predicate'
  | 'correlative_frame'
  | 'adnominal_quotation'
  | 'discourse_connective'
  | 'idiomatic_collocation';
export type ExtractionPass = 'pass1_local_core' | 'pass2_cross_bunsetsu' | 'pass3_correlative_frame';
export type ConstructionHitRole = 'skeleton' | 'tail_inflection' | 'argument';
export interface MorphemeConstructionRef {
  occurrence_id: string;
  rule_id: string;
  category: ConstructionCategory;
  hit_role: ConstructionHitRole;
}
export interface ConstituentElement {
  slot_name: string;
  role: string;
  label: string;
  surface: string;
  lemma: string;
  char_range: [number, number];
  morpheme_indices: number[];
  variant_id?: string | null;
}
export interface BoundSlot {
  name: string;
  role: string;
  surface: string;
  char_range: [number, number];
  morpheme_indices: number[];
  grammatical_form?: string | null;
}
export interface TailInflectionStep {
  operator_id: string;
  kind: string;
  label: string;
  surface: string;
  char_range: [number, number];
}
export interface TailInflectionSummary {
  surface: string;
  char_range: [number, number];
  morpheme_indices: number[];
  steps: TailInflectionStep[];
  summary_label: string;
}
export interface ConstructionInflectionStep {
  operator_id: string;
  kind: string;
  label: string;
  surface: string;
  char_range: [number, number];
}
export interface ConstructionInflectionProfile {
  pos: string;
  pos_label: string;
  base_form: string;
  inflected_surface: string;
  form_key: string;
  form_label: string;
  is_inflected: boolean;
  steps?: ConstructionInflectionStep[];
}
export interface ClauseFoldingHint {
  outer_clause_id: string | null;
  inner_clause_id: string | null;
  folded_range: [number, number];
  label: string;
}
export interface ConstructionDiagnostic {
  rule_id: string;
  pass: ExtractionPass;
  outcome: string;
  char_range: [number, number];
  surface: string;
  reason: string;
}
export type ClauseRelationKind =
  | "causal"
  | "conditional"
  | "concessive"
  | "temporal"
  | "discovery"
  | "purpose"
  | "result"
  | "contrast_parallel"
  | "additive_progressive"
  | "proportional_concomitant"
  | "manner_state"
  | "cleft_explanation";
export interface ClauseRelationRef {
  id: string;
  source: string;
  kind: ClauseRelationKind;
  role_label: string;
  status: AnalysisStatus;
  candidate_kinds?: ClauseRelationKind[];
  sub_clause_id?: string | null;
  host_clause_id?: string | null;
  marker_surface: string;
  marker_range: [number, number];
  sub_range?: [number, number] | null;
  host_range?: [number, number] | null;
  occurrence_id?: string | null;
  evidence?: string[];
}
export interface ConstructionOccurrence {
  id: string;
  rule_id: string;
  entry_id: string;
  pass: ExtractionPass;
  category: ConstructionCategory;
  status: AnalysisStatus;
  actual_surface: string;
  skeleton_ranges: [number, number][];
  full_span_range: [number, number];
  morpheme_indices: number[];
  constituents: ConstituentElement[];
  slots: BoundSlot[];
  variant_ids: string[];
  tail_inflection?: TailInflectionSummary | null;
  inflection?: ConstructionInflectionProfile | null;
  matched_connection_id?: string | null;
  resolved_sense_id?: string | null;
  candidate_sense_ids: string[];
  resolution_kind?: SenseResolutionKind;
  confidence?: number | null;
  sense_scores?: SenseCandidateScore[];
  related_occurrence_ids: string[];
  supersedes_occurrence_ids: string[];
  superseded_by_occurrence_id?: string | null;
  shadowed_l4_operator_ids: string[];
  clause_folding_hint?: ClauseFoldingHint | null;
  refined_role?: string | null;
  clause_relation_kind?: ClauseRelationKind | null;
  evidence: string[];
}
export type RelationTargetKind =
  | 'case_relation'
  | 'modification'
  | 'coordination'
  | 'clause_link'
  | 'bunsetsu_dep';
export interface ParticleStackLayer {
  surface: string;
  lemma: string;
  role: string;
  role_label: string;
  entry_id?: string | null;
  char_range: [number, number];
  morpheme_indices: number[];
}
export interface RelationExplanation {
  id: string;
  target_kind: RelationTargetKind;
  l7_ref_id: string;
  entry_id: string;
  short_label: string;
  refined_role_title: string;
  preserves_l7_label?: boolean;
  status: AnalysisStatus;
  resolved_sense_id?: string | null;
  candidate_sense_ids: string[];
  resolution_kind?: SenseResolutionKind;
  confidence?: number | null;
  sense_scores?: SenseCandidateScore[];
  representative_surface: string;
  representative_range: [number, number];
  representative_morpheme_indices: number[];
  source_surface: string;
  source_range: [number, number];
  source_morpheme_indices: number[];
  target_surface: string;
  target_range: [number, number];
  target_morpheme_indices: number[];
  particle_stack?: ParticleStackLayer[];
  related_l4_operator_ids?: string[];
  related_occurrence_id?: string | null;
  clause_relation_kind?: ClauseRelationKind | null;
  evidence?: string[];
}
export interface MorphologyGroupExplanation {
  id: string;
  rule_id: string;
  chain_id: string;
  encloses_operator_ids: string[];
  char_range: [number, number];
  morpheme_indices: number[];
  surface: string;
  entry_id: string;
  group_kind: string;
  row_label: string;
  status: AnalysisStatus;
  resolved_sense_id?: string | null;
  candidate_sense_ids: string[];
  resolution_kind?: SenseResolutionKind;
  confidence?: number | null;
  sense_scores?: SenseCandidateScore[];
  inflection?: ConstructionInflectionProfile | null;
  evidence?: string[];
}
export type GrammarRefKind = 'construction' | 'relation' | 'morphology_group';
export type GrammarHitRole = 'representative' | 'morphology_group' | 'composition';
export interface MorphemeGrammarRef {
  target_kind: GrammarRefKind;
  target_id: string;
  entry_id: string;
  hit_role: GrammarHitRole;
  short_label: string;
}
export interface SuppressedRelationDiagnostic {
  l7_ref_id: string;
  rule_id: string;
  entry_id: string;
  suppressed_by: string;
  divert_to?: string | null;
  representative_range: [number, number];
  representative_surface: string;
}
export interface ConstructionArtifact {
  schema: string;
  occurrences: ConstructionOccurrence[];
  relation_explanations?: RelationExplanation[];
  suppressed_relations?: SuppressedRelationDiagnostic[];
  morphology_groups?: MorphologyGroupExplanation[];
  clause_relations?: ClauseRelationRef[];
  morpheme_index: Record<number, MorphemeConstructionRef[]>;
  grammar_index?: Record<number, MorphemeGrammarRef[]>;
  category_index: Record<string, string[]>;
  shadowed_l4_operator_ids: string[];
  diagnostics?: ConstructionDiagnostic[];
}
export interface DictionaryBinding { dictionary: string; entry_key: string; occurrence_id: string; headword: string; reading: string; }
export interface LexicalDecision {
  id: string; char_range: [number, number]; members: number[]; candidate_ids: string[]; status: string; reason: string;
  bindings: DictionaryBinding[]; competing_ids: string[];
}
export interface ReadingUnit {
  id: string; char_range: [number, number]; members: number[]; lexical_id: string | null; chain_ids: string[];
  bunsetsu_ids: string[]; query_target_ids: string[];
}
export interface LanguageExplanation {
  id: string; layer: string; source_id: string; char_range: [number, number]; hit_ranges: [number, number][]; members: number[];
  captures: Record<string, number[]>; chain_ids: string[]; concept_id: string | null; sense_id: string | null;
  sense_candidates: string[]; status: string; reason: string; title: string; summary: string; evidence: string[];
}
export interface ApplicationArtifact { version: string; rules_version: number; lexical: LexicalDecision[]; reading_units: ReadingUnit[]; explanations: LanguageExplanation[]; }
export interface RuleAtom {
  surfaces: string[]; base_forms: string[]; pos_major: string[]; pos_sub1: string[]; conjugation_types: string[];
  conjugation_forms: string[]; morphology_features: string[]; capture: string | null; optional: boolean; gap_before: number;
}
export interface LanguageRule {
  id: string; label: string; description: string; kind: 'idiom' | 'grammar_construction' | 'correlative' | 'lexical_unit' | 'functional_morpheme' | 'morphology_feature';
  atoms: RuleAtom[]; priority: number; enabled: boolean; document_id: string | null; allow_whitespace: boolean;
  concept_id: string | null; sense_ids: string[]; display_from: number; display_to: number | null; source_refs: string[];
  gap_after_atom: number | null; gap_bunsetsu: [number, number] | null;
}
export interface LanguageRuleMatch { rule_id: string; members: number[]; char_range: [number, number]; hit_ranges: [number, number][]; captures: Record<string, number[]>; }
export interface RuleSnapshot { schema: string; version: number; rules: LanguageRule[]; }
export interface StructureSpan {
  id: string; kind: string; char_range: [number, number]; status: string; provider: string;
  source_id?: string | null; head_char_range?: [number, number] | null; labels?: string[];
}
export interface AlignmentDiagnostic {
  provider_span_id: string; status: string; reason: string; matched_range: [number, number] | null;
}
export interface QueryOutput {
  analysis_id: string | null; token_id: string | null; dictionary_names: string[];
  groups: { form: QueryForm; form_id?: string | null; entries: DictEntry[]; total: number }[];
  forms: { form_id: string; display_form: string; normalized_form: string; readings: string[]; evidence: string[]; score: number; variants: { surface_form: string; readings: string[]; evidence: string[]; score: number; dictionary_names: string[] }[]; dictionaries: { dictionary_name: string; available: boolean }[] }[];
  selected_form_id?: string | null; mode?: string; observed_form?: string | null; reading?: string | null;
}
