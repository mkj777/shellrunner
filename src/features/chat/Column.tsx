import { MessageSquare, Plus } from "lucide";
import { chats, companions, dock, quickStart, showChat, shownChat } from "../../app/chat";
import { useApp } from "../../app/store";
import { folderName, projectsOf, sameFolder, type Companion } from "../../domain/chat";
import { since } from "../../domain/limits";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";
import { LimitsBand, LoadStrip } from "./Meters";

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

/** One project at a time: its chat and work, the chats without a project, and how full the accounts and the computer are. */
export function Column() {
  const { host } = useApp();
  const shown = shownChat();
  const folder = shown?.project || chats.project || dock()[0] || "";
  const project = projectsOf(host!, companions()).find((p) => sameFolder(p.path, folder));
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
