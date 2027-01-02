import { open as pickPath } from "@tauri-apps/plugin-dialog";
import { Folder, Plus, Search } from "lucide";
import { useEffect, useRef, useState } from "react";
import { chats, companions, dock, loadModels, openProject, places, quickStart, startChat, type Places } from "../../app/chat";
import { request } from "../../app/commands";
import { useApp } from "../../app/store";
import { folderName, sameFolder as same } from "../../domain/chat";
import { ago } from "../../domain/limits";
import { effortFor } from "../../domain/models";
import type { Recent } from "../../domain/types";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";
import { Modal } from "./Modal";

const KEY = "shellrunner.chat.start.v1";
const SHOWN = 30;

interface Picked {
  account: string;
  model: string;
  effort: string;
}

function lastPicked(): Partial<Picked> {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
}

export function QuickStart() {
  const { host } = useApp();
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<Places>({ entries: [], nearby: [] });
  const [picked, setPicked] = useState<Partial<Picked>>(lastPicked);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const { startDir } = host!.settings;
  useEffect(() => void places().then(setFound), [startDir]);
  useEffect(() => void loadModels(), []);

  const accounts = host!.accounts.filter((a) => !a.hidden && ["claude", "codex", "antigravity"].includes(a.kind));
  const account = accounts.find((a) => a.id === picked.account) ?? accounts.find((a) => a.id !== host!.settings.mainAccount) ?? accounts[0];
  const models = chats.models.filter((m) => m.provider === account?.kind && !m.blocked);
  const model = models.find((m) => m.id === picked.model);
  const effort = model && picked.effort ? effortFor(model.efforts, picked.effort) : "";
  const choose = (next: Partial<Picked>) => {
    const now = { ...picked, account: account?.id, ...next };
    setPicked(now);
    localStorage.setItem(KEY, JSON.stringify(now));
  };
  const chosen = { account: account?.id, model: model?.cli ?? undefined, effort: effort || undefined };

  const q = query.trim().toLowerCase();
  const all = [...found.entries.filter((r) => r.kind !== "folder"), ...found.nearby].filter((r, i, l) => l.findIndex((o) => same(o.path, r.path)) === i);
  const hits = all.filter((r) => `${r.name} ${r.repo ?? ""} ${ownerOf(r)?.name ?? ""}`.toLowerCase().includes(q)).slice(0, SHOWN);
  function ownerOf(r: Recent) {
    return companions().filter((c) => c.project && !c.main && same(c.project, r.path)).sort((a, b) => b.used - a.used)[0];
  }
  const open = (path: string) => {
    quickStart(false);
    openProject(path, chosen);
  };
  const begin = () => account && startChat({ ...chosen, text: query.trim() || undefined });
  const pick = async () => {
    const dir = await pickPath({ directory: true, multiple: false, title: "Folder of the project" });
    if (typeof dir === "string") open(dir);
  };
  const change = async () => {
    const dir = await pickPath({ directory: true, multiple: false, title: "Folder with your repositories" });
    if (typeof dir === "string") await request("settings.set", { startDir: dir });
  };
  const keys = (e: React.KeyboardEvent) => {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step || (e.target as HTMLElement).tagName === "SELECT") return;
    e.preventDefault();
    const rows: HTMLElement[] = [input.current!, ...list.current!.querySelectorAll<HTMLElement>(".launch-row")];
    rows[(rows.indexOf(document.activeElement as HTMLElement) + step + rows.length) % rows.length]?.focus();
  };

  return (
    <Modal label="Open a project or start a chat" onClose={() => quickStart(false)} initialFocus={input}>
      <div onKeyDown={keys}>
        <div className="launch-search">
          <Icon node={Search} size={16} stroke={1.7} />
          <input
            ref={input}
            value={query}
            placeholder="Open a project or type a topic for a quick chat…"
            aria-label="Open a project or start a chat"
            onChange={(e) => setQuery(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key !== "Enter") return;
              e.preventDefault();
              if (q && hits[0]?.name.toLowerCase().startsWith(q)) open(hits[0].path);
              else if (q) begin();
            }}
          />
          <button type="button" className="kbd" aria-label="Close" onClick={() => quickStart(false)}>
            Esc
          </button>
        </div>
        <div ref={list} className="launch-body">
          {account ? (
            <div className="launch-quick-chat">
              <div className="row launch-first">
                <ProviderIcon provider={account.kind} size={14} />
                <b className="truncate grow">{q ? `Start chat: “${query.trim()}”` : "Start a chat without a project"}</b>
                <button type="button" className="btn-xs btn-primary" onClick={begin}>
                  <Icon node={Plus} size={12} stroke={1.9} />
                  Start
                </button>
              </div>
              <div className="launch-inline-opts">
                <select className="launch-sel" aria-label="Account" value={account.id} onChange={(e) => choose({ account: e.currentTarget.value, model: "", effort: "" })}>
                  {accounts.map((a) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                    </option>
                  ))}
                </select>
                <select className="launch-sel" aria-label="Model" value={model?.id ?? ""} onChange={(e) => choose({ model: e.currentTarget.value })}>
                  <option value="">Default model</option>
                  {models.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.name}
                    </option>
                  ))}
                </select>
                {!!model?.efforts.length && (
                  <select className="launch-sel" aria-label="Effort" value={effort} onChange={(e) => choose({ effort: e.currentTarget.value })}>
                    <option value="">Default effort</option>
                    {model.efforts.map((e) => (
                      <option key={e} value={e}>
                        {e}
                      </option>
                    ))}
                  </select>
                )}
                <span className="muted launch-hint">Also for new projects, change it anytime</span>
              </div>
            </div>
          ) : (
            <p className="side-none">Add an account in the settings to start a chat.</p>
          )}
          <div className="launch-cat">
            <span>Projects</span>
            <span>1 click to open</span>
          </div>
          {hits.map((r) => {
            const owner = ownerOf(r);
            return (
              <button key={r.path} type="button" className="launch-row" title={r.path} onClick={() => open(r.path)}>
                {owner ? <Figure shape={owner.shape} color={owner.color} size={22} /> : <Icon node={Folder} size={15} className="launch-folder" />}
                <span className="grow truncate">
                  <b>{r.name}</b>
                  <span className="muted"> {owner?.name ?? r.repo ?? r.path}</span>
                </span>
                {dock().some((p) => same(p, r.path)) ? <span className="chip accent">Open</span> : <span className="mono muted launch-when">{r.lastUsed ? ago(r.lastUsed * 1000) : ""}</span>}
              </button>
            );
          })}
          {!hits.length && <p className="side-none">{q ? "No matching projects" : "No projects yet. Open a folder to begin."}</p>}
        </div>
        <div className="launch-foot">
          <button type="button" className="btn-xs btn-quiet" title="Its repositories are listed here" onClick={change}>
            <Icon node={Folder} size={13} />
            <span className="mono">{startDir ? folderName(startDir) : "Choose the folder of your repositories"}</span>
          </button>
          <button type="button" className="btn-xs btn-quiet" onClick={pick}>
            Open folder…
          </button>
        </div>
      </div>
    </Modal>
  );
}
