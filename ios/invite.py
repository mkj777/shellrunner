"""Groups the two computers, makes the workspace the UI tests open with a blocked call that
waits in it, and prints the link of an invitation's QR code. With "again" it only makes a new invitation."""

import json
import socket
import struct
import sys
import time

first, second, work, *again = sys.argv[1:]


PATIENCE = 120


def computer(endpoint):
    deadline = time.monotonic() + PATIENCE
    while True:
        connection = socket.socket(socket.AF_UNIX)
        try:
            connection.connect(endpoint)
            break
        except OSError as error:
            connection.close()
            if time.monotonic() > deadline:
                sys.exit(f"invite.py: no host at {endpoint} after {PATIENCE} s: {error}")
            time.sleep(0.2)
    numbers = iter(range(1, 1000))

    def request(method, params):
        number = next(numbers)
        body = b"\0" + json.dumps({"id": number, "method": method, "params": params}).encode()
        connection.sendall(struct.pack("<I", len(body)) + body)
        while True:
            size = struct.unpack("<I", connection.recv(4, socket.MSG_WAITALL))[0]
            frame = connection.recv(size, socket.MSG_WAITALL)
            if frame[0] == 0:
                answer = json.loads(frame[1:])
                if answer.get("id") == number:
                    if "error" in answer:
                        sys.exit(answer["error"])
                    return answer["ok"]

    request("hello", {"protocol": 3})
    return request


host, studio = computer(first), computer(second)
if not again:
    multiple = work.endswith("/a/work")
    host("settings.set", {"startDir": work, "chatView": multiple})
    tab = host("workspace.create", {"name": "api"})["tab"]
    host(
        "calls.blocked",
        {
            "pane": tab,
            "session": "s1",
            "cwd": work,
            "tool": "Bash",
            "input": {"command": "git push --force origin main"},
            "reason": "[Git Destructive]",
        },
    )
if not again and multiple:
    studio("group.join", {"code": host("group.invite", {})["code"]})
    deadline = time.monotonic() + PATIENCE
    while not host("state", {})["members"]:
        if time.monotonic() > deadline:
            sys.exit(f"invite.py: studio did not join within {PATIENCE} s")
        time.sleep(0.2)
print(host("group.invite", {})["url"])
