# Which model for which task

<!-- Written by `node scripts/models.mjs` from the files in `models/`; change those. -->

As of 2026-12-29. A recommendation: what you say or have in your `CLAUDE.md` comes first. shellrunner shows it in the settings under Models with a look at your own accounts, and gives it to agents that start others.

## By task

| Task | First | Else | Why | Source |
| --- | --- | --- | --- | --- |
| Build a feature | Opus 5.6 `medium` | GPT-6.3 Astra `medium`, Gemini Neon `high` | First in the Intelligence Index with 65 points, before Astra (61) and Neon (59), at half the price of Astra. In two coding tests of Vals, Astra is ahead of Claude, so they are close. | [Artificial Analysis, Intelligence Index v5.1](https://artificialanalysis.ai/leaderboards/models) (independent test, 2026-12-23); [Vals AI, all benchmarks](https://www.vals.ai/benchmarks) (independent test, 2026-12-22) |
| Large refactor, architecture, long work alone | Fable 5.2 `high` | Opus 5.6 `xhigh`, GPT-6.3 Astra `high` | Made for hours of demanding work without you. | [Anthropic, choosing a model](https://platform.claude.com/docs/en/about-claude/models/choosing-a-model) (said by the vendor, 2026-12-23); [Anthropic, effort](https://platform.claude.com/docs/en/build-with-claude/effort) (said by the vendor, 2026-12-23) |
| Code migration | GPT-6.3 Astra `high` | Fable 5.2 `high`, Opus 5.6 `xhigh` | First in the Code Migration test. | [Vals AI, all benchmarks](https://www.vals.ai/benchmarks) (independent test, 2026-12-22) |
| Small, clear fix | Sonnet 5.6 `medium` | GPT-6.2 Sol `medium`, Gemini Helium `medium` | Made for well-scoped code, at half the price of Opus. | [Anthropic, choosing a model](https://platform.claude.com/docs/en/about-claude/models/choosing-a-model) (said by the vendor, 2026-12-23); [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23); [Google, Gemini Helium](https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-gemini-helium/) (said by the vendor, 2026-12-18) |
| Review | Opus 5.6 `medium` | Sonnet 5.6 `medium`, GPT-6.2 Sol `high` | Opus finds as much as Sol with a third fewer comments. More effort finds hardly more. | [CodeRabbit, code review test](https://www.coderabbit.ai/blog/claude-opus-sonnet-5-6-code-review) (independent test, 2026-12-21) |
| Search, read logs, summarize | Haiku 5.5 `medium` | GPT-6 Luna `high`, Gemini Helium `low` | The cheapest and fastest models are enough here. | [Anthropic, choosing a model](https://platform.claude.com/docs/en/about-claude/models/choosing-a-model) (said by the vendor, 2026-12-23); [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23); [Google, Gemini Helium](https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-gemini-helium/) (said by the vendor, 2026-12-18) |
| Web pages and interfaces | GPT-6.3 Astra `medium` | Fable 5.2 `high`, Opus 5.6 `medium` | First in blind votes on websites with 1437, before Fable 5.2 with 1410. Opus 5.6 is too new to be listed. | [Design Arena, websites, by BenchLM](https://benchlm.ai/benchmarks/designarenawebsite) (independent test, 2026-12-23) |
| Create images | GPT Image | Nano Banana 2 | GPT Image is ahead of Nano Banana in blind votes. Claude cannot create images. | [Artificial Analysis, text to image](https://artificialanalysis.ai/image/leaderboard/text-to-image) (independent test, 2026-12-23) |
| 3D models | GPT-6.3 Astra `medium` | Opus 5.6 `medium` | Far ahead in blind votes on Blender: 1604, Fable 5.2 has 1330. | [Design Arena, Blender, by llm.ing](https://llm.ing/benchmarks/design-arena-blender3d) (independent test, 2026-12-23); [Anthropic, Opus 5.6 and Sonnet 5.6](https://www.anthropic.com/claude-opus-5-6-and-sonnet-5-6) (said by the vendor, 2026-12-21) |
| Slides and documents | Opus 5.6 `medium` | Sonnet 5.6 `medium` | Claude leads the votes on slides, though measured with the older Fable 5.1. | [Design Arena, slides, by llm.ing](https://llm.ing/benchmarks/design-arena-htmlslides) (independent test, 2026-12-23); [Anthropic, Opus 5.6 and Sonnet 5.6](https://www.anthropic.com/claude-opus-5-6-and-sonnet-5-6) (said by the vendor, 2026-12-21) |
| Research in law and tax | Gemini Neon `high` | Opus 5.6 `medium` | Gemini leads in tax. In law only a special model is ahead of it, which Codex does not have. | [Vals AI, all benchmarks](https://www.vals.ai/benchmarks) (independent test, 2026-12-22) |
| Write legal texts | Opus 5.6 `high` | GPT-6.3 Astra `high` | First in Harvey LAB 2.0 as Anthropic reports it. OpenAI names itself first in another version of that test. | [Anthropic, Opus 5.6 and Sonnet 5.6](https://www.anthropic.com/claude-opus-5-6-and-sonnet-5-6) (said by the vendor, 2026-12-21); [OpenAI, GPT-6.3 Astra](https://openai.com/index/introducing-gpt-6-3-astra/) (said by the vendor, 2026-12-23) |
| Financial analysis | Fable 5.2 `high` | Gemini Neon `high`, Opus 5.6 `medium` | Close together: Fable 69.5 %, Neon 68.6 %, Opus 67.9 %. | [Vals AI, Finance Agent v2.1](https://www.vals.ai/benchmarks/fabv2-1) (independent test, 2026-12-22) |
| Math and science | GPT-6.3 Astra `high` | Opus 5.6 `high` | First in the Science Index of Vals. | [Vals AI, all benchmarks](https://www.vals.ai/benchmarks) (independent test, 2026-12-22) |
| Steps across office apps | Gemini Neon `high` | Opus 5.6 `medium` | 71 % against 63 % for Opus in AutomationBench, reported by Anthropic, so by a competitor. | [Anthropic, Opus 5.6 and Sonnet 5.6](https://www.anthropic.com/claude-opus-5-6-and-sonnet-5-6) (said by the vendor, 2026-12-21) |
| Research on the web | – | – | No current test compares all three. Take the account with the most room. | Experience, no test found (experience, 2026-12-23) |
| Conversation for a broad audience | GPT-6.3 Astra `medium` | – | A matter of taste. | Experience, no test found (experience, 2026-12-23) |

## By provider

### Claude

First choice for building, review, documents and long work on code.

- **Pro, Team Standard:** Opus, Sonnet and Haiku. Fable only with usage credits.
- **Max, Ultra, Team Premium:** Fable too, for up to half of the weekly limit.

Source: [Claude, plans](https://claude.com/pricing) (said by the vendor, 2026-12-23); [Claude, Fable on your plan](https://support.claude.com/en/articles/15424964-claude-fable-models-on-your-plan) (said by the vendor, 2026-12-23); [Claude Code, models](https://code.claude.com/docs/en/model-config) (said by the vendor, 2026-12-23)

### Codex

First choice for images, 3D, web pages, migrations and science.

- **Free, Go:** Only GPT-6 Luna. No images on Free.
- **Plus, Pro, Business:** Astra, Sol, Terra, Luna and images.

Source: [OpenAI, plans and limits of Codex](https://learn.chatgpt.com/docs/pricing) (said by the vendor, 2026-12-23); [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23)

### Antigravity

First choice for law, tax and steps across office apps. With Helium good for many small tasks side by side.

- **Free, Google AI Plus:** Helium and Hydrogen.
- **Google AI Pro, Ultra:** Neon, Carbon and older Claude models too.

Source: [Google, plans of Antigravity](https://antigravity.google/docs/plans) (said by the vendor, 2026-12-23); [Google, models in Antigravity](https://antigravity.google/docs/models) (said by the vendor, 2026-12-23)

## Models

Models of one size can be compared with each other. The price is that of the API in dollars per million tokens in and out; it only hints at how fast a plan's limit is used.

| Size | Model | Name for the CLI | Good for | Not for | Effort | Limit | Price | Source |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Strongest | Fable 5.2 (Claude) | `fable` | Hours of work without you, architecture, large changes, finance | Small or quick tasks: it uses the limit fastest | Start with high. xhigh only for the hardest long work, max hardly ever. | Uses the limit faster than all other Claude models, about twice as fast as Opus by price. At most half of the weekly limit. | 8 / 40 | [Anthropic, models](https://platform.claude.com/docs/en/about-claude/models/overview) (said by the vendor, 2026-12-23); [Anthropic, choosing a model](https://platform.claude.com/docs/en/about-claude/models/choosing-a-model) (said by the vendor, 2026-12-23); [Anthropic, effort](https://platform.claude.com/docs/en/build-with-claude/effort) (said by the vendor, 2026-12-23); [Claude, Fable on your plan](https://support.claude.com/en/articles/15424964-claude-fable-models-on-your-plan) (said by the vendor, 2026-12-23) |
| Strongest | GPT-6.3 Astra (Codex) | `gpt-6.3-astra` | Web pages, 3D, code migrations, math and science | Small tasks: few messages fit into the limit of Plus | Start with medium. Codex can offer high, xhigh and max on Plus, depending on the account. | On Plus about 18 to 150 messages in 5 hours. | 8 / 40 | [OpenAI, GPT-6.3 Astra](https://openai.com/index/introducing-gpt-6-3-astra/) (said by the vendor, 2026-12-23); [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23); [OpenAI, plans and limits of Codex](https://learn.chatgpt.com/docs/pricing) (said by the vendor, 2026-12-23) |
| Everyday | Gemini Neon (Antigravity) | `gemini-4-neon` | Research in law and tax, finance, steps across office apps | Small tasks: Helium is cheaper | Start with high, its default. | Google names no numbers. Three quarters of the price of Opus. | 3 / 15 | [Google, Gemini 4 Neon](https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-gemini-4-neon/) (said by the vendor, 2026-11-18); [Google, models in Antigravity](https://antigravity.google/docs/models) (said by the vendor, 2026-12-23); [Google, plans of Antigravity](https://antigravity.google/docs/plans) (said by the vendor, 2026-12-23) |
| Everyday | Opus 5.6 (Claude) | `opus` | Features, review, planning, documents, long work on code | Many small tasks at once, creating images | Start with medium. low often is enough for review, xhigh for large changes. | Half the price of Fable, twice that of Sonnet. | 4 / 20 | [Anthropic, models](https://platform.claude.com/docs/en/about-claude/models/overview) (said by the vendor, 2026-12-23); [Anthropic, effort](https://platform.claude.com/docs/en/build-with-claude/effort) (said by the vendor, 2026-12-23); [Anthropic, Opus 5.6 and Sonnet 5.6](https://www.anthropic.com/claude-opus-5-6-and-sonnet-5-6) (said by the vendor, 2026-12-21) |
| Fast | Gemini Helium (Antigravity) | `gemini-helium` | Clear changes to code, looking things up, many tasks side by side | Open, hard tasks: Neon is stronger there | medium for code, low for looking things up. Its default is high. | Google names no numbers. Three quarters of the price of Sonnet. | 1.5 / 7.5 | [Google, Gemini Helium](https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-gemini-helium/) (said by the vendor, 2026-12-18); [Google, models in Antigravity](https://antigravity.google/docs/models) (said by the vendor, 2026-12-23); [Google, plans of Antigravity](https://antigravity.google/docs/plans) (said by the vendor, 2026-12-23) |
| Fast | GPT-6.2 Sol (Codex) | `gpt-6.2-sol` | Everyday code, review, writing | The hardest work: Astra is stronger there | Start with medium, high for review. Which levels it has is not said by OpenAI; Codex knows it. | On Plus about 17 to 180 messages in 5 hours. | 2 / 10 | [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23); [OpenAI, plans and limits of Codex](https://learn.chatgpt.com/docs/pricing) (said by the vendor, 2026-12-23) |
| Fast | Sonnet 5.6 (Claude) | `sonnet` | Clear, well-scoped tasks, bug fixes, data analysis | Open tasks with many unknowns | Start with medium, then high and xhigh. At low it checks its work less. | Half the price of Opus. | 2 / 10 | [Anthropic, models](https://platform.claude.com/docs/en/about-claude/models/overview) (said by the vendor, 2026-12-23); [Anthropic, choosing a model](https://platform.claude.com/docs/en/about-claude/models/choosing-a-model) (said by the vendor, 2026-12-23); [Anthropic, effort](https://platform.claude.com/docs/en/build-with-claude/effort) (said by the vendor, 2026-12-23) |
| Small | GPT-6 Luna (Codex) | `gpt-6-luna` | Summaries, extracting data, small focused code | Building features, hard decisions | Start with high. | On Plus about 350 to 3,000 messages in 5 hours. | 0.1 / 0.5 | [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23); [OpenAI, plans and limits of Codex](https://learn.chatgpt.com/docs/pricing) (said by the vendor, 2026-12-23) |
| Small | Haiku 5.5 (Claude) | `haiku` | Searching, reading logs, sorting, summaries | Building features, hard decisions | Start with medium. low for short tasks, high for longer ones. | A twentieth of the price of Sonnet up to 100K tokens of context, a quarter above. | 0.1 / 0.5 | [Anthropic, models](https://platform.claude.com/docs/en/about-claude/models/overview) (said by the vendor, 2026-12-23); [Anthropic, choosing a model](https://platform.claude.com/docs/en/about-claude/models/choosing-a-model) (said by the vendor, 2026-12-23); [Anthropic, effort](https://platform.claude.com/docs/en/build-with-claude/effort) (said by the vendor, 2026-12-23) |
| Images | GPT Image (Codex) | – | Creating and changing images | – | – | An image uses 3 to 5 times as much of the limit as a turn without one. | – | [Artificial Analysis, text to image](https://artificialanalysis.ai/image/leaderboard/text-to-image) (independent test, 2026-12-23); [OpenAI, plans and limits of Codex](https://learn.chatgpt.com/docs/pricing) (said by the vendor, 2026-12-23) |
| Images | Nano Banana 2 (Antigravity) | – | Creating images | – | – | Google names no numbers. | – | [Artificial Analysis, text to image](https://artificialanalysis.ai/image/leaderboard/text-to-image) (independent test, 2026-12-23); [Google, models in Antigravity](https://antigravity.google/docs/models) (said by the vendor, 2026-12-23) |

## No longer there

- GPT-5.5 since 2026-10-14: use GPT-6.2 Sol. [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23)
- GPT-5.4 since 2026-08-31: use GPT-6.2 Sol. [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23)
- GPT-5.4-mini since 2026-08-31: use GPT-6 Luna. [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23)
- GPT-5.3-Codex-Spark since 2026-09-14: use GPT-6 Luna. [OpenAI, models in Codex](https://learn.chatgpt.com/docs/models) (said by the vendor, 2026-12-23)
- Opus 4.1: use Opus 5.6. [Anthropic, models](https://platform.claude.com/docs/en/about-claude/models/overview) (said by the vendor, 2026-12-23)
- Sonnet 4.5: use Sonnet 5.6. [Anthropic, models](https://platform.claude.com/docs/en/about-claude/models/overview) (said by the vendor, 2026-12-23)

## Changing it

Each task, model and source is one small file in `models/`. Change it, set `updated` in `models/about.json` to today and run `node scripts/models.mjs`, which writes `models/catalog.json` and this page. Every shellrunner fetches `models/catalog.json` from `main` twice a day, so a new model needs no update of the app. It takes a newer state only if all of it passes the checks in `src-tauri/src/guide.rs`.
