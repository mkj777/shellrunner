import { CornerLeftUp } from "lucide";
import { type CSSProperties, Fragment } from "react";
import { type Step, stepNumber, WORKFLOW } from "../../domain/workflow";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { WHO_DOT, WhoName } from "./WorkflowParts";

const mine = (step: Step) => step.who === "you";
const Head = ({ className }: { className: string }) => <i className={cn("absolute size-1.5 rotate-45 border-line-hover", className)} />;

/** From one box to the next: straight down, or over to the other side. */
function Forward({ from, to }: { from: Step; to: Step }) {
  if (mine(from) === mine(to))
    return (
      <span aria-hidden className={cn("relative row-start-(--row) h-4", mine(from) ? "col-start-2" : "col-start-4")}>
        <i className="absolute inset-y-0 left-1/2 border-l border-line-hover" />
        <Head className="bottom-0.5 left-1/2 -translate-x-[2.5px] border-r border-b" />
      </span>
    );
  const right = mine(from);
  return (
    <span aria-hidden className={cn("relative row-span-2 row-start-(--box)", right ? "col-start-4 -ml-5" : "col-start-2 -mr-5")}>
      <i className={cn("absolute top-1/2 bottom-0 border-t border-line-hover", right ? "right-1/2 left-0 rounded-tr-md border-r" : "right-0 left-1/2 rounded-tl-md border-l")} />
      <Head className={cn("bottom-0.5 border-r border-b", right ? "right-1/2 translate-x-[2.5px]" : "left-1/2 -translate-x-[2.5px]")} />
    </span>
  );
}

/** The way back to an earlier box, in the margin on the left. */
function Back({ step, index }: { step: Step; index: number }) {
  const to = stepNumber(step.back!.to);
  const across = !mine(WORKFLOW[to - 1]);
  return (
    <Fragment>
      <i
        aria-hidden
        className={cn("col-start-1 my-7 rounded-l-md border border-r-0 border-dashed border-line-hover", across ? "ml-3" : "ml-0.5")}
        style={{ gridRow: `${to * 2 - 1} / ${index * 2 + 2}` }}
      />
      {across && (
        <span aria-hidden className="relative col-span-2 col-start-2 mt-7" style={{ gridRow: to * 2 - 1 }}>
          <i className="absolute inset-x-0 top-0 border-t border-dashed border-line-hover" />
          <Head className="-top-[2.5px] right-0.5 border-t border-r" />
        </span>
      )}
    </Fragment>
  );
}

export function WorkflowBoxes() {
  return (
    <ol className="m-0 grid list-none grid-cols-[1.5rem_1fr_1.25rem_1fr] p-0">
      {WORKFLOW.map((step, i) => step.back && <Back key={step.id} step={step} index={i} />)}
      {WORKFLOW.map((step, i) => (
        <li key={step.id} data-step={step.id} className="contents" style={{ "--box": i * 2 + 1, "--row": i * 2 + 2 } as CSSProperties}>
          <div className={cn("row-start-(--box) rounded-sm border bg-canvas px-2.5 py-1.5", mine(step) ? "col-start-2 border-flow-you" : "col-start-4 border-line-strong")}>
            <div className="flex items-center gap-1.5">
              <i aria-hidden className={cn("size-1.5 rounded-full", WHO_DOT[step.who])} />
              <WhoName who={step.who} />
            </div>
            <div>{step.title}</div>
            <p className="m-0 text-xs text-ink-muted">{step.text}</p>
            {step.back && (
              <p className="m-0 flex items-center gap-1 text-xs text-ink-secondary">
                <Icon node={CornerLeftUp} size={12} />
                {step.back.when}: back
                <span className="sr-only">to “{WORKFLOW[stepNumber(step.back.to) - 1].title}”</span>
              </p>
            )}
          </div>
          {WORKFLOW[i + 1] && <Forward from={step} to={WORKFLOW[i + 1]} />}
        </li>
      ))}
    </ol>
  );
}
