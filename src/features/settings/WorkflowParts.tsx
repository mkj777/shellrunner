import { WHO, type Who } from "../../domain/workflow";
import { cn } from "../../ui/cn";

export const WHO_DOT: Record<Who, string> = { you: "bg-flow-you", agents: "bg-flow-agents", shellrunner: "bg-flow-shellrunner", github: "bg-flow-github" };
export const WHO_TEXT: Record<Who, string> = { you: "text-flow-you", agents: "text-flow-agents", shellrunner: "text-flow-shellrunner", github: "text-flow-github" };

export const WhoName = ({ who }: { who: Who }) => <span className={cn("shrink-0 font-mono text-micro", WHO_TEXT[who])}>{WHO[who].name}</span>;
