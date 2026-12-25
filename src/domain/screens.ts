/** A screen of another computer, in its real pixels and where it stands on the desktop there. */
export interface Screen {
  x: number;
  y: number;
  width: number;
  height: number;
  /** By how many degrees the screen is turned clockwise; its pictures come unturned. */
  turned: 0 | 90 | 180 | 270;
}

export interface Trouble {
  kind: "connecting" | "lost" | "old" | "here" | "locked" | "secure" | "off" | "taken" | "failed";
  text?: string;
}

/** A changed part of a screen's picture. */
export interface Part {
  x: number;
  y: number;
  jpeg: Uint8Array<ArrayBuffer>;
}

/** Takes a picture apart: the screen, the count of the list it belongs to, and its changed parts. */
export function readPicture(raw: ArrayBuffer | number[]): { screen: number; epoch: number; parts: Part[] } {
  const bytes = new Uint8Array(raw);
  const view = new DataView(bytes.buffer);
  let at = 1 + bytes[0];
  const screen = Number(new TextDecoder().decode(bytes.subarray(2, at)));
  const number = () => view.getUint32((at += 4) - 4, true);
  const epoch = number();
  const parts: Part[] = [];
  while (at < bytes.length) {
    const [x, y, length] = [number(), number(), number()];
    parts.push({ x, y, jpeg: bytes.subarray(at, (at += length)) });
  }
  return { screen, epoch, parts };
}

/** How a canvas has to be turned so that an unturned picture stands upright on it. */
export function upright({ width, height, turned }: Screen): [number, number, number, number, number, number] {
  if (turned === 90) return [0, 1, -1, 0, width, 0];
  if (turned === 180) return [-1, 0, 0, -1, width, height];
  if (turned === 270) return [0, -1, 1, 0, 0, height];
  return [1, 0, 0, 1, 0, 0];
}

/** Places the screens beside each other as they stand there, as large as `room` allows. */
export function arrange(screens: Screen[], room: { width: number; height: number }) {
  const left = Math.min(...screens.map((s) => s.x));
  const top = Math.min(...screens.map((s) => s.y));
  const width = Math.max(...screens.map((s) => s.x + s.width)) - left;
  const height = Math.max(...screens.map((s) => s.y + s.height)) - top;
  const scale = Math.min(room.width / width, room.height / height, 1);
  const [x, y] = [(room.width - width * scale) / 2, (room.height - height * scale) / 2];
  return screens.map((s) => ({ left: x + (s.x - left) * scale, top: y + (s.y - top) * scale, width: s.width * scale, height: s.height * scale }));
}

export function explain({ kind, text }: Trouble, name: string): string {
  switch (kind) {
    case "connecting":
      return `Connecting to ${name} …`;
    case "lost":
      return `${name} cannot be reached. The video feed goes on by itself once it is back.`;
    case "old":
      return `${name} runs an older shellrunner that cannot show its screens. Update shellrunner there, then the video feed starts by itself.`;
    case "here":
      return "The background process of shellrunner on this computer is of another version. Quit shellrunner completely and start it again.";
    case "locked":
      return `${name} is locked. The video feed goes on by itself once it is unlocked.`;
    case "secure":
      return `Windows asks for an administrator's permission on ${name} or shows its sign-in. Nothing can be seen until that is answered there.`;
    case "off":
      return `The screens of ${name} are off or not connected.`;
    case "taken":
      return `The screens of ${name} are now shown on another computer.`;
    case "failed":
      return `${name} cannot show its screens: ${text}`;
  }
}
