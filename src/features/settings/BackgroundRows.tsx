import { useState } from "react";
import { restartEverything, restartWindow } from "../../app/session";
import { showError, useApp } from "../../app/store";
import { installNow } from "../../app/updates";
import { when } from "../../domain/limits";
import { isOutdated, keeperProblem } from "../../domain/settings";
import type { BackgroundStatus } from "../../domain/types";
import { Button } from "../../ui/Button";
import { SettingRow } from "../../ui/Parts";

const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

/** The two parts of shellrunner that run, each with its restart. */
export function BackgroundRows({ status }: { status: BackgroundStatus }) {
  const [busy, setBusy] = useState(false);
  const { host, keeper } = status;
  const { ready } = useApp().update;
  const restart = () => {
    setBusy(true);
    restartWindow()
      .catch((e) => showError(String(e)))
      .finally(() => setBusy(false));
  };
  const problem = keeperProblem(status);
  return (
    <div data-background className="divide-y divide-line">
      <SettingRow
        title="shellrunner UI"
        info="Restart window starts the app again. Every terminal and agent keeps running."
        value={`${host.version} \u00b7 pid ${host.pid} \u00b7 since ${when(host.since)}`}
      >
        {!isOutdated(status) && (
          <Button size="sm" disabled={busy} onClick={ready ? installNow : restart}>
            Restart window
          </Button>
        )}
      </SettingRow>
      <SettingRow
        title="Terminal keeper"
        info="Holds your terminals and can be older than the app. Restart everything replaces it: terminals end, agents continue their sessions."
        value={!problem && `${keeper?.version} \u00b7 pid ${keeper?.pid} \u00b7 ${count(keeper?.terminals?.length ?? 0, "terminal")}, ${count(host.agents, "agent")}`}
        warning={problem}
      >
        <Button size="sm" disabled={busy} onClick={restartEverything}>
          Restart everything
        </Button>
      </SettingRow>
    </div>
  );
}
