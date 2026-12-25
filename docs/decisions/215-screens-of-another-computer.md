# 2026-12-25 The screens of another computer in a window of their own

shellrunner shows the screens of a Windows PC of the group live on another computer: all of them, in their original resolution, in a window beside the normal one. It only shows; mouse and keyboard are not passed on.

- The question comes only on the computer that watches. It names the other computer and says that a video feed of it opens. On the PC nobody has to allow, confirm or switch on anything, as all devices of the group belong to the user.
- Only the user opens the feed, in shellrunner's window. Programs and agents in a terminal do not get it, since anything can be on those screens.
- The pictures go only over Tailscale to computers of the group and are stored nowhere. While nobody watches, nothing is captured.
- On a slow connection there are fewer pictures per second, never a lower resolution.

Why: the user is away with the MacBook while an agent works on a video game on the PC. The terminal shows what the agent writes, but not what happens on the screens. Full remote control would be too much, the agent already controls the PC.

First version: single pictures instead of a video codec, one window per computer with all its screens, and one viewer at a time. The screens of a Mac and the iPhone app come later.
