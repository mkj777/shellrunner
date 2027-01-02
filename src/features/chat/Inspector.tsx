import { Check, ChevronLeft, ChevronRight, CircleX, Clock, ExternalLink, SquareTerminal } from "lucide";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState } from "react";
import { showTerminal } from "../../app/chat";
import { useApp } from "../../app/store";
import { answer, askChange, inspect, itemAt, lookAt, saw, setWork, work } from "../../app/work";
import { isAutopilot, isOver, pullNumber, pullUrl, shortName, took, type Item, type PullDetails } from "../../domain/work";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Permission } from "./Conversation";
import { Drawer } from "./Drawer";
import { Figure } from "./Figure";
import { Modal } from "./Modal";
import { Actions, checksText, DeviceTag, DiffStat, StatusTag, useOwner, Wrong } from "./workParts";

/** The pictures in a pull request's text, one at a time; a click shows one large. */
function Pictures({ of }: { of: string[] }) {
  const [at, setAt] = useState(0);
  const [large, setLarge] = useState(false);
  const shown = of[Math.min(at, of.length - 1)];
  const step = (d: number) => setAt((at + d + of.length) % of.length);
  const turn = (d: number, label: string) => (
    <button type="button" className="icon-btn" aria-label={label} onClick={() => step(d)}>
      <Icon node={d < 0 ? ChevronLeft : ChevronRight} size={14} />
    </button>
  );
  return (
    <figure className="inspector-art">
      <button type="button" aria-label="Show the picture large" onClick={() => setLarge(true)}>
        <img src={shown} alt={`Picture ${at + 1} of the pull request`} />
      </button>
      {of.length > 1 && (
        <figcaption>
          {turn(-1, "Previous picture")}
          <span className="mono">
            {at + 1} / {of.length}
          </span>
          {turn(1, "Next picture")}
        </figcaption>
      )}
      {large && (
        <Modal label="Picture" className="picture-modal" onClose={() => setLarge(false)}>
          <img src={shown} alt={`Picture ${at + 1} of the pull request`} onClick={() => setLarge(false)} />
        </Modal>
      )}
    </figure>
  );
}

const CHECKS = { passed: { icon: Check, tone: "tone-ok", says: "passed" }, failed: { icon: CircleX, tone: "tone-danger", says: "failed" }, running: { icon: Clock, tone: "tone-warn", says: "running" } };

const Checks = ({ checks }: { checks: PullDetails["checks"] }) => (
  <ul className="checks-list" aria-label="Checks">
    {checks.map((c, i) => (
      <li key={i} className="check-line">
        <Icon node={CHECKS[c.state].icon} size={13} className={CHECKS[c.state].tone} />
        <span className="grow truncate" title={c.name}>
          {c.name}
          <span className="sr-only"> {CHECKS[c.state].says}</span>
        </span>
        <span className="dur">{c.state === "running" ? "running" : took(c.seconds)}</span>
      </li>
    ))}
  </ul>
);

interface Writing {
  item: Item;
  label: string;
  placeholder: string;
  ok: string;
  send: (item: Item, text: string) => Promise<unknown>;
  /** Another action beside it is the main one. */
  soft?: boolean;
  cancel?: () => void;
}

/** A text for the agent of a piece of work. It is sent with the button or Ctrl+Enter. */
function Write({ item, label, placeholder, ok, send, soft, cancel }: Writing) {
  const [text, setText] = useState("");
  const box = useRef<HTMLTextAreaElement>(null);
  const busy = !!work.busy[item.key];
  useEffect(() => void (cancel && box.current?.focus()), []);
  const go = () => text.trim() && !busy && void send(item, text.trim());
  return (
    <form
      className="change-form"
      onSubmit={(e) => {
        e.preventDefault();
        go();
      }}
    >
      <textarea
        ref={box}
        required
        value={text}
        placeholder={placeholder}
        aria-label={label}
        onChange={(e) => setText(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" || !(e.ctrlKey || e.metaKey)) return;
          e.preventDefault();
          go();
        }}
      />
      <div className="row form-acts">
        {cancel && (
          <button type="button" className="btn-sm btn-quiet" onClick={cancel}>
            Cancel
          </button>
        )}
        <button type="submit" className={cn("btn-sm", soft ? "btn-secondary" : "btn-primary")} disabled={!text.trim() || busy}>
          {busy ? "Sending…" : ok}
        </button>
      </div>
    </form>
  );
}

/** What a task asks: its options, or an own answer. */
function Question({ item }: { item: Item }) {
  const question = item.task?.question;
  const options = question?.options ?? [];
  const atStart = question?.kind === "start";
  const busy = !!work.busy[item.key];
  return (
    <div className="action-card asks">
      <div className="action-card-title tone-warn">Question from lean task</div>
      <div className="asked">{item.says || "Its agent waits for you."}</div>
      {item.task && !atStart && (
        <>
          {options.length > 0 && (
            <div className="row wrap">
              {options.map((o, i) => (
                <button key={o} type="button" className={cn("btn-sm", i ? "btn-secondary" : "btn-primary")} disabled={busy} onClick={() => void answer(item, o)}>
                  {o}
                </button>
              ))}
            </div>
          )}
          <Write item={item} label="Your answer" placeholder={options.length ? "Or answer in your own words…" : "Your answer…"} ok="Send answer" send={answer} soft={options.length > 0} />
        </>
      )}
      {question?.comment && (
        <button type="button" className="btn-xs btn-quiet" onClick={() => void openUrl(question.comment!)}>
          Open the question on GitHub
        </button>
      )}
    </div>
  );
}

const firstPicture = (now?: PullDetails) => (now?.pictures.length ? now.pictures : null);

function Body({ item }: { item: Item }) {
  const { host } = useApp();
  const { task, pull } = item;
  const owner = useOwner(item.repository, task?.folder);
  const number = pullNumber(item);
  const url = pullUrl(item);
  const look = pull && work.details[pull.url];
  const now = look?.now;
  useEffect(() => void lookAt(item), [item.key, pull?.head]);
  useEffect(() => void (pull && now && saw(pull.url, now.head)), [pull?.url, now?.head]);
  const tab = task?.tab ?? pull?.at?.tab;
  const calls = tab && !tab.startsWith("@") ? (host!.calls ?? []).filter((c) => c.tab === tab) : [];
  const pictures = firstPicture(now);
  const text = item.says || now?.text || (task && !isOver(item) ? task.text : "");
  const building = !!(pull || task?.branch);
  return (
    <>
      <div className="row wrap inspector-tags">
        <StatusTag item={item} />
        <span className="mono muted">
          {shortName(item.repository)}
          {number ? ` #${number}` : ""}
        </span>
        <DeviceTag item={item} size={11} />
        {task?.model && <span className="chip lean">{task.model}</span>}
        {building && !isOver(item) && (isAutopilot(item) ? <span className="chip run">Autopilot</span> : <span className="chip">Sight check</span>)}
      </div>
      <h3 className="inspector-title">{item.title}</h3>
      <div className="row mono muted inspector-branch">
        {(pull?.branch ?? task?.branch) && <span className="truncate">{pull?.branch ?? task?.branch}</span>}
        <DiffStat of={pull ?? item.merged} />
        {checksText(item) && <span>{checksText(item)}</span>}
      </div>
      {pictures && <Pictures key={pull!.url} of={pictures} />}
      {calls.map((c) => (
        <Permission key={c.id} call={c} />
      ))}
      {item.status === "question" && !calls.length && <Question item={item} />}
      {text && item.status !== "question" && <p className={cn("inspector-summary", (item.status === "fix" || item.status === "blocked") && "tone-warn")}>{text}</p>}
      {task?.result && (task.result.decided || task.result.verified) && (
        <dl className="inspector-notes">
          {task.result.decided && (
            <>
              <dt>Decided</dt>
              <dd>{task.result.decided}</dd>
            </>
          )}
          {task.result.verified && (
            <>
              <dt>Checked</dt>
              <dd>{task.result.verified}</dd>
            </>
          )}
        </dl>
      )}
      {now && now.checks.length > 0 && <Checks checks={now.checks} />}
      {pull && !now && <p className="muted">{look?.error ? `GitHub could not be asked: ${look.error}` : "Reading the pull request…"}</p>}
      <div className="row wrap inspector-acts">
        <Actions item={item} main={!work.asks} />
        {tab && !tab.startsWith("@") && (
          <button type="button" className="btn-sm btn-quiet" title="Open the terminal of its agent" onClick={() => showTerminal(tab)}>
            <Icon node={SquareTerminal} size={13} stroke={1.7} />
            Terminal
          </button>
        )}
      </div>
      <Wrong text={work.wrong[item.key]} />
      {work.asks && <Write item={item} label="Change request" placeholder="Tell the lean agent what to adjust…" ok="Send to agent" send={askChange} cancel={() => setWork({ asks: false })} />}
      <div className="inspector-foot">
        {owner ? (
          <span className="row">
            <Figure shape={owner.shape} color={owner.color} size={20} />
            <span>
              Owner: <b>{owner.name}</b>
            </span>
          </span>
        ) : (
          <span />
        )}
        {url && (
          <button type="button" className="btn-xs btn-quiet" onClick={() => void openUrl(url)}>
            <Icon node={ExternalLink} size={12} />
            GitHub
          </button>
        )}
      </div>
    </>
  );
}

export function Inspector() {
  useApp();
  const item = itemAt(work.open);
  if (!item) return null;
  const number = pullNumber(item);
  return (
    <Drawer title={number ? `${shortName(item.repository)} #${number}` : item.repository ? `${shortName(item.repository)} task report` : "Task report"} onClose={() => inspect("")}>
      <Body key={item.key} item={item} />
    </Drawer>
  );
}
