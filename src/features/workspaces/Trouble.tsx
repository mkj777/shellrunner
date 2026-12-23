import { useEffect, useState } from "react";
import { replaceSilentHost, restartEverything } from "../../app/session";
import { useApp } from "../../app/store";
import { BrandMark } from "../../ui/brand/BrandMark";
import { Button } from "../../ui/Button";

/** Long enough that a normal start does not show it. */
const SHOWN_AFTER = 1500;

/** Stands over the workspace area while the terminals cannot be used: what is going on, and what the user can do. */
export function Trouble() {
  const { host, link } = useApp();
  const kind = link === "ready" ? (host?.stuck ? "stuck" : null) : link;
  const [late, setLate] = useState(false);
  const waits = kind === "connecting";
  useEffect(() => {
    setLate(false);
    if (!waits) return;
    const timer = setTimeout(() => setLate(true), SHOWN_AFTER);
    return () => clearTimeout(timer);
  }, [waits]);
  if (!kind || (waits && !late)) return null;
  return (
    <div data-trouble={kind} role={waits ? "status" : "alert"} className="absolute inset-0 layer-notice flex flex-col items-center justify-center gap-5 bg-canvas/95 px-6 text-center motion-safe:animate-cover-in">
      <BrandMark size={40} className={waits ? "motion-safe:[&>rect]:animate-cursor" : undefined} />
      {waits && <p className="m-0 text-lg font-semibold">Connecting to your terminals …</p>}
      {kind === "stuck" && (
        <>
          <div className="flex max-w-90 flex-col gap-1.5">
            <p className="m-0 text-lg font-semibold">Your terminals are not responding</p>
            <p className="m-0 text-ink-muted">They may still be running, and shellrunner keeps trying to reach them. A restart ends them; workspaces stay and agents continue their sessions.</p>
          </div>
          <Button variant="primary" onClick={() => restartEverything()}>
            Restart everything
          </Button>
        </>
      )}
      {kind === "silent" && (
        <>
          <div className="flex max-w-90 flex-col gap-1.5">
            <p className="m-0 text-lg font-semibold">shellrunner lost touch with your terminals</p>
            <p className="m-0 text-ink-muted">Connecting again does not end anything that runs in them.</p>
          </div>
          <div className="flex gap-2">
            <Button onClick={() => restartEverything()}>Restart everything</Button>
            <Button variant="primary" onClick={() => replaceSilentHost()}>
              Connect again
            </Button>
          </div>
        </>
      )}
    </div>
  );
}
