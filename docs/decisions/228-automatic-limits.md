# [superseded 2027-01-01] 2026-12-31 Limits refresh automatically

Account rows are read-only on desktop and iPhone. Claude and Codex poll every two minutes while idle. Claude checks on the one-minute budget during work, and Codex takes new readings from the session events it writes locally. Antigravity reads the CLI every 30 minutes while idle and still uses the one-minute budget after a turn. Local Claude status-line files still work. Existing status-line settings are left alone.

This replaces the manual refresh in #91 and changes the polling schedule in #133. The compatibility request still succeeds for older phone builds.
