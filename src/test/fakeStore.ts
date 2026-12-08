// In-memory stand-in for the Rust store behind the IPC mock. Shapes come from
// the golden file the Rust contract test checks; behaviour mirrors
// src-tauri/src/storage (revisions, conflicts, session) closely enough to
// drive the UI, it is not a second implementation to trust.
import golden from "../../src-tauri/tests/golden/investigation_sample.v1.json";
import compareGolden from "../../src-tauri/tests/golden/compare_good_bad.v1.json";
import type {
  CompareResult,
  Evidence,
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

export class FakeStore {
  workspace: Workspace = structuredClone(G.workspace_open.workspace);
  investigations: Investigation[] = [];
  runs: StoredRun[] = [];
  evidence: Evidence[] = [];
  notes: Note[] = [];
  session: unknown = null;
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
      case "session_save":
        this.session = structuredClone(a.session);
        return v(null);
      case "window_close_ready":
        return v(null);
      default:
        return { handled: false };
    }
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
