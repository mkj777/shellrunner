import { call } from "./host";

const STATE = "shellrunner.state.v1";
const SETTINGS = "shellrunner.settings.v1";
const DONE = "shellrunner.migrated.v1";

interface Saved {
  kind?: string;
  cwd?: string;
  url?: string;
  views?: Saved[];
  a?: Saved;
  b?: Saved;
}

const leaves = (n: Saved): Saved[] => (n.kind === "split" ? [...leaves(n.a!), ...leaves(n.b!)] : n.kind === "group" ? n.views! : [n]);

const read = (key: string) => {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
};

/** Hands what earlier versions kept in the window over to the session host. */
export async function migrate(empty: boolean) {
  if (localStorage.getItem(DONE)) return;
  localStorage.setItem(DONE, "1");
  const old = read(SETTINGS);
  const ignore = () => {};
  if (old) {
    if (old.startDir) await call("settings.set", { startDir: old.startDir }).catch(ignore);
    for (const [account, name] of Object.entries(old.accountNames ?? {})) await call("account.set", { account, name }).catch(ignore);
    for (const account of old.hiddenAccounts ?? []) await call("account.set", { account, hidden: true }).catch(ignore);
    for (const [account, takesOver] of Object.entries(old.autoHandover ?? {})) await call("account.set", { account, takesOver }).catch(ignore);
  }
  if (!empty) return;
  for (const w of read(STATE)?.workspaces ?? []) {
    const tabs: Saved[] = w.root ? leaves(w.root) : [{ cwd: w.cwd }];
    const params = (t: Saved) => (t.kind === "browser" ? { kind: "browser", url: t.url } : { cwd: t.cwd });
    try {
      const made = await call("workspace.create", { ...params(tabs[0]), account: w.accountId || undefined });
      for (const t of tabs.slice(1)) await call("tab.new", { workspace: made.workspace, ...params(t) });
      if (w.customName) await call("workspace.rename", { workspace: made.workspace, name: w.customName });
      if (w.pinned) await call("workspace.pin", { workspace: made.workspace, pinned: true });
    } catch {}
  }
}
