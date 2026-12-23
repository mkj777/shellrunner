import { CornerLeftUp } from "lucide";
import { type Step, stepNumber, type Who, WORKFLOW } from "../../domain/workflow";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { WHO_DOT, WHO_TEXT, WhoName } from "./WorkflowParts";

const LANES: Who[] = ["you", "agents", "shellrunner", "github"];
const LANE = 20;
const FIRST = 30;
const MIDDLE = 14;
const lane = (who: Who) => FIRST + LANES.indexOf(who) * LANE;

/** From the dot of a step down to the next one, which may stand in another lane. */
function Forward({ from, to }: { from: Who; to: Who }) {
  const [a, b] = [lane(from), lane(to)];
  return (
    <i
      className={cn("absolute border-line-hover", a <= b ? "border-l" : "border-r", a !== b && "border-b", a < b && "rounded-bl-md", a > b && "rounded-br-md")}
      style={{ top: MIDDLE, height: "100%", left: Math.min(a, b), width: Math.abs(a - b) + 1 }}
    />
  );
}

/** The way back to an earlier step, left of the lanes. */
function Back({ step, index }: { step: Step; index: number }) {
  const to = stepNumber(step.back!.to);
  const x = step.back!.to === "build" ? 14 : 4;
  const [start, end] = [lane(step.who), lane(WORKFLOW[to - 1].who)];
  return (
    <span aria-hidden className="pointer-events-none relative col-start-1" style={{ gridRow: `${to} / ${index + 1}`, top: MIDDLE }}>
      <i className="absolute inset-y-0 rounded-l-md border border-r-0 border-dashed border-line-hover" style={{ left: x, width: Math.min(start, end) - x }} />
      <i className="absolute top-0 border-t border-dashed border-line-hover" style={{ left: start, width: Math.max(0, end - start) }} />
    </span>
  );
}

export function WorkflowGraph() {
  return (
    <ol className="relative m-0 grid list-none grid-cols-[110px_1fr] p-0">
      {WORKFLOW.map((step, i) => step.back && <Back key={step.id} step={step} index={i} />)}
      {WORKFLOW.map((step, i) => (
        <li key={step.id} data-step={step.id} className="col-span-2 col-start-1 grid grid-cols-subgrid" style={{ gridRow: i + 1 }}>
          <span aria-hidden className="relative">
            {WORKFLOW[i + 1] && <Forward from={step.who} to={WORKFLOW[i + 1].who} />}
            <i className={cn("absolute size-2.5 -translate-1/2 rounded-full ring-3 ring-chrome", WHO_DOT[step.who])} style={{ top: MIDDLE, left: lane(step.who) + 0.5 }} />
          </span>
          <div className="pt-1 pb-3">
            <div className="flex items-baseline justify-between gap-3">
              <span className={step.who === "you" ? WHO_TEXT.you : undefined}>{step.title}</span>
              <WhoName who={step.who} />
            </div>
            <p className="m-0 text-sm text-ink-muted">{step.text}</p>
            {step.back && (
              <p className="m-0 flex items-center gap-1 text-sm text-ink-muted">
                <Icon node={CornerLeftUp} size={12} />
                {step.back.when}: back to “{WORKFLOW[stepNumber(step.back.to) - 1].title}”
              </p>
            )}
          </div>
        </li>
      ))}
    </ol>
  );
}
