import { openUrl } from "@tauri-apps/plugin-opener";
import type { Queue } from "../../domain/types";
import { cn } from "../../ui/cn";
import { SettingRow } from "../../ui/Parts";
import { Select } from "../../ui/Select";

const MOST = [1, 2, 3, 4, 5, 6, 8, 10, 15, 20];

const waits = ({ waiting, error }: Queue) => {
  if (waiting.length) return `${waiting.length} waiting`;
  return error ? null : "None waiting";
};

/** Whether issues with the label `start` get an agent by themselves, and what the others wait for. */
export function IssueQueue({ most, queue, onChange }: { most: number; queue?: Queue | null; onChange: (most: number) => void }) {
  const options = [{ value: 0, text: "Off" }, ...MOST.map((n) => ({ value: n, text: n === 1 ? "1 task at a time" : `${n} tasks at a time` }))];
  const on = most > 0;
  return (
    <div data-queue className="pb-1">
      <SettingRow
        title="Start issues"
        info="Issues of yours on GitHub with the label start get an agent each, the oldest first. Every task on this computer counts, except those that only wait for the merge."
        value={on && (queue ? waits(queue) : "Asking GitHub")}
        warning={on && queue?.error && `GitHub could not be asked: ${queue.error}`}
      >
        <Select label="Start issues" value={most} options={options} onChange={onChange} />
      </SettingRow>
      {on && !!queue?.waiting.length && (
        <ul className="m-0 mb-1 list-none space-y-1.5 border-l border-line p-0 pl-3 text-sm">
          {queue.waiting.map(({ repo, number, title, url, why, stuck }) => (
            <li key={url} className="min-w-0">
              <div className="flex items-baseline gap-2">
                <button type="button" onClick={() => void openUrl(url)} className="min-w-0 truncate rounded-xs text-left hover:underline focus-ring">
                  #{number} {title}
                </button>
                <span className="shrink-0 font-mono text-micro text-ink-faint">{repo.split("/").pop()}</span>
              </div>
              <div className={cn("[overflow-wrap:anywhere] select-text", stuck ? "text-warn" : "text-ink-muted")}>{why}</div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
