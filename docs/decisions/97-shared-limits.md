# 2026-12-21 The computers of a group share limits, matched by login

The computers of a group give each other the newest limits of an account and the time they were fetched, never a token. In the background only one of them fetches per interval. shellrunner still only reads tokens and never refreshes them.

An account is the same on two computers only if both logins name the same account and organization (Codex: user and workspace). The computers send a hash of the two instead of the ids. Names like "Claude 2" and folder names are given by each computer on its own and never count. A login that does not name both is not shared, and neither are values from a statusline file, as that file does not say whose they are.

Why: one computer showed "Token expired" while the other had fresh values, and both asked for the same limits every 5 minutes.
