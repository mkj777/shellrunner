# 2026-12-25 The folder an agent starts in counts as trusted

Whoever starts an agent in a folder trusts it: exactly that folder, and for a worktree its repository, never a folder above. shellrunner sees to it for Claude Code, Codex and Antigravity, whether the user or an agent starts them, also after a resume and an account switch. Only the question about trust goes; approvals, sandbox and auto mode stay as the user set them, and a folder the user entered as untrusted stays untrusted.

Where a program takes trust for one session, shellrunner gives it only for that. A lasting entry is made only where there is no other way: for Claude Code, and for Codex in a folder with an apostrophe in its name.

Why: agents waited for minutes for an answer nobody knew was needed, and starts in a new folder were refused.

Not used: `CLAUDE_CODE_SANDBOXED=1` also skips Claude Code's question for one session, but it is not in Claude Code's documentation and claims a sandbox that is not there.

It replaces the decision of 2026-12-10 that a handover carries trust over from the previous account and shellrunner never answers the trust question itself.
