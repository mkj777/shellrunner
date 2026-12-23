import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const folder = (path) =>
  readdirSync(path)
    .filter((file) => file.endsWith(".json"))
    .sort()
    .map((file) => ({ id: file.slice(0, -5), ...read(`${path}/${file}`) }));
const SIZES = { strongest: "Strongest", everyday: "Everyday", fast: "Fast", small: "Small", tool: "Images" };
const KINDS = { independent: "independent test", vendor: "said by the vendor", experience: "experience" };

/** All small files in `models/` as the one that shellrunner carries and downloads. */
export function bundle() {
  const order = Object.keys(SIZES);
  return {
    ...read("models/about.json"),
    tasks: folder("models/by-task").sort((a, b) => a.order - b.order),
    models: folder("models/by-model").sort((a, b) => order.indexOf(a.size) - order.indexOf(b.size)),
    providers: read("models/providers.json"),
    retired: read("models/retired.json"),
    sources: read("models/sources.json"),
  };
}

/** What is wrong with the references between the files; the host checks the rest in `guide.rs`. */
export function problems({ tasks, models, providers, retired, sources }) {
  const model = new Map(models.map((m) => [m.id, m]));
  const out = [];
  const known = (where, list) => list.filter((id) => !sources[id]).forEach((id) => out.push(`${where}: no source ${id}`));
  for (const t of tasks) {
    if (!t.sources.length) out.push(`${t.id}: no source`);
    known(t.id, t.sources);
    for (const { model: id, effort } of t.picks) {
      if (!model.has(id)) out.push(`${t.id}: no model ${id}`);
      else if (effort ? !model.get(id).efforts.includes(effort) : model.get(id).efforts.length) out.push(`${t.id}: ${id} has no effort "${effort}"`);
    }
  }
  for (const m of models) {
    if (!m.sources.length) out.push(`${m.id}: no source`);
    if (!providers[m.provider]) out.push(`${m.id}: no provider ${m.provider}`);
    known(m.id, m.sources);
  }
  for (const [id, p] of Object.entries(providers)) known(id, p.sources);
  for (const r of retired) {
    known(r.id, [r.source]);
    if (!model.has(r.instead) || model.has(r.id)) out.push(`${r.id}: is still listed or has no successor`);
  }
  return out;
}

export function page({ updated, tasks, models, providers, retired, sources }) {
  const name = (id) => models.find((m) => m.id === id).name;
  const from = (ids) => ids.map((id) => (sources[id].url ? `[${sources[id].name}](${sources[id].url})` : sources[id].name) + ` (${KINDS[sources[id].kind]}, ${sources[id].date})`).join("; ");
  const pick = (p) => (p.effort ? `${name(p.model)} \`${p.effort}\`` : name(p.model));
  const row = (...cells) => `| ${cells.join(" | ")} |`;
  return [
    "# Which model for which task",
    "",
    "<!-- Written by `node scripts/models.mjs` from the files in `models/`; change those. -->",
    "",
    `As of ${updated}. A recommendation: what you say or have in your \`CLAUDE.md\` comes first. shellrunner shows it in the settings under Models with a look at your own accounts, and gives it to agents that start others.`,
    "",
    "## By task",
    "",
    row("Task", "First", "Else", "Why", "Source"),
    row("---", "---", "---", "---", "---"),
    ...tasks.map((t) => row(t.name, t.picks[0] ? pick(t.picks[0]) : "–", t.picks.slice(1).map(pick).join(", ") || "–", t.why, from(t.sources))),
    "",
    "## By provider",
    "",
    ...Object.values(providers).flatMap((p) => [`### ${p.name}`, "", p.best, "", ...p.plans.map((plan) => `- **${plan.name}:** ${plan.has}`), "", `Source: ${from(p.sources)}`, ""]),
    "## Models",
    "",
    "Models of one size can be compared with each other. The price is that of the API in dollars per million tokens in and out; it only hints at how fast a plan's limit is used.",
    "",
    row("Size", "Model", "Name for the CLI", "Good for", "Not for", "Effort", "Limit", "Price", "Source"),
    row("---", "---", "---", "---", "---", "---", "---", "---", "---"),
    ...models.map((m) => row(SIZES[m.size], `${m.name} (${providers[m.provider].name})`, m.cli ? `\`${m.cli}\`` : "–", m.good, m.bad || "–", m.effort || "–", m.usage, m.price ? m.price.join(" / ") : "–", from(m.sources))),
    "",
    "## No longer there",
    "",
    ...retired.map((r) => `- ${r.name}${r.since ? ` since ${r.since}` : ""}: use ${name(r.instead)}. ${from([r.source])}`),
    "",
    "## Changing it",
    "",
    "Each task, model and source is one small file in `models/`. Change it, set `updated` in `models/about.json` to today and run `node scripts/models.mjs`, which writes `models/catalog.json` and this page. Every shellrunner fetches `models/catalog.json` from `main` twice a day, so a new model needs no update of the app. It takes a newer state only if all of it passes the checks in `src-tauri/src/guide.rs`.",
    "",
  ].join("\n");
}

export const files = (all) => ({ "models/catalog.json": `${JSON.stringify(all)}\n`, "docs/models.md": page(all) });

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const all = bundle();
  const wrong = problems(all);
  if (wrong.length) {
    console.error(wrong.join("\n"));
    process.exit(1);
  }
  for (const [path, text] of Object.entries(files(all))) writeFileSync(path, text);
}
