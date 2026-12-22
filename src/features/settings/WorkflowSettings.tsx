import { ALONGSIDE, WHO, type Who } from "../../domain/workflow";
import { cn } from "../../ui/cn";
import { SectionLabel } from "../../ui/Parts";
import { WorkflowBoxes } from "./WorkflowBoxes";
import { WorkflowGraph } from "./WorkflowGraph";
import { WHO_DOT, WhoName } from "./WorkflowParts";

/** The recommended way to work with shellrunner: a picture that explains and changes nothing. */
export const WorkflowSettings = () => (
  <div data-workflow className="py-1">
    <p className="m-0 text-ink-muted">A recommendation. shellrunner works just as well in other ways.</p>
    <ul className="m-0 mt-2 mb-3 grid list-none grid-cols-2 gap-x-4 gap-y-0.5 border-y border-line px-0 py-2 text-sm">
      {(Object.keys(WHO) as Who[]).map((who) => (
        <li key={who} className="flex items-center gap-2">
          <i aria-hidden className={cn("size-2 shrink-0 rounded-full", WHO_DOT[who])} />
          <span>
            {WHO[who].name}: <span className="text-ink-muted">{WHO[who].about}</span>
          </span>
        </li>
      ))}
    </ul>
    {localStorage.getItem("workflow") === "boxes" ? <WorkflowBoxes /> : <WorkflowGraph />}
    <SectionLabel className="mt-3 border-t border-line pt-3">At any time</SectionLabel>
    <ul className="m-0 list-none p-0 text-sm">
      {ALONGSIDE.map(({ who, text }) => (
        <li key={text} className="flex items-baseline justify-between gap-3 py-1">
          <span className="text-ink-muted">{text}</span>
          <WhoName who={who} />
        </li>
      ))}
    </ul>
  </div>
);
