import "./styles/index.css";
import { createRoot } from "react-dom/client";
import { ScreensWindow } from "./features/screens/ScreensWindow";
import { TooltipProvider } from "./ui/Tooltip";

document.addEventListener("contextmenu", (e) => e.preventDefault());

createRoot(document.getElementById("app")!).render(
  <TooltipProvider>
    <ScreensWindow />
  </TooltipProvider>,
);
