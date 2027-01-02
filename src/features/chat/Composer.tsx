import { ArrowUp, Check, ChevronDown, GitPullRequest, Shield, Square, X } from "lucide";
import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import { chats, dropTopic, sendDraft, setChat, setDraft, stopAgent } from "../../app/chat";
import { useApp } from "../../app/store";
import { folderName, LONG_CHAT, PERMISSIONS, type Chat, type Companion, type Runs } from "../../domain/chat";
import { shortTokens } from "../../domain/context";
import type { CliKind } from "../../domain/types";
import { NAMES, ProviderIcon } from "../../ui/brand/ProviderIcon";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Popover } from "./Popover";
import { VoiceToggle } from "./Voice";

function Permissions({ who, runs }: { who: Companion; runs: Runs }) {
  const all = PERMISSIONS[runs.provider] ?? {};
  const modes = runs.modes.filter((m) => all[m]);
  if (!modes.length) return null;
  const now = runs.mode ? all[runs.mode] : undefined;
  return (
    <Popover
      wrap="perm-wrap"
      button={cn("perm-btn", now?.warns && "warn")}
      popup="perm-pop"
      label={`Permission mode for ${who.name}`}
      trigger={
        <>
          <Icon node={Shield} size={12} stroke={1.7} />
          <span>{now?.label ?? "Permissions"}</span>
          <Icon node={ChevronDown} size={10} className="muted" />
        </>
      }
    >
      {(close) => (
        <>
          <div className="perm-pop-head">
            <ProviderIcon provider={runs.provider as CliKind} size={11} />
            <span>{NAMES[runs.provider as CliKind]} permissions</span>
          </div>
          {modes.map((m) => (
            <button
              key={m}
              type="button"
              className={cn("perm-opt", m === runs.mode && "on")}
              aria-pressed={m === runs.mode}
              onClick={() => {
                if (m !== runs.mode) setChat(who, { mode: m });
                close();
              }}
            >
              <span className="perm-opt-top">
                <span className={all[m].warns ? "tone-warn" : undefined}>{all[m].label}</span>
                {m === runs.mode && <Icon node={Check} size={13} className="tone-accent" />}
              </span>
              <span className="perm-opt-desc">{all[m].says}</span>
            </button>
          ))}
        </>
      )}
    </Popover>
  );
}

/** How much the session holds, next to the size from which a fresh chat is worth a thought. */
const Meter = ({ tokens }: { tokens: number }) => (
  <span className="ctx-meter" title={`${shortTokens(tokens)} tokens in this session. From ${shortTokens(LONG_CHAT)} on a fresh chat costs less.`}>
    <span className={cn("ctx-bar", tokens >= LONG_CHAT && "warn")}>
      <i style={{ width: `${Math.min(100, (tokens / LONG_CHAT) * 100)}%` }} />
    </span>
    <span>{shortTokens(tokens)} tokens</span>
  </span>
);

interface Props {
  who: Companion;
  chat: Chat | null;
  /** In the sheet of the main companion. */
  sheet?: boolean;
  input?: RefObject<HTMLTextAreaElement | null>;
}

export function Composer({ who, chat, sheet, input: given }: Props) {
  const { host } = useApp();
  const own = useRef<HTMLTextAreaElement>(null);
  const input = given ?? own;
  const draft = chats.drafts[who.id] ?? "";
  const topic = chats.topics[who.id];
  const begun = chat?.items.some((i) => i.role !== "output");
  const tokens = who.tab && begun ? host!.tabs[who.tab]?.context?.tokens : undefined;
  const shown = useRef(!sheet);
  useEffect(() => {
    if (shown.current) input.current?.focus();
    shown.current = true;
  }, [who.id, topic]);
  useLayoutEffect(() => {
    const box = input.current;
    if (!box) return;
    box.style.height = "auto";
    box.style.height = `${Math.min(112, box.scrollHeight)}px`;
  }, [draft, who.id]);
  const send = () => void sendDraft(who);
  return (
    <div className={sheet ? "ks-composer" : "composer-area"}>
      <div className="measure">
        <div className="composer-box">
          {topic && (
            <div className="composer-ref">
              <Icon node={GitPullRequest} size={12} />
              <span className="truncate grow">
                Context: <b>{topic.replace(/ https:\/\/\S+$/, "")}</b>
              </span>
              <button type="button" className="icon-btn" aria-label="Clear reference" onClick={() => dropTopic(who.id)}>
                <Icon node={X} size={12} />
              </button>
            </div>
          )}
          <div className="composer-row">
            <textarea
              ref={input}
              rows={1}
              value={draft}
              aria-label={`Message ${who.name}`}
              placeholder={sheet ? `Talk to ${who.name} or delegate a standalone task…` : `Message ${who.name}${who.project ? ` about ${folderName(who.project)}` : ""}…`}
              onChange={(e) => setDraft(who.id, e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                send();
              }}
            />
            <div className="composer-inline-acts">
              <VoiceToggle who={who} />
              {chat?.busy && (
                <button type="button" className="send-btn stop" title="Stop" aria-label="Stop" onClick={() => stopAgent(who)}>
                  <Icon node={Square} size={12} stroke={2} />
                </button>
              )}
              {(!chat?.busy || draft.trim()) && (
                <button type="button" className={cn("send-btn", draft.trim() && "ready")} title="Send" aria-label="Send" disabled={!draft.trim()} onClick={send}>
                  <Icon node={ArrowUp} size={15} stroke={1.9} />
                </button>
              )}
            </div>
          </div>
        </div>
        <div className="composer-foot">
          {tokens ? <Meter tokens={tokens} /> : <span />}
          {chat?.runs && <Permissions who={who} runs={chat.runs} />}
        </div>
      </div>
    </div>
  );
}
