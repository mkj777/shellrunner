import { invoke } from "@tauri-apps/api/core";
import { Coffee } from "lucide";
import { useEffect, useState } from "react";
import { IconButton } from "../../ui/Button";
import { cn } from "../../ui/cn";

const ON = "Stays awake with the lid closed, screen on and unlocked, also on battery and after quitting. Click to let the Mac sleep by its own settings";
const OFF = "Keep awake with the lid closed and the screen on and unlocked (asks for your password). Off, the Mac sleeps by its own settings";

export function SleepSwitch() {
  const [on, setOn] = useState(false);
  useEffect(() => {
    const read = () => invoke<boolean>("sleep_disabled").then((v) => setOn(!!v), () => {});
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, []);
  const toggle = () => invoke<boolean>("set_sleep_disabled", { on: !on }).then((v) => setOn(!!v), (e) => console.error(e));
  return <IconButton label={on ? ON : OFF} icon={Coffee} size="xs" aria-pressed={on} className={cn(on && "text-accent! hover:text-accent-hover!")} onClick={toggle} />;
}
