import { invoke } from "@tauri-apps/api/core";
import { Coffee, Plus, Settings } from "lucide";
import { useEffect, useState } from "react";
import { chats, dock, quickStart, showChat, shownChat } from "../../app/chat";
import { openSettings, request } from "../../app/commands";
import { useApp } from "../../app/store";
import { projectsOf, sameFolder, type Project } from "../../domain/chat";
import { isMac } from "../../infra/platform";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";

function ProjectTile({ project, active }: { project: Project; active: boolean }) {
  const owner = project.chats[0]!;
  const n = project.tasks.length;
  const tone = project.asks ? "warn" : project.waits && "attn";
  const says = [`${project.name}, ${owner.name}`, n > 0 && `${n} open ${n === 1 ? "task" : "tasks"}`, project.waits && "waits for you"].filter(Boolean).join(", ");
  return (
    <button type="button" data-project={project.path} className={cn("dock-tile repo-tile", active && "active")} aria-current={active} title={says} aria-label={says} onClick={() => showChat(owner)}>
      <Figure shape={owner.shape} color={owner.color} size={32} />
      {(n > 0 || project.waits) && <span className={cn("dock-count", tone)}>{n || ""}</span>}
    </button>
  );
}

/** Whether the computer is kept awake and how to change that; a Mac does it with a system setting. */
function useAwake(): [boolean, () => void] {
  const host = !!useApp().host?.settings.awake;
  const [mac, setMac] = useState(false);
  useEffect(() => {
    if (!isMac) return;
    const read = () => invoke<boolean>("sleep_disabled").then((v) => setMac(!!v), () => {});
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, []);
  if (isMac) return [mac, () => invoke<boolean>("set_sleep_disabled", { on: !mac }).then((v) => setMac(!!v), (e) => console.error(e))];
  return [host, () => request("awake.set", { on: !host })];
}

export function Dock() {
  const { host } = useApp();
  const [awake, toggleAwake] = useAwake();
  const projects = projectsOf(host!, host!.companions ?? []);
  const open = dock().flatMap((path) => projects.find((p) => sameFolder(p.path, path)) ?? []);
  const elsewhere = projects.some((p) => p.waits && !open.includes(p));
  const shown = shownChat()?.project || chats.project;
  return (
    <nav className="dock-rail" aria-label="Projects">
      {open.length > 0 && <span className="dock-label">Repos</span>}
      {open.map((p) => (
        <ProjectTile key={p.path} project={p} active={!!shown && sameFolder(shown, p.path)} />
      ))}
      <button type="button" className="dock-tile" title="Open a project or start a new chat (Ctrl+K)" aria-label={elsewhere ? "Open a project or start a new chat; another project waits for you" : "Open a project or start a new chat"} onClick={() => quickStart(true)}>
        <Icon node={Plus} size={16} stroke={1.7} />
        {elsewhere && <i className="dock-waits" />}
      </button>
      <span className="spacer" />
      <div className="dock-util-group">
        <button type="button" className={cn("dock-tile", awake && "awake")} aria-pressed={awake} title={awake ? "Keeping the computer awake" : "Keep the computer awake"} aria-label="Keep the computer awake" onClick={toggleAwake}>
          <Icon node={Coffee} size={16} stroke={1.7} />
        </button>
        <button type="button" className="dock-tile" title="Settings" aria-label="Settings" onClick={() => openSettings()}>
          <Icon node={Settings} size={16} stroke={1.7} />
        </button>
      </div>
    </nav>
  );
}
