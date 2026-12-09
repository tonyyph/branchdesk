// In-memory stand-in for the Rust store behind the IPC mock. Shapes come from
// the golden file the Rust contract test checks; behaviour mirrors
// src-tauri/src/storage (revisions, conflicts, session) closely enough to
// drive the UI, it is not a second implementation to trust.
import golden from "../../src-tauri/tests/golden/investigation_sample.v1.json";
import compareGolden from "../../src-tauri/tests/golden/compare_good_bad.v1.json";
import gitGolden from "../../src-tauri/tests/golden/git_context.v1.json";
import captureGolden from "../../src-tauri/tests/golden/capture_poll.v1.json";
import type {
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
} from "../ipc/contract";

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
        const label = device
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
          origin: { kind: "capture" } as StoredRun["origin"],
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
          android: device ? { serial: device.serial, pid: 5100 } : undefined,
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
