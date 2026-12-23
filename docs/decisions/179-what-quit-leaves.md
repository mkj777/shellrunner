# 2026-12-23 Quit leaves the helper of the Claude desktop app and programs with a window

"Quit shellrunner" ends the window, the host, the keeper and everything that runs in the terminals, also what agents left in the background. Two things stay.

`shellrunner-agent`, which the Claude desktop app starts as its MCP server, belongs to that app and ends with it. Why: by all reports the app does not start a server again that ended, so it would not find shellrunner after the next start until the user restarts the app too. The helper holds no terminal and only passes on what the app asks. The same goes for the helper of a Claude or Codex that the user started outside shellrunner.

A program with a window of its own stays open even if it was opened from a terminal. Why: the user sees it and may have unsaved work in it, and for them a browser or an editor is no part of shellrunner.
