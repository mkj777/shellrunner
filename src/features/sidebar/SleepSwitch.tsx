import { invoke } from "@tauri-apps/api/core";
import { Coffee } from "lucide";
import { useEffect, useState } from "react";
import { request } from "../../app/commands";
import { useApp } from "../../app/store";
import { isMac } from "../../infra/platform";
import { IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";

const ON = isMac
  ? "Stays awake with the lid closed, screen on and unlocked, also on battery and after quitting. Click to let the Mac sleep by its own settings"
  : "Stays awake with the screen on also with the window closed. Click to allow sleep";
const OFF = isMac
  ? "Keep awake with the lid closed and the screen on and unlocked (asks for your password). Off, the Mac sleeps by its own settings"
  : "Keep the computer awake and its screen on, also with the window closed";

const CoffeeButton = ({ on, toggle }: { on: boolean; toggle: () => void }) => <IconButton label={on ? ON : OFF} icon={Coffee} size={isMac ? "xs" : "md"} tipSide="top" aria-pressed={on} className={cn(on && "text-accent! hover:text-accent-hover!")} onClick={toggle} />;

function MacSwitch() {
  const [on, setOn] = useState(false);
  useEffect(() => {
    const read = () => invoke<boolean>("sleep_disabled").then((v) => setOn(!!v), () => {});
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, []);
  const toggle = () => invoke<boolean>("set_sleep_disabled", { on: !on }).then((v) => setOn(!!v), (e) => console.error(e));
  return <CoffeeButton on={on} toggle={toggle} />;
}

function HostSwitch() {
  const on = !!useApp().host?.settings.awake;
  return <CoffeeButton on={on} toggle={() => request("awake.set", { on: !on })} />;
}

export const SleepSwitch = () => (isMac ? <MacSwitch /> : <HostSwitch />);
