# 2026-12-23 A chat works while its subagents run, not while a command does

A chat whose turn is over still counts as working as long as a subagent it left in the background runs. If only a command is left there, such as a build or a server, it rests.

Why: a subagent always ends, and then the chat goes on by itself, so nobody should wait for it to be done or close it. A command can be a server that never ends; the chat would look busy for ever and never go to sleep. Claude Code draws the same line in the title of its terminal, so shellrunner never says something else than the terminal itself. When a command ends and wakes the chat, it shows work again within a second.

It is not shown as a state of its own: the row would need a further sign, and the user can act on neither.
