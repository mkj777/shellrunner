import { AudioLines, Mic, MicOff } from "lucide";
import { chats, showChat, shownChat } from "../../app/chat";
import { useApp } from "../../app/store";
import { lastLine, talk, toggleTalk, voiceIn, voiceOf } from "../../app/voice";
import { folderName, type Companion } from "../../domain/chat";
import { begins, phase, type Voice } from "../../domain/voice";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";

export const Wave = ({ still }: { still: boolean }) => (
  <div className={cn("wave", still && "muted")} aria-hidden="true">
    <i />
    <i />
    <i />
    <i />
    <i />
  </div>
);

export const isStill = (voice: Voice) => voice === "muted" || begins(voice);

export function MuteButton({ who, voice, className }: { who: Companion; voice: Voice; className?: string }) {
  const muted = voice === "muted";
  const label = `${muted ? "Unmute" : "Mute"} the microphone`;
  return (
    <button type="button" className={cn("icon-btn", className)} title={label} aria-label={label} disabled={begins(voice)} onClick={() => talk(who, muted ? "unmute" : "mute")}>
      <Icon node={muted ? Mic : MicOff} size={14} stroke={1.7} />
    </button>
  );
}

export const EndButton = ({ who, className }: { who: Companion; className?: string }) => (
  <button type="button" className={cn("btn-xs btn-danger", className)} aria-label={`End the voice conversation with ${who.name}`} onClick={() => talk(who, "stop")}>
    End
  </button>
);

/** Starts and ends the voice conversation from the input of a chat. */
export function VoiceToggle({ who }: { who: Companion }) {
  useApp();
  const on = !!voiceIn(who);
  const how = voiceOf(who);
  if (!on && !how) return null;
  const label = on ? `End the voice conversation with ${who.name}` : `Talk live with ${who.name}`;
  return (
    <button type="button" className={cn("icon-btn", on && "on")} title={how ? `${label} (${how.command})` : label} aria-label={label} aria-pressed={on} onClick={() => toggleTalk(who)}>
      <Icon node={AudioLines} size={15} stroke={1.7} />
    </button>
  );
}

/** The running conversation in the sheet of the main companion. */
export function VoiceBlock({ who }: { who: Companion }) {
  const voice = voiceIn(who);
  const how = voiceOf(who);
  if (!voice) return null;
  const line = lastLine(who);
  return (
    <div className="ks-voice-live">
      <div className="row">
        <Wave still={isStill(voice)} />
        <div className="col grow">
          <b>{phase(voice, who.name)}</b>
          {how && (
            <span className="mono muted">
              {how.account} {how.command} (live conversation)
            </span>
          )}
        </div>
        <button type="button" className="btn-xs btn-secondary" disabled={begins(voice)} onClick={() => talk(who, voice === "muted" ? "unmute" : "mute")}>
          {voice === "muted" ? "Unmute" : "Mute"}
        </button>
        <EndButton who={who} />
      </div>
      {line && <div className="ks-said">“{line}”</div>}
    </div>
  );
}

/** The running conversation with another chat; it stays in sight on every page. */
export function FloatVoice({ who }: { who: Companion }) {
  const voice = voiceIn(who)!;
  const here = chats.section === "chat" && shownChat() === who;
  return (
    <section className="float-chat-voice" aria-label={`Voice conversation with ${who.name}`} style={{ "--vc-color": who.color } as React.CSSProperties}>
      <Figure shape={who.shape} color={who.color} size={26} />
      <Wave still={isStill(voice)} />
      <div className="col vc-copy">
        <div className="row">
          <b style={{ color: who.color }}>{who.name}</b>
          {who.project && <span className="mono muted truncate">{folderName(who.project)}</span>}
          <span className="muted vc-phase">{phase(voice, who.name)}</span>
        </div>
        <span className="muted truncate vc-line">{lastLine(who)}</span>
      </div>
      {!here && (
        <button type="button" className="btn-xs btn-secondary" onClick={() => showChat(who)}>
          Open
        </button>
      )}
      <MuteButton who={who} voice={voice} className="vc-mute" />
      <EndButton who={who} />
    </section>
  );
}
