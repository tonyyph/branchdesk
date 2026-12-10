import "./ui.css";

/**
 * A file path that may not fit: the beginning gives way first ("/private/var/…/ledger-demo/demo.sqlite"),
 * the last two parts always stay visible. The whole path is in the tooltip and read by VoiceOver.
 */
export function PathText({ path, className }: { path: string; className?: string }) {
  const parts = path.split("/");
  const keep = parts.length > 3 ? 2 : parts.length;
  const tail = parts.slice(parts.length - keep).join("/");
  const head = parts.length > keep ? `${parts.slice(0, parts.length - keep).join("/")}/` : "";
  return (
    <span className={`path-text mono${className ? ` ${className}` : ""}`} title={path} aria-label={path}>
      <span className="path-head" aria-hidden="true">
        {head}
      </span>
      <span className="path-tail" aria-hidden="true">
        {tail}
      </span>
    </span>
  );
}
