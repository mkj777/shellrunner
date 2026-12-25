import assert from "node:assert/strict";
import { test } from "node:test";
import { arrange, explain, readPicture, upright } from "../src/domain/screens.ts";

const screen = (x, y, width, height, turned = 0) => ({ x, y, width, height, turned });

test("a picture comes apart into its screen, its list and its parts", () => {
  const u32 = (n) => [...new Uint8Array(new Uint32Array([n]).buffer)];
  const raw = [2, ..."s1"].map((c) => (typeof c === "string" ? c.charCodeAt(0) : c));
  const picture = readPicture([...raw, ...u32(7), ...u32(16), ...u32(128), ...u32(2), 1, 2, ...u32(0), ...u32(256), ...u32(1), 3]);
  assert.deepEqual([picture.screen, picture.epoch], [1, 7]);
  assert.deepEqual(
    picture.parts.map((p) => [p.x, p.y, ...p.jpeg]),
    [
      [16, 128, 1, 2],
      [0, 256, 3],
    ],
  );
});

test("a turned screen stands upright", () => {
  const corner = (s, x, y) => {
    const [a, b, c, d, e, f] = upright(s);
    return [a * x + c * y + e, b * x + d * y + f];
  };
  assert.deepEqual(corner(screen(0, 0, 1080, 1920, 90), 0, 0), [1080, 0]);
  assert.deepEqual(corner(screen(0, 0, 1080, 1920, 270), 0, 0), [0, 1920]);
  assert.deepEqual(corner(screen(0, 0, 1920, 1080, 180), 0, 0), [1920, 1080]);
});

test("the screens stand as on the desk and are never enlarged", () => {
  const two = [screen(-1920, 0, 1920, 1080), screen(0, 0, 3840, 2160)];
  assert.deepEqual(arrange(two, { width: 576, height: 416 }), [
    { left: 0, top: 100, width: 192, height: 108 },
    { left: 192, top: 100, width: 384, height: 216 },
  ]);
  assert.equal(arrange([screen(5, 5, 100, 50)], { width: 1000, height: 1000 })[0].width, 100);
});

test("every trouble names the other computer", () => {
  for (const kind of ["connecting", "lost", "old", "locked", "secure", "off", "taken", "failed"]) assert.match(explain({ kind, text: "why" }, "Gaming-PC"), /Gaming-PC/);
});
