import { CircleCheck, GitMerge, GitPullRequest, GitPullRequestDraft, ListTodo, MessageCircle } from "lucide";
import { openProject, talkAbout } from "../../app/chat";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useApp } from "../../app/store";
import { approve, inspect, work } from "../../app/work";
import { since } from "../../domain/limits";
import { labelOf, ownerOf, pullNumber, pullUrl, topic, waitsForUser, type Item } from "../../domain/work";
import type { Companion } from "../../domain/chat";
import type { System } from "../../domain/types";
import { SystemMark } from "../../ui/brand/SystemMark";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";

export const when = (seconds: number) => (seconds ? since(seconds * 1000) || "now" : "");

export function WorkIcon({ item, size = 14 }: { item: Item; size?: number }) {
  const { status } = item;
  const asks = status === "question" || status === "fix" || status === "blocked";
  if (!pullNumber(item)) return <Icon node={status === "done" ? CircleCheck : ListTodo} size={size} stroke={1.7} className={asks ? "tone-warn" : waitsForUser(item) ? "tone-accent" : status === "running" ? "tone-run" : "muted"} />;
  if (status === "merged") return <Icon node={GitMerge} size={size} stroke={1.7} className="tone-merged" />;
  if (waitsForUser(item)) return <Icon node={item.pull?.draft === false ? GitPullRequest : GitPullRequestDraft} size={size} stroke={1.7} className={asks ? "tone-warn" : "tone-accent"} />;
  return <Icon node={GitPullRequest} size={size} stroke={1.7} className={status === "merging" ? "tone-ok" : status === "running" || status === "checking" ? "tone-run" : "muted"} />;
}

export const StatusTag = ({ item }: { item: Item }) => <span className={`status-tag st-${item.status}`}>{labelOf(item)}</span>;

/** The computer a piece of work is on, if its agent runs on another one than this. */
export function placeOf(item: Item): { computer: string; system: System | null } | null {
  const at = item.task?.computer ? item.task : item.pull?.at?.computer ? item.pull.at : null;
  return at ? { computer: at.computer!, system: at.system ?? null } : null;
}

export function DeviceTag({ item, size = 10 }: { item: Item; size?: number }) {
  const at = placeOf(item);
  if (!at) return null;
  return (
    <span className="device-tag remote">
      {at.system && <SystemMark system={at.system} size={size} />}
      <span>{at.computer}</span>
    </span>
  );
}

export const DiffStat = ({ of }: { of?: { added: number; removed: number } }) =>
  of ? (
    <span>
      <span className="diffstat-add">+{of.added}</span> <span className="diffstat-del">-{of.removed}</span>
    </span>
  ) : null;

/** What GitHub says about it in a few words, as far as it is worth knowing. */
export function checksText(item: Item): string {
  const { pull } = item;
  if (!pull) return "";
  if (pull.conflict) return "Merge conflict";
  if (pull.checks) return pull.checks === "failed" ? "Checks failed" : "Checks running";
  return pull.draft ? "Draft" : "";
}

/** The chat that is asked about a project's work. */
export const useOwner = (repository: string, folder?: string): Companion | undefined => ownerOf(useApp().host?.companions ?? [], repository, folder);

interface Talk {
  about: string;
  repository: string;
  folder?: string;
  /** Only the icon, for rows. */
  small?: boolean;
  label?: string;
}

/** Takes a piece of work into the chat of its project, as what the next message is about. */
export function TalkButton({ about, repository, folder, small, label }: Talk) {
  const owner = useOwner(repository, folder);
  if (!owner && !folder) return null;
  const go = () => {
    inspect("");
    if (owner) talkAbout(owner, about);
    else openProject(folder!);
  };
  const says = owner ? `Talk to ${owner.name}` : "Open a chat";
  return small ? (
    <button type="button" className="icon-btn row-talk" title={says} aria-label={says} onClick={go}>
      <Icon node={MessageCircle} size={13} stroke={1.7} />
    </button>
  ) : (
    <button type="button" className="btn-sm btn-quiet" onClick={go}>
      <Icon node={MessageCircle} size={13} stroke={1.7} />
      {(owner && label) || says}
    </button>
  );
}

export const GitHubButton = ({ url, small }: { url: string; small?: boolean }) => (
  <button type="button" className={cn(small ? "btn-xs" : "btn-sm", "btn-quiet")} onClick={() => void openUrl(url)}>
    GitHub
  </button>
);

/** Whether the user can say that it is good: whatever does not go on by itself and is not broken. */
export const canApprove = (i: Item) => ["look", "merge", "report", "checking"].includes(i.status) && (i.status !== "checking" || !!i.pull);

export function ApproveButton({ item, main, small }: { item: Item; main?: boolean; small?: boolean }) {
  const busy = !!work.busy[item.key];
  return (
    <button type="button" className={cn(small ? "btn-xs" : "btn-sm", main ? "btn-primary" : "btn-approve-soft")} disabled={busy} onClick={() => void approve(item)}>
      {busy ? "One moment…" : item.pull ? "Looks good" : "Mark done"}
    </button>
  );
}

/** What the user can do about a piece of work right now; the first action is the main one. */
export function Actions({ item, main }: { item: Item; main?: boolean }) {
  const { status, task } = item;
  const url = pullUrl(item);
  const talk = <TalkButton about={topic(item)} repository={item.repository} folder={placeOf(item) ? undefined : task?.folder} label={status === "question" ? "Discuss" : undefined} />;
  const change = (soft: boolean) => (
    <button type="button" className={cn("btn-sm", soft ? "btn-secondary" : "btn-primary")} onClick={() => inspect(item.key, true)}>
      Ask for changes
    </button>
  );
  return (
    <>
      {canApprove(item) && <ApproveButton item={item} main={main} />}
      {(status === "look" || status === "merge" || status === "checking") && !!url && change(true)}
      {(status === "fix" || status === "blocked") && change(!main)}
      {status === "question" && !main && (
        <button type="button" className="btn-sm btn-secondary" onClick={() => inspect(item.key)}>
          Answer
        </button>
      )}
      {talk}
    </>
  );
}

export const Wrong = ({ text }: { text?: string }) =>
  text ? (
    <p className="work-wrong" role="alert">
      {text}
    </p>
  ) : null;
