import { useEffect, useRef, useState } from "react";
import { arrange, explain, type Screen } from "../../domain/screens";
import { Button } from "../../ui/Button";
import { cn } from "../../ui/cn";
import { canvases, change, connect, useFeed } from "./feed";

const title = (screen: Screen, i: number) => `Screen ${i + 1}, ${screen.width} × ${screen.height}`;

/** The size of an element in CSS pixels. */
function useRoom() {
  const ref = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState({ width: 1, height: 1 });
  useEffect(() => {
    const observer = new ResizeObserver(([entry]) => setRoom({ width: entry.contentRect.width, height: entry.contentRect.height }));
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, []);
  return [ref, room] as const;
}

/** The screens, arranged as on the desk there; one of them alone has its original size, or fits the window. */
export function ScreensWindow() {
  const { name, screens, trouble, only } = useFeed();
  const [fit, setFit] = useState(false);
  const [ref, room] = useRoom();
  useEffect(() => void connect(), []);
  useEffect(() => {
    document.title = `Screens of ${name}`;
  }, [name]);
  useEffect(() => {
    const back = (e: KeyboardEvent) => e.key === "Escape" && change({ only: null });
    window.addEventListener("keydown", back);
    return () => window.removeEventListener("keydown", back);
  }, []);
  const places = screens.length ? arrange(screens, room) : [];
  const place = (screen: Screen, i: number) => {
    if (only === null) return { position: "absolute" as const, ...places[i] };
    if (only !== i) return { display: "none" };
    if (fit) return { position: "absolute" as const, ...arrange([screen], room)[0] };
    return { width: screen.width / devicePixelRatio, height: screen.height / devicePixelRatio, flex: "none", margin: "auto" };
  };
  return (
    <div className="flex h-full flex-col bg-canvas">
      <div role="toolbar" aria-label="Screens" className="flex min-h-10 shrink-0 items-center gap-2 border-b border-line bg-chrome px-3">
        {screens.length > 1 && (
          <Button size="sm" variant={only === null ? "primary" : "secondary"} aria-pressed={only === null} onClick={() => change({ only: null })}>
            All screens
          </Button>
        )}
        {screens.map((s, i) => (
          <Button key={i} size="sm" variant={only === i ? "primary" : "secondary"} aria-pressed={only === i} onClick={() => change({ only: i })}>
            {title(s, i)}
          </Button>
        ))}
        <span className="flex-1" />
        {only !== null && (
          <Button size="sm" onClick={() => setFit(!fit)}>
            {fit ? "Original size" : "Fit to window"}
          </Button>
        )}
      </div>
      <div ref={ref} className={cn("relative flex min-h-0 flex-1 bg-field", only !== null && !fit ? "overflow-auto" : "overflow-hidden")}>
        {screens.map((s, i) => (
          <canvas
            key={i}
            ref={(canvas) => {
              if (canvas) canvases.set(i, canvas);
              return () => void canvases.delete(i);
            }}
            role="img"
            aria-label={title(s, i)}
            style={place(s, i)}
            className={cn(trouble && "invisible", only === null && "cursor-pointer outline outline-line hover:outline-line-hover")}
            onClick={() => only === null && change({ only: i })}
          />
        ))}
      </div>
      {trouble && (
        <div role="status" className="absolute inset-x-0 top-10 bottom-0 flex flex-col items-center justify-center gap-3 bg-field p-6 text-center text-lg text-ink-secondary">
          <p className="m-0 max-w-120">{explain(trouble, name)}</p>
          {trouble.kind === "taken" && (
            <Button variant="primary" onClick={connect}>
              Show them here
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
