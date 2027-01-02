import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide";
import { useApp } from "../../app/store";
import { BrandMark } from "../../ui/brand/BrandMark";
import { Icon } from "../../ui/Icon";

export function ChatBar() {
  const { maximized } = useApp();
  const win = getCurrentWindow();
  return (
    <header className="titlebar" data-tauri-drag-region>
      <div className="title-mark" data-tauri-drag-region>
        <BrandMark size={15} />
      </div>
      <div className="win-btns [.mac_&]:hidden">
        <button type="button" className="win-btn" aria-label="Minimize" onClick={() => win.minimize()}>
          <Icon node={Minus} size={12.5} stroke={1.45} />
        </button>
        <button type="button" className="win-btn" aria-label={maximized ? "Restore" : "Maximize"} onClick={() => win.toggleMaximize()}>
          <Icon node={maximized ? Copy : Square} size={11} stroke={1.45} />
        </button>
        <button type="button" className="win-btn close" aria-label="Close window" onClick={() => win.close()}>
          <Icon node={X} size={12.5} stroke={1.45} />
        </button>
      </div>
    </header>
  );
}
