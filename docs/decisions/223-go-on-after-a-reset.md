# 2026-12-30 Whoever a full limit stopped goes on by itself after the reset

- If no other account may take over, an agent of Claude Code, Codex or Antigravity waits for the reset and then goes on. It waits asleep too, and across a restart of shellrunner or the computer. If another account that may take over gets room first, it goes on there.
- shellrunner speaks to an agent once. If Claude Code noted that it goes on by itself, it gets the first four minutes after the reset.
- Whoever calls the work off (`Esc` or `Ctrl+C` in the empty input), or writes something else, ends the waiting. Unsent text and open questions hold it; the user is told when an agent stands still after the reset.
- An agent that finds the limit still full waits for the next reset. Where no reset is known, it tries again after 30 minutes, then after twice as long, at most 6 hours.
- An agent that waits for a reset does not count as waiting for the user.

Why: Claude Code does not plan to go on while Remote Control is connected (anthropics/claude-code#100650), and says nothing about it. In the conversations looked at, no session without its note "set to continue automatically" went on because of the reset; it stood until somebody or something else started a turn. Codex and Antigravity never go on by themselves. The first point and the limits of the second and third are the user's (#223), the times were chosen by the agent.
