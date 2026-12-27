# 2026-12-27 A workspace belongs to no Claude account

A terminal opened by hand runs on the default account, as if it were opened outside shellrunner: new workspace, tab and split alike. The launcher offers no terminal per account and the right-click menu no "New shells use …". Plain terminals an earlier version had set to another account go back to the default when the host starts.

A choice that works without being seen is not wanted, and the menu entries were not used. Agents that shellrunner starts run on the account chosen for them and move at a limit as before, sessions resumed after a restart stay on theirs, and adding an account still opens a terminal to log in to exactly that one.

Still valid of the two entries this replaces: a shell gets the `CLAUDE_CONFIG_DIR` of its terminal's account, the arrow beside plus stays gone, the launcher offers a browser, and this computer's line always shows, as it holds the plus.
