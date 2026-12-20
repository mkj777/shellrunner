import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown, ChevronRight, ExternalLink, LayoutPanelTop } from "lucide";
import { useState } from "react";
import { activate, request, reveal } from "../../app/commands";
import { openMenu, useApp } from "../../app/store";
import { cut, groups, NARROW, runsOn, toneOf } from "../../domain/tasks";
import { placeOf } from "../../domain/layout";
import type { TaskRow } from "../../domain/types";
import { Button } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { SectionLabel, StatusDot } from "../../ui/Parts";
import { TextField } from "../../ui/TextField";

const ROW = "flex h-control-sm w-full items-center gap-2 pr-2 pl-3 text-left text-xs focus-ring hover:bg-hover";

function Answer({ task }: { task: TaskRow }) {
  const [text, setText] = useState("");
  const send = (answer: string) => answer.trim() && request("tasks.answer", { args: { task: task.id, answer: answer.trim() } });
  const question = task.question;
  if (!question) return null;
  return (
    <div data-task-question className="flex flex-col gap-1.5 pt-1">
      <p className="m-0 text-xs [overflow-wrap:anywhere] select-text">{question.text}</p>
      {!["approval", "gh", "pull request"].includes(question.kind) && (
        <>
          <div className="flex flex-wrap gap-1.5">
            {question.options.map((option) => (
              <Button key={option} size="sm" onClick={() => send(option)}>
                {option}
              </Button>
            ))}
          </div>
          <TextField
            className="h-control-sm"
            placeholder="Answer"
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                send(text);
                setText("");
              }
            }}
          />
        </>
      )}
      {question.kind === "pull request" && (
        <div className="flex flex-wrap gap-1.5">
          <Button size="sm" variant="primary" onClick={() => send("merge")}>
            Merge
          </Button>
        </div>
      )}
    </div>
  );
}

function Result({ task }: { task: TaskRow }) {
  const r = task.result;
  const line = (label: string, body: string) =>
    body && (
      <p className="m-0 text-xs [overflow-wrap:anywhere] select-text">
        <span className="text-ink-muted">{label} </span>
        {body}
      </p>
    );
  return (
    <div data-task-result className="flex flex-col gap-1 pt-1">
      {task.tookOver && <p className="m-0 text-xs text-ink-muted">Opus took over after two reviews with a blocker.</p>}
      {r ? (
        <>
          {line("", r.summary)}
          {line("Decided", r.decided)}
          {line("Verified", r.verified)}
        </>
      ) : (
        line("", task.note ?? task.error ?? "No result.")
      )}
      <div className="flex flex-wrap gap-1.5 pt-0.5">
        {task.link && (
          <Button size="sm" onClick={() => openUrl(task.link!)}>
            <Icon node={ExternalLink} size={12} />
            Pull request
          </Button>
        )}
        {(task.tab || task.conversation) && (
          <Button
            size="sm"
            onClick={async () => {
              const opened = await request<{ tab: string }>("tasks.open", { task: task.id });
              if (opened?.tab) reveal({ tab: opened.tab });
            }}
          >
            Open conversation
          </Button>
        )}
      </div>
    </div>
  );
}

function Task({ task, open, onToggle, narrow }: { task: TaskRow; open: boolean; onToggle: () => void; narrow: boolean }) {
  const { host, place } = useApp();
  const here = task.tab ? placeOf(host, task.tab)?.ws.id : undefined;
  const running = task.state === "working" || task.state === "checking";
  const click = () => {
    if (running && task.tab) return reveal({ tab: task.tab });
    onToggle();
  };
  return (
    <div data-task={task.id} data-state={task.state}>
      <button
        type="button"
        aria-expanded={running && task.tab ? undefined : open}
        data-active={here && here === place.active ? true : undefined}
        className={cn(ROW, here && here === place.active && "cursor-bar bg-selected font-medium")}
        onClick={click}
        onContextMenu={(e) => {
          if (!task.tab) return;
          e.preventDefault();
          e.stopPropagation();
          openMenu([{ text: "Make workspace", icon: LayoutPanelTop, action: () => request("tasks.workspace", { task: task.id }).then(() => here && activate(here)) }]);
        }}
      >
        <StatusDot tone={toneOf(task)} />
        <span className="min-w-0 flex-1 truncate">{task.title}</span>
        {!narrow && <span className="max-w-[40%] shrink-0 truncate font-mono text-micro text-ink-muted">{task.project}</span>}
      </button>
      {open && (
        <div className="px-3 pb-2 pl-6">
          <p className="m-0 font-mono text-micro text-ink-muted">{runsOn(task)}</p>
          {task.state === "needs you" ? <Answer task={task} /> : <Result task={task} />}
        </div>
      )}
    </div>
  );
}

/** What was handed out: the open tasks one line each, the finished ones folded into one line. */
export function TaskList() {
  const { host, place } = useApp();
  const [views, setViews] = useState<Record<string, boolean>>({});
  const [doneShown, setDoneShown] = useState(false);
  const [allOpen, setAllOpen] = useState(false);
  const [allDone, setAllDone] = useState(false);
  const tasks = host?.tasks ?? [];
  if (!tasks.length) return null;
  const narrow = place.sidebarWidth < NARROW;
  const { open, done } = groups(tasks);
  const unfolded = (task: TaskRow) => views[task.id] ?? task.state === "needs you";
  const row = (task: TaskRow) => <Task key={task.id} task={task} narrow={narrow} open={unfolded(task)} onToggle={() => setViews((was) => ({ ...was, [task.id]: !unfolded(task) }))} />;
  const first = cut(open, allOpen);
  const rest = cut(done, allDone);
  return (
    <section data-task-list aria-label="Tasks" className="max-h-[45%] shrink-0 overflow-y-auto border-b border-line pb-1 select-none scroll-thin">
      <SectionLabel className="px-3 pt-2.5 pb-1">Tasks</SectionLabel>
      {first.shown.map(row)}
      {first.more > 0 && (
        <button type="button" data-more className={cn(ROW, "text-ink-muted")} onClick={() => setAllOpen(true)}>
          + {first.more} more
        </button>
      )}
      {done.length > 0 && (
        <>
          <button type="button" data-done-line aria-expanded={doneShown} className={cn(ROW, "text-ink-muted")} onClick={() => setDoneShown((s) => !s)}>
            <Icon node={doneShown ? ChevronDown : ChevronRight} size={12} />
            <span>{done.length} done</span>
          </button>
          {doneShown && rest.shown.map(row)}
          {doneShown && rest.more > 0 && (
            <button type="button" data-more className={cn(ROW, "text-ink-muted")} onClick={() => setAllDone(true)}>
              + {rest.more} more
            </button>
          )}
        </>
      )}
    </section>
  );
}
