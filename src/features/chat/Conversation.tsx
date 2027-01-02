import { ChevronRight, Code, GitPullRequest, LoaderCircle, Shield } from "lucide";
import { memo, useEffect, useLayoutEffect, useMemo, useRef, type ReactNode } from "react";
import { answerQuestion, chatIn, chats, decideCall, liveIn } from "../../app/chat";
import { useApp } from "../../app/store";
import { work } from "../../app/work";
import { onTheirWay, stepLine, traceLine, turnsOf, unwritten, type ChatDiff, type ChatItem, type ChatQuestion, type Companion, type Turn } from "../../domain/chat";
import type { HeldCall } from "../../domain/types";
import { handedOut, topicOf } from "../../domain/work";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { DelegateCard } from "./DelegateCard";
import { Figure } from "./Figure";
import { Markdown } from "./Markdown";

const clock = (at: number) => new Date(at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });

function dayName(at: number): string {
  const day = new Date(at);
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 86_400_000);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  return day.toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" });
}

const Trace = ({ steps, folder }: { steps: ChatItem[]; folder: string }) => (
  <details className="trace">
    <summary>
      <Icon node={Code} size={12} />
      {traceLine(steps)}
      <span className="chev">
        <Icon node={ChevronRight} size={12} />
      </span>
    </summary>
    <div className="trace-body">
      {steps.map((s, i) => (
        <span key={i}>{stepLine(s, folder)}</span>
      ))}
    </div>
  </details>
);

const Diff = ({ diff, folder }: { diff: ChatDiff; folder: string }) => {
  const more = diff.added + diff.removed - diff.lines.filter((l) => !l.startsWith(" ")).length;
  return (
    <div className="diff-card">
      <div className="diff-head">
        <span className="truncate">{stepLine({ role: "tool", text: diff.file, detail: null, does: "read", target: diff.file }, folder).slice(5)}</span>
        <span>
          <span className="diffstat-add">+{diff.added}</span> <span className="diffstat-del">-{diff.removed}</span>
        </span>
      </div>
      {diff.lines.slice(0, 14).map((l, i) => (
        <div key={i} className={`diff-line ${l.startsWith("+") ? "diff-add" : l.startsWith("-") ? "diff-del" : "diff-ctx"}`}>
          {l[0]} {l.slice(1)}
        </div>
      ))}
      {(diff.lines.length > 14 || more > 0) && <div className="diff-line diff-ctx">…</div>}
    </div>
  );
};

/** A task that was handed out: as a card while it is known, otherwise as the call it was. */
function HandedOut({ title, step, main }: { title: string; step: ChatItem; main: boolean }) {
  useApp();
  const item = main && handedOut(work.items, title);
  return item ? <DelegateCard item={item} /> : <Trace steps={[step]} folder="" />;
}

/** What the user wrote, with what it is about above it. */
function UserText({ text, pending }: { text: string; pending?: boolean }) {
  const about = topicOf(text);
  return (
    <div className={cn("msg-user-bubble", pending && "pending")}>
      {about && (
        <div className="msg-ref">
          <Icon node={GitPullRequest} size={11} />
          {about.topic}
        </div>
      )}
      {about ? about.rest : text}
    </div>
  );
}

const TurnView = memo(({ turn, who, folder }: { turn: Turn; who: Companion; folder: string }) => {
  switch (turn.kind) {
    case "day":
      return <div className="day-divider">{dayName(turn.at)}</div>;
    case "user":
      return (
        <div className="msg-user">
          <UserText text={turn.text} />
        </div>
      );
    case "told":
      return (
        <details className="trace told">
          <summary>
            <span className="truncate">shellrunner: {turn.text}</span>
            {turn.rest && (
              <span className="chev">
                <Icon node={ChevronRight} size={12} />
              </span>
            )}
          </summary>
          {turn.rest && (
            <div className="trace-body">
              <span>{turn.rest}</span>
            </div>
          )}
        </details>
      );
    case "agent":
      return (
        <div className="msg-bot">
          <div className="msg-bot-body">
            <div className="msg-bot-head">
              <span className="msg-bot-name" style={{ color: who.color }}>
                {who.name}
              </span>
              {who.main && turn.parts.some((p) => p.kind === "task") && <span className="chip lean">Delegates execution</span>}
              {turn.at && <span className="msg-bot-time">{clock(turn.at)}</span>}
            </div>
            {turn.parts.map((p, i) => {
              switch (p.kind) {
                case "text":
                  return <Markdown key={i} text={p.text} />;
                case "trace":
                  return <Trace key={i} steps={p.steps} folder={folder} />;
                case "diff":
                  return <Diff key={i} diff={p.diff} folder={folder} />;
                case "task":
                  return <HandedOut key={i} title={p.title} step={p.step} main={who.main} />;
              }
            })}
          </div>
        </div>
      );
  }
}, (a, b) => a.who === b.who && a.folder === b.folder && JSON.stringify(a.turn) === JSON.stringify(b.turn));

export function Permission({ call }: { call: HeldCall }) {
  return (
    <div className="inline-prompt" role="group" aria-label={`Permission for ${call.tool}`}>
      <div className="inline-prompt-head">
        <Icon node={Shield} size={14} className="tone-warn" />
        <span>
          <b>{call.kind === "blocked" ? `Auto mode blocked ${call.tool}` : `Allow ${call.tool}?`}</b> {call.reason || call.about}
        </span>
      </div>
      <pre className="md-code">{call.call}</pre>
      {call.cut && <p className="muted">This call is longer than shown. Open the terminal to read and allow it.</p>}
      <div className="inline-prompt-acts">
        {!call.cut && (
          <button type="button" className="btn-sm btn-primary" onClick={() => decideCall(call.id, true)}>
            Allow once
          </button>
        )}
        <button type="button" className="btn-sm btn-secondary" onClick={() => decideCall(call.id, false)}>
          Deny
        </button>
      </div>
    </div>
  );
}

function Question({ who, question }: { who: Companion; question: ChatQuestion }) {
  const selected = question.choices.findIndex((c) => c.selected);
  return (
    <div className="inline-prompt" role="group" aria-label="Question">
      <div className="inline-prompt-head">
        <b>{question.text}</b>
      </div>
      <div className="inline-choices">
        {question.choices.map((c, i) => (
          <button key={c.key} type="button" className={i === selected ? "on" : undefined} onClick={() => answerQuestion(who, c.key)}>
            <span className="mono muted">{c.key}</span>
            <span className="col">
              <span>{c.label}</span>
              {c.detail && <span className="muted">{c.detail}</span>}
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

export function Conversation({ who, after, sheet }: { who: Companion; after?: ReactNode; sheet?: boolean }) {
  const { host } = useApp();
  const chat = chatIn(who.tab);
  const tab = who.tab ? host!.tabs[who.tab] : undefined;
  const calls = (host!.calls ?? []).filter((c) => c.tab === who.tab);
  const folder = who.project ?? tab?.cwd ?? "";
  const items = chat?.items;
  const writing = chat?.busy ? unwritten(items ?? [], liveIn(who.tab)) : "";
  const turns = useMemo(() => turnsOf(writing ? [...(items ?? []), { role: "agent", text: writing, detail: null }] : (items ?? [])), [items, writing]);
  const feed = useRef<HTMLDivElement>(null);
  const stays = useRef(true);
  useEffect(() => void (stays.current = true), [who.id]);
  useLayoutEffect(() => {
    if (stays.current && feed.current) feed.current.scrollTop = feed.current.scrollHeight;
  });
  const waits = calls.length > 0 || !!chat?.question || tab?.status === "asking";
  const sending = onTheirWay(items ?? [], chat?.sending ?? [], chats.sent[who.tab ?? ""] ?? []);
  const empty = !turns.length && !sending.length;
  return (
    <div
      ref={feed}
      className={sheet ? "ks-feed" : "feed"}
      tabIndex={-1}
      onScroll={(e) => {
        const { scrollHeight, scrollTop, clientHeight } = e.currentTarget;
        stays.current = scrollHeight - scrollTop - clientHeight < 40;
      }}
    >
      <div className="measure" aria-live="polite">
        {empty && (!who.tab || chat) && (
          <div className="chat-empty">
            <Figure shape={who.shape} color={who.color} size={54} />
            <h2>{who.name}</h2>
            <p className="muted">{who.main ? "Ask about anything or hand it over. Each piece of work goes to an agent of its own, and its report waits here." : who.scope}</p>
            {!who.tab && <p className="muted">{who.main ? "Your next message starts its session." : "The last session has ended. Your next message starts a new one."}</p>}
          </div>
        )}
        {turns.map((t) => (
          <TurnView key={t.key} turn={t} who={who} folder={folder} />
        ))}
        {sending.map((text, i) => (
          <div key={i} className="msg-user">
            <UserText text={text} pending />
          </div>
        ))}
        {chat?.busy && !waits && (
          <div className="msg-working" role="status">
            <Icon node={LoaderCircle} size={13} className="animate-working" />
            {who.name} is working
          </div>
        )}
        {calls.map((c) => (
          <Permission key={c.id} call={c} />
        ))}
        {!calls.length && chat?.question && <Question who={who} question={chat.question} />}
        {after}
      </div>
    </div>
  );
}
