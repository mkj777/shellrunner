import { X } from "lucide";
import { useRef, useState } from "react";
import { useApp } from "../../app/store";
import { setWork, work, writeIssue } from "../../app/work";
import { AUTOPILOT, shortName, START } from "../../domain/work";
import { Icon } from "../../ui/Icon";
import { Modal } from "./Modal";
import { Wrong } from "./workParts";

/** Writes an issue for the project in the column. */
export function NewIssue() {
  useApp();
  const repo = work.writes;
  const title = useRef<HTMLInputElement>(null);
  const [issue, setIssue] = useState({ title: "", body: "", start: true, autopilot: false });
  const set = (what: Partial<typeof issue>) => setIssue({ ...issue, ...what });
  const close = () => setWork({ writes: "" });
  const busy = !!work.busy[repo];
  return (
    <Modal label={`New issue in ${shortName(repo)}`} onClose={close} initialFocus={title}>
      <div className="dlg-head">
        <h3>New issue in {shortName(repo)}</h3>
        <button type="button" className="icon-btn" aria-label="Close" onClick={close}>
          <Icon node={X} size={16} />
        </button>
      </div>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void writeIssue(repo, issue);
        }}
      >
        <div className="dlg-body">
          <label className="dlg-field">
            <span>Title</span>
            <input ref={title} required maxLength={200} value={issue.title} placeholder="Add keyboard shortcut to switch active projects" onChange={(e) => set({ title: e.currentTarget.value })} />
          </label>
          <label className="dlg-field">
            <span>What and why</span>
            <textarea rows={5} value={issue.body} placeholder="Goal, reason and when it is done" onChange={(e) => set({ body: e.currentTarget.value })} />
          </label>
          <div className="row dlg-checks">
            <label>
              <input type="checkbox" checked={issue.start} onChange={(e) => set({ start: e.currentTarget.checked })} /> Arm <code className="mono">{START}</code>
            </label>
            <label>
              <input type="checkbox" checked={issue.autopilot} onChange={(e) => set({ autopilot: e.currentTarget.checked })} /> Enable <code className="mono">{AUTOPILOT}</code>
            </label>
          </div>
          <Wrong text={work.wrong[repo]} />
        </div>
        <div className="dlg-foot">
          <button type="button" className="btn btn-quiet" onClick={close}>
            Cancel
          </button>
          <button type="submit" className="btn btn-primary" disabled={!issue.title.trim() || busy}>
            {busy ? "Creating…" : "Create issue"}
          </button>
        </div>
      </form>
    </Modal>
  );
}
