import { useEffect, useState } from "react";
import { diffLines } from "../../domain/diff";
import { statusText } from "../../domain/setup";
import type { SetupEntry } from "../../domain/types";
import { call } from "../../infra/host";
import { cn } from "../../ui/cn";

type Versions = { mine: string | null; theirs: string | null; mineSize: number | null; theirsSize: number | null };

const LINE = { same: "", here: "bg-danger/12", there: "bg-ok/12" };
const SIGN = { same: " ", here: "−", there: "+" };

function Content({ versions, compared }: { versions: Versions; compared: boolean }) {
  const { mine, theirs, mineSize, theirsSize } = versions;
  if ((mineSize !== null && mine === null) || (theirsSize !== null && theirs === null))
    return (
      <p className="m-0 px-3 py-2 text-sm text-ink-muted">
        Not text. Here {mineSize ?? "–"} bytes, there {theirsSize ?? "–"} bytes.
      </p>
    );
  const one = !compared || mine === null || theirs === null;
  const lines = one ? (mine ?? theirs ?? "").split("\n").map((text) => ({ kind: "same" as const, text })) : diffLines(mine, theirs);
  return (
    <pre data-diff className="m-0 py-1 font-mono text-xs select-text">
      {lines.map((line, i) => (
        <div key={i} data-line={line.kind} className={cn("px-3 break-words whitespace-pre-wrap", LINE[line.kind])}>
          <span className="mr-2 text-ink-faint select-none">{SIGN[line.kind]}</span>
          {line.text}
        </div>
      ))}
    </pre>
  );
}

/** One file or setting, here and there. */
export function EntryDetail({ entry, peer }: { entry: SetupEntry; peer?: string }) {
  const [versions, setVersions] = useState<Versions | string | null>(null);
  useEffect(() => {
    let current = true;
    setVersions(null);
    call<Versions>("sync.entry", { key: entry.key, peer })
      .then((v) => current && setVersions(v))
      .catch((e) => current && setVersions(String(e)));
    return () => {
      current = false;
    };
  }, [entry.key, entry.mine, entry.theirs, peer]);

  return (
    <section className="border-b border-line">
      <header className="flex items-baseline gap-2 border-b border-line bg-chrome px-3 py-1.5">
        <span className="min-w-0 flex-1 truncate font-mono text-xs">{entry.key}</span>
        <span className="text-xs text-ink-muted">
          {[peer ? statusText(entry) : null, entry.status === "conflict" ? `newer ${entry.newer}` : null, entry.reason].filter(Boolean).join(" · ")}
        </span>
      </header>
      {typeof versions === "string" ? (
        <p className="m-0 px-3 py-2 text-sm text-danger">{versions}</p>
      ) : versions ? (
        <Content versions={versions} compared={!!peer} />
      ) : (
        <p className="m-0 px-3 py-2 text-sm text-ink-muted">Loading…</p>
      )}
    </section>
  );
}
