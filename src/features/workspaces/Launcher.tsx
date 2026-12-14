import { Folder, FolderOpen, GitBranch, Globe, SquareTerminal } from "lucide";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { claudeAccounts, closeLauncher, newWorkspace, pickFolder, request } from "../../app/commands";
import { ago } from "../../domain/limits";
import type { Recent } from "../../domain/types";
import { GithubMark } from "../../ui/brand/GithubMark";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { Icon } from "../../ui/Icon";
import { SectionLabel } from "../../ui/Parts";

const SECTIONS: [Recent["kind"], string][] = [
  ["github", "GitHub"],
  ["git", "Projects"],
  ["folder", "Folders"],
];
const SHOWN = 6;

function Choice({ mark, name, detail, meta, ...props }: { mark: ReactNode; name: string; detail?: string; meta?: string; autoFocus?: boolean; onClick: () => void }) {
  return (
    <button type="button" data-choice className="flex w-full items-center gap-3 rounded-sm px-3 py-2 text-left hover:bg-hover focus-visible:bg-selected focus-ring" {...props}>
      <span className="grid w-4 shrink-0 place-items-center text-ink-secondary">{mark}</span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-lg font-semibold">{name}</span>
        {detail && <span className="block truncate font-mono text-micro text-ink-muted">{detail}</span>}
      </span>
      {meta && <span className="shrink-0 font-mono text-micro text-ink-faint">{meta}</span>}
    </button>
  );
}

/** Where a new workspace starts: a plain terminal or a place worked in lately. */
export function Launcher() {
  const [recent, setRecent] = useState<Recent[]>([]);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    request<{ entries: Recent[] }>("recent.list").then((r) => setRecent(r?.entries ?? []));
  }, []);

  const keys = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") return closeLauncher();
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const all = [...box.current!.querySelectorAll<HTMLButtonElement>("[data-choice]")];
    all[(all.indexOf(document.activeElement as HTMLButtonElement) + step + all.length) % all.length]?.focus();
  };
  const open = (cwd?: string) => newWorkspace({ cwd });
  const accounts = claudeAccounts();

  return (
    <div ref={box} tabIndex={-1} data-launcher role="dialog" aria-label="New workspace" className="absolute inset-0 layer-notice overflow-y-auto scroll-thin bg-canvas" onKeyDown={keys}>
      <div className="mx-auto flex w-full max-w-[560px] flex-col gap-5 px-5 py-10">
        <div>
          <Choice mark={<Icon node={SquareTerminal} />} name="Terminal" detail="An empty terminal" meta="Enter" autoFocus onClick={() => open()} />
          <Choice mark={<Icon node={Globe} />} name="Browser" detail="A workspace that starts with a web page" onClick={() => newWorkspace({ kind: "browser" })} />
          <Choice mark={<Icon node={FolderOpen} />} name="Open folder…" onClick={() => pickFolder()} />
        </div>
        {accounts.length > 1 && (
          <section data-accounts>
            <SectionLabel className="px-3 pb-1">Terminal on an account</SectionLabel>
            {accounts.map((a) => (
              <Choice key={a.id} mark={<ProviderIcon provider="claude" />} name={a.name} meta={a.subscription ?? undefined} onClick={() => newWorkspace({ account: a.id })} />
            ))}
          </section>
        )}
        {SECTIONS.map(([kind, title]) => {
          const entries = recent.filter((r) => r.kind === kind).slice(0, SHOWN);
          if (!entries.length) return null;
          return (
            <section key={kind} data-recent={kind}>
              <SectionLabel className="px-3 pb-1">{title}</SectionLabel>
              {entries.map((r) => (
                <Choice
                  key={r.path}
                  mark={kind === "github" ? <GithubMark /> : <Icon node={kind === "git" ? GitBranch : Folder} />}
                  name={r.repo ?? r.name}
                  detail={r.path}
                  meta={ago(r.lastUsed * 1000)}
                  onClick={() => open(r.path)}
                />
              ))}
            </section>
          );
        })}
      </div>
    </div>
  );
}
