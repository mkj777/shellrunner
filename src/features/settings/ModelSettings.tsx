import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronRight, Plus, RefreshCw, SquarePen, Undo2 } from "lucide";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { showError } from "../../app/store";
import { bestPick, effortFor, pickPlace, shortDate, type ModelGuide, type ModelInfo, type ModelPick, type ModelProvider, type ModelSource, type ModelTask } from "../../domain/models";
import { call } from "../../infra/host";
import { Button, IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { SectionLabel, Warning } from "../../ui/Parts";
import { Select } from "../../ui/Select";
import { TextField } from "../../ui/TextField";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";

const NEW = "new";
const KIND = { independent: "Independent", vendor: "Vendor", experience: "Experience" };
const failed = (e: unknown) => showError(String(e));

const Tag = ({ children, accent }: { children: string; accent?: boolean }) => (
  <span className={cn("rounded-xs border px-1.5 font-mono text-micro whitespace-nowrap", accent ? "border-accent text-accent" : "border-line-strong text-ink-muted")}>{children}</span>
);

const Chip = ({ provider, name, effort, dim }: { provider: ModelProvider; name: string; effort?: string; dim?: boolean }) => (
  <span className={cn("flex min-w-0 items-center gap-2", dim && "opacity-55")}>
    <ProviderIcon provider={provider} size={14} />
    <span className="whitespace-nowrap">{name}</span>
    {effort && <span className="font-mono text-xs text-ink-muted">{effort}</span>}
  </span>
);

const PickChip = ({ pick }: { pick: ModelPick }) => <Chip provider={pick.provider} name={pick.name} effort={pick.effort} dim={!!pick.blocked} />;

const Sources = ({ sources }: { sources: ModelSource[] }) => (
  <ul className="m-0 flex min-w-0 flex-1 list-none flex-col gap-1 p-0 text-sm text-ink-muted">
    {sources.map((s) => (
      <li key={s.name} className="flex items-center gap-2">
        <Tag>{KIND[s.kind]}</Tag>
        {s.url ? (
          <button type="button" onClick={() => void openUrl(s.url!)} className="min-w-0 truncate rounded-xs text-left underline decoration-line-strong underline-offset-2 hover:text-ink focus-ring">
            {s.name}
          </button>
        ) : (
          <span className="min-w-0 truncate">{s.name}</span>
        )}
        <span className="whitespace-nowrap">{shortDate(s.date)}</span>
      </li>
    ))}
  </ul>
);

/** A line that opens to what is behind it. */
function Row({ id, name, side, open, onToggle, children }: { id: string; name: ReactNode; side: ReactNode; open: boolean; onToggle: () => void; children: ReactNode }) {
  return (
    <div data-model-row={id}>
      <button type="button" aria-expanded={open} onClick={onToggle} className="flex min-h-9 w-full items-center gap-2 text-left hover:bg-hover focus-ring">
        <Icon node={ChevronRight} size={14} className={cn("shrink-0 text-ink-muted", open && "rotate-90")} />
        <span className="flex min-w-0 flex-1 items-center gap-2">{name}</span>
        {side}
      </button>
      {open && <div className="pb-3 pl-5.5">{children}</div>}
    </div>
  );
}

/** Chooses a model for a task, or adds a task of the user's own. */
function Change({ task, models, onSave, onCancel }: { task: ModelTask | null; models: ModelInfo[]; onSave: (own: object) => void; onCancel: () => void }) {
  const from = models.find((m) => m.id === task?.own?.model) ?? models.find((m) => m.id === (task && bestPick(task.picks)?.model)) ?? models.find((m) => !m.blocked) ?? models[0];
  const wanted = (task?.own?.model === from.id ? task.own.effort : task?.picks.find((p) => p.model === from.id)?.effort) ?? "medium";
  const [name, setName] = useState(task?.name ?? "");
  const [model, setModel] = useState(from.id);
  const [effort, setEffort] = useState(effortFor(from.efforts, wanted));
  const [note, setNote] = useState(task?.own?.note ?? "");
  const selected = models.find((m) => m.id === model);
  const efforts = selected?.efforts ?? [];
  const named = !task || task.added;
  const choose = (id: string) => {
    setModel(id);
    setEffort(effortFor(models.find((m) => m.id === id)!.efforts, effort));
  };
  return (
    <form
      data-model-change
      className="mt-2 flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        onSave({ task: task?.id ?? "", name, model, effort, note });
      }}
    >
      {named && <TextField aria-label="Name of the task" placeholder="Task, e.g. Release notes" maxLength={40} value={name} onValueChange={setName} autoFocus />}
      <div className="flex gap-2">
        <Select label="Model" value={model} options={models.map((m) => ({ value: m.id, text: m.blocked ? `${m.name} – ${m.blocked}` : m.name }))} onChange={choose} />
        {efforts.length > 0 && <Select label="Effort" value={effort} options={efforts.map((e) => ({ value: e, text: e }))} onChange={setEffort} />}
      </div>
      <TextField aria-label="Note" placeholder="Note, optional" maxLength={200} value={note} onValueChange={setNote} />
      <div className="flex gap-2">
        <Button type="submit" size="sm" variant="primary" disabled={!selected || (named && !name.trim())}>
          Save
        </Button>
        <Button size="sm" onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

/** Which model suits which task on the accounts here, with the user's own changes. */
export function ModelSettings() {
  const [guide, setGuide] = useState<ModelGuide | null>(null);
  const [problem, setProblem] = useState("");
  const [open, setOpen] = useState("");
  const [changing, setChanging] = useState("");
  const latest = useRef(0);
  const read = useCallback(async () => {
    const request = ++latest.current;
    try {
      const current = await call<ModelGuide>("models.get");
      if (request === latest.current) setGuide(current);
    } catch (e) {
      if (request === latest.current) setProblem(String(e));
    }
  }, []);
  useEffect(() => void read(), [read]);
  const loading = guide?.loading ?? false;
  useEffect(() => {
    const again = setInterval(read, loading ? 500 : 5_000);
    return () => clearInterval(again);
  }, [loading, read]);
  if (!guide) return problem ? <Warning>{problem}</Warning> : null;

  const toggle = (id: string) => {
    setChanging("");
    setOpen(open === id ? "" : id);
  };
  const own = (params: object) =>
    call("models.own", params).then(() => {
      setChanging("");
      return read();
    }, failed);
  const refresh = () => call("models.refresh").then(read, failed);

  return (
    <div data-models className="py-1">
      <div className="flex items-center justify-between gap-3 pb-2">
        <p className="m-0 text-ink-muted">What suits which task, on your accounts.</p>
        <span className="flex items-center gap-1 text-sm whitespace-nowrap text-ink-muted">
          As of {shortDate(guide.updated)}
          <IconButton label="Refresh models and accounts" icon={RefreshCw} size="sm" disabled={loading} onClick={refresh} />
        </span>
      </div>
      {guide.old && <Warning>This state is more than 60 days old. Newer models may be missing.</Warning>}
      {guide.error && <Warning>No newer state could be read: {guide.error}. This is the last known one.</Warning>}
      <div className="divide-y divide-line border-y border-line">
        {guide.tasks.map((task) => {
          const best = bestPick(task.picks);
          const side = <span className="w-56 shrink-0">{best ? <PickChip pick={best} /> : <span className="text-ink-muted">Most room</span>}</span>;
          const name = (
            <>
              <span className="truncate">{task.name}</span>
              {task.own && <Tag accent>Yours</Tag>}
            </>
          );
          return (
            <Row key={task.id} id={task.id} name={name} side={side} open={open === task.id} onToggle={() => toggle(task.id)}>
              {task.lost && <Warning>{task.lost}</Warning>}
              {task.own?.note && <p className="m-0 mb-2 text-sm">{task.own.note}</p>}
              {task.why && <p className="m-0 mb-2 text-sm text-ink-secondary">{task.why}</p>}
              {task.picks.map((p) => (
                <div key={p.model} className="flex min-h-7 items-center gap-3 text-sm">
                  <span className="w-60 shrink-0">
                    <PickChip pick={p} />
                  </span>
                  <span className="min-w-0 flex-1 truncate text-ink-muted">{pickPlace(p)}</span>
                  {p.own && <Tag accent>Yours</Tag>}
                </div>
              ))}
              {changing === task.id ? (
                <Change task={task} models={guide.models} onSave={own} onCancel={() => setChanging("")} />
              ) : (
                <div className="mt-2 flex flex-wrap items-center justify-end gap-2">
                  <div className="w-full">
                    <Sources sources={task.sources} />
                  </div>
                  {task.own && (
                    <Button size="sm" variant="quiet" onClick={() => own({ task: task.id, remove: true })}>
                      <Icon node={Undo2} size={13} />
                      {task.added ? "Remove" : "Undo my change"}
                    </Button>
                  )}
                  <Button size="sm" variant="quiet" onClick={() => setChanging(task.id)}>
                    <Icon node={SquarePen} size={13} />
                    Change for me
                  </Button>
                </div>
              )}
            </Row>
          );
        })}
      </div>
      <div className="pt-2">
        {changing === NEW ? (
          <Change task={null} models={guide.models} onSave={own} onCancel={() => setChanging("")} />
        ) : (
          <Button
            size="sm"
            variant="quiet"
            onClick={() => {
              setOpen("");
              setChanging(NEW);
            }}
          >
            <Icon node={Plus} size={13} />
            Add a task
          </Button>
        )}
      </div>
      <SectionLabel className="mt-5 mb-2">Providers and their models</SectionLabel>
      <div className="divide-y divide-line border-y border-line">
        {guide.providers.map((p) => {
          const name = <Chip provider={p.id} name={p.name} />;
          return (
            <Row key={p.id} id={p.id} name={name} side={null} open={open === p.id} onToggle={() => toggle(p.id)}>
              <p className="m-0 mb-2 text-sm text-ink-secondary">{p.best}</p>
              {guide.models
                .filter((m) => m.provider === p.id)
                .map((m) => (
                  <div key={m.id} className="mb-3 text-sm">
                    <div className="flex items-center gap-2">
                      <span className="font-semibold">{m.name}</span>
                      {m.cli && <span className="font-mono text-xs text-ink-muted select-text">{m.cli}</span>}
                      {m.blocked && <span className="text-ink-muted">{m.blocked}</span>}
                    </div>
                    <p className="m-0 text-ink-secondary">Good for: {m.good}.</p>
                    {m.bad && <p className="m-0 text-ink-secondary">Not for: {m.bad}.</p>}
                    <p className="m-0 mb-1 text-ink-muted">{[m.effort, m.usage].filter(Boolean).join(" ")}</p>
                    <Sources sources={m.sources} />
                  </div>
                ))}
              {p.plans.map((plan) => (
                <p key={plan.name} className="m-0 text-sm text-ink-secondary">
                  <span className="text-ink">{plan.name}:</span> {plan.has}
                </p>
              ))}
              <div className="mt-2">
                <Sources sources={p.sources} />
              </div>
            </Row>
          );
        })}
      </div>
    </div>
  );
}
