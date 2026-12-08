// IPC contract v1. Mirrors src-tauri/src/commands/dto.rs.
// The golden file src-tauri/tests/golden/open_sample.v1.json is checked by both
// the Rust contract test and the UI tests, so drift fails on one side.

import { invoke } from "@tauri-apps/api/core";

export const DTO_VERSION = 1;
export const SAMPLE_ID = "foreground-duplicate-tx";

export interface AppVersion {
  dto_version: number;
  name: string;
  version: string;
  tauri_version: string;
  event_schema_version: number;
}

export type RunRole = "baseline" | "candidate" | "variant";

export interface ParseErrorInfo {
  line: number;
  byte_offset: number;
  column: number | null;
  kind:
    | "line_too_long"
    | "invalid_utf8"
    | "invalid_json"
    | "unsupported_version"
    | "invalid_event"
    | "unsanitized_payload"
    | "run_mismatch";
  message: string;
}

export interface RunMeta {
  run_id: string;
  label: string;
  role: RunRole;
  file: string;
  description: string;
  device: string;
  app_build: string;
  commit: string;
  event_count: number;
  lines_read: number;
  sources: { id: string; kind: string; event_count: number }[];
  operations: { name: string; event_count: number; instance_count: number }[];
  gap_count: number;
  first_ingest_time: string | null;
  last_ingest_time: string | null;
  errors: ParseErrorInfo[];
  errors_omitted: number;
  truncated: boolean;
}

export interface Sample {
  dto_version: number;
  sample_id: string;
  title: string;
  summary: string;
  fixture_version: string;
  event_schema_version: number;
  synthetic: boolean;
  runs: RunMeta[];
}

export interface CommandError {
  code: string;
  message: string;
}

export function isCommandError(e: unknown): e is CommandError {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

function assertVersion<T extends { dto_version: number }>(dto: T): T {
  if (dto.dto_version !== DTO_VERSION) {
    throw { code: "dto_version", message: `Unsupported DTO version ${dto.dto_version}` } satisfies CommandError;
  }
  return dto;
}

export async function appVersion(): Promise<AppVersion> {
  return assertVersion(await invoke<AppVersion>("app_version"));
}

export async function openSample(sampleId: string = SAMPLE_ID): Promise<Sample> {
  return assertVersion(await invoke<Sample>("open_sample", { sampleId }));
}

// ---- compare (DTO v1, mirrors CompareDto in dto.rs) -------------------------

export type Confidence = "unique" | "inferred" | "ambiguous";
export type RowStatus = "same" | "changed" | "added" | "missing";
export type RowNote = "extra_attempt" | "capture_gap" | "unmatched_operation" | "unpaired_source";

export interface CompareEvent {
  index: number;
  source_id: string;
  seq: number;
  source_time: string | null;
  ingest_time: string;
  correlation: Partial<Record<"operation_id" | "request_id" | "trace_id" | "span_id" | "parent_span_id", string>>;
  payload: Record<string, unknown>;
  quality: { gap?: { reason: string; dropped_events?: number }; truncated_fields?: string[] };
}

export interface CompareRow {
  index: number;
  status: RowStatus;
  confidence: Confidence;
  significant: boolean;
  note: RowNote | null;
  operation: string;
  step: string;
  source: number;
  operation_pair: number;
  baseline: CompareEvent | null;
  candidate: CompareEvent | null;
  field_diffs: { path: string; baseline?: unknown; candidate?: unknown }[];
  field_diffs_truncated: boolean;
}

export interface FirstDifference {
  kind: "observed" | "bounded" | "unknown";
  row: number | null;
  last_equal_row: number | null;
  incomplete_rows: number[];
  earlier_incomplete_rows: number[];
  confidence: Confidence;
  alternatives: string[];
  reason: string;
}

export interface CompareResult {
  dto_version: number;
  sample_id: string;
  baseline: { run_id: string; label: string; event_count: number; parse_error_count: number };
  candidate: { run_id: string; label: string; event_count: number; parse_error_count: number };
  volatile_fields: string[];
  verdict: "no_difference" | "no_business_difference" | "difference";
  first_difference: FirstDifference | null;
  per_source_first: { source: number; row: number }[];
  sources: {
    label: string;
    kind: string;
    baseline_id: string | null;
    candidate_id: string | null;
    matched_by: "id" | "kind" | "unpaired";
  }[];
  operations: {
    name: string;
    baseline_op_id: string | null;
    candidate_op_id: string | null;
    confidence: Confidence;
    alternatives: string[];
    reason: string;
  }[];
  rows: CompareRow[];
  stats: {
    baseline_events: number;
    candidate_events: number;
    same: number;
    changed: number;
    added: number;
    missing: number;
    ambiguous: number;
  };
  warnings: string[];
}

export async function compareSampleRuns(
  baselineRunId: string,
  candidateRunId: string,
  volatileFields?: string[],
  sampleId: string = SAMPLE_ID,
): Promise<CompareResult> {
  return assertVersion(
    await invoke<CompareResult>("compare_sample_runs", {
      sampleId,
      baselineRunId,
      candidateRunId,
      volatileFields: volatileFields ?? null,
    }),
  );
}

export interface SmokeCheck {
  name: string;
  ok: boolean;
  detail: string;
}

export function smokeMode(): Promise<boolean> {
  return invoke<boolean>("smoke_mode");
}

export function smokeLayout(width: number, height: number, zoom: number): Promise<void> {
  return invoke("smoke_layout", { width, height, zoom });
}

export function smokeCapture(name: string): Promise<string | null> {
  return invoke<string | null>("smoke_capture", { name });
}

export function smokeFinish(report: { ok: boolean; checks: SmokeCheck[] }): Promise<void> {
  return invoke("smoke_finish", { report });
}
