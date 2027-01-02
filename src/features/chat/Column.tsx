import { CircleDot, GitPullRequest, ListTodo, MessageSquare, Plus } from "lucide";
import { chats, companions, dock, quickStart, showChat, shownChat, showSection, type Section } from "../../app/chat";
import { useApp } from "../../app/store";
import { inspect, work } from "../../app/work";
import { folderName, projectsOf, sameFolder, type Companion, type Project } from "../../domain/chat";
import { since } from "../../domain/limits";
import { belongs, isOver, issueBelongs, pullNumber, pullsFor, waitsForUser, type Item } from "../../domain/work";
import { SystemMark } from "../../ui/brand/SystemMark";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";
import { LimitsBand, LoadStrip } from "./Meters";
import { placeOf, WorkIcon } from "./workParts";

const LISTED = 8;

function ChatRow({ chat, selected }: { chat: Companion; selected: boolean }) {
  const { host } = useApp();
  const tab = chat.tab ? host!.tabs[chat.tab] : undefined;
  return (
    <div className={cn("chat-row", selected && "selected")}>
      <button type="button" className="chat-hit" aria-current={selected} onClick={() => showChat(chat)}>
        <Figure shape={chat.shape} color={chat.color} size={22} />
        <span className="chat-copy">
          <span className="chat-name truncate">{chat.name}</span>
          <span className="chat-sub truncate">{chat.role}</span>
        </span>
      </button>
      {tab?.waiting ? <i className="chat-waits" title="Waits for you" /> : tab?.busy ? <i className="chat-runs" title="Is working" /> : <span className="chat-time">{since(chat.used * 1000)}</span>}
    </div>
  );
}

function Nav({ to, icon, label, n, tone }: { to: Section; icon: typeof ListTodo; label: string; n: number; tone?: string }) {
  const on = chats.section === to;
  return (
    <button type="button" className={cn("nav-item", on && "active")} aria-current={on} onClick={() => showSection(to)}>
      <Icon node={icon} size={14} stroke={1.7} />
      <span>{label}</span>
      <span className="nav-meta">
        <span className={cn("pill-count", tone ?? (!n && "zero"))}>{n}</span>
      </span>
    </button>
  );
}

const toneOf = (items: Item[]) => (items.some((i) => i.status === "question") ? "warn" : items.some(waitsForUser) ? "attn" : undefined);

function TaskLine({ item, marks }: { item: Item; marks: boolean }) {
  const { host } = useApp();
  const number = pullNumber(item);
  const at = placeOf(item);
  const system = at ? at.system : host!.system;
  return (
    <button type="button" className="inline-task-btn" title={`${item.title}${at ? ` (${at.computer})` : ""}`} onClick={() => inspect(item.key)}>
      <WorkIcon item={item} size={13} />
      <span className="truncate grow">{item.title}</span>
      {number && <span className="pr-num">#{number}</span>}
      {marks && system && (
        <span className={cn("device-mark", at && "remote")}>
          <SystemMark system={system} size={10} />
        </span>
      )}
    </button>
  );
}

/** What is being worked on in a project: its pull requests, issues and open tasks. */
function ProjectWork({ project }: { project: Project }) {
  const mine = work.items.filter((i) => belongs(i, project));
  const open = mine.filter((i) => i.task && !isOver(i)).sort((a, b) => Number(waitsForUser(b)) - Number(waitsForUser(a)));
  const pulls = pullsFor(mine, "open");
  return (
    <>
      {project.repo && (
        <>
          <Nav to="pulls" icon={GitPullRequest} label="Pull requests" n={pulls.length} tone={toneOf(pulls)} />
          <Nav to="issues" icon={CircleDot} label="Issues" n={(work.state?.issues ?? []).filter((i) => issueBelongs(i, project)).length} />
        </>
      )}
      <div className="side-section">
        <div className="side-head">
          <span>Lean tasks</span>
          <button type="button" className={cn("side-head-btn", chats.section === "tasks" && "on")} aria-current={chats.section === "tasks"} aria-label={`All tasks (${open.length})`} onClick={() => showSection("tasks")}>
            All ({open.length})
          </button>
        </div>
        {open.slice(0, LISTED).map((i) => (
          <TaskLine key={i.key} item={i} marks={open.some(placeOf)} />
        ))}
        {!open.length && <p className="side-none">No lean tasks running</p>}
      </div>
    </>
  );
}

/** One project at a time: its chat and work, the chats without a project, and how full the accounts and the computer are. */
export function Column() {
  const { host } = useApp();
  const shown = shownChat();
  const folder = shown?.project || chats.project || dock()[0] || "";
  const project = projectsOf(host!.tabs, companions()).find((p) => sameFolder(p.path, folder));
  const owner = project?.chats.find((c) => c === shown) ?? project?.chats[0];
  const atOwner = chats.section === "chat" && owner === shown;
  const others = project?.chats.filter((c) => c !== owner) ?? [];
  const loose = companions().filter((c) => !c.project && !c.main).sort((a, b) => b.used - a.used);
  const list = [...others, ...loose];
  const branch = chats.open && chats.open.tab === owner?.tab ? chats.open.branch : null;
  return (
    <aside className="sidebar" aria-label="Project">
      <div className="side-scroll">
        {project && owner && (
          <div className="side-section">
            <div className="side-head">
              <span className="truncate" title={project.path}>
                {folderName(project.path)}
              </span>
              {branch && <span className="side-branch truncate">{branch}</span>}
            </div>
            <button type="button" className={cn("nav-item", atOwner && "active")} aria-current={atOwner} onClick={() => showChat(owner)}>
              <Icon node={MessageSquare} size={14} stroke={1.7} />
              <span className="truncate">{owner.name}</span>
            </button>
            <ProjectWork project={project} />
          </div>
        )}
        <div className="side-section">
          <div className="side-head">
            <span>{list.length ? "From last time" : "Chats"}</span>
            <button type="button" className="side-head-btn" onClick={() => quickStart(true)}>
              <Icon node={Plus} size={11} />
              New
            </button>
          </div>
          {list.map((c) => (
            <ChatRow key={c.id} chat={c} selected={chats.section === "chat" && c.id === shown?.id} />
          ))}
          {!list.length && !project && <p className="side-none">No chats yet</p>}
        </div>
      </div>
      <LimitsBand />
      <LoadStrip />
    </aside>
  );
}
