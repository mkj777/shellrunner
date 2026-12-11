import { useEffect, useState } from "react";
import { diffLines, type DiffLine } from "../../domain/diff";
import { held } from "../../domain/setup";
import type { SetupEntry } from "../../domain/types";
import { call } from "../../infra/host";
import { cn } from "../../ui/cn";

type Versions = { mine: string | null; theirs: string | null; mineSize: number | null; theirsSize: number | null };

/** The names of the two computers as the dialog shows them. */
export type Names = { here: string; there: string };

const TINT = { here: "bg-warn/15", there: "bg-accent/15" };
const SWATCH = { here: "bg-warn", there: "bg-accent" };

function Legend({ names, lines }: { names: Names; lines: DiffLine[] }) {
  const count = (side: "here" | "there") => {
    const n = lines.filter((l) => l.kind === side).length;
    return `${n} ${n === 1 ? "line" : "lines"}`;
  };
  return (
    <div data-legend className="flex flex-wrap items-center gap-x-4 gap-y-1 border-b border-line px-3 py-1.5 text-xs text-ink-muted">
      {(["here", "there"] as const).map((side) => (
        <span key={side} className="flex items-center gap-1.5">
          <i className={cn("inline-block size-2.5 rounded-xs", SWATCH[side])} />
          Only on {side === "here" ? "this computer" : names.there}: {count(side)}
        </span>
      ))}
    </div>
  );
}

function SideBySide({ versions, names }: { versions: Versions; names: Names }) {
  const lines = diffLines(versions.mine ?? "", versions.theirs ?? "");
  return (
    <>
      <Legend names={names} lines={lines} />
      <div data-diff className="grid grid-cols-2 divide-x divide-line font-mono text-xs select-text">
        {(["here", "there"] as const).map((side) => (
          <div key={side} data-pane={side} className="min-w-0 py-1">
            <div className="mb-1 truncate px-3 font-sans text-xs font-semibold text-ink-secondary">{names[side]}</div>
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
    </>
  );
}

function Alone({ text, owner }: { text: string; owner: string }) {
  return (
    <>
      <p data-alone className="m-0 border-b border-line px-3 py-1.5 text-xs text-ink-muted">
        Only on {owner}. The other computer has nothing to compare it with.
      </p>
      <pre data-diff className="m-0 py-1 font-mono text-xs select-text">
        {text.split("\n").map((line, i) => (
          <div key={i} data-line="same" className="min-h-4 px-3 break-words whitespace-pre-wrap">
            {line}
          </div>
        ))}
      </pre>
    </>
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
  if (compared && (mine === null) !== (theirs === null)) return <Alone text={mine ?? theirs ?? ""} owner={mine === null ? names.there : names.here} />;
  return <Alone text={mine ?? theirs ?? ""} owner={names.here} />;
}

/** One file or setting on both computers. */
export function EntryDetail({ entry, peer, names }: { entry: SetupEntry; peer?: string; names: Names }) {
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
      <header className="flex items-baseline gap-2 border-b border-line bg-chrome px-3 py-1.5">
        <span className="min-w-0 flex-1 truncate font-mono text-xs">{entry.key}</span>
        <span className="text-xs text-ink-muted">
          {[compared ? `${names.here}: ${held(entry, "here")} · ${names.there}: ${held(entry, "there")}` : null, entry.reason].filter(Boolean).join(" · ")}
        </span>
      </header>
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
