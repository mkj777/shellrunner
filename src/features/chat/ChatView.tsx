import { ChevronRight } from "lucide";
import { useEffect, useLayoutEffect } from "react";
import { chatIn, chats, companions, dock, editIdentity, mainCompanion, needsMain, quickStart, shownChat, showSection, watchChat } from "../../app/chat";
import { reportFocus } from "../../app/commands";
import { useApp } from "../../app/store";
import { talking, voiceIn } from "../../app/voice";
import { inspect, noteVisit, watchWork, work } from "../../app/work";
import { folderName, projectsOf, sameFolder, type Companion } from "../../domain/chat";
import { belongs, isOver, labelOf, pullNumber, waitsForUser } from "../../domain/work";
import { call } from "../../infra/host";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { disposeTerminals } from "../workspaces/views";
import { ChatBar } from "./ChatBar";
import { ChatHead } from "./ChatHead";
import { Column } from "./Column";
import { Composer } from "./Composer";
import { Conversation } from "./Conversation";
import { Dock } from "./Dock";
import { IdentityDialog } from "./IdentityDialog";
import { Inspector } from "./Inspector";
import { MainDock } from "./MainDock";
import { MainSheet } from "./MainSheet";
import { NewIssue } from "./NewIssue";
import { Notices } from "./Notices";
import { Onboarding } from "./Onboarding";
import { QuickStart } from "./QuickStart";
import { SinceVisit } from "./SinceVisit";
import { WorkPage } from "./WorkPages";

const Nobody = () => (
  <div className="feed">
    <div className="measure chat-empty">
      <h2>No chat yet</h2>
      <p className="muted">Open a project or ask something right away. Each chat is a full session of your agent.</p>
      <button type="button" className="btn btn-primary" onClick={() => quickStart(true)}>
        New chat
      </button>
    </div>
  </div>
);

/** What the tasks of a chat's project report, without touching the chat. */
function ReportStrip({ who }: { who: Companion }) {
  const open = who.project ? work.items.filter((i) => i.task && !isOver(i) && belongs(i, { path: who.project!, repo: who.repo })) : [];
  const waits = open.find((i) => i.status === "question") ?? open.find(waitsForUser);
  if (!open.length) return null;
  const number = waits && pullNumber(waits);
  return (
    <div className={cn("report-strip", waits && (waits.status === "question" ? "warn" : "attn"))}>
      <span className={cn("dot", !waits && "runs")} />
      <span className="truncate grow">
        {waits ? (
          <>
            <b>{number ? `PR #${number}` : "Task"}</b> {waits.title} <span className="muted">{labelOf(waits)}</span>
          </>
        ) : (
          `${open.length} lean ${open.length === 1 ? "task" : "tasks"} running in ${folderName(who.project!)}`
        )}
      </span>
      <span className="chip lean">Report only</span>
      {waits ? (
        <button type="button" className="btn-xs btn-secondary" onClick={() => inspect(waits.key)}>
          Inspect
          <Icon node={ChevronRight} size={12} />
        </button>
      ) : (
        <button type="button" className="btn-xs btn-quiet" onClick={() => showSection("tasks")}>
          View tasks
        </button>
      )}
    </div>
  );
}

function Stage() {
  const { host } = useApp();
  const who = shownChat();
  const folder = who?.project || chats.project || dock()[0] || "";
  const project = projectsOf(host!.tabs, companions()).find((p) => sameFolder(p.path, folder));
  if (chats.section !== "chat")
    return (
      <main className={cn("stage", talking() && "has-chat-voice")}>
        <WorkPage section={chats.section} place={project} owner={who?.project ? who : project?.chats[0]} />
        <MainDock />
      </main>
    );
  const chat = chatIn(who?.tab);
  return (
    <main className={cn("stage", talking() && "has-chat-voice")} style={{ "--chat-color": who?.color } as React.CSSProperties}>
      <div className="stage-aura" />
      {who ? (
        <>
          <ChatHead who={who} runs={chat?.runs} />
          <ReportStrip who={who} />
          <Conversation key={who.id} who={who} after={<Notices who={who} />} />
          <Composer who={who} chat={chat} />
        </>
      ) : (
        <Nobody />
      )}
      <MainDock />
    </main>
  );
}

/** A chat on the screen of a focused window waits for nobody to notice it. */
function useSeen(tab: string | null) {
  const { host } = useApp();
  const waits = !!tab && !!host?.tabs[tab]?.waiting;
  useEffect(() => {
    const seen = () => waits && document.hasFocus() && call("term.seen", { tab }).catch(() => {});
    seen();
    window.addEventListener("focus", seen);
    return () => window.removeEventListener("focus", seen);
  }, [tab, waits]);
}

/** The window as chats instead of terminals. It reads the sessions and wakes none of them. */
export function ChatView() {
  const { host, link } = useApp();
  const tab = shownChat()?.tab ?? null;
  const main = mainCompanion();
  const mainTab = (chats.sheet && main?.tab) || null;
  const beside = mainTab ?? (voiceIn(main) ? main : talking())?.tab ?? null;
  useLayoutEffect(() => {
    document.documentElement.dataset.view = "chat";
    disposeTerminals();
    reportFocus();
    return () => {
      delete document.documentElement.dataset.view;
      watchChat(null);
      watchChat(null, true);
    };
  }, []);
  useEffect(() => void (link === "ready" && watchChat(tab)), [tab, link]);
  useEffect(() => void (link === "ready" && watchChat(beside, true)), [beside, link]);
  useSeen(tab);
  useSeen(mainTab);
  useEffect(() => {
    if (link !== "ready") return;
    void watchWork(true);
    return () => void watchWork(false);
  }, [link]);
  useEffect(() => {
    const here = () => document.hasFocus() && noteVisit();
    here();
    const timer = setInterval(here, 60_000);
    window.addEventListener("focus", here);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", here);
    };
  }, []);
  if (!host) return null;
  if (needsMain())
    return (
      <div className="cv">
        <ChatBar />
        <Onboarding />
      </div>
    );
  return (
    <div className="cv">
      <ChatBar />
      <div className="workspace">
        <Dock />
        <Column />
        <Stage />
      </div>
      {chats.sheet && main && <MainSheet who={main} />}
      {work.open && !chats.sheet && <Inspector />}
      {work.since && <SinceVisit />}
      {work.writes && <NewIssue key={work.writes} />}
      <div role="status">{work.toast && <div className="toast">{work.toast}</div>}</div>
      {chats.quickStart && <QuickStart />}
      {chats.identity && <IdentityDialog key={chats.identity} id={chats.identity} onClose={() => editIdentity("")} />}
    </div>
  );
}
