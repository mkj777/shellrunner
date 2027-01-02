import { CircleDot, GitPullRequest, ListTodo, Lock, MessageSquare, Plus } from "lucide";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { showChat, type Section } from "../../app/chat";
import { openSettings } from "../../app/commands";
import { useApp } from "../../app/store";
import { inspect, issueState, lookAt, setWork, toggleLabel, work } from "../../app/work";
import { folderName, type Companion } from "../../domain/chat";
import { areasOf, AUTOPILOT, belongs, issueBelongs, issuesFor, issueTopic, isArmed, isOver, pullNumber, pullsFor, shortName, START, topic, waitsForUser, workOn, type IssueFilter, type Item, type Place, type PullFilter, type WorkIssue } from "../../domain/work";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { ApproveButton, Actions, canApprove, checksText, DeviceTag, DiffStat, placeOf, StatusTag, TalkButton, when, WorkIcon, Wrong } from "./workParts";

const TITLES: Record<Exclude<Section, "chat">, string> = { tasks: "Tasks", pulls: "Pull requests", issues: "Issues" };
const SECTION_ICONS = { tasks: ListTodo, pulls: GitPullRequest, issues: CircleDot };
const SHOWN = 20;

/** The first rows of a long list, and the rest once it is asked for. */
function Long<T>({ list, children }: { list: T[]; children: (one: T) => ReactNode }) {
  const [all, setAll] = useState(false);
  return (
    <>
      {(all ? list : list.slice(0, SHOWN)).map(children)}
      {!all && list.length > SHOWN && (
        <button type="button" className="btn-sm btn-quiet more" onClick={() => setAll(true)}>
          Show {list.length - SHOWN} more
        </button>
      )}
    </>
  );
}

const Filters = <T extends string>({ all, on, pick, label }: { all: [T, string][]; on: T; pick: (to: T) => void; label: string }) => (
  <div className="filter-bar" role="group" aria-label={label}>
    {all.map(([id, text]) => (
      <button key={id} type="button" className={cn("filter-pill", on === id && "on")} aria-pressed={on === id} onClick={() => pick(id)}>
        {text}
      </button>
    ))}
  </div>
);

const Picture = ({ item }: { item: Item }) => {
  useEffect(() => void lookAt(item), [item.pull?.head]);
  const first = item.pull && work.details[item.pull.url]?.now?.pictures[0];
  return first ? <img className="card-art" src={first} alt="" loading="lazy" /> : null;
};

function TaskCard({ item, first, all }: { item: Item; first: boolean; all: boolean }) {
  const number = pullNumber(item);
  const { task } = item;
  return (
    <div className="task-card">
      <button type="button" className="task-card-hit" onClick={() => inspect(item.key)}>
        {first && <Picture item={item} />}
        <div className="task-card-body">
          <div className="row card-top">
            <span className="row">
              <StatusTag item={item} />
              {task?.model && <span className="chip lean">{task.model}</span>}
            </span>
            <span className="mono muted card-when">{when(item.at)}</span>
          </div>
          <div className="tc-title">{item.title}</div>
          {item.says && <div className="card-says">{item.says}</div>}
          <div className="tc-meta">
            {all && <span>{shortName(item.repository)}</span>}
            {number ? <span>PR #{number}</span> : task?.branch && <span>{task.branch}</span>}
            <DeviceTag item={item} />
            {!!task?.issues.length && <span>Closes {task.issues.map((n) => `#${n}`).join(", ")}</span>}
            <DiffStat of={item.pull} />
            {checksText(item) && <span>{checksText(item)}</span>}
          </div>
        </div>
      </button>
      <div className="task-card-foot">
        <Actions item={item} />
        <Wrong text={work.wrong[item.key]} />
      </div>
    </div>
  );
}

function WorkRow({ item, all, quick }: { item: Item; all: boolean; quick?: boolean }) {
  const number = pullNumber(item);
  return (
    <div className="pr-row">
      <span className="row-icon">
        <WorkIcon item={item} />
      </span>
      <button type="button" className="pr-main" onClick={() => inspect(item.key)}>
        <span className="pr-title">
          <span className="truncate">{item.title}</span>
          {!quick && item.task?.model && !isOver(item) && <span className="chip lean">{item.task.model}</span>}
        </span>
        <span className="pr-sub">
          <span>{number ? (all ? `${shortName(item.repository)}#${number}` : `#${number}`) : `${all ? `${shortName(item.repository)} ` : ""}${isOver(item) ? "No pull request" : "No PR yet"}`}</span>
          <DeviceTag item={item} />
          <DiffStat of={item.pull ?? item.merged} />
          {checksText(item) && <span>{checksText(item)}</span>}
          <span>{when(item.at)}</span>
        </span>
        <Wrong text={work.wrong[item.key]} />
      </button>
      {quick ? (
        <div className="pr-quick">
          {canApprove(item) && waitsForUser(item) ? (
            <ApproveButton item={item} small />
          ) : item.status === "question" ? (
            <button type="button" className="btn-xs btn-secondary" onClick={() => inspect(item.key)}>
              Answer
            </button>
          ) : (
            <StatusTag item={item} />
          )}
          <TalkButton about={topic(item)} repository={item.repository} folder={placeOf(item) ? undefined : item.task?.folder} small />
        </div>
      ) : (
        <StatusTag item={item} />
      )}
    </div>
  );
}

const None = ({ children }: { children: ReactNode }) => <p className="muted list-none-note">{children}</p>;

function Tasks({ items, name, all, owner }: { items: Item[]; name: string; all: boolean; owner?: Companion }) {
  const tasks = items.filter((i) => i.task);
  const open = tasks.filter((i) => !isOver(i));
  const waits = open.filter(waitsForUser);
  const runs = open.filter((i) => !waitsForUser(i));
  const over = tasks.filter(isOver);
  return (
    <>
      <div className="page-head">
        <div>
          <h2>{all ? "All tasks" : `${name} tasks`}</h2>
          <div className="page-sub">Background tasks run in lean terminals and file reports here{owner && !all ? ` without waking ${owner.name}` : ""}.</div>
        </div>
      </div>
      <div className="sec-label">Waiting on you ({waits.length})</div>
      {waits.length ? <Long list={waits}>{(i) => <TaskCard key={i.key} item={i} first={i === waits[0]} all={all} />}</Long> : <None>Nothing waiting on you.</None>}
      <div className="sec-label">Running ({runs.length})</div>
      <div className="list-table">{runs.length ? <Long list={runs}>{(i) => <WorkRow key={i.key} item={i} all={all} />}</Long> : <None>No tasks running.</None>}</div>
      {over.length > 0 && (
        <>
          <div className="sec-label">Completed ({over.length})</div>
          <div className="list-table">
            <Long list={over}>{(i) => <WorkRow key={i.key} item={i} all={all} />}</Long>
          </div>
        </>
      )}
    </>
  );
}

/** Why there may be nothing from GitHub, and who is logged in there. */
function GitHubLine({ scope }: { scope: string }) {
  const { state } = work;
  if (state?.error) return <div className="page-sub tone-warn">GitHub could not be asked: {state.error}</div>;
  return (
    <div className="page-sub">
      {state?.login && <span className="mono">@{state.login}</span>}
      <span>{state?.at ? scope : "Asking GitHub"}</span>
    </div>
  );
}

function Pulls({ items, name, all }: { items: Item[]; name: string; all: boolean }) {
  const count = (f: PullFilter) => pullsFor(items, f).length;
  const rows = pullsFor(items, work.pulls);
  return (
    <>
      <div className="page-head">
        <div>
          <h2>{all ? "All pull requests" : `${name} pull requests`}</h2>
          <GitHubLine scope={all ? "across all repositories" : `scoped to ${name}`} />
        </div>
      </div>
      <Filters
        label="Which pull requests"
        on={work.pulls}
        pick={(pulls) => setWork({ pulls })}
        all={[
          ["open", `Open (${count("open")})`],
          ["needs", `Needs you (${count("needs")})`],
          ["autopilot", "Autopilot"],
          ["merged", "Merged"],
        ]}
      />
      <div className="list-table">{rows.length ? <Long key={work.pulls} list={rows}>{(i) => <WorkRow key={i.key} item={i} all={all} quick />}</Long> : <None>No pull requests match this filter.</None>}</div>
    </>
  );
}

function IssueRow({ issue, all }: { issue: WorkIssue; all: boolean }) {
  const on = workOn(issue, work.items);
  const { busy, wrong } = issueState(issue);
  const label = (name: string, className: string) => {
    const has = issue.labels.includes(name);
    return (
      <button type="button" className={cn("lbl-toggle", has && className)} aria-pressed={has} disabled={busy || !issue.writes} title={issue.writes ? `${has ? "Take off" : "Set"} the label ${name}` : "You cannot set labels in this repository"} onClick={() => void toggleLabel(issue, name)}>
        {name}
      </button>
    );
  };
  return (
    <div className="issue-row">
      <span className="issue-num">#{issue.number}</span>
      <div className="issue-body">
        <button type="button" className="issue-title truncate" title="Open on GitHub" onClick={() => void openUrl(issue.url)}>
          {issue.title}
        </button>
        <div className="issue-meta">
          {all && <span className="mono">{shortName(issue.repo)}</span>}
          {areasOf(issue)
            .slice(0, 3)
            .map((a) => (
              <span key={a} className="chip mono">
                {a}
              </span>
            ))}
          {on?.task && <span className="status-tag st-running">{on.status === "question" ? "Lean task asks you" : waitsForUser(on) ? "Lean task is ready" : "Lean task active"}</span>}
          {issue.blockedBy.length > 0 && (
            <span className="blocked-tag">
              <Icon node={Lock} size={11} />
              Blocked by {issue.blockedBy.join(", ")}
            </span>
          )}
          {issue.pr && <span className="mono">PR #{issue.pr.number}</span>}
          <span className="mono">{when(issue.updated ?? 0)}</span>
        </div>
        <Wrong text={wrong} />
      </div>
      <div className="row issue-acts">
        {label(START, "start-on")}
        {label(AUTOPILOT, "auto-on")}
        <TalkButton about={issueTopic(issue)} repository={issue.repo} small />
      </div>
    </div>
  );
}

function Issues({ issues, name, all }: { issues: WorkIssue[]; name: string; all: boolean }) {
  const { host } = useApp();
  const count = (f: IssueFilter) => issuesFor(issues, work.items, f).length;
  const rows = issuesFor(issues, work.items, work.issues);
  const idle = !host!.settings.startIssues && issues.some(isArmed);
  return (
    <>
      <div className="page-head">
        <div>
          <h2>{all ? "All issues" : `${name} issues`}</h2>
          {work.state?.error ? (
            <GitHubLine scope="" />
          ) : (
            <div className="page-sub">
              <span>
                Toggle <code className="mono">start</code> to arm an issue for shellrunner or <code className="mono">autopilot</code> to merge without sight check.
              </span>
            </div>
          )}
        </div>
      </div>
      {idle && (
        <div className="notice-bar page-note">
          <span>Armed issues do not start, as Start issues is off on this computer.</span>
          <button type="button" className="btn-xs btn-secondary" onClick={() => openSettings()}>
            Settings
          </button>
        </div>
      )}
      <Filters
        label="Which issues"
        on={work.issues}
        pick={(issues) => setWork({ issues })}
        all={[
          ["all", `All (${count("all")})`],
          ["armed", `Armed start (${count("armed")})`],
          ["running", `Running (${count("running")})`],
          ["backlog", `Backlog (${count("backlog")})`],
        ]}
      />
      <div className="list-table">{rows.length ? <Long key={work.issues} list={rows}>{(i) => <IssueRow key={i.url} issue={i} all={all} />}</Long> : <None>No issues in this filter.</None>}</div>
    </>
  );
}

/** The tasks, pull requests or issues of the project in the column, or of all. */
export function WorkPage({ section, place, owner }: { section: Exclude<Section, "chat">; place?: Place; owner?: Companion }) {
  useApp();
  const all = work.scope === "all" || !place;
  const name = place ? folderName(place.path) : "";
  const items = useMemo(() => (all ? work.items : work.items.filter((i) => belongs(i, place!))), [work.items, all, place?.path, place?.repo]);
  const issues = (work.state?.issues ?? []).filter((i) => all || issueBelongs(i, place!));
  const total = section === "issues" ? (work.state?.issues.length ?? 0) : section === "pulls" ? (work.state?.pulls.length ?? 0) : work.items.filter((i) => i.task && !isOver(i)).length;
  const repo = place?.repo;
  return (
    <>
      <div className="chat-header">
        <span className="head-icon">
          <Icon node={SECTION_ICONS[section]} size={15} stroke={1.7} />
        </span>
        <div className="col grow">
          <div className="chat-header-title">
            <h2 className="truncate">{all ? "All projects" : name}</h2>
            <span className="role truncate">{TITLES[section]}</span>
          </div>
          {!all && <div className="chat-header-meta mono muted head-repo">{repo ?? place!.path}</div>}
        </div>
        {place && (
          <div className="scope-pills" role="group" aria-label="Which projects">
            <button type="button" className={cn(!all && "on")} aria-pressed={!all} onClick={() => setWork({ scope: "project" })}>
              {name}
            </button>
            <button type="button" className={cn(all && "on")} aria-pressed={all} onClick={() => setWork({ scope: "all" })}>
              All ({total})
            </button>
          </div>
        )}
        {section === "issues" && repo && (
          <button type="button" className="btn-sm btn-primary" onClick={() => setWork({ writes: repo })}>
            <Icon node={Plus} size={13} />
            New issue
          </button>
        )}
        {owner && (
          <button type="button" className="btn-sm btn-secondary" onClick={() => showChat(owner)}>
            <Icon node={MessageSquare} size={13} stroke={1.7} />
            Chat with {owner.name}
          </button>
        )}
      </div>
      <div className="canvas-page" key={section} tabIndex={-1}>
        <div className="canvas-inner">
          {!work.state ? <None>Reading the list…</None> : section === "tasks" ? <Tasks items={items} name={name} all={all} owner={owner} /> : section === "pulls" ? <Pulls items={items} name={name} all={all} /> : <Issues issues={issues} name={name} all={all} />}
        </div>
      </div>
    </>
  );
}
