/** Who does a step. It also says what the step rests on: only `shellrunner` happens by itself, and `github` needs a set-up CI. */
export type Who = "you" | "agents" | "shellrunner" | "github";

export const WHO: Record<Who, { name: string; about: string }> = {
  you: { name: "You", about: "you are needed" },
  agents: { name: "Agents", about: "a way of working" },
  shellrunner: { name: "shellrunner", about: "happens by itself" },
  github: { name: "GitHub", about: "needs a set-up CI" },
};

export interface Step {
  id: string;
  who: Who;
  title: string;
  text: string;
  /** The way back to an earlier step, and when it is taken. */
  back?: { to: string; when: string };
}

/** The recommended workflow, in order. The picture, its text and what a screen reader gets all come from here. */
export const WORKFLOW: Step[] = [
  { id: "base", who: "agents", title: "Prepare the project once", text: "PRD, CLAUDE.md, architecture, UI basis, one check script, a CI that runs it, and a guide to trying the app." },
  { id: "idea", who: "you", title: "Bring an idea", text: "An idea, a bug or a wish goes to the main session." },
  { id: "issues", who: "agents", title: "Turn it into issues", text: "The main session writes down the goal and gives what belongs together to one agent." },
  { id: "open", who: "shellrunner", title: "Open a workspace per task", text: "Each agent gets a worktree and a branch of its own." },
  { id: "build", who: "agents", title: "Build and try it", text: "Many agents work at once. The pull request stays a draft, and whoever is stuck asks you." },
  { id: "report", who: "agents", title: "Say what is finished", text: "The main session names what can pass and where a look pays off." },
  { id: "look", who: "you", title: "Look at the result", text: "If it fits, mark the pull request as ready for review. Only you do that.", back: { to: "build", when: "Does not fit" } },
  { id: "review", who: "github", title: "Review once", text: "Checks and one review run. If the review finds something, a fixer goes over it once." },
  { id: "merge", who: "you", title: "Merge", text: "When the checks are green and nothing is open.", back: { to: "build", when: "Something is open" } },
  { id: "tidy", who: "shellrunner", title: "Clean up", text: "The agent slept until now. Its workspace closes, and its worktree goes if nothing in it gets lost." },
  { id: "release", who: "you", title: "Release and use it", text: "Small and often.", back: { to: "idea", when: "You notice something" } },
];

/** What happens beside the steps, at any time. */
export const ALONGSIDE: { who: Who; text: string }[] = [
  { who: "shellrunner", text: "When an account is full, its session goes on with another one that takes over." },
  { who: "you", text: "When an agent needs an approval, you are asked in the window or on the iPhone." },
  { who: "agents", text: "What held an agent up stands in its pull request, and the workflow gets better from it." },
];

export const stepNumber = (id: string) => WORKFLOW.findIndex((s) => s.id === id) + 1;
