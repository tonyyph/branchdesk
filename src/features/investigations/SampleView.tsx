import type { RunMeta, Sample } from "../../ipc/contract";

const ROLE_LABEL: Record<RunMeta["role"], string> = {
  baseline: "Baseline",
  candidate: "Candidate",
  variant: "Variant",
};

function timeOnly(iso: string | null): string {
  if (!iso) return "—";
  const t = iso.indexOf("T");
  return t >= 0 ? iso.slice(t + 1).replace("Z", " UTC") : iso;
}

function Health({ run }: { run: RunMeta }) {
  const errors = run.errors.length + run.errors_omitted;
  if (errors > 0) {
    const first = run.errors[0];
    return (
      <span className="health health-warning" title={first?.message}>
        <span aria-hidden="true">⚠</span> {errors} parse error{errors > 1 ? "s" : ""}
        {first ? ` · line ${first.line}: ${first.kind}` : ""}
      </span>
    );
  }
  if (run.gap_count > 0) {
    return (
      <span className="health health-warning">
        <span aria-hidden="true">◐</span> {run.gap_count} capture gap{run.gap_count > 1 ? "s" : ""}
      </span>
    );
  }
  return (
    <span className="health health-ok">
      <span aria-hidden="true">✓</span> Parsed cleanly
    </span>
  );
}

function RunCard({ run }: { run: RunMeta }) {
  return (
    <article className="run-card" aria-labelledby={`run-${run.run_id}`}>
      <header className="run-card-head">
        <span className={`role role-${run.role}`}>{ROLE_LABEL[run.role]}</span>
        <h3 id={`run-${run.run_id}`}>{run.label}</h3>
        <Health run={run} />
      </header>
      <p className="muted">{run.description}</p>
      <dl className="meta">
        <dt>Events</dt>
        <dd className="mono">{run.event_count}</dd>
        <dt>Sources</dt>
        <dd className="mono">
          {run.sources.map((s) => `${s.id} (${s.kind}) ${s.event_count}`).join(" · ") || "—"}
        </dd>
        <dt>Operations</dt>
        <dd className="mono">
          {run.operations
            .map((o) => (o.instance_count > 1 ? `${o.name} ×${o.instance_count}` : o.name))
            .join(" · ") || "—"}
        </dd>
        <dt>Captured</dt>
        <dd className="mono">
          {timeOnly(run.first_ingest_time)} → {timeOnly(run.last_ingest_time)}
        </dd>
        <dt>Build</dt>
        <dd>
          {run.app_build} · <span className="mono">{run.commit}</span>
        </dd>
        <dt>Device</dt>
        <dd>{run.device}</dd>
        <dt>File</dt>
        <dd className="mono">{run.file}</dd>
      </dl>
    </article>
  );
}

export function SampleView({ sample }: { sample: Sample }) {
  const pair = sample.runs.filter((r) => r.role !== "variant");
  const variants = sample.runs.filter((r) => r.role === "variant");
  return (
    <div className="sample">
      <header className="sample-head">
        <h2>{sample.title}</h2>
        <p>{sample.summary}</p>
        <p className="badges">
          <span className="badge mono">fixture {sample.fixture_version}</span>
          <span className="badge mono">event schema v{sample.event_schema_version}</span>
          {sample.synthetic && <span className="badge">Synthetic data</span>}
        </p>
      </header>

      <section aria-labelledby="pair-title">
        <h3 id="pair-title" className="section-title">
          Runs to compare
        </h3>
        <div className="run-pair">
          {pair.map((r) => (
            <RunCard key={r.run_id} run={r} />
          ))}
        </div>
      </section>

      <section aria-labelledby="variants-title">
        <h3 id="variants-title" className="section-title">
          Edge-case variants
        </h3>
        <table className="variants">
          <thead>
            <tr>
              <th scope="col">Run</th>
              <th scope="col" className="num">
                Events
              </th>
              <th scope="col">Status</th>
              <th scope="col">What it exercises</th>
            </tr>
          </thead>
          <tbody>
            {variants.map((r) => (
              <tr key={r.run_id}>
                <th scope="row">
                  {r.label}
                  <div className="mono muted small">{r.file}</div>
                </th>
                <td className="num mono">{r.event_count}</td>
                <td>
                  <Health run={r} />
                </td>
                <td className="muted">{r.description}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
    </div>
  );
}
