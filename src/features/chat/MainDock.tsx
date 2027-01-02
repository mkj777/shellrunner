import { MessageCircle } from "lucide";
import { mainCompanion, openMain } from "../../app/chat";
import { useApp } from "../../app/store";
import { work } from "../../app/work";
import { mainStatus, mainWork } from "../../domain/work";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";

/** The main companion at the corner of the stage, over every page. */
export function MainDock() {
  const { host } = useApp();
  const who = mainCompanion();
  if (!who) return null;
  const mine = mainWork(work.items);
  const { text, attention } = mainStatus(mine, who.tab ? host!.tabs[who.tab] : undefined);
  const open = () => openMain("chat");
  return (
    <div className="corner-stack">
      <div className="main-dock" style={{ "--main-color": who.color } as React.CSSProperties}>
        <button type="button" className="main-chat-btn" aria-label={`Open the chat with ${who.name}${mine.length ? `, ${mine.length} open tasks` : ""}`} onClick={open}>
          <Icon node={MessageCircle} size={13} stroke={1.7} />
          <span>Chat</span>
          {mine.length > 0 && <span className="main-count-dot">{mine.length}</span>}
        </button>
        <div className="main-copy">
          <span className="main-name">{who.name}</span>
          <span className={cn("main-status", attention && "attn")} role="status">
            {text}
          </span>
        </div>
        <button type="button" className="main-hero-btn" title={`Talk to ${who.name}`} aria-label={`Talk to ${who.name}`} onClick={open}>
          <span className="main-hero-glow" />
          <span className="main-hero-fig">
            <Figure shape={who.shape} color={who.color} size={58} alive />
          </span>
        </button>
      </div>
    </div>
  );
}
