import { inspect } from "../../app/work";
import type { Item } from "../../domain/work";
import { DeviceTag, StatusTag } from "./workParts";

/** A task the main companion handed out. */
export const DelegateCard = ({ item }: { item: Item }) => {
  const says = item.says || item.task?.text;
  return (
    <div className="delegate-card">
      <div className="delegate-top">
        <StatusTag item={item} />
        <span className="row">
          <DeviceTag item={item} />
          {item.task?.model && <span className="chip lean">{item.task.model}</span>}
        </span>
      </div>
      <div className="delegate-title">{item.title}</div>
      {says && <div className="delegate-sub clipped">{says}</div>}
      <div className="row">
        <button type="button" className="btn-xs btn-secondary" onClick={() => inspect(item.key)}>
          {item.status === "question" ? "Answer" : item.task?.result ? "Read report" : "Open task"}
        </button>
      </div>
    </div>
  );
};
