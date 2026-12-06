export type ReviewStatus = "pending" | "approved" | "needs_revision" | "rejected";

export interface PathItem {
  id: string;
  group: string;
  label: string;
  steps: string[];
  branch?: string;
  categories?: string[];
  forms?: string[];
  ctypes?: string[];
  exclude_ctypes?: string[];
  exact_category?: boolean;
  capabilities?: number;
  internal?: boolean;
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
  examples?: string[];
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

export interface MorphologyBatchExportItem {
  id: string;
  order: number;
  category: string;
  file: string;
  score: number;
  grade: "A" | "B" | "C" | "D";
  issues: string[];
  operator: RuleSnapshot["operator"];
  rules: RuleSnapshot["rules"];
  paths: RuleSnapshot["paths"];
  explanation: RuleSnapshot["explanation"];
}

export interface MorphologyBatchExport {
  schema: "readux.morphology-batch-export.v1";
  exported_at: string;
  source_schema: string;
  total: number;
  items: MorphologyBatchExportItem[];
}

export interface MorphologyPendingExportItem {
  id: string;
  order: number;
  category: string;
  file: string;
  status: ReviewStatus;
  score: number;
  expected_score: number;
  grade: "A" | "B" | "C" | "D";
  issues: string[];
  comment: string;
  change_summary: string[];
  deprecated?: boolean;
  operator: RuleSnapshot["operator"];
  rules: RuleSnapshot["rules"];
  paths: RuleSnapshot["paths"];
  explanation: RuleSnapshot["explanation"];
}

export interface MorphologyPendingExport {
  schema: "readux.morphology-pending-export.v1";
  exported_at: string;
  source_schema: string;
  batch: number;
  scope: "pending" | "all";
  total: number;
  items: MorphologyPendingExportItem[];
}
