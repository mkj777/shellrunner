import { RefreshCw } from "lucide";
import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import { closeDialog, useApp } from "../../app/store";
import { actions, CATEGORIES, choosable, held, oneSided, outcomesOf, TOOLS, units, type Act, type Outcome, type Unit } from "../../domain/setup";
import type { Comparison, Ignored, SyncNote } from "../../domain/types";
import { call } from "../../infra/host";
import { Button, IconButton } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { Choice } from "../../ui/Choice";
import { cn } from "../../ui/cn";
import { Dialog } from "../../ui/Dialog";
import { SectionLabel } from "../../ui/Parts";
import { Select } from "../../ui/Select";
import { TextField } from "../../ui/TextField";
import { EntryDetail, type Names } from "./EntryDetail";

type Filter = "different" | "all" | "ignored";

const TITLE = (names: Names): Record<Outcome, string> => ({
  mine: "Take this computer's version",
  theirs: `Take ${names.there}'s version`,
  none: "Delete on both",
});

const SHORT = (names: Names): Record<Outcome, string> => ({
  mine: `${names.here}'s version`,
  theirs: `${names.there}'s version`,
  none: "Delete on both",
});

const WORD: Record<Exclude<Act, null>, string> = { added: "added", replaced: "replaced", deleted: "deleted" };

/** The entry of a unit that decides how the unit is shown. */
const lead = (unit: Unit) => unit.entries.find((e) => e.status === unit.status)!;

/** What an outcome does to a unit on each computer, in words. */
function consequence(unit: Unit, outcome: Outcome, names: Names): string[] {
  const entries = unit.entries.filter((e) => choosable(e, outcome));
  return (["here", "there"] as const).map((side) => {
    const kinds = [...new Set(entries.map((e) => actions(e, outcome)[side]).filter((a): a is Exclude<Act, null> => a !== null))].map((a) => WORD[a]);
    return `${names[side]}: ${kinds.length ? kinds.join(" and ") : "unchanged"}`;
  });
}

/** The outcome all picked entries of a unit share, if they share one. */
function pickedOutcome(unit: Unit, picked: Map<string, Outcome>): Outcome | "mixed" | null {
  const set = new Set(unit.entries.filter((e) => picked.has(e.key)).map((e) => picked.get(e.key)!));
  if (!set.size) return null;
  return set.size === 1 ? [...set][0] : "mixed";
}

function IgnoredList({ title, list }: { title: string; list: Ignored[] }) {
  return (
    <section className="mb-4">
      <SectionLabel className="px-3 py-2">{title}</SectionLabel>
      {list.length ? (
        <ul className="m-0 list-none divide-y divide-line border-y border-line p-0">
          {list.map((i) => (
            <li key={`${i.place}/${i.name}`} data-ignored={i.name} className="grid grid-cols-[1fr_1fr_1fr] gap-3 px-3 py-1.5 text-sm select-text">
              <span className="truncate font-mono text-xs">{i.name}</span>
              <span className="truncate font-mono text-xs text-ink-muted">{i.place}</span>
              <span className="text-ink-muted">{i.reason}</span>
            </li>
          ))}
        </ul>
      ) : (
        <p className="m-0 px-3 text-sm text-ink-muted">Nothing.</p>
      )}
    </section>
  );
}

/** The three things that can happen to an entry, as one choice with what each does. */
function Outcomes({ unit, picked, names, busy, onChoose }: { unit: Unit; picked: Map<string, Outcome>; names: Names; busy: boolean; onChoose: (o: Outcome) => void }) {
  const current = pickedOutcome(unit, picked);
  const title = TITLE(names);
  const blocked = unit.entries.filter((e) => e.status === "blocked");
  const options = outcomesOf(unit);
  return (
    <div className="flex flex-col gap-2 border-b border-line p-3">
      <SectionLabel>What should both computers have?</SectionLabel>
      <div role="radiogroup" aria-label={`What both computers get of ${unit.name}`} className={cn("grid gap-2", options.length === 3 ? "grid-cols-3" : "grid-cols-2")}>
      {options.map((outcome) => {
        const on = current === outcome;
        const possible = unit.entries.some((e) => choosable(e, outcome));
        return (
          <button
            key={outcome}
            type="button"
            role="radio"
            aria-checked={on}
            data-outcome={outcome}
            disabled={busy || !possible}
            onClick={() => onChoose(outcome)}
            className={cn(
              "flex flex-col items-start gap-1 rounded-sm border px-3 py-2 text-left focus-ring disabled:opacity-45",
              on ? (outcome === "none" ? "border-danger bg-danger/10" : "border-accent bg-selected") : "border-line-strong hover:bg-hover",
            )}
          >
            <span className={cn("font-semibold", on && outcome === "none" && "text-danger")}>{title[outcome]}</span>
            <span className="flex min-w-0 flex-col text-sm text-ink-muted">
              {(possible ? consequence(unit, outcome, names) : ["Not possible, see below"]).map((line) => (
                <span key={line} className="truncate">
                  {line}
                </span>
              ))}
            </span>
          </button>
        );
      })}
      </div>
      {blocked.map((e) => (
        <p key={e.key} data-blocked className="m-0 text-sm text-warn">
          {e.key}: {e.reason ?? "cannot be taken over"}
        </p>
      ))}
      {current === "mixed" && <p className="m-0 text-sm text-warn">The files of this entry have different outcomes. Choose one to set them all.</p>}
      {current === null && <p className="m-0 text-sm text-ink-muted">Nothing chosen: this entry stays as it is. Click a chosen outcome again to undo it.</p>}
    </div>
  );
}

/** Both setups next to each other; changes only what is chosen. */
export function CompareDialog({ first, connected }: { first?: string; connected?: string }) {
  const { host } = useApp();
  const peers = host?.peers ?? [];
  const [peer, setPeer] = useState(() => first ?? (peers.find((p) => p.online) ?? peers[0])?.id);
  const [found, setFound] = useState<Comparison | null>(null);
  const [picked, setPicked] = useState<Map<string, Outcome>>(new Map());
  const [open, setOpen] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("different");
  const [search, setSearch] = useState("");
  const [error, setError] = useState("");
  const [skipped, setSkipped] = useState<SyncNote[]>([]);
  const [busy, setBusy] = useState(true);
  const other = peers.find((p) => p.id === peer)?.name ?? "the other computer";
  const names: Names = { here: "This computer", there: other };

  const latest = useRef(0);
  const selected = useRef(peer);
  selected.current = peer;

  const load = useCallback(async () => {
    const run = ++latest.current;
    setBusy(true);
    setError("");
    try {
      const next = await call<Comparison>("sync.compare", { peer }).catch(async (e) => {
        if (run === latest.current) setError(String(e));
        return call<Comparison>("sync.compare", {});
      });
      if (run !== latest.current) return;
      if (next.error) setError(next.error);
      setFound(next);
      setPicked(new Map());
    } catch (e) {
      if (run !== latest.current) return;
      setError(String(e));
    }
    setBusy(false);
  }, [peer]);
  useEffect(() => {
    setSkipped([]);
    setFound(null);
    setPicked(new Map());
    load();
  }, [load]);

  const compared = !!peer && !!found && !error;
  const all = units(found?.entries ?? []);
  const word = search.trim().toLowerCase();
  const matches = (text: string) => !word || text.toLowerCase().includes(word);
  const shown = all.filter((u) => (filter === "all" || !compared || u.status !== "same") && matches(`${u.name} ${u.category} ${u.entries.map((e) => e.key).join(" ")}`));
  const ignored = (list: Ignored[]) => list.filter((i) => matches(`${i.name} ${i.place} ${i.reason}`));
  const opened = all.find((u) => u.id === open);

  const choose = (unit: Unit, outcome: Outcome) => {
    const entries = unit.entries.filter((e) => choosable(e, outcome));
    const on = entries.every((e) => picked.get(e.key) === outcome);
    const next = new Map(picked);
    unit.entries.forEach((e) => next.delete(e.key));
    if (!on) entries.forEach((e) => next.set(e.key, outcome));
    setPicked(next);
  };
  const apply = async (choices: Map<string, Outcome>) => {
    const entries = found!.entries.filter((e) => choices.has(e.key)).map((e) => ({ ...e, use: choices.get(e.key) }));
    setBusy(true);
    setError("");
    try {
      const report = await call<{ skipped: SyncNote[] }>("sync.apply", { peer, entries });
      if (selected.current !== peer) return;
      await load();
      if (selected.current === peer) setSkipped(report.skipped);
    } catch (e) {
      if (selected.current !== peer) return;
      setError(String(e));
      setBusy(false);
    }
  };

  const chosen = (found?.entries ?? []).filter((e) => picked.has(e.key));
  const total = { here: { changed: 0, deleted: 0 }, there: { changed: 0, deleted: 0 } };
  for (const e of chosen)
    for (const side of ["here", "there"] as const) {
      const act = actions(e, picked.get(e.key)!)[side];
      if (act === "deleted") total[side].deleted++;
      else if (act) total[side].changed++;
    }
  const count = (side: "here" | "there") => {
    const { changed, deleted } = total[side];
    return `${names[side]}: ${changed ? `${changed} changed` : ""}${changed && deleted ? ", " : ""}${deleted ? `${deleted} deleted` : ""}${changed || deleted ? "" : "no change"}`;
  };
  const everything = new Map(picked);
  for (const e of found?.entries ?? []) {
    const way = oneSided(e);
    if (way && !picked.has(e.key)) everything.set(e.key, way);
  }
  const changes = (choices: Map<string, Outcome>) => all.filter((u) => u.entries.some((e) => choices.has(e.key))).length;
  const deletes = total.here.deleted + total.there.deleted;
  const short = SHORT(names);

  return (
    <Dialog title="Compare setup" onClose={closeDialog} className="h-[min(52rem,calc(100vh-4rem))] w-[min(76rem,calc(100vw-4rem))]">
      <div className="flex shrink-0 items-center gap-3 border-b border-line px-3 py-2">
        {peers.length > 1 && <Select label="Compare with" value={peer!} options={peers.map((p) => ({ value: p.id, text: p.name }))} onChange={setPeer} />}
        <TextField aria-label="Search setup" className="min-w-0 flex-1" placeholder="Search" value={search} onChange={(e) => setSearch(e.currentTarget.value)} />
        <div className="w-80">
          <Choice
            label="Show"
            value={filter}
            onChange={setFilter}
            options={[
              { value: "different", content: compared ? "Different" : "Found" },
              { value: "all", content: "All" },
              { value: "ignored", content: "Not synced" },
            ]}
          />
        </div>
        <IconButton label="Compare again" icon={RefreshCw} onClick={load} />
      </div>
      {compared && (
        <p data-help className="m-0 shrink-0 border-b border-line px-3 py-1.5 text-sm text-ink-muted">
          <strong className="font-semibold text-ink">{names.here}</strong> ({host?.computer ?? "this one"}) and <strong className="font-semibold text-ink">{names.there}</strong>. For each entry choose what both
          computers should have. Nothing changes until you press an Apply button.
        </p>
      )}
      {connected && (
        <p data-connected className="m-0 shrink-0 border-b border-line px-3 py-1.5 text-sm text-ok">
          Connected to {connected}. Nothing is copied until you choose it.
        </p>
      )}
      {error && <p className="m-0 shrink-0 border-b border-line px-3 py-1.5 text-sm text-danger">{error}</p>}
      {!peer && <p className="m-0 shrink-0 border-b border-line px-3 py-1.5 text-sm text-ink-muted">No other computer yet. This is what was detected here.</p>}
      {skipped.length > 0 && (
        <ul className="m-0 max-h-20 shrink-0 list-none overflow-y-auto border-b border-line px-3 py-1.5 text-sm text-warn scroll-thin">
          {skipped.map((s) => (
            <li key={s.key} data-sync-note>
              {s.key}: {s.reason}
            </li>
          ))}
        </ul>
      )}
      <div className="flex min-h-0 flex-1">
        {filter === "ignored" ? (
          <div className="min-w-0 flex-1 overflow-y-auto scroll-thin">
            <IgnoredList title="Found here, stays here" list={ignored(found?.ignored ?? [])} />
            {compared &&
              (found!.theirIgnored ? (
                <IgnoredList title={`Found on ${other}, stays there`} list={ignored(found!.theirIgnored)} />
              ) : (
                <p className="px-3 text-sm text-ink-muted">{other} does not report this yet. Update shellrunner there.</p>
              ))}
            <p className="px-3 text-sm text-ink-muted">Logins, history, hooks, the status line and other settings are never synced.</p>
          </div>
        ) : (
          <>
            <div className="w-96 shrink-0 overflow-y-auto border-r border-line scroll-thin">
              {TOOLS.map((tool) => {
                const owned = shown.filter((u) => u.tool === tool.id);
                if (!owned.length) return null;
                return (
                  <section key={tool.id} data-tool={tool.id} className="border-b border-line">
                    <header className="sticky top-0 layer-handle flex items-center gap-2 border-b border-line bg-chrome px-3 py-2 font-semibold">
                      <ProviderIcon provider={tool.id} />
                      {tool.name}
                    </header>
                    {CATEGORIES.map((category) => {
                      const rows = owned.filter((u) => u.category === category);
                      if (!rows.length) return null;
                      return (
                        <Fragment key={category}>
                          <SectionLabel className="px-3 pt-3 pb-1">
                            {category} · {rows.length}
                          </SectionLabel>
                          {rows.map((unit) => {
                            const outcome = pickedOutcome(unit, picked);
                            const entry = lead(unit);
                            return (
                              <button
                                key={unit.id}
                                type="button"
                                data-unit={unit.id}
                                data-picked={outcome ?? ""}
                                className={cn("flex w-full flex-col items-stretch gap-0.5 px-3 py-1.5 text-left focus-ring", open === unit.id ? "cursor-bar bg-selected" : "hover:bg-hover")}
                                onClick={() => setOpen(unit.id)}
                              >
                                <span className="flex items-baseline gap-2">
                                  <span className="min-w-0 flex-1 truncate">{unit.name}</span>
                                  {compared && (
                                    <span data-chosen className={cn("shrink-0 text-xs font-semibold", outcome === "none" ? "text-danger" : outcome ? "text-accent" : "text-ink-faint")}>
                                      {outcome === "mixed" ? "Mixed" : outcome ? short[outcome] : unit.status === "same" ? "Same" : "Not chosen"}
                                    </span>
                                  )}
                                </span>
                                {compared && unit.status !== "same" && (
                                  <span className="truncate text-xs text-ink-muted">
                                    {unit.status === "blocked" ? "Cannot sync" : `${names.here}: ${held(entry, "here")} · ${names.there}: ${held(entry, "there")}`}
                                  </span>
                                )}
                              </button>
                            );
                          })}
                        </Fragment>
                      );
                    })}
                  </section>
                );
              })}
              {!shown.length && <p className="px-3 text-sm text-ink-muted">{busy ? "Comparing…" : word ? "Nothing matches." : "No differences."}</p>}
            </div>
            <div className="min-w-0 flex-1 overflow-y-auto scroll-thin">
              {opened ? (
                <>
                  <header className="flex items-baseline gap-2 border-b border-line px-3 py-2">
                    <span className="min-w-0 flex-1 truncate font-semibold">{opened.name}</span>
                    <span className="text-xs text-ink-muted">{opened.category}</span>
                  </header>
                  {compared && <Outcomes unit={opened} picked={picked} names={names} busy={busy} onChoose={(o) => choose(opened, o)} />}
                  {opened.entries
                    .filter((e) => filter === "all" || !compared || e.status !== "same" || opened.status === "same")
                    .map((e) => (
                      <EntryDetail key={e.key} entry={e} peer={compared ? peer : undefined} names={names} />
                    ))}
                </>
              ) : (
                <p className="px-3 py-2 text-sm text-ink-muted">Select an entry to compare it and to choose what both computers get.</p>
              )}
            </div>
          </>
        )}
      </div>
      <footer className="flex shrink-0 items-center gap-3 border-t border-line px-3 py-2.5">
        <span data-summary className={cn("min-w-0 flex-1 text-sm", deletes ? "text-danger" : "text-ink-muted")}>
          {compared
            ? chosen.length
              ? `${count("here")} · ${count("there")}. What is replaced or deleted is kept as a backup.`
              : "Nothing chosen yet."
            : `${found?.entries.length ?? 0} entries detected`}
        </span>
        <Button onClick={closeDialog}>Close</Button>
        <Button disabled={!compared || busy || !everything.size} onClick={() => apply(everything)}>
          Apply all ({changes(everything)})
        </Button>
        <Button variant="primary" disabled={!compared || busy || !chosen.length} onClick={() => apply(picked)}>
          Apply selected ({changes(picked)})
        </Button>
      </footer>
    </Dialog>
  );
}
