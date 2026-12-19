import { SectionLabel } from "../../ui/Parts";

const CHAIN = ["You", "Claude app", "Chef session"];
const AGENTS = ["Agent", "Agent", "Agent"];

const STEPS = [
  { title: "Talk to the Claude app", text: "Say what you want by voice or text; the app passes it on to the chef session in shellrunner." },
  { title: "The chef starts agents", text: "It opens sub-sessions in their own workspaces and worktrees, on this PC or a Mac, each with the model and effort that fits." },
  { title: "Agents talk to each other", text: "They send each other messages across workspaces and computers, and report what is done, and what they need to ask, to the chef session." },
  { title: "You say yes to what leaves", text: "The chef asks for your yes before a pull request or a release; the app, the window or your phone can give it." },
  { title: "A limit does not stop a session", text: "At a usage limit the same session continues on another account you allowed." },
];

const Both = () => (
  <svg width="22" height="10" viewBox="0 0 22 10" aria-hidden className="shrink-0 text-accent">
    <path d="M1 5h20M5 1 1 5l4 4M17 1l4 4-4 4" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

const Vertical = () => (
  <svg width="10" height="26" viewBox="0 0 10 26" aria-hidden className="shrink-0 text-accent">
    <path d="M5 1v24M1 5l4-4 4 4M1 21l4 4 4-4" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

const Arrow = () => (
  <svg width="16" height="10" viewBox="0 0 16 10" aria-hidden className="shrink-0 text-ink-faint">
    <path d="M0 5h13M9 1l4 4-4 4" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

/** The recommended way to work with shellrunner, as a short flow with one sentence per step. */
export function WorkflowSettings() {
  return (
    <>
      <div data-workflow-chain className="flex flex-col gap-3 rounded-sm border border-line bg-field px-3 py-3">
        <div className="flex flex-wrap items-center gap-2">
          {CHAIN.map((name, i) => (
            <span key={name} className="flex items-center gap-2">
              <span className={i === 2 ? "rounded-xs border border-accent px-2 py-1 text-sm font-medium text-accent" : "rounded-xs border border-line-strong px-2 py-1 text-sm text-ink"}>{name}</span>
              {i < CHAIN.length - 1 && <Arrow />}
            </span>
          ))}
        </div>
        <div data-workflow-link className="flex items-center gap-2 pl-4">
          <Vertical />
          <span className="text-sm text-ink-muted">Chef session starts agents, agents report back</span>
        </div>
        <div data-workflow-agents className="flex flex-wrap items-center gap-2 rounded-xs border border-dashed border-line-strong px-2 py-2">
          {AGENTS.map((name, i) => (
            <span key={i} className="flex items-center gap-2">
              <span className="rounded-xs border border-line-strong px-2 py-1 text-sm text-ink">{name}</span>
              {i < AGENTS.length - 1 && <Both />}
            </span>
          ))}
          <span className="text-sm text-ink-muted">start from the chef, message each other, report back</span>
        </div>
      </div>
      <SectionLabel className="mt-5 mb-1">Recommended workflow</SectionLabel>
      <ol data-workflow-steps className="m-0 list-none divide-y divide-line border-t border-line p-0">
        {STEPS.map((s, i) => (
          <li key={s.title} className="flex gap-3 py-2.5">
            <span className="mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full border border-line-strong font-mono text-micro text-ink-muted">{i + 1}</span>
            <div className="min-w-0">
              <div className="font-medium">{s.title}</div>
              <div className="text-sm text-ink-muted">{s.text}</div>
            </div>
          </li>
        ))}
      </ol>
    </>
  );
}
