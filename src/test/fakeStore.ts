// In-memory stand-in for the Rust store behind the IPC mock. Shapes come from
// the golden file the Rust contract test checks; behaviour mirrors
// src-tauri/src/storage (revisions, conflicts, session) closely enough to
// drive the UI, it is not a second implementation to trust.
import golden from "../../src-tauri/tests/golden/investigation_sample.v1.json";
import compareGolden from "../../src-tauri/tests/golden/compare_good_bad.v1.json";
import gitGolden from "../../src-tauri/tests/golden/git_context.v1.json";
import captureGolden from "../../src-tauri/tests/golden/capture_poll.v1.json";
import handoffGolden from "../../src-tauri/tests/golden/handoff.v1.json";
import reviewGolden from "../../src-tauri/tests/golden/review.v1.json";
import type {
  ExportOptions,
  ExportRecord,
  Playbook,
  PlaybookBody,
  PlaybookDraft,
  Retest,
  Verdict,
  DbProfile,
  DbResult,
  QueryDraft,
  SavedQuery,
  IosStatus,
  BackendSource,
  HttpEnvDto,
  HttpExchange,
  HttpRequestDef,
  HttpRequestDraft,
  AndroidDevice,
  AndroidStatus,
  CaptureInfo,
  CapturePoll,
  CompareResult,
  LiveItem,
  Evidence,
  GitCompareDto,
  GitContextDto,
  GitSnapshotDto,
  Investigation,
  InvestigationDto,
  Note,
  RowAnchor,
  SearchHit,
  StoredRun,
  Workspace,
  ReviewDiffDto,
  ReviewOverviewDto,
  ReviewSessionDto,
  ReviewVerdict,
} from "../ipc/contract";

/** Change review golden: one active review with two files, a verdict and two notes. */
export const REVIEW = reviewGolden as unknown as {
  overview: ReviewOverviewDto;
  session: ReviewSessionDto;
  entry_diff: ReviewDiffDto;
};

const H = handoffGolden as unknown as { playbook_draft: PlaybookDraft; retest_run: Retest };
const G = golden as unknown as {
  workspace_open: { workspace: Workspace };
  sample_investigation_open: InvestigationDto;
};
const COMPARE = compareGolden as unknown as CompareResult;
const GIT = gitGolden as unknown as { git_context: GitContextDto; git_compare: GitCompareDto };
/** Golden snapshots: [0] main with uncommitted changes, [1] after switching to fix/dedupe-merge. */
const GIT_SNAPSHOTS = GIT.git_context.snapshots;
const CAPTURE = captureGolden as unknown as CapturePoll;

/** A capture simulated by the fake: each poll "receives" `perPoll` more lines. */
interface FakeCapture {
  info: CaptureInfo;
  items: LiveItem[];
  perPoll: number;
  /** Android captures: logcat metadata on every line. */
  android?: { serial: string; pid: number } | undefined;
}

const fakeDevice = (serial: string, state: AndroidDevice["state"], avd: string | null, problem: string | null): AndroidDevice => ({
  serial,
  state,
  model: avd ? "sdk_gphone64_arm64" : null,
  product: null,
  device: null,
  transport_id: null,
  emulator: serial.startsWith("emulator-"),
  avd,
  problem,
});

export class FakeStore {
  review = structuredClone(REVIEW);
  workspace: Workspace = structuredClone(G.workspace_open.workspace);
  investigations: Investigation[] = [];
  runs: StoredRun[] = [];
  evidence: Evidence[] = [];
  notes: Note[] = [];
  session: unknown = null;
  gitSnapshots: GitSnapshotDto[] = [];
  /** Which golden snapshot the next capture returns (simulates the repo changing). */
  nextGitState = 0;
  captures: FakeCapture[] = [];
  backendSources: BackendSource[] = [];
  /** What the native file picker "chooses" next (null: cancelled). */
  nextPickedFile: string | null = "/Users/fixture/api/logs/api.jsonl";
  redactFields: string[] = [];
  httpRequests: HttpRequestDef[] = [];
  httpEnvs: Record<string, HttpEnvDto> = {
    local: { name: "local", vars: { base_url: "http://127.0.0.1:8080" }, secrets: { token: true } },
    staging: { name: "staging", vars: {}, secrets: {} },
  };
  exchanges: HttpExchange[] = [];
  /** Status the fake server answers with. */
  httpStatus = 200;
  dbProfiles: DbProfile[] = [];
  dbQueries: SavedQuery[] = [];
  /** Kept results by run token (pins read from here, like Rust). */
  dbRuns = new Map<string, { result: DbResult; profile: DbProfile; query: SavedQuery; values: string[]; at: number }>();
  /** Error code db_run fails with, if set. */
  dbRunError: { code: string; message: string } | null = null;
  ios: IosStatus = {
    dto_version: 1,
    xcode: { developer_dir: "/Applications/Xcode.app/Contents/Developer", found_by: "xcode-select" },
    problem: null,
    devices: [
      { udid: "C91BAD30-0000-4000-8000-000000000003", name: "iPad mini (A17 Pro)", runtime: "iOS 26.4", state: "Booted", available: true, problem: null },
      { udid: "EB89737D-0000-4000-8000-000000000004", name: "iPhone 17 Pro", runtime: "iOS 26.4", state: "Booted", available: true, problem: null },
      {
        udid: "B4E149F7-0000-4000-8000-000000000001",
        name: "iPad mini (A17 Pro)",
        runtime: "iOS 18.1",
        state: "Shutdown",
        available: true,
        problem: "shutdown: boot it in Simulator.app (File → Open Simulator) or run `xcrun simctl boot B4E149F7-0000-4000-8000-000000000001`.",
      },
    ],
    hint: null,
  };
  /** Lines each poll adds to a running fake capture. */
  linesPerPoll = 40;
  /** Recording status a fake capture reports while running. */
  recordingStatus: "recording" | "disk_full" = "recording";
  android: AndroidStatus = {
    dto_version: 1,
    adb: { path: "/Users/fixture/Library/Android/sdk/platform-tools/adb", found_by: "Android Studio default SDK", version: "1.0.41 (36.0.0)" },
    adb_problem: null,
    chosen_path: null,
    devices: [
      fakeDevice("emulator-5554", "device", "Pixel_A", null),
      fakeDevice("emulator-5556", "device", "Pixel_B", null),
      fakeDevice("R58M40ABCDE", "unauthorized", null, "unauthorized: unlock the device and accept the USB debugging prompt."),
    ],
    devices_problem: null,
  };
  private tick = 1000;
  /** Set to make a command fail (error injection). */
  failures: Partial<Record<string, { code: string; message: string }>> = {};

  private now() {
    return 1_765_184_400_000 + ++this.tick * 1000;
  }
  /** File names the fake picker returns, in order (null = cancelled, "broken" = unreadable). */
  importQueue: (string | null)[] = [];
  playbooks: Playbook[] = [];
  retests: Retest[] = [];
  exports: ExportRecord[] = [];
  /** What the fake save panel returns, in order (null = cancelled); default a file name. */
  saveQueue: (string | null)[] = [];

  private id(p: string) {
    return `${p}_f${++this.tick}`;
  }
  private dto(investigationId: string): InvestigationDto {
    const investigation = this.investigations.find((i) => i.id === investigationId);
    if (!investigation) throw { code: "not_found", message: "investigation not found" };
    investigation.opened_at = this.now();
    return structuredClone({
      dto_version: 1,
      investigation,
      runs: this.runs.filter((r) => r.investigation_id === investigationId),
      evidence: this.evidence.filter((e) => e.investigation_id === investigationId),
      notes: this.notes.filter((n) => n.investigation_id === investigationId),
    });
  }

  /** Simulates another window saving the note. */
  editElsewhere(noteId: string, body: string) {
    const n = this.notes.find((x) => x.id === noteId);
    if (!n) throw new Error("no note");
    n.body = body;
    n.revision += 1;
    n.updated_at = this.now();
  }

  handle(cmd: string, a: Record<string, unknown>): { handled: boolean; value?: unknown } {
    const fail = this.failures[cmd];
    if (fail) throw fail;
    const v = (value?: unknown) => ({ handled: true, value: structuredClone(value) });
    switch (cmd) {
      case "workspace_open":
        return v({
          dto_version: 1,
          workspace: this.workspace,
          investigations: [...this.investigations].sort((x, y) => y.opened_at - x.opened_at),
          session: this.session,
        });
      case "sample_investigation_open": {
        let inv = this.investigations.find((i) => i.origin === `sample:${String(a.sampleId)}`);
        if (!inv) {
          const t = this.now();
          inv = { ...G.sample_investigation_open.investigation, id: this.id("inv"), created_at: t, updated_at: t, opened_at: t };
          this.investigations.push(inv);
          for (const r of G.sample_investigation_open.runs) this.runs.push({ ...r, investigation_id: inv.id });
        }
        return v(this.dto(inv.id));
      }
      case "investigation_open":
        return v(this.dto(String(a.investigationId)));
      case "investigation_create": {
        const t = this.now();
        const inv: Investigation = {
          id: this.id("inv"),
          workspace_id: this.workspace.id,
          title: String(a.title),
          origin: null,
          created_at: t,
          updated_at: t,
          opened_at: t,
        };
        this.investigations.push(inv);
        return v(this.dto(inv.id));
      }
      case "investigation_rename": {
        const inv = this.investigations.find((i) => i.id === a.investigationId);
        const title = String(a.title).trim();
        if (!inv) throw { code: "not_found", message: "investigation not found" };
        if (!title) throw { code: "invalid", message: "a title cannot be empty" };
        inv.title = title;
        inv.updated_at = this.now();
        return v(inv);
      }
      case "pin_compare_row": {
        const anchor = a.anchor as RowAnchor;
        const row = COMPARE.rows.find(
          (r) =>
            (r.baseline?.index ?? null) === anchor.baseline_index &&
            (r.candidate?.index ?? null) === anchor.candidate_index,
        );
        if (!row) throw { code: "row_not_found", message: "that row is not in the comparison of these runs" };
        const t = this.now();
        const ev: Evidence = {
          id: this.id("ev"),
          investigation_id: String(a.investigationId),
          kind: "compare_row",
          title: `${row.operation} ${row.step}`,
          snapshot: row,
          provenance: { anchor, engine: "compare", compare_dto_version: 1, row_index_at_pin: row.index },
          live_ref: null,
          created_at: t,
        };
        this.evidence.push(ev);
        let note: Note | null = null;
        if (typeof a.noteBody === "string") {
          note = this.newNote(ev.investigation_id, ev.id, a.noteBody, t);
        }
        return v({ dto_version: 1, evidence: ev, note });
      }
      case "note_create":
        return v(this.newNote(String(a.investigationId), (a.evidenceId as string | null) ?? null, String(a.body), this.now()));
      case "note_save": {
        const n = this.notes.find((x) => x.id === a.noteId);
        if (!n) throw { code: "not_found", message: "note not found" };
        if (n.revision !== a.baseRevision) {
          throw { code: "conflict", message: `this note was changed elsewhere (now revision ${n.revision})` };
        }
        n.body = String(a.body);
        n.revision += 1;
        n.updated_at = this.now();
        return v(n);
      }
      case "note_get": {
        const n = this.notes.find((x) => x.id === a.noteId);
        if (!n) throw { code: "not_found", message: "note not found" };
        return v(n);
      }
      case "workspace_search": {
        const q = String(a.query).trim().toLowerCase();
        const hits: SearchHit[] = [];
        if (!q) return v(hits);
        for (const n of this.notes) {
          if (!n.body.toLowerCase().includes(q)) continue;
          const inv = this.investigations.find((i) => i.id === n.investigation_id);
          const ev = this.evidence.find((e) => e.id === n.evidence_id);
          hits.push({
            kind: "note",
            id: n.id,
            investigation_id: n.investigation_id,
            investigation_title: inv?.title ?? "",
            evidence_id: n.evidence_id,
            title: ev?.title ?? "Note",
            snippet: n.body,
            updated_at: n.updated_at,
          });
        }
        return v(hits);
      }
      case "workspace_set_repo":
      case "workspace_choose_repo":
        this.workspace.root_path = cmd === "workspace_set_repo" ? ((a.path as string | null) ?? null) : GIT.git_context.repo?.root ?? null;
        return v(this.workspace);
      case "run_capture_git": {
        if (!this.workspace.root_path) throw { code: "no_repo", message: "choose the repository of this workspace first" };
        const src = GIT_SNAPSHOTS[Math.min(this.nextGitState, GIT_SNAPSHOTS.length - 1)];
        if (!src) throw new Error("golden has no snapshots");
        const snap: GitSnapshotDto = { ...structuredClone(src), id: this.id("git"), run_id: String(a.runId), captured_at: this.now() };
        this.gitSnapshots.push(snap);
        return v(snap);
      }
      case "git_context": {
        const runIds = new Set(this.runs.filter((r) => r.investigation_id === a.investigationId).map((r) => r.id));
        const root = this.workspace.root_path;
        return v({
          dto_version: 1,
          repo: root ? { root, name: root.split("/").pop() ?? root, available: true, problem: null } : null,
          snapshots: this.runs
            .filter((r) => runIds.has(r.id))
            .map((r) => this.latestGit(r.id))
            .filter((x): x is GitSnapshotDto => x !== undefined),
        });
      }
      case "git_compare": {
        const b = this.latestGit(String(a.baselineRunId));
        const c = this.latestGit(String(a.candidateRunId));
        const g = structuredClone(GIT.git_compare);
        const side = (snap: GitSnapshotDto | undefined, from: GitCompareDto["baseline"]) =>
          snap && from ? { ...from, snapshot_id: snap.id, captured_at: snap.captured_at } : null;
        const both = b && c;
        return v({
          ...g,
          baseline: side(b, g.baseline),
          candidate: side(c, g.candidate),
          committed: both ? g.committed : null,
          committed_unavailable: null,
          uncommitted: both ? g.uncommitted : [],
        });
      }
      case "pin_git_change": {
        const snap = this.gitSnapshots.find((x) => x.id === a.snapshotId);
        if (!snap) throw { code: "not_found", message: "Git snapshot not found" };
        const side = a.side as "staged" | "unstaged";
        const file = snap.snapshot[side].files.find((f) => f.path === a.path);
        if (!file) throw { code: "not_found", message: `${String(a.path)} has no ${side} change in this snapshot` };
        const hunkIndex = (a.hunkIndex as number | null) ?? null;
        const hunk = hunkIndex === null ? undefined : file.hunks[hunkIndex];
        if (hunkIndex !== null && !hunk) throw { code: "not_found", message: "no such hunk" };
        const t = this.now();
        const h = snap.snapshot.head;
        const ev: Evidence = {
          id: this.id("ev"),
          investigation_id: String(a.investigationId),
          kind: hunk ? "git_hunk" : "git_file",
          title: hunk ? `${file.path} ${hunk.header.split(" @@")[0]} @@` : file.path,
          snapshot: {
            repo: snap.snapshot.repo.name,
            worktree: snap.snapshot.repo.worktree,
            branch: h.branch,
            short: h.short,
            detached: h.detached,
            unborn: h.unborn,
            captured_at: snap.captured_at,
            side,
            file: hunk ? { ...file, hunks: [hunk] } : file,
          },
          provenance: { git_snapshot_id: snap.id, run_id: snap.run_id, head_oid: h.oid, side, path: file.path, hunk_index: hunkIndex },
          live_ref: null,
          created_at: t,
        };
        this.evidence.push(ev);
        const note = typeof a.noteBody === "string" ? this.newNote(ev.investigation_id, ev.id, a.noteBody, t) : null;
        return v({ dto_version: 1, evidence: ev, note });
      }
      case "capture_start": {
        if (!this.investigations.some((i) => i.id === a.investigationId)) {
          throw { code: "not_found", message: "investigation not found" };
        }
        const t = this.now();
        const runId = this.id("run");
        const source = a.source as { kind: string; profile?: string; serial?: string; package?: string | null };
        const device = source.kind === "android" ? this.android.devices.find((d) => d.serial === source.serial) : undefined;
        if (source.kind === "android") {
          if (!device) throw { code: "device_not_found", message: `${source.serial} is not connected. Refresh the device list.` };
          if (device.problem) throw { code: "device_not_ready", message: `${device.avd ?? "Android device"} (${device.serial}) is ${device.problem}` };
        }
        const sim =
          source.kind === "ios" ? this.ios.devices.find((d) => d.udid === (source as { udid?: string }).udid) : undefined;
        if (source.kind === "ios" && sim?.state !== "Booted") {
          throw { code: "device_not_ready", message: `${sim?.name ?? "that simulator"} is not booted` };
        }
        const backendSrc = source.kind === "backend" ? this.backendSources.find((b) => b.id === (source as { source_id?: string }).source_id) : undefined;
        const label = sim
          ? `${sim.name} · ${sim.runtime} (${sim.udid.slice(0, 8)}) · ${(source as { process?: string | null }).process ?? "all processes"}`
          : backendSrc
          ? backendSrc.name
          : device
          ? `${device.avd ?? "Android device"} (${device.serial}) · ${source.package ?? "all processes"}`
          : source.profile === "faults"
            ? "Synthetic with faults"
            : "Synthetic, 500 lines/s";
        this.runs.push({
          id: runId,
          investigation_id: String(a.investigationId),
          label: `Live: ${label}`,
          role: null,
          persistence: "temporary",
          origin: { kind: "capture", source_kind: sim ? "ios" : device ? "android" : backendSrc ? "file" : "synthetic" } as StoredRun["origin"],
          event_count: 0,
          created_at: t,
          sources: [{ source_id: "synthetic", kind: "tool", event_count: 0 }],
        });
        const info: CaptureInfo = {
          ...structuredClone(CAPTURE.info),
          id: this.id("cap"),
          owner: String(a.investigationId),
          run_id: runId,
          label,
          state: { status: "running" },
          source_kind: sim ? "ios" : backendSrc ? "file" : device ? "android" : "synthetic",
          started_at_ms: Date.now(),
          counters: { ...CAPTURE.info.counters, received: 0, accepted: 0, gaps: 0, partial: 0, bytes_in: 0 },
          retained: 0,
          last_seq: 0,
          recording: a.record
            ? { status: "recording", file: `${runId}.jsonl`, bytes: 0, limit_bytes: 536870912, lines: 0, dropped: 0, message: null }
            : null,
        };
        this.captures.push({
          info,
          items: [],
          perPoll: this.linesPerPoll,
          android: device ? { serial: device.serial, pid: 5100 } : sim ? { serial: sim.udid, pid: 7100 } : undefined,
        });
        return v({ dto_version: 1, ...info });
      }
      case "capture_poll": {
        const c = this.captures.find((x) => x.info.id === a.captureId);
        if (!c) throw { code: "capture_not_found", message: "this capture does not exist" };
        if (c.info.state.status === "running") this.feed(c);
        const after = Number(a.afterSeq);
        const items = c.items.filter((i) => i.seq > after).slice(0, Number(a.max));
        return v({ dto_version: 1, items, missed: 0, info: c.info });
      }
      case "capture_stop":
        return v({ dto_version: 1, ...this.stopCapture(String(a.captureId)) });
      case "capture_stop_investigation":
        return v(
          this.captures
            .filter((c) => c.info.owner === a.investigationId && c.info.state.status === "running")
            .map((c) => this.stopCapture(c.info.id).capture),
        );
      case "backend_sources":
        return v(this.backendSources);
      case "backend_choose_file": {
        if (!this.nextPickedFile) return v(null);
        const t = this.now();
        const src: BackendSource = {
          id: this.id("src"),
          workspace_id: String(a.workspaceId),
          kind: "file",
          name: this.nextPickedFile.split("/").at(-1) ?? "log",
          path: this.nextPickedFile,
          args: [],
          cwd: null,
          created_at: t,
          updated_at: t,
        };
        this.backendSources.push(src);
        return v(src);
      }
      case "backend_delete_source":
        this.backendSources = this.backendSources.filter((x) => x.id !== a.sourceId);
        return v(null);
      case "redact_fields_get":
        return v(this.redactFields);
      case "redact_fields_set":
        this.redactFields = (a.fields as string[]).map((f) => f.trim()).filter(Boolean);
        return v(this.redactFields);
      case "correlate_request": {
        const rid = String(a.requestId);
        const matches = this.captures
          .filter((c) => c.info.owner === a.investigationId)
          .map((c) => ({
            capture_id: c.info.id,
            label: c.info.label,
            source_kind: c.info.source_kind,
            side: c.info.source_kind === "android" ? "mobile" : c.info.source_kind === "file" ? "backend" : "other",
            items: c.items.filter((i) => i.request_id === rid),
          }))
          .filter((g) => g.items.length > 0);
        const backendFound = matches.some((m) => m.side === "backend");
        const near =
          backendFound || !a.anchor
            ? []
            : this.captures
                .filter((c) => c.info.owner === a.investigationId && c.info.source_kind === "file")
                .map((c) => ({ capture_id: c.info.id, label: c.info.label, source_kind: "file", side: "backend", items: c.items.slice(0, 2) }))
                .filter((g) => g.items.length > 0);
        return v({
          dto_version: 1,
          request_id: rid,
          matches,
          exchanges: this.exchanges.filter((x) => x.correlation_id === rid),
          near_in_time: near,
          window_ms: 2000,
        });
      }
      case "pin_manual_link": {
        const t = this.now();
        const ev: Evidence = {
          id: this.id("ev"),
          investigation_id: String(a.investigationId),
          kind: "manual_link",
          title: "Linked by hand: mobile ↔ backend (40 ms apart, no shared id)",
          snapshot: { schema: 1, basis: "time" },
          provenance: { a: a.a, b: a.b },
          live_ref: null,
          created_at: t,
        };
        this.evidence.push(ev);
        const note = typeof a.noteBody === "string" ? this.newNote(ev.investigation_id, ev.id, a.noteBody, t) : null;
        return v({ dto_version: 1, evidence: ev, note });
      }
      case "http_workspace":
        return v({
          dto_version: 1,
          requests: this.httpRequests,
          envs: [this.httpEnvs.local, this.httpEnvs.staging],
          redact_fields: this.redactFields,
        });
      case "http_save_request": {
        const d = a.draft as HttpRequestDraft;
        if (!d.name.trim()) throw { code: "invalid", message: "give the request a name (at most 200 characters)" };
        const t = this.now();
        const existing = this.httpRequests.find((r) => r.id === a.id);
        const r: HttpRequestDef = { ...d, id: existing?.id ?? this.id("req"), workspace_id: String(a.workspaceId), created_at: existing?.created_at ?? t, updated_at: t };
        this.httpRequests = existing ? this.httpRequests.map((x) => (x.id === r.id ? r : x)) : [...this.httpRequests, r];
        return v(r);
      }
      case "http_delete_request":
        this.httpRequests = this.httpRequests.filter((r) => r.id !== a.id);
        return v(null);
      case "http_save_env": {
        const secrets: Record<string, boolean> = {};
        for (const sec of a.secrets as { name: string; value: string | null }[]) {
          secrets[sec.name] = sec.value !== null || (this.httpEnvs[String(a.env)]?.secrets[sec.name] ?? false);
        }
        const e: HttpEnvDto = { name: a.env as "local" | "staging", vars: a.vars as Record<string, string>, secrets };
        this.httpEnvs[String(a.env)] = e;
        return v(e);
      }
      case "http_send": {
        const r = a.request as { request_id: string; env: string; confirm_repeat: boolean; investigation_id: string | null };
        const def = this.httpRequests.find((x) => x.id === r.request_id);
        if (!def) throw { code: "not_found", message: "request not found" };
        const before = this.exchanges.filter((x) => x.request_id === def.id).length;
        if ((def.method === "POST" || def.method === "PATCH") && before > 0 && !r.confirm_repeat) {
          throw {
            code: "confirm_repeat",
            message: `This ${def.method} was sent before. Sending it again may repeat its effect (for example a second transaction). Confirm to send it again.`,
          };
        }
        const cid = `bd-${String(this.exchanges.length + 1).padStart(16, "0")}`;
        const x: HttpExchange = {
          id: this.id("hx"),
          workspace_id: def.workspace_id,
          investigation_id: r.investigation_id,
          request_id: def.id,
          env: r.env,
          correlation_id: cid,
          method: def.method,
          url: def.url.replace("{{base_url}}", "http://127.0.0.1:8080"),
          status: this.httpStatus,
          outcome: "response",
          sent_at: Date.now(),
          duration_ms: 12,
          data: {
            request: { url: "", headers: [{ name: "Authorization", value: "[REDACTED]" }], body: { kind: "empty" }, body_bytes: 0 },
            response: {
              status: this.httpStatus,
              headers: [{ name: "content-type", value: "application/json" }],
              body: this.httpStatus === 200 ? { kind: "json", json: { ok: true, access_token: "[REDACTED]" } } : { kind: "invalid_json", error: "line 1, column 8: ends too early", text: '{"a": 1,' },
              bytes_read: 40,
              declared_length: 40,
              truncated: false,
            },
            error: null,
          },
        };
        this.exchanges.unshift(x);
        return v({ dto_version: 1, exchange: x });
      }
      case "http_history":
        return v(this.exchanges.filter((x) => x.request_id === a.requestId));
      case "http_cancel":
        return v(false);
      case "capture_find": {
        const c = this.captures.find((x) => x.info.id === a.captureId);
        if (!c) throw { code: "capture_not_found", message: "this capture does not exist" };
        const rid = String(a.requestId);
        const items = c.items.filter((i) => i.kind === "line" && (i.request_id === rid || i.text.includes(rid)));
        return v({ dto_version: 1, request_id: rid, items, info: c.info });
      }
      case "pin_capture_lines": {
        const c = this.captures.find((x) => x.info.id === a.captureId);
        if (!c) throw { code: "capture_not_found", message: "this capture does not exist" };
        const lines = c.items.filter((i) => i.seq >= Number(a.fromSeq) && i.seq <= Number(a.toSeq));
        if (lines.length === 0) throw { code: "not_found", message: "those lines have left the live buffer" };
        if (lines.length > 200) throw { code: "invalid", message: `pin at most 200 lines at once (${lines.length} selected)` };
        const t = this.now();
        const ev: Evidence = {
          id: this.id("ev"),
          investigation_id: String(a.investigationId),
          kind: "log_lines",
          title: `${lines.length} ${lines.length === 1 ? "line" : "lines"} from ${c.info.label}`,
          snapshot: { schema: 1, source: c.info.label, lines },
          provenance: { capture_id: c.info.id, from_seq: a.fromSeq, to_seq: a.toSeq },
          live_ref: null,
          created_at: t,
        };
        this.evidence.push(ev);
        const note = typeof a.noteBody === "string" ? this.newNote(ev.investigation_id, ev.id, a.noteBody, t) : null;
        return v({ dto_version: 1, evidence: ev, note });
      }
      case "db_workspace":
        return v({ dto_version: 1, profiles: this.dbProfiles, queries: this.dbQueries });
      case "db_choose_sqlite": {
        const t = this.now();
        const p: DbProfile = {
          id: this.id("db"),
          workspace_id: String(a.workspaceId),
          name: "ledger.sqlite",
          env: "local",
          config: { kind: "sqlite", path: "/Users/fixture/data/ledger.sqlite" },
          created_at: t,
          updated_at: t,
          has_password: false,
        };
        this.dbProfiles.push(p);
        return v(p);
      }
      case "db_save_profile": {
        const input = a.profile as { id: string | null; name: string; env: "local" | "staging"; config: DbProfile["config"]; password: string | null };
        if (input.config.kind === "postgres" && input.config.sslmode === "disable" && !["127.0.0.1", "localhost"].includes(input.config.host)) {
          throw { code: "invalid", message: `${input.config.host} is not this Mac: use TLS (verify-full) so the password and the data are not sent in clear` };
        }
        const t = this.now();
        const old = this.dbProfiles.find((x) => x.id === input.id);
        const p: DbProfile = {
          id: old?.id ?? this.id("db"),
          workspace_id: String(a.workspaceId),
          name: input.name,
          env: input.env,
          config: old?.config.kind === "sqlite" ? old.config : input.config,
          created_at: old?.created_at ?? t,
          updated_at: t,
          has_password: input.password !== null ? input.password !== "" : (old?.has_password ?? false),
        };
        this.dbProfiles = old ? this.dbProfiles.map((x) => (x.id === p.id ? p : x)) : [...this.dbProfiles, p];
        return v(p);
      }
      case "db_delete_profile":
        this.dbProfiles = this.dbProfiles.filter((x) => x.id !== a.id);
        return v(null);
      case "db_test":
        return v({
          dto_version: 1,
          info: { version: "PostgreSQL 16.15 (Homebrew)", user: "branchdesk_reader", database: "ledger", writable_tables: 0, warnings: [] },
          tables: [
            { schema: "public", name: "payment_requests", columns: [["request_id", "text"], ["transaction_id", "text"]] },
            { schema: "public", name: "transactions", columns: [["id", "text"], ["amount", "numeric"], ["note", "text"]] },
          ],
        });
      case "db_save_query": {
        const d = a.draft as QueryDraft;
        if (!d.name.trim()) throw { code: "invalid", message: "give the query a name (at most 200 characters)" };
        const t = this.now();
        const old = this.dbQueries.find((x) => x.id === a.id);
        const q: SavedQuery = { ...d, id: old?.id ?? this.id("q"), workspace_id: String(a.workspaceId), created_at: old?.created_at ?? t, updated_at: t };
        this.dbQueries = old ? this.dbQueries.map((x) => (x.id === q.id ? q : x)) : [...this.dbQueries, q];
        return v(q);
      }
      case "db_delete_query":
        this.dbQueries = this.dbQueries.filter((x) => x.id !== a.id);
        return v(null);
      case "db_request_ids":
        return v(["req_6c2d1a88", "req_3e8c0d71", "req_0b7e4f12"]);
      case "db_cancel":
        return v(false);
      case "db_run": {
        if (this.dbRunError) throw this.dbRunError;
        const profile = this.dbProfiles.find((x) => x.id === a.profileId);
        const query = this.dbQueries.find((x) => x.id === a.queryId);
        if (!profile || !query) throw { code: "not_found", message: "not found" };
        const values = a.values as string[];
        const hit = values[0] === "req_6c2d1a88" || values[0] === "cr_55";
        const result: DbResult = {
          columns: [
            { name: "id", db_type: "text", hidden: false },
            { name: "amount", db_type: "numeric", hidden: false },
            { name: "note", db_type: "text", hidden: false },
            { name: "merchant", db_type: "text", hidden: false },
            { name: "created_at", db_type: "timestamptz", hidden: false },
            { name: "receipt", db_type: "text", hidden: false },
            { name: "card_token", db_type: "text", hidden: true },
          ],
          rows: hit
            ? [
                [
                  { kind: "text", value: "tx_1001" },
                  { kind: "decimal", value: "125000.00" },
                  { kind: "text", value: "" },
                  { kind: "null" },
                  { kind: "timestamp", value: "2026-12-08 02:00:00.125000Z" },
                  { kind: "text", value: "Receipt 1001: line item; ", full_len: 6614 },
                  { kind: "redacted", value: "[REDACTED]" },
                ],
              ]
            : [],
          truncated: false,
          row_cap: query.row_cap,
          elapsed_ms: 4,
        };
        const at = Date.now();
        this.dbRuns.set(String(a.token), { result, profile, query, values, at });
        return v({ dto_version: 1, token: a.token, executed_at: at, env: profile.env, profile_name: profile.name, result });
      }
      case "pin_db_rows": {
        const run = this.dbRuns.get(String(a.token));
        if (!run) throw { code: "not_found", message: "that result is no longer kept; run the query again" };
        const rows = a.rows as number[];
        const columns = a.columns as number[];
        const t = this.now();
        const ev: Evidence = {
          id: this.id("ev"),
          investigation_id: String(a.investigationId),
          kind: "db_rows",
          title: `${rows.length} ${rows.length === 1 ? "row" : "rows"} × ${columns.length} columns from ${run.query.name} (${run.profile.env})`,
          snapshot: {
            schema: 1,
            database: { name: run.profile.name, kind: run.profile.config.kind, env: run.profile.env },
            query: { name: run.query.name, template: run.query.sql, params: run.query.params.map((p, i) => ({ name: p.name, type: p.type, value: run.values[i] })) },
            executed_at: run.at,
            columns: columns.map((c) => run.result.columns[c]),
            rows: rows.map((r) => columns.map((c) => run.result.rows[r]?.[c])),
            result_rows: run.result.rows.length,
            result_truncated: false,
          },
          provenance: { run: a.token },
          live_ref: null,
          created_at: t,
        };
        this.evidence.push(ev);
        const note = typeof a.noteBody === "string" ? this.newNote(ev.investigation_id, ev.id, a.noteBody, t) : null;
        return v({ dto_version: 1, evidence: ev, note });
      }
      case "ios_status":
        return v(structuredClone(this.ios));
      case "ios_apps":
        return v({
          dto_version: 1,
          udid: a.udid,
          apps: [
            { bundle_id: "com.example.ledger", pid: 7100, executable: "Ledger", display_name: "Ledger" },
            { bundle_id: "com.apple.Preferences", pid: 900, executable: "Preferences", display_name: "Settings" },
          ],
        });
      case "import_run_file": {
        // next queued file name; null = the user cancelled the picker
        const name = this.importQueue.length > 0 ? this.importQueue.shift() : "good";
        if (name === null || name === undefined) return v(null);
        if (name === "broken") {
          throw { code: "no_events", message: "no event in broken.jsonl could be read; first problem: line 1: expected value (json)" };
        }
        const t = Date.now();
        const sources = [
          { source_id: "mobile.app", kind: "mobile", event_count: 10 },
          { source_id: "backend.api", kind: "backend", event_count: 6 },
        ];
        const run: StoredRun = {
          id: this.id("run"),
          investigation_id: String(a.investigationId),
          label: `Imported: ${name}`,
          role: null,
          persistence: "recorded",
          origin: { kind: "import", file: `${name}.jsonl`, run_ids: [name], events: 16, parse_errors: 0 } as StoredRun["origin"],
          event_count: 16,
          created_at: t,
          sources,
        };
        this.runs.push(run);
        return v({ dto_version: 1, run: structuredClone(run), events: 16, sources, errors: [], errors_total: 0 });
      }
      case "compare_recorded_runs": {
        const label = (id: unknown) => this.runs.find((r) => r.id === id)?.label ?? String(id);
        return v({
          ...structuredClone(COMPARE),
          sample_id: "recorded",
          baseline: { ...COMPARE.baseline, run_id: String(a.baselineRunId), label: label(a.baselineRunId) },
          candidate: { ...COMPARE.candidate, run_id: String(a.candidateRunId), label: label(a.candidateRunId) },
        });
      }
      case "android_status":
        return v(structuredClone(this.android));
      case "android_choose_adb":
        return v(null);
      case "android_forget_adb":
        this.android.chosen_path = null;
        return v(structuredClone(this.android));
      case "android_apps":
        return v({
          dto_version: 1,
          serial: a.serial,
          apps: [
            { package: "com.example.ledger", pids: [5100], installed_by_user: true },
            { package: "com.example.notes", pids: [], installed_by_user: true },
          ],
        });
      case "capture_list":
        return v(this.captures.filter((c) => c.info.owner === a.investigationId).map((c) => c.info));
      case "session_save":
        this.session = structuredClone(a.session);
        return v(null);
      case "window_close_ready":
        return v(null);
      case "playbook_draft":
        return v(H.playbook_draft);
      case "playbook_list":
        return v({
          dto_version: 1,
          playbooks: this.playbooks.filter((p) => p.investigation_id === a.investigationId),
          retests: this.retests.filter((r) => r.investigation_id === a.investigationId),
        });
      case "playbook_save": {
        const body = a.body as PlaybookBody;
        const name = String(a.name);
        if (!name.trim()) throw { code: "invalid", message: "the playbook needs a name" };
        const t = this.now();
        const old = this.playbooks.find((p) => p.id === a.playbookId);
        if (old) {
          Object.assign(old, { name, body, revision: old.revision + 1, updated_at: t });
          return v(old);
        }
        const p: Playbook = { id: this.id("pb"), workspace_id: this.workspace.id, investigation_id: String(a.investigationId), name, body, revision: 1, created_at: t, updated_at: t };
        this.playbooks.unshift(p);
        return v(p);
      }
      case "playbook_delete":
        this.playbooks = this.playbooks.filter((p) => p.id !== a.playbookId);
        this.retests = this.retests.filter((r) => r.playbook_id !== a.playbookId);
        return v(null);
      case "retest_run": {
        const pb = this.playbooks.find((p) => p.id === a.playbookId);
        const run = this.runs.find((r) => r.id === a.runId);
        if (!pb || !run) throw { code: "not_found", message: "playbook or run not found" };
        const kind = (run.origin as { run_id?: string }).run_id;
        const base = structuredClone(H.retest_run);
        const verdict: Verdict = kind === "bad" ? "fail" : kind === "good" && a.runQueries ? "pass" : "inconclusive";
        if (verdict !== "fail") {
          for (const x of base.result.assertions) {
            x.verdict = verdict === "pass" ? "pass" : "inconclusive";
            x.actual = verdict === "pass" ? x.expected : null;
            x.reason = verdict === "pass" ? "as expected" : "milestone not in this run";
          }
          base.result.summary = verdict === "pass" ? `${base.result.assertions.length} pass, 0 fail, 0 inconclusive` : `0 pass, 0 fail, ${base.result.assertions.length} inconclusive`;
        }
        const r: Retest = { ...base, id: this.id("rt"), playbook_id: pb.id, playbook_revision: pb.revision, investigation_id: String(a.investigationId), run_id: run.id, run_label: run.label, verdict, result: { ...base.result, verdict }, created_at: this.now() };
        this.retests.unshift(r);
        return v({ dto_version: 1, retest: r });
      }
      case "export_catalog": {
        const inv = String(a.investigationId);
        const notes = this.notes.filter((n) => n.investigation_id === inv);
        const questions = [...new Set(notes.flatMap((n) => n.body.split("\n").map((l) => l.trim()).filter((l) => l.endsWith("?") && l.length > 3)))];
        return v({
          dto_version: 1,
          title: this.investigations.find((i) => i.id === inv)?.title ?? "",
          evidence: this.evidence
            .filter((e) => e.investigation_id === inv)
            .map((e) => {
              const snap = e.snapshot as { field_diffs?: { path: string }[]; columns?: { name: string }[] };
              return {
                id: e.id,
                title: e.title,
                kind: e.kind,
                created_at: e.created_at,
                fields: e.kind === "compare_row" ? (snap.field_diffs ?? []).map((d) => d.path) : e.kind === "db_rows" ? (snap.columns ?? []).map((c) => c.name) : [],
                notes: notes.filter((n) => n.evidence_id === e.id).length,
              };
            }),
          loose_notes: notes.filter((n) => n.evidence_id === null).length,
          questions,
          exports: this.exports.filter((x) => x.investigation_id === inv).map((x) => ({ id: x.id, file_name: x.file_name, sha256: x.sha256, bytes: x.markdown.length, created_at: x.created_at })),
        });
      }
      case "export_preview":
        return v(this.renderExport(String(a.investigationId), a.options as ExportOptions, 1_765_184_400_000));
      case "export_save": {
        const prev = a.previewed as { exported_at: number; sha256: string };
        const p = this.renderExport(String(a.investigationId), a.options as ExportOptions, prev.exported_at);
        if (p.sha256 !== prev.sha256) throw { code: "preview_outdated", message: "the investigation changed since the preview; check the new preview and save again" };
        const picked = this.saveQueue.length > 0 ? this.saveQueue.shift() : p.file_name;
        if (picked == null) return v(null);
        const rec: ExportRecord = { id: this.id("ex"), investigation_id: String(a.investigationId), file_name: picked, markdown: p.markdown, options: a.options, sha256: p.sha256, created_at: this.now() };
        this.exports.unshift(rec);
        return v({ dto_version: 1, export: { id: rec.id, file_name: rec.file_name, sha256: rec.sha256, bytes: rec.markdown.length, created_at: rec.created_at }, path: `/Users/qa/Desktop/${picked}` });
      }
      case "export_get": {
        const x = this.exports.find((e) => e.id === a.exportId);
        if (!x) throw { code: "not_found", message: "export not found" };
        return v(x);
      }
      case "review_overview":
        return v(this.review.overview);
      case "review_tick":
        return v(0);
      case "review_session":
        if (a.sessionId !== this.review.session.summary.session.id) throw { code: "not_found", message: "review session not found" };
        return v(this.review.session);
      case "review_set_verdict": {
        const f = this.review.session.files.find((x) => x.path === a.path);
        if (!f) throw { code: "not_found", message: "review file not found" };
        f.verdict = a.verdict as ReviewVerdict;
        f.verdict_at = f.verdict === "undecided" ? null : this.now();
        const live = this.review.session.files.filter((x) => x.state === "changed");
        const p = {
          good: live.filter((x) => x.verdict === "good").length,
          needs_change: live.filter((x) => x.verdict === "needs_change").length,
          undecided: live.filter((x) => x.verdict === "undecided").length,
          percent_good: 0,
        };
        p.percent_good = live.length ? Math.floor((p.good * 100) / live.length) : 0;
        this.review.session.summary.progress = p;
        const listed = this.review.overview.repos[0]?.sessions.find((x) => x.session.id === this.review.session.summary.session.id);
        if (listed) listed.progress = p;
        return v(this.review.session);
      }
      case "review_note_add": {
        const t = this.now();
        const n = { id: this.id("rnote"), path: (a.path as string | null) ?? null, body: String(a.body).trim(), created_at: t, updated_at: t };
        if (!n.body) throw { code: "invalid", message: "a note needs some text" };
        this.review.session.notes.push(n);
        return v(n);
      }
      case "review_note_delete":
        this.review.session.notes = this.review.session.notes.filter((n) => n.id !== a.noteId);
        return v(null);
      case "review_entry_diff": {
        const e = this.review.session.entries.find((x) => x.id === a.entryId);
        if (!e) throw { code: "not_found", message: "review entry not found" };
        const same = this.review.entry_diff.entry?.id === e.id;
        return v({ dto_version: 1, path: e.path, entry: e, live: false, diff: same ? this.review.entry_diff.diff : null });
      }
      case "review_file_diff":
        return v({ dto_version: 1, path: String(a.path), entry: null, live: true, diff: this.review.entry_diff.diff });
      case "review_repo_add":
        return v(null);
      case "review_repo_remove":
        throw { code: "invalid", message: "the workspace's own repository is always reviewed" };
      default:
        return { handled: false };
    }
  }

  private feed(c: FakeCapture) {
    const template = CAPTURE.items.find((i) => i.kind === "line" && i.request_id);
    if (!template) throw new Error("golden has no event line");
    for (let k = 0; k < c.perPoll; k++) {
      const seq = c.items.length + 1;
      const at = Date.now();
      c.items.push({
        ...template,
        seq,
        at_ms: at,
        request_id: `req_${seq}`,
        text: `${template.text} #${seq}`,
        ...(c.android ? { log: { device_ms: at, pid: c.android.pid, tid: c.android.pid, level: "I" as const, tag: "ReactNativeJS" } } : {}),
      });
    }
    const n = c.items.length;
    c.info = {
      ...c.info,
      last_seq: n,
      retained: n,
      counters: { ...c.info.counters, received: n, accepted: n },
      recording: c.info.recording
        ? {
            ...c.info.recording,
            status: this.recordingStatus,
            bytes: n * 200,
            lines: n,
            message: this.recordingStatus === "disk_full" ? "the disk is full" : null,
          }
        : null,
    };
  }

  private stopCapture(id: string) {
    const c = this.captures.find((x) => x.info.id === id);
    if (!c) throw { code: "capture_not_found", message: "this capture does not exist" };
    const seq = c.items.length + 1;
    c.items.push({ seq, generation: 1, at_ms: Date.now(), kind: "lifecycle", text: "Capture stopped" });
    const rec = c.info.recording;
    c.info = {
      ...c.info,
      state: { status: "stopped", reason: "stopped" },
      last_seq: seq,
      rate: 0,
      recording: rec ? { ...rec, status: rec.status === "recording" ? "finished" : rec.status } : null,
    };
    const run = this.runs.find((r) => r.id === c.info.run_id) ?? null;
    if (run) {
      run.event_count = c.info.counters.accepted;
      if (rec && rec.lines > 0) run.persistence = "recorded";
    }
    return { capture: c.info, run };
  }

  /** A stand-in for the Rust renderer: enough text to see choices change it. */
  private renderExport(inv: string, o: ExportOptions, at: number) {
    const lines = [`# ${o.title}`, "", `Exported from Branch Desk on ${new Date(at).toISOString().slice(0, 16)} UTC.`];
    if (o.summary) lines.push("", "## Summary", "", o.summary);
    const pb = this.playbooks.find((p) => p.id === o.playbook_id);
    if (pb) lines.push("", "## Steps to reproduce", "", ...pb.body.steps.map((s, i) => `${i + 1}. ${s}`));
    const rt = this.retests.find((r) => r.id === o.retest_id);
    if (rt) lines.push("", "## Retest", "", `- Result: **${rt.verdict}** (${rt.result.summary})`);
    lines.push("", "## Evidence");
    for (const c of o.evidence) {
      const e = this.evidence.find((x) => x.id === c.id && x.investigation_id === inv);
      if (!e) throw { code: "invalid", message: "a chosen pin is not in this investigation" };
      lines.push("", `### ${e.title}`);
      if (c.notes) for (const n of this.notes.filter((n) => n.evidence_id === e.id)) lines.push("", `> ${n.body.replace(/Bearer \S+/g, "[REDACTED]")}`);
      const diffs = (e.snapshot as { field_diffs?: { path: string }[] }).field_diffs ?? [];
      for (const d of diffs) if (!c.fields || c.fields.includes(d.path)) lines.push(`- ${d.path}`);
    }
    if (o.questions.length) lines.push("", "## Open questions", "", ...o.questions.map((q) => `- ${q}`));
    const markdown = lines.join("\n") + "\n";
    let h = 0;
    for (const ch of markdown) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
    const file_name = `${o.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "investigation"}.md`;
    return { dto_version: 1, exported_at: at, markdown, file_name, sha256: h.toString(16) };
  }

  private latestGit(runId: string): GitSnapshotDto | undefined {
    return this.gitSnapshots.filter((g) => g.run_id === runId).at(-1);
  }

  private newNote(investigationId: string, evidenceId: string | null, body: string, t: number): Note {
    const n: Note = {
      id: this.id("note"),
      investigation_id: investigationId,
      evidence_id: evidenceId,
      body,
      revision: 1,
      created_at: t,
      updated_at: t,
    };
    this.notes.push(n);
    return n;
  }
}
