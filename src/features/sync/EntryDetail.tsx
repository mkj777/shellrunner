import { useEffect, useState } from "react";
import { diffLines } from "../../domain/diff";
import type { SetupEntry } from "../../domain/types";
import { call } from "../../infra/host";
import { cn } from "../../ui/cn";

type Versions = { mine: string | null; theirs: string | null; mineSize: number | null; theirsSize: number | null };

/** The names of the two computers as the dialog shows them. */
export type Names = { here: string; there: string };

const TINT = { here: "bg-diff-here/15", there: "bg-diff-there/15" };
const SWATCH = { here: "bg-diff-here", there: "bg-diff-there" };

function SideBySide({ versions, names }: { versions: Versions; names: Names }) {
  const lines = diffLines(versions.mine ?? "", versions.theirs ?? "");
  const head = (side: "here" | "there") => {
    const n = lines.filter((l) => l.kind === side).length;
    return n ? `${names[side]} · ${n} ${n === 1 ? "line" : "lines"} only ${side}` : names[side];
  };
  return (
    <div data-diff className="grid grid-cols-2 divide-x divide-line font-mono text-xs select-text">
      {(["here", "there"] as const).map((side) => (
        <div key={side} data-pane={side} className="min-w-0 pb-1">
          <div data-head={side} className="mb-1 flex items-center gap-1.5 border-b border-line px-3 py-1 font-sans text-ink-secondary">
            <i className={cn("inline-block size-2 shrink-0 rounded-xs", SWATCH[side])} />
            <span className="truncate">{head(side)}</span>
          </div>
          {lines.map((line, i) => {
            const own = line.kind === "same" || line.kind === side;
            return (
              <div key={i} data-line={own ? line.kind : "gap"} className={cn("min-h-4 px-3 break-words whitespace-pre-wrap", own && line.kind !== "same" && TINT[side])}>
                {own ? line.text : ""}
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}

function Alone({ text }: { text: string }) {
  return (
    <pre data-diff className="m-0 py-1 font-mono text-xs select-text">
      {text.split("\n").map((line, i) => (
        <div key={i} data-line="same" className="min-h-4 px-3 break-words whitespace-pre-wrap">
          {line}
        </div>
      ))}
    </pre>
  );
}

function Content({ versions, compared, names }: { versions: Versions; compared: boolean; names: Names }) {
  const { mine, theirs, mineSize, theirsSize } = versions;
  if ((mineSize !== null && mine === null) || (theirsSize !== null && theirs === null))
    return (
      <p className="m-0 px-3 py-2 text-sm text-ink-muted">
        Not text. {names.here}: {mineSize ?? "missing"}
        {mineSize === null ? "" : " bytes"}, {names.there}: {theirsSize ?? "missing"}
        {theirsSize === null ? "" : " bytes"}.
      </p>
    );
  if (compared && mine !== null && theirs !== null) return <SideBySide versions={versions} names={names} />;
  return <Alone text={mine ?? theirs ?? ""} />;
}

/** One file or setting; its name is shown when its unit has several. */
export function EntryDetail({ entry, peer, names, title, note }: { entry: SetupEntry; peer?: string; names: Names; title?: string; note: string }) {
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

  const compared = !!peer;
  return (
    <section data-entry={entry.key} className="border-b border-line">
      {(title || note) && (
        <header className="flex items-baseline gap-2 border-b border-line bg-chrome px-3 py-1.5 text-xs">
          {title && <span className="min-w-0 flex-1 truncate font-mono">{title}</span>}
          {note && (
            <span data-note className="text-ink-muted">
              {note}
            </span>
          )}
        </header>
      )}
      {typeof versions === "string" ? (
        <p className="m-0 px-3 py-2 text-sm text-danger">{versions}</p>
      ) : versions ? (
        <Content versions={versions} compared={compared} names={names} />
      ) : (
        <p className="m-0 px-3 py-2 text-sm text-ink-muted">Loading…</p>
      )}
    </section>
  );
}
