// IPC contract v1. Mirrors src-tauri/src/commands/dto.rs.
// The golden file src-tauri/tests/golden/open_sample.v1.json is checked by both
// the Rust contract test and the UI tests, so drift fails on one side.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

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
  /** Absent when the compare was sent without payloads (`CompareResult.payloads_key`): fetch with `compareRowEvents`. */
  payload?: Record<string, unknown>;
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
  /** Large runs: rows come without payloads; `compareRowEvents(payloads_key, row)` returns them. */
  payloads_key?: string;
  /** Large runs: the rows in compact form (`rows` empty on the wire); `expandCompactRows` fills `rows`. */
  rows_compact?: CompactRows;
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

// ---- workspace, investigations, evidence, notes (DTO v1, commands/workspace.rs) --
// Golden: src-tauri/tests/golden/investigation_sample.v1.json

export interface Workspace {
  id: string;
  name: string;
  root_path: string | null;
  created_at: number;
  opened_at: number;
}

export interface Investigation {
  id: string;
  workspace_id: string;
  title: string;
  /** `sample:<sample_id>` for the built-in sample, else null. */
  origin: string | null;
  created_at: number;
  updated_at: number;
  opened_at: number;
}

export interface StoredRun {
  id: string;
  investigation_id: string;
  label: string;
  role: string | null;
  persistence: "temporary" | "recorded";
  origin: { sample_id?: string; run_id?: string } & Record<string, unknown>;
  event_count: number;
  created_at: number;
  sources: { source_id: string; kind: string; event_count: number }[];
}

/** Identifies a compare row by inputs + event index on each side. */
export interface RowAnchor {
  sample_id: string;
  baseline_run_id: string;
  candidate_run_id: string;
  volatile_fields: string[] | null;
  baseline_index: number | null;
  candidate_index: number | null;
}

export interface Evidence {
  id: string;
  investigation_id: string;
  kind: string;
  title: string;
  /** For `compare_row`: the sanitized row as it was when pinned. */
  snapshot: CompareRow | Record<string, unknown>;
  provenance: { anchor?: RowAnchor; row_index_at_pin?: number } & Record<string, unknown>;
  live_ref: unknown;
  created_at: number;
}

export interface Note {
  id: string;
  investigation_id: string;
  evidence_id: string | null;
  body: string;
  revision: number;
  created_at: number;
  updated_at: number;
}

export interface SearchHit {
  kind: "note" | "evidence";
  id: string;
  investigation_id: string;
  investigation_title: string;
  evidence_id: string | null;
  title: string;
  snippet: string;
  updated_at: number;
}

export interface WorkspaceDto {
  dto_version: number;
  workspace: Workspace;
  investigations: Investigation[];
  session: unknown;
}

export interface InvestigationDto {
  dto_version: number;
  investigation: Investigation;
  runs: StoredRun[];
  evidence: Evidence[];
  notes: Note[];
}

export interface PinDto {
  dto_version: number;
  evidence: Evidence;
  note: Note | null;
}

export async function workspaceOpen(): Promise<WorkspaceDto> {
  return assertVersion(await invoke<WorkspaceDto>("workspace_open"));
}

export async function investigationCreate(workspaceId: string, title: string): Promise<InvestigationDto> {
  return assertVersion(await invoke<InvestigationDto>("investigation_create", { workspaceId, title }));
}

export function investigationRename(investigationId: string, title: string): Promise<Investigation> {
  return invoke<Investigation>("investigation_rename", { investigationId, title });
}

export async function investigationOpen(investigationId: string): Promise<InvestigationDto> {
  return assertVersion(await invoke<InvestigationDto>("investigation_open", { investigationId }));
}

export async function sampleInvestigationOpen(workspaceId: string, sampleId: string = SAMPLE_ID): Promise<InvestigationDto> {
  return assertVersion(await invoke<InvestigationDto>("sample_investigation_open", { workspaceId, sampleId }));
}

export async function pinCompareRow(investigationId: string, anchor: RowAnchor, noteBody: string | null): Promise<PinDto> {
  return assertVersion(await invoke<PinDto>("pin_compare_row", { investigationId, anchor, noteBody }));
}

export function noteCreate(investigationId: string, evidenceId: string | null, body: string): Promise<Note> {
  return invoke<Note>("note_create", { investigationId, evidenceId, body });
}

/** Resolves only after the store committed. Rejects with code `conflict` on a stale revision. */
export function noteSave(noteId: string, body: string, baseRevision: number): Promise<Note> {
  return invoke<Note>("note_save", { noteId, body, baseRevision });
}

export function noteGet(noteId: string): Promise<Note> {
  return invoke<Note>("note_get", { noteId });
}

export function workspaceSearch(workspaceId: string, query: string): Promise<SearchHit[]> {
  return invoke<SearchHit[]>("workspace_search", { workspaceId, query });
}

export function sessionSave(workspaceId: string, session: unknown): Promise<void> {
  return invoke("session_save", { workspaceId, session });
}

// ---- Git context (DTO v1, commands/git.rs) ------------------------------------
// Golden: src-tauri/tests/golden/git_context.v1.json

export interface GitHunk {
  header: string;
  old_start: number;
  old_lines: number;
  new_start: number;
  new_lines: number;
  /** Header line + body, sanitized. */
  text: string;
}

export interface GitFileDiff {
  path: string;
  old_path: string | null;
  change: "added" | "deleted" | "modified" | "renamed" | "copied" | "mode";
  added: number | null;
  deleted: number | null;
  binary: boolean;
  hunks: GitHunk[];
  truncated: boolean;
  withheld: string | null;
  redacted_lines: number;
}

export interface GitDiff {
  files: GitFileDiff[];
  files_omitted: number;
  patch_truncated: boolean;
}

export interface GitStatusEntry {
  path: string;
  old_path: string | null;
  kind: "changed" | "renamed" | "unmerged" | "untracked";
  index: string;
  worktree: string;
}

export interface GitCounts {
  staged: number;
  unstaged: number;
  untracked: number;
  conflicted: number;
}

export interface GitSnapshot {
  schema: number;
  git_version: string;
  repo: { root: string; name: string; git_dir: string; worktree: boolean };
  head: {
    oid: string | null;
    short: string | null;
    branch: string | null;
    detached: boolean;
    unborn: boolean;
    subject: string | null;
    committed_at: string | null;
  };
  upstream: { name: string; ahead: number; behind: number } | null;
  busy: { index_lock: boolean; operation: string | null };
  counts: GitCounts;
  status: GitStatusEntry[];
  status_truncated: boolean;
  staged: GitDiff;
  unstaged: GitDiff;
  warnings: string[];
}

export interface GitSnapshotDto {
  dto_version: number;
  id: string;
  run_id: string | null;
  captured_at: number;
  snapshot: GitSnapshot;
}

export interface GitContextDto {
  dto_version: number;
  repo: { root: string; name: string; available: boolean; problem: string | null } | null;
  snapshots: GitSnapshotDto[];
}

export interface GitSide {
  snapshot_id: string;
  captured_at: number;
  branch: string | null;
  short: string | null;
  detached: boolean;
  unborn: boolean;
  worktree: boolean;
  busy: boolean;
  counts: GitCounts;
}

export interface GitCompareDto {
  dto_version: number;
  baseline: GitSide | null;
  candidate: GitSide | null;
  committed: {
    same_head: boolean;
    ahead: number;
    behind: number;
    commits: { short: string; subject: string }[];
    commits_truncated: boolean;
    files: { path: string; old_path: string | null; added: number | null; deleted: number | null; binary: boolean }[];
    files_truncated: boolean;
  } | null;
  committed_unavailable: string | null;
  uncommitted: { path: string; baseline: string | null; candidate: string | null; same_change: boolean }[];
}

export type GitSideName = "staged" | "unstaged";

/** Opens the native folder picker (Rust side). Null when cancelled. */
export function workspaceChooseRepo(workspaceId: string): Promise<Workspace | null> {
  return invoke<Workspace | null>("workspace_choose_repo", { workspaceId });
}

/** Sets the repository by path; null clears it. Rejects with `not_a_repo`. */
export function workspaceSetRepo(workspaceId: string, path: string | null): Promise<Workspace> {
  return invoke<Workspace>("workspace_set_repo", { workspaceId, path });
}

/** Reads the repository now (read-only) and stores the snapshot for the run. */
export async function runCaptureGit(runId: string): Promise<GitSnapshotDto> {
  return assertVersion(await invoke<GitSnapshotDto>("run_capture_git", { runId }));
}

export async function gitContext(investigationId: string): Promise<GitContextDto> {
  return assertVersion(await invoke<GitContextDto>("git_context", { investigationId }));
}

export async function gitCompare(baselineRunId: string, candidateRunId: string): Promise<GitCompareDto> {
  return assertVersion(await invoke<GitCompareDto>("git_compare", { baselineRunId, candidateRunId }));
}

/** Pins one hunk (`hunkIndex`) or the whole file from a stored snapshot. */
export async function pinGitChange(
  investigationId: string,
  snapshotId: string,
  side: GitSideName,
  path: string,
  hunkIndex: number | null,
  noteBody: string | null,
): Promise<PinDto> {
  return assertVersion(
    await invoke<PinDto>("pin_git_change", { investigationId, snapshotId, side, path, hunkIndex, noteBody }),
  );
}

// ---- live capture (DTO v1, commands/capture.rs) -------------------------------
// Golden: src-tauri/tests/golden/capture_poll.v1.json

export interface LiveItem {
  seq: number;
  generation: number;
  /** Wall clock (ms) when Rust read the bytes. */
  at_ms: number;
  kind: "line" | "gap" | "lifecycle";
  /** Sanitized. */
  text: string;
  operation?: string;
  step?: string;
  request_id?: string;
  invalid_utf8?: boolean;
  truncated?: boolean;
  partial?: boolean;
  /** Device log lines: what logcat said about the line. */
  log?: LogMeta;
  /** "stderr" for a service's error stream. */
  stream?: string;
}

export interface LogMeta {
  /** Device clock, ms since epoch. */
  device_ms: number;
  pid: number;
  tid: number;
  level: "V" | "D" | "I" | "W" | "E" | "F" | "A";
  tag: string;
}

export type CaptureStatus =
  | { status: "starting" }
  | { status: "running" }
  | { status: "reconnecting"; attempt: number; waiting?: string }
  | { status: "stopping" }
  | { status: "stopped"; reason: string }
  | { status: "failed"; message: string };

export interface CaptureCounters {
  received: number;
  accepted: number;
  dropped: number;
  stale: number;
  gaps: number;
  invalid_utf8: number;
  truncated: number;
  partial: number;
  bytes_in: number;
}

export interface Recording {
  status: "recording" | "limit_reached" | "disk_full" | "failed" | "finished";
  file: string;
  bytes: number;
  limit_bytes: number;
  lines: number;
  dropped: number;
  message: string | null;
}

export interface CaptureInfo {
  id: string;
  owner: string;
  run_id: string | null;
  label: string;
  source_kind: "android" | "ios" | "file" | "service" | "synthetic" | "process";
  state: CaptureStatus;
  generation: number;
  started_at_ms: number;
  counters: CaptureCounters;
  retained: number;
  retained_bytes: number;
  evicted: number;
  last_seq: number;
  rate: number;
  recording: Recording | null;
  stderr_tail: string[];
}

export interface CapturePoll {
  dto_version: number;
  items: LiveItem[];
  /** Items after `afterSeq` that left the Rust buffer before this poll. */
  missed: number;
  info: CaptureInfo;
}

export type CaptureSource =
  | { kind: "synthetic"; profile: "steady" | "faults"; rate_per_sec: number }
  | { kind: "android"; serial: string; package: string | null; tag: string | null }
  | { kind: "backend"; source_id: string; from_start: boolean }
  | { kind: "ios"; udid: string; process: string | null; subsystem: string | null }
  | { kind: "smoke_process" };

export function isFinal(s: CaptureStatus): boolean {
  return s.status === "stopped" || s.status === "failed";
}

export async function captureStart(investigationId: string, source: CaptureSource, record: boolean): Promise<CaptureInfo> {
  return assertVersion(
    await invoke<CaptureInfo & { dto_version: number }>("capture_start", { investigationId, source, record }),
  );
}

export async function captureStop(captureId: string): Promise<{ capture: CaptureInfo; run: StoredRun | null }> {
  return assertVersion(
    await invoke<{ dto_version: number; capture: CaptureInfo; run: StoredRun | null }>("capture_stop", { captureId }),
  );
}

export function captureStopInvestigation(investigationId: string): Promise<CaptureInfo[]> {
  return invoke<CaptureInfo[]>("capture_stop_investigation", { investigationId });
}

/** Lines after `afterSeq` (at most `max`), plus the capture's state and counters. */
export async function capturePoll(captureId: string, afterSeq: number, max: number): Promise<CapturePoll> {
  return assertVersion(await invoke<CapturePoll>("capture_poll", { captureId, afterSeq, max }));
}

export function captureList(investigationId: string): Promise<CaptureInfo[]> {
  return invoke<CaptureInfo[]>("capture_list", { investigationId });
}

export interface CaptureFind {
  dto_version: number;
  request_id: string;
  items: LiveItem[];
  info: CaptureInfo;
}

/** Lines of a capture (still in its buffer) that carry this request id. */
export async function captureFind(captureId: string, requestId: string): Promise<CaptureFind> {
  return assertVersion(await invoke<CaptureFind>("capture_find", { captureId, requestId }));
}

/** Pins lines `fromSeq..=toSeq` of a capture (at most 200) as evidence. */
export async function pinCaptureLines(
  investigationId: string,
  captureId: string,
  fromSeq: number,
  toSeq: number,
  noteBody: string | null,
): Promise<PinDto> {
  return assertVersion(
    await invoke<PinDto>("pin_capture_lines", { investigationId, captureId, fromSeq, toSeq, noteBody }),
  );
}

// ---- Android (DTO v1, commands/android.rs) ------------------------------------

export interface AdbInfo {
  path: string;
  /** e.g. "$ANDROID_HOME", "PATH", "chosen in Branch Desk" */
  found_by: string;
  version: string;
}

export type DeviceState = "device" | "offline" | "unauthorized" | "no_permissions" | "missing" | { other: string };

export interface AndroidDevice {
  serial: string;
  state: DeviceState;
  model: string | null;
  product: string | null;
  device: string | null;
  transport_id: string | null;
  emulator: boolean;
  avd: string | null;
  /** Why it cannot be used now, in words; null when usable. */
  problem: string | null;
}

export interface AndroidStatus {
  dto_version: number;
  adb: AdbInfo | null;
  adb_problem: { code: string; message: string } | null;
  chosen_path: string | null;
  devices: AndroidDevice[];
  devices_problem: { code: string; message: string } | null;
}

export interface AndroidApp {
  package: string;
  pids: number[];
  installed_by_user: boolean;
}

export async function androidStatus(): Promise<AndroidStatus> {
  return assertVersion(await invoke<AndroidStatus>("android_status"));
}

/** Native file picker; null when cancelled. */
export async function androidChooseAdb(): Promise<AndroidStatus | null> {
  const s = await invoke<AndroidStatus | null>("android_choose_adb");
  return s ? assertVersion(s) : null;
}

export async function androidForgetAdb(): Promise<AndroidStatus> {
  return assertVersion(await invoke<AndroidStatus>("android_forget_adb"));
}

export async function androidApps(serial: string): Promise<AndroidApp[]> {
  return assertVersion(await invoke<{ dto_version: number; apps: AndroidApp[] }>("android_apps", { serial })).apps;
}

// ---- iOS Simulator (DTO v1, commands/ios.rs) ------------------------------------

export interface SimDevice {
  udid: string;
  name: string;
  /** e.g. "iOS 26.4" */
  runtime: string;
  /** "Booted", "Shutdown", … */
  state: string;
  available: boolean;
  problem: string | null;
}

export interface SimApp {
  bundle_id: string;
  pid: number | null;
  /** The process name log filters match. */
  executable: string | null;
  display_name: string | null;
}

export interface IosStatus {
  dto_version: number;
  xcode: { developer_dir: string; found_by: string } | null;
  /** Xcode missing or not selected, with how to fix it. */
  problem: { code: string; message: string } | null;
  devices: SimDevice[];
  /** When no simulator is booted. */
  hint: string | null;
}

export async function iosStatus(): Promise<IosStatus> {
  return assertVersion(await invoke<IosStatus>("ios_status"));
}

export async function iosApps(udid: string): Promise<SimApp[]> {
  return assertVersion(await invoke<{ dto_version: number; apps: SimApp[] }>("ios_apps", { udid })).apps;
}

/** Names repeat across runtimes; runtime and UDID start tell them apart. */
export function simDeviceName(d: SimDevice): string {
  return `${d.name} · ${d.runtime} (${d.udid.slice(0, 8)})`;
}

export function deviceName(d: AndroidDevice): string {
  return `${d.avd ?? d.model ?? "Android device"} (${d.serial})`;
}

// ---- backend sources, correlation, HTTP (DTO v1, commands/{backend,http}.rs) ----------

export interface BackendSource {
  id: string;
  workspace_id: string;
  kind: "file" | "service";
  name: string;
  /** Chosen with a native picker. */
  path: string;
  args: string[];
  cwd: string | null;
  created_at: number;
  updated_at: number;
}

export function backendSources(workspaceId: string): Promise<BackendSource[]> {
  return invoke<BackendSource[]>("backend_sources", { workspaceId });
}
/** Native file picker; null when cancelled. */
export function backendChooseFile(workspaceId: string): Promise<BackendSource | null> {
  return invoke<BackendSource | null>("backend_choose_file", { workspaceId });
}
/** Native picker for the program; null when cancelled. */
export function backendChooseService(workspaceId: string): Promise<BackendSource | null> {
  return invoke<BackendSource | null>("backend_choose_service", { workspaceId });
}
export function backendChooseCwd(sourceId: string): Promise<BackendSource | null> {
  return invoke<BackendSource | null>("backend_choose_cwd", { sourceId });
}
export function backendUpdateSource(sourceId: string, name: string, args: string[]): Promise<BackendSource> {
  return invoke<BackendSource>("backend_update_source", { sourceId, name, args });
}
export function backendDeleteSource(sourceId: string): Promise<void> {
  return invoke("backend_delete_source", { sourceId });
}
/** Two recorded live runs (any platform) through the same engine as the sample. */
export async function compareRecordedRuns(baselineRunId: string, candidateRunId: string): Promise<CompareResult> {
  return expandCompactRows(assertVersion(await invoke<CompareResult>("compare_recorded_runs", { baselineRunId, candidateRunId })));
}

/** The two full events (times, ids, payload) of one row of a compare sent without them. Mirrors `commands::compare_cache::RowEventsDto`. */
export interface RowEvents {
  dto_version: number;
  row: number;
  baseline: CompareEvent | null;
  candidate: CompareEvent | null;
}

/** Mirrors `commands::dto::CompactRowsDto` (COMPACT_ROW_COLS numbers per row). */
export interface CompactRows {
  strings: string[];
  cols: number[];
  corr: [[number, number][], [number, number][]][];
  diffs: [number, CompareRow["field_diffs"]][];
}

const COMPACT_ROW_COLS = 11;
const STATUSES: RowStatus[] = ["same", "changed", "added", "missing"];
const CONFIDENCES: Confidence[] = ["unique", "inferred", "ambiguous"];
const NOTES: RowNote[] = ["extra_attempt", "capture_gap", "unmatched_operation", "unpaired_source"];
const CORRELATION_KEYS = ["operation_id", "request_id", "trace_id", "span_id", "parent_span_id"] as const;

/**
 * Rows of a large compare arrive packed (`rows_compact`): one string table,
 * numbers per row, field diffs only where there are some. This rebuilds the
 * `CompareRow`s the views use. Their events carry the index, source and ids
 * only (no payload, times or seq): the Inspector loads those by row.
 */
export function expandCompactRows(r: CompareResult): CompareResult {
  const c = r.rows_compact;
  if (!c) return r;
  const diffs = new Map(c.diffs);
  const rows: CompareRow[] = [];
  const n = c.cols.length / COMPACT_ROW_COLS;
  for (let i = 0; i < n; i++) {
    const k = i * COMPACT_ROW_COLS;
    const v = (j: number) => c.cols[k + j] as number;
    const source = v(6);
    const sides = c.corr[i] ?? [[], []];
    const ev = (index: number, side: 0 | 1): CompareEvent | null => {
      if (index < 0) return null;
      const src = r.sources[source];
      const correlation: CompareEvent["correlation"] = {};
      for (const [key, at] of sides[side]) {
        const name = CORRELATION_KEYS[key];
        const value = c.strings[at];
        if (name && value !== undefined) correlation[name] = value;
      }
      return {
        index,
        source_id: (side === 0 ? src?.baseline_id : src?.candidate_id) ?? src?.label ?? "",
        seq: -1,
        source_time: null,
        ingest_time: "",
        correlation,
        quality: {},
      };
    };
    const note = v(3);
    rows.push({
      index: i,
      status: STATUSES[v(0)] ?? "same",
      confidence: CONFIDENCES[v(1)] ?? "inferred",
      significant: v(2) === 1,
      note: note >= 0 ? (NOTES[note] ?? null) : null,
      operation: c.strings[v(4)] ?? "",
      step: c.strings[v(5)] ?? "",
      source,
      operation_pair: v(7),
      baseline: ev(v(8), 0),
      candidate: ev(v(9), 1),
      field_diffs: diffs.get(i) ?? [],
      field_diffs_truncated: v(10) === 1,
    });
  }
  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  const { rows_compact: _packed, ...rest } = r;
  return { ...rest, rows };
}

export async function compareRowEvents(payloadsKey: string, row: number): Promise<RowEvents> {
  return assertVersion(await invoke<RowEvents>("compare_row_events", { payloadsKey, row }));
}

/** A run file imported through the native picker (event contract v1 lines). Mirrors `commands::imports::ImportedDto`. */
export interface ImportedRun {
  dto_version: number;
  run: StoredRun;
  events: number;
  sources: { source_id: string; kind: string; event_count: number }[];
  /** "line N: reason (kind)", never line content */
  errors: string[];
  errors_total: number;
}
/** Opens the native file picker; null when cancelled. */
export async function importRunFile(investigationId: string): Promise<ImportedRun | null> {
  const r = await invoke<ImportedRun | null>("import_run_file", { investigationId });
  return r ? assertVersion(r) : null;
}

export function smokeBackendUrl(): Promise<string | null> {
  return invoke<string | null>("smoke_backend_url");
}
export function smokeBackendSource(workspaceId: string): Promise<BackendSource | null> {
  return invoke<BackendSource | null>("smoke_backend_source", { workspaceId });
}

export function redactFieldsGet(): Promise<string[]> {
  return invoke<string[]>("redact_fields_get");
}
export function redactFieldsSet(fields: string[]): Promise<string[]> {
  return invoke<string[]>("redact_fields_set", { fields });
}

export interface LineRef {
  capture_id: string;
  seq: number;
}

export interface SourceLines {
  capture_id: string;
  label: string;
  source_kind: CaptureInfo["source_kind"];
  side: "mobile" | "backend" | "other";
  items: LiveItem[];
}

export interface HttpExchange {
  id: string;
  workspace_id: string;
  investigation_id: string | null;
  request_id: string | null;
  env: string;
  correlation_id: string;
  method: string;
  url: string;
  status: number | null;
  outcome: "response" | "timeout" | "cancelled" | "failed";
  sent_at: number;
  duration_ms: number;
  data: {
    request: { url: string; headers: { name: string; value: string }[]; body: HttpBody; body_bytes: number };
    response: null | {
      status: number;
      headers: { name: string; value: string }[];
      body: HttpBody;
      bytes_read: number;
      declared_length: number | null;
      truncated: boolean;
    };
    error: string | null;
  };
}

export type HttpBody =
  | { kind: "empty" }
  | { kind: "json"; json: unknown }
  | { kind: "invalid_json"; error: string; text: string }
  | { kind: "json_truncated" | "text"; text: string }
  | { kind: "binary"; bytes: number };

export interface Correlation {
  dto_version: number;
  request_id: string;
  matches: SourceLines[];
  exchanges: HttpExchange[];
  /** Only when no backend line carries the id: backend lines close in time. */
  near_in_time: SourceLines[];
  window_ms: number;
}

/** Every capture of the investigation and the HTTP sends with this request id. */
export async function correlateRequest(investigationId: string, requestId: string, anchor: LineRef | null): Promise<Correlation> {
  return assertVersion(await invoke<Correlation>("correlate_request", { investigationId, requestId, anchor }));
}

/** Pins two lines linked by hand (close in time, no shared id). */
export async function pinManualLink(investigationId: string, a: LineRef, b: LineRef, noteBody: string | null): Promise<PinDto> {
  return assertVersion(await invoke<PinDto>("pin_manual_link", { investigationId, a, b, noteBody }));
}

export interface HttpHeader {
  name: string;
  value: string;
}

export interface HttpRequestDraft {
  name: string;
  method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS";
  url: string;
  headers: HttpHeader[];
  body: string;
  timeout_ms: number;
  request_id_header: string;
}

export interface HttpRequestDef extends HttpRequestDraft {
  id: string;
  workspace_id: string;
  created_at: number;
  updated_at: number;
}

export interface HttpEnvDto {
  name: "local" | "staging";
  vars: Record<string, string>;
  /** Secret variable → whether the Keychain holds a value (never the value). */
  secrets: Record<string, boolean>;
}

export interface HttpWorkspace {
  dto_version: number;
  requests: HttpRequestDef[];
  envs: HttpEnvDto[];
  redact_fields: string[];
}

export async function httpWorkspace(workspaceId: string): Promise<HttpWorkspace> {
  return assertVersion(await invoke<HttpWorkspace>("http_workspace", { workspaceId }));
}
export function httpSaveRequest(workspaceId: string, id: string | null, draft: HttpRequestDraft): Promise<HttpRequestDef> {
  return invoke<HttpRequestDef>("http_save_request", { workspaceId, id, draft });
}
export function httpDeleteRequest(id: string): Promise<void> {
  return invoke("http_delete_request", { id });
}
/** `secrets[].value` null keeps the Keychain value. */
export function httpSaveEnv(
  workspaceId: string,
  env: "local" | "staging",
  vars: Record<string, string>,
  secrets: { name: string; value: string | null }[],
): Promise<HttpEnvDto> {
  return invoke<HttpEnvDto>("http_save_env", { workspaceId, env, vars, secrets });
}
export async function httpSend(request: {
  workspace_id: string;
  investigation_id: string | null;
  request_id: string;
  env: "local" | "staging";
  send_id: string;
  confirm_repeat: boolean;
}): Promise<HttpExchange> {
  return assertVersion(await invoke<{ dto_version: number; exchange: HttpExchange }>("http_send", { request })).exchange;
}
export function httpCancel(sendId: string): Promise<boolean> {
  return invoke<boolean>("http_cancel", { sendId });
}
export function httpHistory(requestId: string): Promise<HttpExchange[]> {
  return invoke<HttpExchange[]>("http_history", { requestId });
}
export function smokeKeychainCleanup(workspaceId: string): Promise<number> {
  return invoke<number>("smoke_keychain_cleanup", { workspaceId });
}

// ---- external databases (DTO v1, commands/databases.rs) ----------------------------

export type DbConfig =
  | { kind: "postgres"; host: string; port: number; database: string; user: string; sslmode: "disable" | "verify-full" }
  | { kind: "sqlite"; path: string };

export interface DbProfile {
  id: string;
  workspace_id: string;
  name: string;
  env: "local" | "staging";
  config: DbConfig;
  created_at: number;
  updated_at: number;
  /** The Keychain holds a password (never the password). */
  has_password: boolean;
}

export type ParamType = "text" | "int" | "bigint" | "numeric" | "bool" | "timestamp" | "date" | "uuid";

export interface QueryDraft {
  name: string;
  /** With `:name` placeholders. */
  sql: string;
  params: { name: string; type: ParamType }[];
  row_cap: number;
  timeout_ms: number;
}

export interface SavedQuery extends QueryDraft {
  id: string;
  workspace_id: string;
  created_at: number;
  updated_at: number;
}

export interface DbCell {
  kind: "null" | "bool" | "int" | "float" | "decimal" | "text" | "timestamp" | "date" | "time" | "uuid" | "json" | "bytes" | "other" | "redacted";
  value?: string;
  /** Full length when the value was cut to a preview. */
  full_len?: number;
  db_type?: string;
}

export interface DbColumn {
  name: string;
  db_type: string;
  hidden: boolean;
}

export interface DbResult {
  columns: DbColumn[];
  rows: DbCell[][];
  truncated: boolean;
  row_cap: number;
  elapsed_ms: number;
}

export interface DbRun {
  dto_version: number;
  token: string;
  executed_at: number;
  env: string;
  profile_name: string;
  result: DbResult;
}

export interface DbServerInfo {
  version: string;
  user: string | null;
  database: string | null;
  writable_tables: number | null;
  warnings: string[];
}

export interface DbTable {
  schema: string | null;
  name: string;
  columns: [string, string][];
}

export async function dbWorkspace(workspaceId: string): Promise<{ profiles: DbProfile[]; queries: SavedQuery[] }> {
  return assertVersion(await invoke<{ dto_version: number; profiles: DbProfile[]; queries: SavedQuery[] }>("db_workspace", { workspaceId }));
}
/** `password`: null keeps the Keychain value, "" removes it. */
export function dbSaveProfile(
  workspaceId: string,
  profile: { id: string | null; name: string; env: string; config: DbConfig; password: string | null },
): Promise<DbProfile> {
  return invoke<DbProfile>("db_save_profile", { workspaceId, profile });
}
/** Native file picker; null when cancelled. */
export function dbChooseSqlite(workspaceId: string, env: string): Promise<DbProfile | null> {
  return invoke<DbProfile | null>("db_choose_sqlite", { workspaceId, env });
}
export function dbDeleteProfile(id: string): Promise<void> {
  return invoke("db_delete_profile", { id });
}
export async function dbTest(profileId: string): Promise<{ info: DbServerInfo; tables: DbTable[] }> {
  return assertVersion(await invoke<{ dto_version: number; info: DbServerInfo; tables: DbTable[] }>("db_test", { profileId }));
}
export function dbSaveQuery(workspaceId: string, id: string | null, draft: QueryDraft): Promise<SavedQuery> {
  return invoke<SavedQuery>("db_save_query", { workspaceId, id, draft });
}
export function dbDeleteQuery(id: string): Promise<void> {
  return invoke("db_delete_query", { id });
}
/** Runs a saved query: only from an explicit Run. */
export async function dbRun(token: string, profileId: string, queryId: string, values: string[]): Promise<DbRun> {
  return assertVersion(await invoke<DbRun>("db_run", { token, profileId, queryId, values }));
}
export function dbCancel(token: string): Promise<boolean> {
  return invoke<boolean>("db_cancel", { token });
}
export function dbRequestIds(investigationId: string): Promise<string[]> {
  return invoke<string[]>("db_request_ids", { investigationId });
}
export async function pinDbRows(investigationId: string, token: string, rows: number[], columns: number[], noteBody: string | null): Promise<PinDto> {
  return assertVersion(await invoke<PinDto>("pin_db_rows", { investigationId, token, rows, columns, noteBody }));
}
/** Smoke only: the fixture SQLite file, or ("demo") the ledger demo backend's database. */
export function smokeDbSqlite(workspaceId: string, which: "fixture" | "demo" = "fixture"): Promise<DbProfile | null> {
  return invoke<DbProfile | null>("smoke_db_sqlite", { workspaceId, which });
}
export function smokeDbPostgres(): Promise<{ host: string; port: number; database: string; user: string; password: string } | null> {
  return invoke("smoke_db_postgres");
}
export function smokeDbCleanup(workspaceId: string): Promise<number> {
  return invoke<number>("smoke_db_cleanup", { workspaceId });
}

export function captureSimulateWake(): Promise<void> {
  return invoke("capture_simulate_wake");
}

export function windowCloseReady(): Promise<void> {
  return invoke("window_close_ready");
}

/** The window (or app) is about to close; flush, then call `windowCloseReady`. */
export async function onCloseRequested(handler: () => void): Promise<() => void> {
  return listen("branchdesk://close-requested", handler);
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

export function smokePhase(): Promise<number> {
  return invoke<number>("smoke_phase");
}

export function smokeRepo(): Promise<string | null> {
  return invoke<string | null>("smoke_repo");
}

export function smokeLog(line: string): Promise<void> {
  return invoke("smoke_log", { line });
}

export function smokeFakeSimctl(action: "shutdown" | "boot" | "restart", udid: string): Promise<void> {
  return invoke("smoke_fake_simctl", { action, udid });
}

export function smokeFakeAdb(action: "restart" | "unplug" | "replug", serial: string): Promise<void> {
  return invoke("smoke_fake_adb", { action, serial });
}

export function smokeClose(report: { ok: boolean; checks: SmokeCheck[] }): Promise<void> {
  return invoke("smoke_close", { report });
}

export function smokeFinish(report: { ok: boolean; checks: SmokeCheck[] }): Promise<void> {
  return invoke("smoke_finish", { report });
}

// ---- playbooks, retests, Markdown export (stage 13) ------------------------------
// Mirrors `domain::playbook`, `storage::playbooks`, `commands::{playbooks, export}`.

export type Verdict = "pass" | "fail" | "inconclusive";

export interface Milestone {
  name: string;
  operation: string;
  step: string;
  source_kind?: string | null;
}
export interface QueryRef {
  query_id: string;
  profile_id?: string | null;
  name: string;
  param?: string | null;
  bind_milestone?: string | null;
  expect_rows?: number | null;
}
export interface Assertion {
  label: string;
  milestone: string;
  path: string;
  expected: unknown;
}
export interface PlaybookBody {
  schema: number;
  steps: string[];
  milestones: Milestone[];
  queries: QueryRef[];
  assertions: Assertion[];
}
export interface Playbook {
  id: string;
  workspace_id: string;
  investigation_id: string | null;
  name: string;
  body: PlaybookBody;
  revision: number;
  created_at: number;
  updated_at: number;
}
export interface MilestoneResult {
  name: string;
  found: number;
  source_id: string | null;
  seq: number | null;
  request_id: string | null;
  incomplete: boolean;
}
export interface AssertionResult {
  label: string;
  milestone: string;
  path: string;
  expected: unknown;
  actual: unknown;
  verdict: Verdict;
  reason: string;
}
export interface QueryCheck {
  name: string;
  param: string | null;
  value: string | null;
  expect_rows: number | null;
  rows: number | null;
  verdict: Verdict;
  reason: string;
}
export interface Evaluation {
  verdict: Verdict;
  milestones: MilestoneResult[];
  assertions: AssertionResult[];
  queries: QueryCheck[];
  summary: string;
}
export interface Retest {
  id: string;
  playbook_id: string;
  playbook_revision: number;
  investigation_id: string;
  run_id: string;
  run_label: string;
  verdict: Verdict;
  result: Evaluation;
  created_at: number;
}
export interface PlaybookDraft {
  dto_version: number;
  name: string;
  body: PlaybookBody;
  from: string;
}
export interface PlaybooksDto {
  dto_version: number;
  playbooks: Playbook[];
  retests: Retest[];
}

export async function playbookDraft(investigationId: string): Promise<PlaybookDraft> {
  return assertVersion(await invoke<PlaybookDraft>("playbook_draft", { investigationId }));
}
export async function playbookList(investigationId: string): Promise<PlaybooksDto> {
  return assertVersion(await invoke<PlaybooksDto>("playbook_list", { investigationId }));
}
export function playbookSave(investigationId: string, playbookId: string | null, name: string, body: PlaybookBody): Promise<Playbook> {
  return invoke<Playbook>("playbook_save", { investigationId, playbookId, name, body });
}
export function playbookDelete(playbookId: string): Promise<void> {
  return invoke("playbook_delete", { playbookId });
}
/** Evaluates a run; saved queries run only when `runQueries` is true. */
export async function retestRun(playbookId: string, investigationId: string, runId: string, runQueries: boolean): Promise<{ dto_version: number; retest: Retest }> {
  return assertVersion(await invoke<{ dto_version: number; retest: Retest }>("retest_run", { playbookId, investigationId, runId, runQueries }));
}

export interface EvidenceChoice {
  id: string;
  /** null = all fields */
  fields: string[] | null;
  notes: boolean;
}
export interface ExportOptions {
  title: string;
  summary: string | null;
  build: boolean;
  playbook_id: string | null;
  retest_id: string | null;
  evidence: EvidenceChoice[];
  loose_notes: boolean;
  questions: string[];
}
export interface ExportSummary {
  id: string;
  file_name: string;
  sha256: string;
  bytes: number;
  created_at: number;
}
export interface ExportCatalog {
  dto_version: number;
  title: string;
  evidence: { id: string; title: string; kind: string; created_at: number; fields: string[]; notes: number }[];
  loose_notes: number;
  questions: string[];
  exports: ExportSummary[];
}
export interface ExportPreview {
  dto_version: number;
  exported_at: number;
  markdown: string;
  file_name: string;
  sha256: string;
}
export interface ExportRecord {
  id: string;
  investigation_id: string;
  file_name: string;
  markdown: string;
  options: unknown;
  sha256: string;
  created_at: number;
}

export async function exportCatalog(investigationId: string): Promise<ExportCatalog> {
  return assertVersion(await invoke<ExportCatalog>("export_catalog", { investigationId }));
}
export async function exportPreview(investigationId: string, options: ExportOptions): Promise<ExportPreview> {
  return assertVersion(await invoke<ExportPreview>("export_preview", { investigationId, options }));
}
/** Opens the save panel and writes exactly the previewed text; null when cancelled. */
export async function exportSave(
  investigationId: string,
  options: ExportOptions,
  previewed: { exported_at: number; sha256: string },
): Promise<{ dto_version: number; export: ExportSummary; path: string } | null> {
  const r = await invoke<{ dto_version: number; export: ExportSummary; path: string } | null>("export_save", { investigationId, options, previewed });
  return r ? assertVersion(r) : null;
}
export function exportGet(exportId: string): Promise<ExportRecord> {
  return invoke<ExportRecord>("export_get", { exportId });
}

// ---- desktop shell (stage 14) -------------------------------------------------------
// Mirrors `menu.rs`: the menu bar sends Branch Desk items as `branchdesk://menu` with their id.

export async function onMenu(handler: (id: string) => void): Promise<() => void> {
  return listen<string>("branchdesk://menu", (e) => handler(e.payload));
}
/** View → Zoom: 0.5–2.0. */
export function windowSetZoom(zoom: number): Promise<void> {
  return invoke("window_set_zoom", { zoom });
}
/** The small welcome window at launch, or the full workspace (Rust sizes the window). */
export function windowSetMode(mode: "launcher" | "workspace"): Promise<void> {
  return invoke("window_set_mode", { mode });
}
/** Native window appearance (vibrancy, traffic lights) follows the app's theme. */
export function windowSetTheme(theme: "system" | "light" | "dark"): Promise<void> {
  return invoke("window_set_theme", { theme });
}
/** macOS Reduce Transparency (Accessibility › Display): glass falls back to opaque surfaces. */
export function systemReduceTransparency(): Promise<boolean> {
  return invoke("system_reduce_transparency");
}
/** Smoke only: result of an AX request answered by scripts/native-smoke.mjs. */
export function smokeAxResult(name: string): Promise<{ ok: boolean; detail: string; data?: unknown } | null> {
  return invoke("smoke_ax_result", { name });
}
/** Smoke/load only: `BRANCHDESK_LOAD_<name>` (SECS, RATE, RECORD, ROUND). */
export function smokeParam(name: "SECS" | "RATE" | "RECORD" | "ROUND"): Promise<string | null> {
  return invoke("smoke_param", { name });
}

// ---- diagnostics (stage 15) ----
export interface DiagnosticsDto {
  text: string;
  sha256: string;
  file_name: string;
}
export function diagnosticsPreview(): Promise<DiagnosticsDto> {
  return invoke<DiagnosticsDto>("diagnostics_preview");
}
/** Native save panel; null when closed. Saves exactly the previewed text. */
export function diagnosticsSave(sha256: string): Promise<string | null> {
  return invoke<string | null>("diagnostics_save", { sha256 });
}

// ---- change review (commands/review.rs) ----
export type ReviewVerdict = "undecided" | "good" | "needs_change";
export interface ReviewRepo {
  id: string;
  workspace_id: string;
  root: string;
  name: string;
  /** workspace = the workspace's own repository (always watched) */
  origin: "workspace" | "added";
  added_at: number;
}
export interface ReviewProgress {
  good: number;
  needs_change: number;
  undecided: number;
  percent_good: number;
}
export interface ReviewSession {
  id: string;
  repo_id: string;
  number: number;
  title: string;
  branch: string | null;
  base_oid: string | null;
  state: "active" | "parked" | "archived";
  end_reason: "committed" | "switched" | "stash_dropped" | "discarded" | null;
  stash_oid: string | null;
  commit_oid: string | null;
  started_at: number;
  updated_at: number;
  ended_at: number | null;
}
export interface ReviewSessionSummary {
  session: ReviewSession;
  files: number;
  added: number;
  deleted: number;
  progress: ReviewProgress;
}
export interface ReviewFile {
  path: string;
  state: "changed" | "discarded" | "committed";
  verdict: ReviewVerdict;
  verdict_at: number | null;
  added: number;
  deleted: number;
  modifications: number;
  first_at: number;
  last_at: number;
}
export type ReviewEntryKind =
  | "modified"
  | "added"
  | "deleted"
  | "discarded"
  | "offline"
  | "committed"
  | "parked"
  | "resumed"
  | "switched";
export interface ReviewEntry {
  id: string;
  path: string | null;
  kind: ReviewEntryKind;
  added: number;
  deleted: number;
  has_diff: boolean;
  at: number;
}
export interface ReviewNote {
  id: string;
  path: string | null;
  body: string;
  created_at: number;
  updated_at: number;
}
export interface ReviewRepoDto {
  repo: ReviewRepo;
  error: string | null;
  sessions: ReviewSessionSummary[];
}
export interface ReviewOverviewDto {
  dto_version: 1;
  repos: ReviewRepoDto[];
}
export interface ReviewSessionDto {
  dto_version: 1;
  summary: ReviewSessionSummary;
  files: ReviewFile[];
  entries: ReviewEntry[];
  entries_total: number;
  notes: ReviewNote[];
}
export interface ReviewHunk {
  header: string;
  text: string;
}
export interface ReviewDiff {
  added: number;
  deleted: number;
  hunks: ReviewHunk[];
  withheld: string | null;
  truncated: boolean;
  redacted_lines: number;
}
export interface ReviewDiffDto {
  dto_version: 1;
  path: string | null;
  entry: ReviewEntry | null;
  live: boolean;
  diff: ReviewDiff | null;
}
export function reviewOverview(workspaceId: string): Promise<ReviewOverviewDto> {
  return invoke<ReviewOverviewDto>("review_overview", { workspaceId });
}
/** Looks at every watched repository now; returns the entries recorded. */
export function reviewTick(): Promise<number> {
  return invoke<number>("review_tick");
}
export function reviewSession(sessionId: string): Promise<ReviewSessionDto> {
  return invoke<ReviewSessionDto>("review_session", { sessionId });
}
export function reviewSetVerdict(sessionId: string, path: string, verdict: ReviewVerdict): Promise<ReviewSessionDto> {
  return invoke<ReviewSessionDto>("review_set_verdict", { sessionId, path, verdict });
}
export function reviewNoteAdd(sessionId: string, path: string | null, body: string): Promise<ReviewNote> {
  return invoke<ReviewNote>("review_note_add", { sessionId, path, body });
}
export function reviewNoteDelete(noteId: string): Promise<void> {
  return invoke("review_note_delete", { noteId });
}
export function reviewEntryDiff(entryId: string): Promise<ReviewDiffDto> {
  return invoke<ReviewDiffDto>("review_entry_diff", { entryId });
}
/** The file's change since the review's base commit, read from disk now. */
export function reviewFileDiff(sessionId: string, path: string): Promise<ReviewDiffDto> {
  return invoke<ReviewDiffDto>("review_file_diff", { sessionId, path });
}
/** Native folder picker; null when closed. */
export function reviewRepoAdd(workspaceId: string): Promise<ReviewRepo | null> {
  return invoke<ReviewRepo | null>("review_repo_add", { workspaceId });
}
export function reviewRepoRemove(repoId: string): Promise<void> {
  return invoke("review_repo_remove", { repoId });
}
