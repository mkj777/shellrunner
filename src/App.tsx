import { DeviceChoice } from "./features/workspaces/DeviceChoice";
import { useEffect, useRef } from "react";
import { focus, focusedTab, focusLauncher, inChats, launcherShown, reportFocus } from "./app/commands";
import { app, closeDialog, closeMenu, finishDialog, useApp } from "./app/store";
import { AddAccountDialog } from "./features/accounts/AddAccountDialog";
import { setOccluder, suppressBrowsers, syncBrowsers } from "./features/browser/BrowserView";
import { CallsDialog } from "./features/calls/CallsDialog";
import { ChatView } from "./features/chat/ChatView";
import { PairDialog } from "./features/devices/PairDialog";
import { SettingsDialog } from "./features/settings/SettingsDialog";
import { SetupDialog } from "./features/setup/SetupDialog";
import { WelcomeDialog } from "./features/setup/WelcomeDialog";
import { CompareDialog } from "./features/sync/CompareDialog";
import { Sidebar } from "./features/sidebar/Sidebar";
import { UpdateDialog } from "./features/updates/UpdateDialog";
import { ResizeEdges, TitleBar } from "./features/window/WindowFrame";
import { Stages } from "./features/workspaces/Stages";
import { CloseDialog } from "./features/workspaces/CloseDialog";
import { views } from "./features/workspaces/views";
import { isMac } from "./infra/platform";
import { Button } from "./ui/Button";
import { cn } from "./ui/cn";
import { Dialog, DialogActions, DialogBody } from "./ui/Dialog";
import { PointMenu } from "./ui/Menu";
import { TooltipProvider } from "./ui/Tooltip";

function DialogHost() {
  const { dialog } = useApp();
  const ok = useRef<HTMLButtonElement>(null);
  if (!dialog) return null;
  switch (dialog.kind) {
    case "settings":
      return <SettingsDialog />;
    case "calls":
      return <CallsDialog />;
    case "device":
      return <DeviceChoice />;
    case "update":
      return <UpdateDialog offer={dialog.offer} info={dialog.info} answer={dialog.answer} />;
    case "close":
      return <CloseDialog name={dialog.name} closing={dialog.closing} answer={dialog.answer} />;
    case "account":
      return <AddAccountDialog />;
    case "compare":
      return <CompareDialog key={dialog.peer} first={dialog.peer} connected={dialog.connected} />;
    case "setup":
      return <SetupDialog status={dialog.status} />;
    case "welcome":
      return <WelcomeDialog />;
    case "pair":
      return <PairDialog {...dialog} />;
    case "error":
      return (
        <Dialog title="That did not work" onClose={closeDialog} initialFocus={ok}>
          <DialogBody>
            <p className="m-0 [overflow-wrap:anywhere] select-text">{dialog.text}</p>
          </DialogBody>
          <DialogActions>
            <Button ref={ok} variant="primary" onClick={closeDialog}>
              OK
            </Button>
          </DialogActions>
        </Dialog>
      );
    case "confirm": {
      const yes = () => {
        dialog.answer(true);
        finishDialog();
      };
      return (
        <Dialog title={dialog.title} onClose={closeDialog} initialFocus={ok}>
          <DialogBody>
            <p className="m-0">{dialog.text}</p>
          </DialogBody>
          <DialogActions>
            <Button onClick={closeDialog}>{dialog.cancel}</Button>
            <Button ref={ok} variant="primary" onClick={yes}>
              {dialog.ok}
            </Button>
          </DialogActions>
        </Dialog>
      );
    }
  }
}

function MenuHost() {
  const { menu } = useApp();
  const from = useRef<HTMLElement | null>(null);
  const seen = useRef<typeof menu>(null);
  if (menu && menu !== seen.current) from.current = document.activeElement as HTMLElement | null;
  seen.current = menu;
  if (!menu) return null;
  const back = () => {
    closeMenu();
    from.current?.focus();
  };
  return (
    <PointMenu
      x={menu.x}
      y={menu.y}
      items={menu.items}
      popupRef={(el) => {
        if (el) requestAnimationFrame(() => el.isConnected && setOccluder(el.getBoundingClientRect()));
        else setOccluder(null);
      }}
      onPick={(action) => {
        back();
        action();
      }}
      onClose={() => app.menu && back()}
    />
  );
}

/** Keeps the keyboard on the focused terminal and the native browsers in place. */
function useWindowEffects() {
  const { host, place, dialog, renaming } = useApp();
  const chat = inChats();
  const launcher = launcherShown() && !chat;
  const title = (!chat && host?.workspaces.find((w) => w.id === place.active)?.name) || "";
  useEffect(() => {
    document.title = title ? `${title} – shellrunner` : "shellrunner";
  }, [title]);
  const covered = !!dialog || launcher || chat;
  useEffect(() => suppressBrowsers(covered), [covered]);
  const asking = useRef(false);
  useEffect(() => {
    if (asking.current && !dialog && launcher) requestAnimationFrame(() => !app.dialog && focusLauncher());
    asking.current = !!dialog;
  }, [dialog, launcher]);
  useEffect(() => {
    syncBrowsers();
    if (covered) {
      if (launcher || chat) reportFocus();
      focus.shown = "";
      return;
    }
    const tab = focusedTab();
    const key = tab ? `${place.active}/${tab}` : "";
    if (key !== focus.shown && !renaming) {
      focus.shown = key;
      requestAnimationFrame(() => {
        if (tab && !app.renaming && !app.dialog && !launcherShown()) views.get(tab)?.focus();
      });
    }
    reportFocus();
  });
}

export function App() {
  const { maximized } = useApp();
  const chat = inChats();
  useWindowEffects();
  return (
    <TooltipProvider>
      <div className={cn("relative flex h-full overflow-hidden bg-canvas", isMac && "mac", !isMac && !maximized && "rounded-window border border-line-strong")}>
        {!maximized && !isMac && <ResizeEdges />}
        {chat ? (
          <ChatView />
        ) : (
          <>
            <Sidebar />
            <main className="flex min-w-0 flex-1 flex-col">
              <TitleBar />
              <Stages />
            </main>
          </>
        )}
      </div>
      <DialogHost />
      <MenuHost />
    </TooltipProvider>
  );
}
