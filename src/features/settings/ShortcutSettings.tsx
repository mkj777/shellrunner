import { CHAT_SHORTCUTS, SHORTCUTS } from "../../app/shortcuts";
import { useApp } from "../../app/store";
import { Kbd } from "../../ui/Parts";

export const ShortcutSettings = () => (
  <dl className="m-0 divide-y divide-line">
    {(useApp().host?.settings.chatView ? CHAT_SHORTCUTS : SHORTCUTS).map(([keys, what]) => (
      <div key={keys} className="flex min-h-8 items-center justify-between gap-4 py-1">
        <dt>{what}</dt>
        <dd className="m-0">
          <Kbd>{keys}</Kbd>
        </dd>
      </div>
    ))}
  </dl>
);
