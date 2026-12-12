import { expect, test, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { connect, type Socket } from "node:net";
import { join, resolve } from "node:path";
import { App } from "./app";

const EXE = resolve("src-tauri/target/debug/shellrunner.exe");

/** Draws like Claude Code: all of it after a change of size, else only what changed. */
const INK = `
param([int]$ticks = 1000000)
$e = [string][char]27
$size = ""
$n = 0
while ($n -lt $ticks -and -not (Test-Path stop)) {
  $w = [Console]::WindowWidth
  $now = "$w x $([Console]::WindowHeight)"
  $rule = [string][char]0x2500 * ($w - 1)
  $status = "status " + ("=" * [Math]::Max(1, $w - 30)) + " end"
  if ($now -ne $size) {
    $size = $now
    Write-Host -NoNewline "$e[2J$e[H"
    1..12 | ForEach-Object { Write-Host "history line $_" }
    Write-Host $rule
    Write-Host ([string][char]0x276F + " ")
    Write-Host $rule
    Write-Host $status
    Write-Host -NoNewline "tick"
  }
  $n++
  Write-Host -NoNewline "$e[7G$n "
  Start-Sleep -Milliseconds 40
}
Write-Host ""
Write-Host "INK DONE"
`;

/** A second window of this computer, as another one that drives the same terminals. */
class Driver {
  private socket!: Socket;
  private next = 0;
  private waiting = new Map<number, () => void>();

  async start(app: App) {
    const env = { ...process.env, SHELLRUNNER_DATA: join(app.root, "data"), SHELLRUNNER_HOME: app.home };
    const endpoint = execFileSync(EXE, ["endpoint"], { env }).toString().trim();
    await new Promise<void>((ok, fail) => {
      this.socket = connect(endpoint);
      this.socket.once("connect", ok);
      this.socket.once("error", fail);
    });
    let buffered = Buffer.alloc(0);
    this.socket.on("data", (data) => {
      buffered = Buffer.concat([buffered, data]);
      while (buffered.length >= 4 && buffered.length >= 4 + buffered.readUInt32LE(0)) {
        const body = buffered.subarray(4, 4 + buffered.readUInt32LE(0));
        buffered = buffered.subarray(4 + body.length);
        if (body[0] === 0) this.waiting.get(JSON.parse(body.subarray(1).toString()).id)?.();
      }
    });
    await this.call("hello", { protocol: 3, client: "window" });
  }

  call(method: string, params: object): Promise<void> {
    const id = ++this.next;
    const body = Buffer.concat([Buffer.from([0]), Buffer.from(JSON.stringify({ id, method, params }))]);
    const length = Buffer.alloc(4);
    length.writeUInt32LE(body.length);
    return new Promise((ok) => {
      this.waiting.set(id, ok);
      this.socket.write(Buffer.concat([length, body]));
    });
  }

  resize(tab: string, cols: number, rows: number) {
    return this.call("term.resize", { tab, cols, rows, claim: true });
  }

  stop() {
    this.socket.destroy();
  }
}

const app = new App();
const driver = new Driver();
const page = (): Page => app.page;
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

test.describe.configure({ mode: "serial" });

test.beforeAll(async () => {
  await app.setup();
  writeFileSync(join(app.work, "ink.ps1"), INK);
  await page().getByRole("dialog").getByRole("button", { name: "Not now" }).click();
  await app.call("settings.set", { startDir: app.work });
  await driver.start(app);
});

test.afterAll(async () => {
  driver.stop();
  await app.shutdown();
});

async function terminal(): Promise<string> {
  const before = Object.keys((await app.state()).tabs);
  await page().getByRole("button", { name: "New workspace" }).first().click();
  await expect.poll(async () => Object.keys((await app.state()).tabs).length).toBe(before.length + 1);
  const tab = Object.keys((await app.state()).tabs).find((t) => !before.includes(t))!;
  await app.expectScreen(tab, "work>");
  return tab;
}

interface View {
  cols: number;
  rows: number;
  lines: string[];
}

const view = (tab: string) => page().evaluate((t) => (window as any).__shellrunnerTest.view(t) as View, tab);

/** The window shows the size and the screen of the host, once both rest. */
async function same(tab: string, when: string) {
  let report = "";
  await expect
    .poll(
      async () => {
        const size = (await app.state()).tabs[tab].size as [number, number];
        const shown = await view(tab);
        const { text } = await app.call<{ text: string }>("term.text", { tab, lines: 500 });
        const trim = (lines: string[]) => lines.join("\n").replace(/\s+$/, "").split("\n").map((l) => l.trimEnd());
        const mine = trim(shown.lines);
        const theirs = trim(text.split("\n")).slice(-mine.length);
        report = `${when}\nhost ${size} window ${shown.cols},${shown.rows}\n--- host\n${theirs.join("\n")}\n--- window\n${mine.join("\n")}`;
        return shown.cols === size[0] && shown.rows === size[1] && mine.join("\n") === theirs.join("\n");
      },
      { timeout: 8_000, message: when },
    )
    .toBe(true)
    .catch(() => {
      throw new Error(report);
    });
}

/** The window takes the size back, as a click into its terminal does. */
const claim = (tab: string) => page().locator(`.term[data-tab="${tab}"]`).click();

const stopInk = async (tab: string) => {
  writeFileSync(join(app.work, "stop"), "");
  await app.expectScreen(tab, "INK DONE");
  execFileSync("powershell", ["-NoProfile", "-Command", `Remove-Item '${join(app.work, "stop")}'`]);
};

test("long lines survive a narrow and wide again", async () => {
  const tab = await terminal();
  await app.type('1..6 | % { "$_ " + ("abcdefghij" * 14) + " tail$_" }');
  await app.expectScreen(tab, "tail6");
  await same(tab, "before");
  const whole = (await view(tab)).lines.join("\n").trimEnd();
  for (const cols of [50, 200, 40]) {
    await driver.resize(tab, cols, 30);
    await sleep(600);
    await same(tab, `another one has ${cols} columns`);
    await claim(tab);
    await sleep(600);
    await same(tab, `taken back from ${cols} columns`);
    expect((await view(tab)).lines.join("\n").trimEnd(), `after ${cols} columns`).toBe(whole);
  }
});

test("a redrawing program stays whole while the size changes hands", async () => {
  const tab = await terminal();
  await app.type(".\\ink.ps1");
  await app.expectScreen(tab, "history line 12");
  for (let i = 0; i < 12; i++) {
    await driver.resize(tab, i % 2 ? 60 : 45, 24);
    await sleep(i % 3 === 0 ? 10 : 150);
    await claim(tab);
    await sleep(i % 4 === 0 ? 10 : 150);
  }
  await stopInk(tab);
  await same(tab, "after twelve changes");
});

test("a change of size that the program never notices damages nothing", async () => {
  const tab = await terminal();
  await app.type(".\\ink.ps1");
  await app.expectScreen(tab, "history line 12");
  await sleep(600);
  await same(tab, "at rest");
  const [cols, rows] = (await app.state()).tabs[tab].size;
  const whole = (await view(tab)).lines.filter((l) => /history|status|\u2500/.test(l));
  for (let i = 0; i < 8; i++) {
    await driver.resize(tab, 30, rows);
    await driver.resize(tab, cols, rows);
  }
  await sleep(1000);
  expect((await view(tab)).lines.filter((l) => /history|status|\u2500/.test(l))).toEqual(whole);
  await stopInk(tab);
});

test("output pouring in while the size changes hands arrives whole", async () => {
  const tab = await terminal();
  const [cols, rows] = (await app.state()).tabs[tab].size;
  await app.type('1..3000 | % { "burst $_ " + ("=" * ($_ % 90)) }; "BURST DONE"');
  for (let i = 0; i < 25; i++) {
    await driver.resize(tab, 40 + (i % 5) * 9, 20 + (i % 3));
    await sleep(20 + (i % 4) * 30);
    if (i % 2) await claim(tab);
  }
  await claim(tab);
  await app.expectScreen(tab, "BURST DONE");
  await driver.resize(tab, cols, rows);
  await claim(tab);
  await sleep(800);
  await same(tab, "after the burst");
});

test("glyphs take the same room in the window as on the host", async () => {
  const tab = await terminal();
  await app.type('$g = 0x25CF,0x23FA,0x273B,0x23BF,0x276F,0x2500,0x2713,0x26A0,0x2B1D,0x25B6,0x4E2D | % { [string][char]$_ }; $g += [char]::ConvertFromUtf32(0x1F600); $g | % { "$_|x" * 3 }');
  await app.expectScreen(tab, "work>");
  await sleep(800);
  await same(tab, "glyphs");
  await driver.resize(tab, 70, 24);
  await sleep(600);
  await same(tab, "glyphs after a change");
});

test("a terminal resized while hidden is whole when shown", async () => {
  const first = await terminal();
  await app.type(".\\ink.ps1 60");
  await app.expectScreen(first, "INK DONE");
  const second = await terminal();
  await driver.resize(first, 55, 20);
  await sleep(600);
  const shown = page().locator(`.term[data-tab="${first}"]`);
  await expect(shown).toBeHidden();
  await page().keyboard.press("Control+Shift+Tab");
  const index = (await app.state()).workspaces.findIndex((w: any) => JSON.stringify(w).includes(first));
  await page().keyboard.press(`Control+${index + 1}`);
  await expect(shown).toBeVisible();
  await sleep(600);
  await same(first, "shown again");
  expect(second).not.toBe(first);
});

test("a window opened again shows what the host has", async () => {
  const tab = await terminal();
  await app.type('1..80 | % { "row $_ " + ("z" * $_) }');
  await app.expectScreen(tab, "row 80");
  await driver.resize(tab, 66, 18);
  await sleep(600);
  await page().reload();
  await expect.poll(async () => (await view(tab))?.lines.length ?? 0).toBeGreaterThan(0);
  await same(tab, "after a reload");
});
