"""Groups the two computers, makes the workspace the UI tests open with an approval that
waits in it, and prints the link of an invitation's QR code. With "again" it only makes a new invitation."""

import json
import socket
import struct
import sys
import time

first, second, work, *again = sys.argv[1:]


def computer(endpoint):
    connection = socket.socket(socket.AF_UNIX)
    for _ in range(100):
        try:
            connection.connect(endpoint)
            break
        except OSError:
            time.sleep(0.1)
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
    tab = host("workspace.create", {"name": "api"})["tab"]
    host(
        "approvals.request",
        {
            "pane": tab,
            "action": "Tag release v9.9.9",
            "commands": ["git tag v9.9.9", "git push origin v9.9.9"],
            "reason": "CI is green on main",
            "cwd": work,
        },
    )
    studio("group.join", {"code": host("group.invite", {})["code"]})
    for _ in range(100):
        if host("state", {})["members"]:
            break
        time.sleep(0.1)
print(host("group.invite", {})["url"])
