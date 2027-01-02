# Screenshots

`pnpm shots` takes pictures of the whole shellrunner window with made-up data. It renders the real app
(`index.html`, `src`) in a headless browser; only Tauri and the session host are stand-ins. It opens no
window and touches neither an installed or running shellrunner nor its data.

```bash
pnpm install --frozen-lockfile
pnpm exec playwright install chromium-headless-shell   # once per Playwright version
pnpm shots                                             # window, drag, settings
pnpm shots --ref origin/main --prefix before-          # the same pictures of another commit
```

The pictures land in `test-results/shots` (not in git) or in the folder you name: `pnpm shots <folder>`.

| Option | Meaning |
| --- | --- |
| `--ref <commit>` | Shows that commit instead of the working copy, with the packages installed here. |
| `--data <file.mjs>` | Changes the sample data for this run, see below. |
| `--only <name,name>` | Only these pictures. |
| `--prefix <text>` | Goes before each file name. |
| `--size <1440x900>` | Size of the window; the picture has twice as many pixels. |

Exit code 1 means that the page reported an error or a picture could not be taken. The output then also
lists the requests to the host that were answered with `null`; often one of them needs an answer in `answers`.

`pnpm shots --data scripts/shots/chat.mjs` takes the pictures of the chat view with its projects, work, main companion and voice.

## Your own data for a pull request

Leave `scripts/shots/data.mjs` as it is and write a file anywhere, whose default export changes the data.
`scripts/shots/example.mjs` is one. Use made-up names only, the repository is public.

```js
export default function change(data) {
  data.state.workspaces.push(data.ws("wb", "Translate the menu", { busy: true }));
  data.shots = {
    menu: async (page) => {
      await page.getByRole("button", { name: "Settings", exact: true }).click();
    },
  };
}
```

- `state`: what the host sends, typed as `State` in `src/domain/types.ts`. `ws`, `account` and `usage` build its parts.
- `place`: what the window remembers, such as the active workspace and the width of the sidebar.
- `screens`: the text of each terminal by tab id (`p` and the workspace id), with ANSI colors; `*` is for all others.
- `answers`: answers of the host by method; `{ refused: "…" }` is an error.
- `shots`: one picture per entry. Its function gets the Playwright page and brings the window there; `null` leaves it as it opens.

In the page, `window.__state({ accounts: [...] })` sends a changed part of `state` as the host does, and
`window.__answer(method, value)` changes an answer of the host. `window.__sent` holds what the app sent to the host.

`pnpm shots --data scripts/shots/model-plan.mjs` also checks an upgrade, downgrade and manual refresh while Models stays open.

The terminals are drawn without WebGL, because headless WebGL draws them at twice their size.

Animations stand still, browser tabs stay empty (they are native windows of Tauri), and the window looks like
the system it runs on. On macOS the three window buttons are missing, because the system draws them.
