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

export interface SmokeCheck {
  name: string;
  ok: boolean;
  detail: string;
}

export function smokeMode(): Promise<boolean> {
  return invoke<boolean>("smoke_mode");
}

export function smokeFinish(report: { ok: boolean; checks: SmokeCheck[] }): Promise<void> {
  return invoke("smoke_finish", { report });
}
