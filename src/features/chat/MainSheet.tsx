import { Dialog } from "@base-ui/react/dialog";
import { AudioLines, Plus, SquareTerminal, X } from "lucide";
import { useRef } from "react";
import { chatIn, chats, openMain, openTerminal } from "../../app/chat";
import { useApp } from "../../app/store";
import { toggleTalk, voiceIn, voiceOf } from "../../app/voice";
import { work } from "../../app/work";
import type { Companion } from "../../domain/chat";
import { shortTokens } from "../../domain/context";
import { mainWork, waitsForUser } from "../../domain/work";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { ModelControl } from "./ChatHead";
import { Composer } from "./Composer";
import { Conversation } from "./Conversation";
import { DelegateCard } from "./DelegateCard";
import { Figure } from "./Figure";
import { Inspector } from "./Inspector";
import { Notices } from "./Notices";
import { VoiceBlock } from "./Voice";

/** The chat with the main companion and what it handed out, beside whatever else is shown. */
export function MainSheet({ who }: { who: Companion }) {
  const { host } = useApp();
  const input = useRef<HTMLTextAreaElement>(null);
  const chat = chatIn(who.tab);
  const mine = mainWork(work.items);
  const tokens = who.tab && host!.tabs[who.tab]?.context?.tokens;
  const voice = voiceIn(who);
  const close = () => openMain("");
  const delegate = () => {
    openMain("chat");
    input.current?.focus();
  };
  const tab = (to: "chat" | "tasks", label: React.ReactNode) => (
    <button type="button" role="tab" className={cn("ks-tab", chats.sheet === to && "on")} aria-selected={chats.sheet === to} onClick={() => openMain(to)}>
      {label}
    </button>
  );
  return (
    <Dialog.Root open onOpenChange={(open) => !open && close()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="main-sheet-scrim layer-dialog" />
        <Dialog.Popup data-dialog initialFocus={input} className="cv main-sheet layer-dialog" style={{ "--main-color": who.color, "--chat-color": who.color } as React.CSSProperties}>
          <div className="main-sheet-aura" />
          <div className="ks-head">
            <Figure shape={who.shape} color={who.color} size={38} alive />
            <div className="col grow">
              <div className="row">
                <Dialog.Title render={<b className="ks-name" />}>{who.name}</Dialog.Title>
                <span className="muted truncate ks-role">{who.role}</span>
              </div>
              <div className="chat-header-meta">
                <ModelControl who={who} runs={chat?.runs} />
              </div>
            </div>
            {(voice || voiceOf(who)) && (
              <button type="button" className={cn("btn-sm btn-voice", voice && "live")} title={voice ? "End the voice conversation" : `Talk live with ${who.name}`} aria-pressed={!!voice} onClick={() => toggleTalk(who)}>
                <Icon node={AudioLines} size={14} stroke={1.9} />
                {voice ? "Live" : "Talk"}
              </button>
            )}
            {who.tab && (
              <button type="button" className="icon-btn" title="Open this session in the terminal view" aria-label="Open terminal" onClick={() => openTerminal(who)}>
                <Icon node={SquareTerminal} size={15} stroke={1.7} />
              </button>
            )}
            <Dialog.Close className="icon-btn" aria-label={`Close the chat with ${who.name}`}>
              <Icon node={X} size={16} />
            </Dialog.Close>
          </div>
          <div className="ks-tabs">
            <div role="tablist" aria-label={who.name} className="row">
              {tab("chat", "Chat")}
              {tab(
                "tasks",
                <>
                  Delegated tasks <span className={cn("mono", mine.some(waitsForUser) && "tone-accent")}>{mine.length}</span>
                </>,
              )}
            </div>
            <span className="spacer" />
            {!!tokens && <span className="mono muted ks-tokens">{shortTokens(tokens)} tokens</span>}
          </div>
          <VoiceBlock who={who} />
          {chats.sheet === "chat" ? (
            <Conversation who={who} sheet after={<Notices who={who} />} />
          ) : (
            <div className="ks-feed" tabIndex={-1}>
              <div className="row ks-list-head">
                <span className="muted grow">Tasks {who.name} handed to agents of their own</span>
                <button type="button" className="btn-xs btn-secondary" onClick={delegate}>
                  <Icon node={Plus} size={12} />
                  Delegate
                </button>
              </div>
              {mine.map((i) => (
                <DelegateCard key={i.key} item={i} />
              ))}
              {!mine.length && <p className="muted">No delegated tasks open.</p>}
            </div>
          )}
          <Composer who={who} chat={chat} sheet input={input} />
          {work.open && <Inspector />}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
