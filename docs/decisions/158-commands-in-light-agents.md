# 2026-12-23 Light agents keep their slash commands

An agent with the profile `lite` is no longer started with `--disable-slash-commands`.

Why: the flag also switches off the built-in commands, so `/exit` was answered with "Unknown command" and no started agent could change its account. It saved nothing any more: with `--tools` limited to the working tools, Claude Code sends no skill or command to the model, and the first request is the same size with and without the flag (measured with Claude Code 2.1.356, also with skills and commands in the account and the project).

Replaces the part about `--disable-slash-commands` in the entry of 2026-12-20 on the light start in the archive.
