import { TriangleAlert, X } from "lucide";
import { useEffect, useLayoutEffect, useState } from "react";
import { chats, dropNote, openTerminal, quickStart, sendText, shownChat, startAgain, watchChat } from "../../app/chat";
import { reportFocus } from "../../app/commands";
import { ask, useApp } from "../../app/store";
import { LONG_CHAT, SUMMARIZE, type Companion } from "../../domain/chat";
import { shortTokens } from "../../domain/context";
import { call } from "../../infra/host";
import { Icon } from "../../ui/Icon";
import { disposeTerminals } from "../workspaces/views";
import { ChatBar } from "./ChatBar";
import { ChatHead } from "./ChatHead";
import { Column } from "./Column";
import { Composer } from "./Composer";
import { Conversation } from "./Conversation";
import { Dock } from "./Dock";
import { IdentityDialog } from "./IdentityDialog";
import { QuickStart } from "./QuickStart";

/** Whether something has been true for a while, so that what passes at once is not shown. */
function useLasting(now: boolean, ms: number): boolean {
  const [lasts, setLasts] = useState(false);
  useEffect(() => {
    if (!now) return setLasts(false);
    const timer = setTimeout(() => setLasts(true), ms);
    return () => clearTimeout(timer);
  }, [now, ms]);
  return now && lasts;
}

function Notices({ who }: { who: Companion }) {
  const { host } = useApp();
  const chat = chats.open;
  const tokens = (who.tab && host!.tabs[who.tab]?.context?.tokens) || 0;
  const tab = who.tab ? host!.tabs[who.tab] : undefined;
  const unread = useLasting(tab?.status === "asking" && !chat?.question && !host!.calls?.some((c) => c.tab === who.tab), 3000);
  const hangs = chat?.hangs ?? (chat && unread ? `${who.name} waits for an answer that only the terminal shows.` : "");
  const note = chats.note?.tab === who.tab ? chats.note.text : "";
  const fresh = async () => {
    if (await ask("Start fresh?", `${who.name} begins a new, empty session in the same place. This conversation stays on disk, and its terminal is closed.`, "Start fresh")) startAgain(who);
  };
  return (
    <>
      {hangs && (
        <div className="notice-bar">
          <span>{hangs}</span>
          <button type="button" className="btn-xs btn-secondary" onClick={() => openTerminal(who)}>
            Open terminal
          </button>
        </div>
      )}
      {note && (
        <div className="notice-bar">
          <span>{note}</span>
          <button type="button" className="icon-btn" aria-label="Dismiss" onClick={dropNote}>
            <Icon node={X} size={13} />
          </button>
        </div>
      )}
      {tokens >= LONG_CHAT && !chat?.busy && (
        <div className="notice-bar">
          <span className="row">
            <Icon node={TriangleAlert} size={15} className="tone-warn" />
            <span>
              <b>{shortTokens(tokens)} tokens used.</b> Keep talking or wrap up, nothing resets by itself.
            </span>
          </span>
          <span className="row">
            <button type="button" className="btn-xs btn-secondary" onClick={() => sendText(who, SUMMARIZE[host!.tabs[who.tab!]?.agent ?? ""] ?? "/compact")}>
              Summarize
            </button>
            <button type="button" className="btn-xs btn-quiet" onClick={fresh}>
              Start fresh
            </button>
          </span>
        </div>
      )}
    </>
  );
}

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

function Stage() {
  const who = shownChat();
  const chat = chats.open?.tab === who?.tab ? chats.open : null;
  return (
    <main className="stage" style={{ "--chat-color": who?.color } as React.CSSProperties}>
      <div className="stage-aura" />
      {who ? (
        <>
          <ChatHead who={who} runs={chat?.runs} />
          <Conversation key={who.id} who={who} after={<Notices who={who} />} />
          <Composer who={who} chat={chat} />
        </>
      ) : (
        <Nobody />
      )}
    </main>
  );
}

/** The window as chats instead of terminals. It reads the sessions and wakes none of them. */
export function ChatView() {
  const { host, link } = useApp();
  const shown = shownChat();
  const tab = shown?.tab ?? null;
  const waits = !!tab && !!host?.tabs[tab]?.waiting;
  useLayoutEffect(() => {
    document.documentElement.dataset.view = "chat";
    disposeTerminals();
    reportFocus();
    return () => {
      delete document.documentElement.dataset.view;
      watchChat(null);
    };
  }, []);
  useEffect(() => void (link === "ready" && watchChat(tab)), [tab, link]);
  useEffect(() => {
    const seen = () => waits && document.hasFocus() && call("term.seen", { tab }).catch(() => {});
    seen();
    window.addEventListener("focus", seen);
    return () => window.removeEventListener("focus", seen);
  }, [tab, waits]);
  if (!host) return null;
  return (
    <div className="cv">
      <ChatBar />
      <div className="workspace">
        <Dock />
        <Column />
        <Stage />
      </div>
      {chats.quickStart && <QuickStart />}
      {chats.identity && <IdentityDialog key={chats.identity} id={chats.identity} />}
    </div>
  );
}
