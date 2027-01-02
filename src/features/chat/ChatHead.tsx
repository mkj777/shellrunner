import { ChevronDown, Compass, SquareTerminal } from "lucide";
import { useEffect } from "react";
import { chats, editIdentity, freeAccount, loadModels, openTerminal, setChat } from "../../app/chat";
import { useApp } from "../../app/store";
import { folderName, modelOf, type Companion, type Runs } from "../../domain/chat";
import { effortFor, type ModelInfo } from "../../domain/models";
import type { Account, CliKind } from "../../domain/types";
import { ProviderIcon } from "../../ui/brand/ProviderIcon";
import { cn } from "../../ui/cn";
import { Icon } from "../../ui/Icon";
import { Figure } from "./Figure";
import { Popover } from "./Popover";

interface ModelMenu {
  who: Companion;
  account: string;
  runs: Runs;
  model?: ModelInfo;
  close: () => void;
}

function ModelMenuBody({ who, account, runs, model, close }: ModelMenu) {
  const { host } = useApp();
  const accounts = host!.accounts.filter((a) => !a.hidden || a.id === account);
  const pick = (to: Account, m: ModelInfo) => {
    const effort = effortFor(m.efforts, runs.effort ?? "");
    setChat(who, { account: to.id, model: m.cli!, ...(effort && (to.kind !== runs.provider || effort !== runs.effort) ? { effort } : {}) });
    close();
  };
  const efforts = model?.efforts ?? [];
  return (
    <>
      <div className="model-pop-head">Model</div>
      <div className="col model-list">
        {accounts.flatMap((a) =>
          chats.models
            .filter((m) => m.provider === a.kind && !m.blocked)
            .map((m) => {
              const on = a.id === account && m === model;
              return (
                <button key={`${a.id} ${m.id}`} type="button" className={cn("model-opt", on && "on")} aria-pressed={on} onClick={() => pick(a, m)}>
                  <ProviderIcon provider={a.kind} size={13} />
                  <span className="grow">{m.name}</span>
                  <span className="mono muted model-of">{a.name}</span>
                </button>
              );
            }),
        )}
        {!chats.models.length && <p className="side-none">The list of models could not be read</p>}
      </div>
      {efforts.length > 0 && (
        <>
          <div className="model-pop-head">Effort</div>
          <div className="effort-seg" style={{ gridTemplateColumns: `repeat(${efforts.length},1fr)` }}>
            {efforts.map((e) => (
              <button
                key={e}
                type="button"
                className={runs.effort === e ? "on" : undefined}
                aria-pressed={runs.effort === e}
                onClick={() => {
                  setChat(who, runs.provider === "antigravity" ? { model: model!.cli!, effort: e } : { effort: e });
                  close();
                }}
              >
                {e}
              </button>
            ))}
          </div>
        </>
      )}
    </>
  );
}

/** What the next session of a chat without one runs with. */
function runsNext(who: Companion, account: string, accounts: Account[]): Runs | null {
  const start = chats.starts[who.id];
  const provider = accounts.find((a) => a.id === account)?.kind;
  return provider ? { provider, model: start?.model ?? null, effort: start?.effort ?? null, mode: null, modes: [], waits: false } : null;
}

export function ModelControl({ who, runs: now }: { who: Companion; runs?: Runs | null }) {
  const { host } = useApp();
  useEffect(() => void loadModels(), []);
  const account = (who.tab ? host!.tabs[who.tab]?.account : (chats.starts[who.id]?.account ?? freeAccount())) ?? "";
  const runs = who.tab ? now : runsNext(who, account, host!.accounts);
  if (!runs) return null;
  const model = modelOf(chats.models, runs.provider, runs.model);
  const name = model?.name ?? runs.model;
  return (
    <Popover
      wrap="model-trigger-wrap"
      button="model-trigger"
      popup="model-pop"
      label={`Model and effort for ${who.name}`}
      title={runs.waits ? "Changes once this turn has ended" : "Change model or effort"}
      trigger={
        <>
          <ProviderIcon provider={runs.provider as CliKind} size={12} />
          <span>{name ?? (who.tab ? "Model" : "Default model")}</span>
          {runs.effort && <span className="eff-text">{runs.effort}</span>}
          {runs.waits && <span className="eff-text">next turn</span>}
          <Icon node={ChevronDown} size={11} className="muted" />
        </>
      }
    >
      {(close) => <ModelMenuBody who={who} account={account} runs={runs} model={model} close={close} />}
    </Popover>
  );
}

export function ChatHead({ who, runs }: { who: Companion; runs?: Runs | null }) {
  return (
    <div className="chat-header">
      <Figure shape={who.shape} color={who.color} size={32} />
      <div className="col grow">
        <div className="chat-header-title">
          <h2 className="truncate">{who.name}</h2>
          {who.project && <span className="repo-inline mono">{folderName(who.project)}</span>}
          <span className="role truncate">{who.role}</span>
        </div>
        <div className="chat-header-meta">
          <ModelControl who={who} runs={runs} />
          <button type="button" className="scope-link" title="View and edit name, role, area and figure" onClick={() => editIdentity(who.id)}>
            <Icon node={Compass} size={12} stroke={1.7} />
            Identity & scope
          </button>
        </div>
      </div>
      {who.tab && (
        <button type="button" className="btn-sm btn-quiet" title="Open this session in the terminal view" onClick={() => openTerminal(who)}>
          <Icon node={SquareTerminal} size={14} stroke={1.7} />
          Terminal
        </button>
      )}
    </div>
  );
}
