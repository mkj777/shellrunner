import { ChevronRight } from "lucide";
import { happened, inspect, setWork, work } from "../../app/work";
import { useApp } from "../../app/store";
import { pullNumber, shortName, waitsForUser } from "../../domain/work";
import { Icon } from "../../ui/Icon";
import { Drawer } from "./Drawer";

const MOST = 60;

/** The time of today, or the day before that. */
function stamp(seconds: number): string {
  const at = new Date(seconds * 1000);
  const today = at.toDateString() === new Date().toDateString();
  return today ? at.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" }) : at.toLocaleDateString("en-GB", { day: "numeric", month: "short" });
}

/** What ended or needs the user since they last used the window. */
export function SinceVisit() {
  useApp();
  const all = happened().slice(0, MOST);
  const left = work.visit?.left;
  return (
    <Drawer title="Since last visit" left onClose={() => setWork({ since: false })}>
      <div className="list-table">
        {all.map(({ item, what }) => {
          const number = pullNumber(item);
          return (
            <button key={item.key} type="button" className="act-row" onClick={() => inspect(item.key)}>
              <span className="act-time">{stamp(item.at)}</span>
              <span className="grow">
                <span className="act-title">{item.title}</span>
                <span className="act-sub">
                  {what}{item.repository && ` in ${shortName(item.repository)}`}
                  {number ? ` #${number}` : ""}
                </span>
              </span>
              <Icon node={ChevronRight} size={13} className={waitsForUser(item) ? "tone-accent" : "muted"} />
            </button>
          );
        })}
      </div>
      {!all.length && <p className="muted list-none-note">Nothing has ended or asked for you{left ? ` since ${stamp(left)}` : ""}.</p>}
    </Drawer>
  );
}
