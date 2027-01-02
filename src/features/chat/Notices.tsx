import { TriangleAlert, X } from "lucide";
import { useEffect, useState } from "react";
import { chatIn, chats, dropNote, openTerminal, sendText, startAgain } from "../../app/chat";
import { ask, useApp } from "../../app/store";
import { LONG_CHAT, SUMMARIZE, type Companion } from "../../domain/chat";
import { shortTokens } from "../../domain/context";
import { Icon } from "../../ui/Icon";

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

/** What the user should know about a chat, below its last message. */
export function Notices({ who }: { who: Companion }) {
  const { host } = useApp();
  const chat = chatIn(who.tab);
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
