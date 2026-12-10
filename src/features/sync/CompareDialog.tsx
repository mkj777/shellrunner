import { RefreshCw } from "lucide";
import { Fragment, useCallback, useEffect, useState } from "react";
import { closeDialog, useApp } from "../../app/store";
import { CATEGORIES, statusText, suggested, takeable, units, type Status, type Unit } from "../../domain/setup";
import type { Comparison, Ignored, SyncNote } from "../../domain/types";
import { call } from "../../infra/host";
import { Button, IconButton } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Choice } from "../../ui/Choice";
import { cn } from "../../ui/cn";
import { Dialog } from "../../ui/Dialog";
import { SectionLabel } from "../../ui/Parts";
import { Select } from "../../ui/Select";
import { TextField } from "../../ui/TextField";
import { EntryDetail } from "./EntryDetail";

type Filter = "different" | "all" | "ignored";

const TONE: Record<Status, string> = {
  new: "text-ok",
  newer: "text-ok",
  removed: "text-danger",
  conflict: "text-warn",
  here: "text-ink-muted",
  blocked: "text-warn",
  same: "text-ink-faint",
};

function unitStatus(unit: Unit): string {
  const entry = unit.entries.find((e) => e.status === unit.status)!;
  return statusText(entry);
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

/** Both setups next to each other; copies only what is selected. */
export function CompareDialog({ first, connected }: { first?: string; connected?: string }) {
  const { host } = useApp();
  const peers = host?.peers ?? [];
  const [peer, setPeer] = useState(() => first ?? (peers.find((p) => p.online) ?? peers[0])?.id);
  const [found, setFound] = useState<Comparison | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("different");
  const [search, setSearch] = useState("");
  const [error, setError] = useState("");
  const [skipped, setSkipped] = useState<SyncNote[]>([]);
  const [busy, setBusy] = useState(true);
  const name = peers.find((p) => p.id === peer)?.name;

  const load = useCallback(async () => {
    setBusy(true);
    setError("");
    try {
      const next = await call<Comparison>("sync.compare", { peer }).catch(async (e) => {
        setError(String(e));
        return call<Comparison>("sync.compare", {});
      });
      if (next.error) setError(next.error);
      setFound(next);
      setPicked(new Set(next.entries.filter(suggested).map((e) => e.key)));
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  }, [peer]);
  useEffect(() => {
    setSkipped([]);
    load();
  }, [load]);

  const compared = !!peer && !!found && !error;
  const all = units(found?.entries ?? []);
  const word = search.trim().toLowerCase();
  const matches = (text: string) => !word || text.toLowerCase().includes(word);
  const shown = all.filter((u) => (filter === "all" || !compared || u.status !== "same") && matches(`${u.name} ${u.category} ${u.entries.map((e) => e.key).join(" ")}`));
  const ignored = (list: Ignored[]) => list.filter((i) => matches(`${i.name} ${i.place} ${i.reason}`));
  const opened = all.find((u) => u.id === open);

  const pick = (keys: string[], on: boolean) => {
    const next = new Set(picked);
    keys.forEach((k) => (on ? next.add(k) : next.delete(k)));
    setPicked(next);
  };
  const apply = async () => {
    setBusy(true);
    setError("");
    try {
      const report = await call<{ skipped: SyncNote[] }>("sync.apply", { peer, entries: found!.entries.filter((e) => picked.has(e.key)) });
      await load();
      setSkipped(report.skipped);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <Dialog title="Compare setup" onClose={closeDialog} className="h-160 w-240">
      <div className="flex shrink-0 items-center gap-3 border-b border-line px-3 py-2">
        {peers.length > 1 && <Select label="Computer" value={peer!} options={peers.map((p) => ({ value: p.id, text: p.name }))} onChange={setPeer} />}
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
      {connected && <p data-connected className="m-0 shrink-0 border-b border-line px-3 py-1.5 text-sm text-ok">Connected to {connected}. Nothing is copied until you pick it.</p>}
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
                <IgnoredList title={`Found on ${name}, stays there`} list={ignored(found!.theirIgnored)} />
              ) : (
                <p className="px-3 text-sm text-ink-muted">{name} does not report this yet. Update shellrunner there.</p>
              ))}
            <p className="px-3 text-sm text-ink-muted">Logins, history, hooks, the status line and other settings are never synced.</p>
          </div>
        ) : (
          <>
            <div className="w-96 shrink-0 overflow-y-auto border-r border-line scroll-thin">
              {CATEGORIES.map((category) => {
                const rows = shown.filter((u) => u.category === category);
                if (!rows.length) return null;
                return (
                  <Fragment key={category}>
                    <SectionLabel className="px-3 pt-3 pb-1">
                      {category} · {rows.length}
                    </SectionLabel>
                    {rows.map((unit) => {
                      const can = unit.entries.filter(takeable).map((e) => e.key);
                      const on = can.filter((k) => picked.has(k)).length;
                      return (
                        <div key={unit.id} data-unit={unit.id} className={cn("flex h-8 items-center gap-2.5 pl-3", open === unit.id ? "cursor-bar bg-selected" : "hover:bg-hover")}>
                          {compared && <Checkbox label={`Sync ${unit.name}`} checked={can.length > 0 && on === can.length} mixed={on > 0 && on < can.length} disabled={!can.length} onChange={(v) => pick(can, v)} />}
                          <button type="button" className="flex h-full min-w-0 flex-1 items-center gap-2 pr-3 text-left focus-ring" onClick={() => setOpen(unit.id)}>
                            <span className="min-w-0 flex-1 truncate">{unit.name}</span>
                            {compared && <span className={cn("shrink-0 text-xs", TONE[unit.status])}>{unitStatus(unit)}</span>}
                          </button>
                        </div>
                      );
                    })}
                  </Fragment>
                );
              })}
              {!shown.length && <p className="px-3 text-sm text-ink-muted">{busy ? "Comparing…" : word ? "Nothing matches." : "No differences."}</p>}
            </div>
            <div className="min-w-0 flex-1 overflow-y-auto scroll-thin">
              {opened ? (
                opened.entries.filter((e) => filter === "all" || !compared || e.status !== "same").map((e) => <EntryDetail key={e.key} entry={e} peer={compared ? peer : undefined} />)
              ) : (
                <p className="px-3 text-sm text-ink-muted">Select an entry to see it.</p>
              )}
            </div>
          </>
        )}
      </div>
      <footer className="flex shrink-0 items-center gap-3 border-t border-line px-3 py-2.5">
        <span className="min-w-0 flex-1 text-sm text-ink-muted">{compared ? `Copies from ${name} to this computer. What is replaced is kept.` : `${found?.entries.length ?? 0} entries detected`}</span>
        <Button onClick={closeDialog}>Close</Button>
        <Button variant="primary" disabled={!compared || busy || !picked.size} onClick={apply}>
          Sync selected ({picked.size})
        </Button>
      </footer>
    </Dialog>
  );
}
