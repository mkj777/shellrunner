"""Saved conversations for the UI tests. Sleeping sessions need no agent program or login."""

import json
from pathlib import Path
import sys
import time

root = Path(sys.argv[1])
state = root / "data/state-dev"
state.mkdir(parents=True, exist_ok=True)
layout = {"workspaces": [], "tabs": {}}
companions = []


def chat(name, project, shape, color, prompt, answer):
    tab = name.lower()
    folder = root / project
    folder.mkdir(exist_ok=True)
    transcript = root / (tab + ".jsonl")
    transcript.write_text("".join(
        json.dumps({"type": role, "message": {"content": text}}) + "\n"
        for role, text in [("user", prompt), ("assistant", answer)]
    ))
    companions.append({
        "name": name, "id": tab, "tab": tab, "main": not project,
        "shape": shape, "color": color, "project": str(folder) if project else None,
    })
    layout["workspaces"].append({
        "id": "workspace-" + tab, "customName": project or name, "account": ".claude",
        "pinned": bool(project), "root": {"type": "pane", "id": "pane-" + tab, "tabs": [tab], "active": tab},
    })
    layout["tabs"][tab] = {
        "kind": "term", "account": ".claude", "cwd": str(folder), "used": time.time() - 600,
        "agent": {"kind": "claude", "session": tab, "transcript": str(transcript), "cwd": str(folder)},
    }


chat("Kora", "", "dome", "#e8c26a", "How did the startup tests go?",
     "Windows opens 0.8 seconds faster after loading fonts on demand. The Mac time stayed the same.")
chat("Finn", "kestrel", "cuboid", "#7cb7ff", "Can we keep the last reading when a refresh fails?",
     "Yes. I kept the last good reading and let its age tell you when it went stale.")
chat("Nora", "verve-web", "clover", "#f29379", "How is sign-in looking?",
     "The form fits on a small phone now. I also checked it with larger text.")
(state / "tasks.json").write_text(json.dumps({"list": [
    {"id": "t1", "title": "Quiet limit refresh", "project": "kestrel", "folder": str(root / "kestrel"),
     "state": "done", "from": "kora", "unread": True, "changed": time.time() - 180,
     "result": {"summary": "Kept the last reading visible after a failed refresh.", "verified": "Both tests passed."}},
    {"id": "t2", "title": "Simplify the sign-in form", "project": "verve-web", "folder": str(root / "verve-web"),
     "state": "done", "changed": time.time() - 60,
     "result": {"summary": "The form fits on small screens.", "verified": "Checked with large text."}},
]}))
(state / "layout.json").write_text(json.dumps(layout))
(state / "companions.json").write_text(json.dumps({"list": companions}))
