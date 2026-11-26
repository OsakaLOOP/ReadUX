export type ReviewStatus = "pending" | "approved" | "needs_revision" | "rejected";

export interface PathItem {
  id: string;
  group: string;
  label: string;
  steps: string[];
  categories?: string[];
  forms?: string[];
  ctypes?: string[];
  exclude_ctypes?: string[];
  exact_category?: boolean;
  capabilities?: number;
  connector?: string;
  connector_paths?: string[];
  previous_operators?: string[];
  exclude_previous_operators?: string[];
  next?: Record<string, unknown>;
  following?: Record<string, unknown>;
  exclude_following?: Record<string, unknown>;
  predecessors?: Record<string, unknown>[];
  evidence?: string[];
  input?: string;
}

export interface PathBundle {
  source: string;
  rule_id: string;
  label: string;
  scope?: string;
  predicate?: string;
  paths: PathItem[];
}

export interface RuleExplanation {
  concept_id: string;
  title: string;
  function_summary: string;
  connection: string;
  example_pairs: { ja: string; zh: string }[];
  examples: { ja: string; zh: string }[];
  has_example_pair: boolean;
  builtin_fallback_used: boolean;
  builtin_meaning?: string;
}

export interface RuleSnapshot {
  operator: {
    definition: Record<string, unknown>;
    execution: Record<string, unknown>;
    connection_type: string;
    connection_rule: string | null;
  };
  rules: {
    features: Record<string, unknown>[];
    connections: Record<string, unknown>[];
    sequences: Record<string, unknown>[];
    predicates: Record<string, unknown>[];
    classical_aux: Record<string, unknown>[];
  };
  paths: PathBundle | null;
  explanation: RuleExplanation;
  change_summary?: string[];
  expected_score?: number;
  deprecated?: boolean;
}

export interface MorphologyReviewItem {
  id: string;
  order: number;
  category: string;
  file: string;
  score: number;
  grade: "A" | "B" | "C" | "D";
  expected_score: number;
  issues: string[];
  status: ReviewStatus;
  comment: string;
  reviewed_at: string | null;
  before: RuleSnapshot;
  after: RuleSnapshot;
}

export interface MorphologyReviewQueue {
  schema: string;
  total: number;
  items: MorphologyReviewItem[];
}

export interface DiffEntry {
  key: string;
  beforeVal: string;
  afterVal: string;
  kind: "same" | "added" | "removed" | "changed";
}
