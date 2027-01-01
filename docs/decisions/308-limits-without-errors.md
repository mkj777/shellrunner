# 2027-01-01 The limits never show an error and are as current as each source allows

No text says why limits could not be fetched, on any computer or the iPhone: no "Too many requests", no expired login, nothing else. What shows is the last values and their age. This replaces what #178 said about an expired login and the error in the open limits.

Keeping the limits current uses no tokens and no limits. Claude Code sessions in shellrunner's terminals tell their limits with each answer through a small plugin that comes with the terminal. A status line in the account settings was the other way; it costs a visible row under every input, so it is not used.

Claude is asked every two minutes while idle, because a request each minute led to "too many requests" after about five. Codex is asked every minute, as its own CLI does. Antigravity stays at 30 minutes while idle, because each look starts its CLI. A status line the user set up for Antigravity keeps showing what it shows and passes the quota on besides. This replaces the schedule and the status-line rule in #228; rows stay read-only without a manual refresh.

An idle account whose login has expired keeps its old values until its CLI runs once. Starting the CLI for that would use a token refresh the user did not ask for, so it is not done.
