import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink } from "lucide";
import { useState } from "react";
import { activate } from "../../app/commands";
import { openDialog, useApp } from "../../app/store";
import { clock } from "../../domain/limits";
import { DO, shownOf, waitingFor, type Waiting } from "../../domain/waiting";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Tip } from "../../ui/Tooltip";
import { About, AboutNeed, Families, OpenedRow, PullRequestColumn, Row, starterOf } from "./Sidebar";

/** A held call is answered in its dialog, all else at the agent or, without one here, on GitHub. */
function open({ need, ws, pullRequest }: Waiting) {
  if (need.kind === "call" && !ws?.peer) openDialog({ kind: "calls" });
  else if (ws) activate(ws.id);
  else if (pullRequest) void openUrl(pullRequest.url);
}

const Todo = ({ entry }: { entry: Waiting }) => (
  <button
    type="button"
    data-todo={entry.need.kind}
    className="shrink-0 rounded-xs text-xs font-medium text-accent focus-ring hover:underline"
    onClick={(e) => {
      e.stopPropagation();
      open(entry);
    }}
    onDoubleClick={(e) => e.stopPropagation()}
  >
    {DO[entry.need.kind]}
  </button>
);

function Entry({ entry }: { entry: Waiting }) {
  const { ws, family } = entry;
  if (ws && family)
    return (
      <>
        <OpenedRow ws={ws} session={starterOf(ws)} level={1} todo={<Todo entry={entry} />} />
        {family.opened.length > 0 && (
          <div role="group" aria-label={`Started by ${ws.name}`} className="bg-canvas">
            <Families list={family.opened} zone={ws.id} session={ws} level={2} />
          </div>
        )}
      </>
    );
  const about = ws ? (
    <About ws={ws} />
  ) : (
    <>
      <div>{entry.name}</div>
      <AboutNeed need={entry.need} />
      {entry.project && <div className="font-mono text-micro text-ink-muted">{entry.project}</div>}
      {entry.pullRequest && <div className="text-ink-muted">No agent here. Opens on GitHub.</div>}
    </>
  );
  return (
    <Tip label={about} side="right">
      <Row short onClick={() => open(entry)}>
        <PullRequestColumn pr={entry.pullRequest} always />
        <span className="min-w-0 flex-1 truncate">{entry.name}</span>
        <Todo entry={entry} />
        <span className="flex w-3.5 shrink-0 justify-end text-ink-faint">{!ws && entry.pullRequest && <Icon node={ExternalLink} size={12} />}</span>
      </Row>
    </Tip>
  );
}

/** What waits for the user, of all computers and projects, above everything else; one pale line while nothing does. */
export function ForYou() {
  const { host } = useApp();
  const [all, setAll] = useState(false);
  if (!host) return null;
  const list = waitingFor(host);
  const shown = shownOf(list, all);
  const { at, error } = host.mine ?? { at: null, error: null };
  return (
    <section aria-label="For you" data-section="For you" className="pb-1">
      <div className="sticky top-0 layer-raised flex h-7 items-center gap-2 bg-chrome px-3">
        <span className={cn("label-mono flex-1", list.length ? "text-ink" : "text-ink-faint")}>For you</span>
        {list.length > 0 ? (
          <span data-count className="min-w-4.5 rounded-xs bg-accent px-1 text-center font-mono text-micro leading-4 font-bold text-accent-ink">
            {list.length}
          </span>
        ) : (
          !error && <span className="text-xs text-ink-faint">{at ? "nothing" : "asking GitHub"}</span>
        )}
      </div>
      {error && (
        <Tip label={error} side="right">
          <div data-github-error className="px-3 pb-1 text-xs text-warn">
            {at ? `GitHub does not answer, as of ${clock(at)}` : "GitHub does not answer"}
          </div>
        </Tip>
      )}
      {shown.map((entry) => (
        <div key={entry.key} data-for-you={entry.need.kind}>
          <Entry entry={entry} />
        </div>
      ))}
      {(shown.length < list.length || all) && (
        <button type="button" className="h-control-sm w-full px-3 text-left text-xs text-ink-muted focus-ring hover:bg-hover hover:text-ink" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `${list.length - shown.length} more`}
        </button>
      )}
    </section>
  );
}
