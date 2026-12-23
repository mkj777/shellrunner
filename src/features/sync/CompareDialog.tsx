import { RefreshCw } from "lucide";
import { useCallback, useEffect, useRef, useState } from "react";
import { closeDialog, useApp } from "../../app/store";
import { actions, choices, choosable, effect, groupOf, KIND, oneSided, remark, state, units, why, type Group, type Outcome, type Unit } from "../../domain/setup";
import type { Comparison, Ignored, SyncNote } from "../../domain/types";
import { call } from "../../infra/host";
import { Button, IconButton } from "../../ui/Button";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { Choice } from "../../ui/Choice";
import { Checkbox } from "../../ui/Checkbox";
import { cn } from "../../ui/cn";
import { Dialog, DialogActions } from "../../ui/Dialog";
import { SectionLabel } from "../../ui/Parts";
import { Select } from "../../ui/Select";
import { TextField } from "../../ui/TextField";
import { EntryDetail, type Names } from "./EntryDetail";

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

const GROUPS: { id: Group; title: (there: string) => string; takes?: boolean }[] = [
  { id: "decide", title: () => "Needs your decision" },
  { id: "from", title: (there) => `From ${there}`, takes: true },
  { id: "to", title: (there) => `To ${there}`, takes: true },
  { id: "cannot", title: () => "Cannot sync" },
  { id: "same", title: () => "Identical" },
];

/** A unit's choices with the sentence that says what the chosen one does. */
function Decision({ unit, picked, there, busy, onChoose }: { unit: Unit; picked: Map<string, Outcome>; there: string; busy: boolean; onChoose: (o: Outcome | null) => void }) {
  const current = pickedOutcome(unit, picked);
  const options = choices(unit, there);
  return (
    <div className="flex flex-col gap-2 border-b border-line p-3">
      <Choice
        label={`What happens to ${unit.name}`}
        value={current === "mixed" ? null : current}
        onChange={onChoose}
        onClear={() => onChoose(null)}
        options={options.map((o) => ({ value: o.outcome, content: <span className="truncate">{o.label}</span>, disabled: busy || !o.possible, danger: o.outcome === "none" }))}
      />
      <p data-effect className={cn("m-0 text-sm", current === "none" ? "text-danger" : "text-ink-muted")}>
        {current === null ? "Stays as it is." : current === "mixed" ? "Its files have different choices." : effect(unit, current, there)}
      </p>
    </div>
  );
}

/** What differs between two setups and what to do about it; changes only what is chosen. */
export function CompareDialog({ first, connected }: { first?: string; connected?: string }) {
  const { host } = useApp();
  const peers = host?.peers ?? [];
  const [peer, setPeer] = useState(() => first ?? (peers.find((p) => p.online) ?? peers[0])?.id);
  const [found, setFound] = useState<Comparison | null>(null);
  const [picked, setPicked] = useState<Map<string, Outcome>>(new Map());
  const [open, setOpen] = useState<string | null>(null);
  const [identical, setIdentical] = useState(false);
  const [ignoredShown, setIgnoredShown] = useState(false);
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
  const all = units(found?.entries ?? []).sort((a, b) => a.tool.localeCompare(b.tool));
  const word = search.trim().toLowerCase();
  const matches = (text: string) => !word || text.toLowerCase().includes(word);
  const shown = all.filter((u) => matches(`${u.name} ${u.category} ${u.entries.map((e) => e.key).join(" ")}`));
  const ignored = (list: Ignored[]) => list.filter((i) => matches(`${i.name} ${i.place} ${i.reason}`));
  const sections = compared
    ? GROUPS.filter((g) => g.id !== "same" || identical).map((g) => ({ ...g, title: g.title(other), rows: shown.filter((u) => groupOf(u) === g.id) }))
    : [{ id: "found", title: "Found here", takes: false, rows: shown }];
  const listed = sections.flatMap((g) => g.rows);
  const opened = listed.find((u) => u.id === open) ?? listed[0];
  const left = (found?.ignored.length ?? 0) + (compared ? (found?.theirIgnored?.length ?? 0) : 0);
  const same = compared ? all.filter((u) => groupOf(u) === "same").length : 0;

  const choose = (unit: Unit, outcome: Outcome | null) => {
    const next = new Map(picked);
    unit.entries.forEach((e) => next.delete(e.key));
    if (outcome) unit.entries.filter((e) => choosable(e, outcome)).forEach((e) => next.set(e.key, outcome));
    setPicked(next);
  };
  const isPicked = (unit: Unit) => unit.entries.some((e) => picked.has(e.key));
  const isTaken = (unit: Unit) => isPicked(unit) && unit.entries.every((e) => (picked.get(e.key) ?? null) === (e.status === "blocked" ? null : oneSided(e)));
  const take = (list: Unit[], on: boolean) => {
    const next = new Map(picked);
    for (const e of list.flatMap((u) => u.entries)) {
      const way = oneSided(e);
      next.delete(e.key);
      if (on && way) next.set(e.key, way);
    }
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
  for (const unit of all.filter((u) => ["from", "to"].includes(groupOf(u)) && !isPicked(u)))
    for (const e of unit.entries) {
      const way = oneSided(e);
      if (way) everything.set(e.key, way);
    }
  const changes = (choices: Map<string, Outcome>) => all.filter((u) => u.entries.some((e) => choices.has(e.key))).length;
  const deletes = total.here.deleted + total.there.deleted;
  const overwrites = chosen.some((e) => Object.values(actions(e, picked.get(e.key)!)).includes("replaced"));
  const summary = !compared
    ? `${found?.entries.length ?? 0} entries detected`
    : chosen.length
      ? `${count("here")} · ${count("there")}${deletes || overwrites ? ". Backups are kept." : ""}`
      : "Nothing selected.";

  const row = (unit: Unit, takes: boolean) => {
    const outcome = pickedOutcome(unit, picked);
    const chosenLabel = outcome === "mixed" ? "Mixed" : choices(unit, other).find((o) => o.outcome === outcome)?.label;
    return (
      <div key={unit.id} data-unit={unit.id} className={cn("flex items-center gap-2 pl-3", opened?.id === unit.id ? "cursor-bar bg-selected" : "hover:bg-hover")}>
        {takes ? (
          <Checkbox label={`Take ${unit.name}`} checked={isTaken(unit)} mixed={isPicked(unit) && !isTaken(unit)} disabled={busy} onChange={() => take([unit], !isTaken(unit))} />
        ) : (
          <span className="w-4 shrink-0" />
        )}
        <button type="button" className="flex h-8 min-w-0 flex-1 items-center gap-2 pr-3 text-left focus-ring" onClick={() => setOpen(unit.id)}>
          <ProviderIcon provider={unit.tool} size={12} />
          <span className="min-w-0 truncate">{unit.name}</span>
          <span className="shrink-0 text-xs text-ink-faint">{KIND[unit.category]}</span>
          <span className="flex-1" />
          {chosenLabel ? (
            <span data-chosen className={cn("max-w-[45%] truncate text-xs font-semibold", outcome === "none" ? "text-danger" : "text-accent")}>
              {chosenLabel}
            </span>
          ) : (
            compared && <span className="max-w-[45%] truncate text-xs text-ink-muted">{state(unit, other)}</span>
          )}
        </button>
      </div>
    );
  };

  return (
    <Dialog title={peer ? `Compare with ${other}` : "Setup on this computer"} onClose={closeDialog} className="h-[min(52rem,calc(100vh-4rem))] w-[min(72rem,calc(100vw-4rem))]">
      <div className="flex shrink-0 items-center gap-3 border-b border-line px-3 py-2">
        {peers.length > 1 && <Select label="Compare with" value={peer!} options={peers.map((p) => ({ value: p.id, text: p.name }))} onChange={setPeer} />}
        <TextField aria-label="Search setup" className="min-w-0 flex-1" placeholder="Search" value={search} onChange={(e) => setSearch(e.currentTarget.value)} />
        <IconButton label="Compare again" icon={RefreshCw} onClick={load} />
      </div>
      {connected && (
        <p data-connected className="m-0 shrink-0 border-b border-line px-3 py-1.5 text-sm text-ok">
          Connected to {connected}. Nothing is copied until you choose it.
        </p>
      )}
      {error && <p className="m-0 shrink-0 border-b border-line px-3 py-1.5 text-sm text-danger">{error}</p>}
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
        {ignoredShown ? (
          <div className="min-w-0 flex-1 overflow-y-auto scroll-thin">
            <div className="p-2">
              <Button variant="quiet" size="sm" onClick={() => setIgnoredShown(false)}>
                Back
              </Button>
            </div>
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
            <div className="flex w-[27rem] shrink-0 flex-col border-r border-line">
              <div className="min-h-0 flex-1 overflow-y-auto scroll-thin">
                {sections
                  .filter((g) => g.rows.length)
                  .map((g) => (
                    <section key={g.id} data-group={g.id} className="border-b border-line pb-1">
                      <header className="sticky top-0 layer-handle flex h-8 items-center gap-2 bg-chrome pl-3">
                        {g.takes ? (
                          <Checkbox
                            label={`Take all of ${g.title}`}
                            checked={g.rows.every(isTaken)}
                            mixed={!g.rows.every(isTaken) && g.rows.some(isPicked)}
                            disabled={busy}
                            onChange={() => take(g.rows, !g.rows.every(isTaken))}
                          />
                        ) : (
                          <span className="w-4 shrink-0" />
                        )}
                        <SectionLabel>
                          {g.title} · {g.rows.length}
                        </SectionLabel>
                      </header>
                      {g.rows.map((unit) => row(unit, !!g.takes))}
                    </section>
                  ))}
                {!listed.length && <p className="px-3 text-sm text-ink-muted">{busy ? "Comparing…" : word ? "Nothing matches." : "No differences."}</p>}
              </div>
              <div className="flex shrink-0 gap-1 border-t border-line p-1.5">
                {same > 0 && (
                  <Button variant="quiet" size="sm" onClick={() => setIdentical(!identical)}>
                    {identical ? "Hide" : "Show"} identical ({same})
                  </Button>
                )}
                <Button variant="quiet" size="sm" onClick={() => setIgnoredShown(true)}>
                  Not synced{left > 0 && ` (${left})`}
                </Button>
              </div>
            </div>
            <div data-detail={opened?.id} className="min-w-0 flex-1 overflow-y-auto scroll-thin">
              {opened && (
                <>
                  <header className="border-b border-line px-3 py-2">
                    <div className="flex items-baseline gap-2">
                      <span className="min-w-0 truncate font-semibold">{opened.name}</span>
                      <span className="text-xs text-ink-faint">{KIND[opened.category]}</span>
                    </div>
                    {compared && (
                      <div data-why className="text-sm text-ink-muted">
                        {why(opened, other)}
                      </div>
                    )}
                  </header>
                  {compared && groupOf(opened) !== "same" && <Decision unit={opened} picked={picked} there={other} busy={busy} onChoose={(o) => choose(opened, o)} />}
                  {opened.entries
                    .filter((e) => !compared || e.status !== "same" || groupOf(opened) === "same")
                    .map((e) => (
                      <EntryDetail
                        key={e.key}
                        entry={e}
                        peer={compared ? peer : undefined}
                        names={names}
                        title={opened.entries.length > 1 ? e.key.split("/").slice(3).join("/") || e.key : undefined}
                        note={compared ? remark(opened, e, other) : (e.reason ?? "")}
                      />
                    ))}
                </>
              )}
            </div>
          </>
        )}
      </div>
      <footer className="shrink-0 border-t border-line pt-3">
        <p data-summary className={cn("mx-5 mt-0 mb-2 text-sm", deletes ? "text-danger" : "text-ink-muted")}>
          {summary}
        </p>
        <DialogActions>
          <Button onClick={closeDialog}>Close</Button>
          <Button disabled={!compared || busy || !everything.size} onClick={() => apply(everything)}>
            Apply all ({changes(everything)})
          </Button>
          <Button variant="primary" disabled={!compared || busy || !chosen.length} onClick={() => apply(picked)}>
            Apply selected ({changes(picked)})
          </Button>
        </DialogActions>
      </footer>
    </Dialog>
  );
}
