import { AudioLines, MessageCircle } from "lucide";
import { useRef } from "react";
import { mainCompanion, openMain } from "../../app/chat";
import { useApp } from "../../app/store";
import { lastLine, talking, toggleTalk, voiceIn, voiceOf } from "../../app/voice";
import { work } from "../../app/work";
import type { Companion } from "../../domain/chat";
import { phase, type Voice } from "../../domain/voice";
import { mainStatus, mainWork } from "../../domain/work";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";
import { EndButton, FloatVoice, isStill, MuteButton, Wave } from "./Voice";

const open = () => openMain("chat");

const Live = ({ who, voice }: { who: Companion; voice: Voice }) => (
  <>
    <EndButton who={who} className="main-round" />
    <MuteButton who={who} voice={voice} className="main-round" />
    <button type="button" className="main-chat-btn small" aria-label={`Open the chat with ${who.name}`} onClick={open}>
      <Icon node={MessageCircle} size={12} stroke={1.7} />
      Chat
    </button>
    <div className="main-said">
      <b>{phase(voice, who.name)}</b>
      <span className="truncate">{lastLine(who)}</span>
    </div>
    <Wave still={isStill(voice)} />
  </>
);

/** The main companion at the corner of the stage, over every page, and a conversation with another chat above it. */
export function MainDock() {
  const { host } = useApp();
  const hero = useRef<HTMLButtonElement>(null);
  const who = mainCompanion();
  const other = talking();
  if (!who) return null;
  const voice = voiceIn(who);
  const talks = !!voice || !!voiceOf(who);
  const mine = mainWork(work.items);
  const { text, attention } = mainStatus(mine, who.tab ? host!.tabs[who.tab] : undefined);
  const start = () => {
    hero.current?.focus({ preventScroll: true });
    void toggleTalk(who);
  };
  const does = voice ? `End the voice conversation with ${who.name}` : talks ? `Talk live with ${who.name}` : `Open the chat with ${who.name}`;
  return (
    <div className="corner-stack">
      {other && <FloatVoice who={other} />}
      <div className={cn("main-dock", voice && "live")} style={{ "--main-color": who.color } as React.CSSProperties}>
        {voice ? (
          <Live who={who} voice={voice} />
        ) : (
          <>
            <button type="button" className="main-chat-btn" aria-label={`Open the chat with ${who.name}${mine.length ? `, ${mine.length} open tasks` : ""}`} onClick={open}>
              <Icon node={MessageCircle} size={13} stroke={1.7} />
              <span>Chat</span>
              {mine.length > 0 && <span className="main-count-dot">{mine.length}</span>}
            </button>
            {talks && (
              <button type="button" className="main-talk-btn" onClick={start}>
                <Icon node={AudioLines} size={14} stroke={1.9} />
                Talk
              </button>
            )}
            <div className="main-copy">
              <span className="main-name">{who.name}</span>
              <span className={cn("main-status", attention && "attn")} role="status">
                {text}
              </span>
            </div>
          </>
        )}
        <button ref={hero} type="button" className="main-hero-btn" title={talks && !voice ? `${does} (V)` : does} aria-label={does} onClick={talks ? () => toggleTalk(who) : open}>
          <span className="main-hero-glow" />
          <span className="main-hero-fig">
            <Figure shape={who.shape} color={who.color} size={58} alive />
          </span>
        </button>
      </div>
    </div>
  );
}
