"""Makes the workspace the UI tests open and prints "address code" of an invitation."""

import json
import socket
import struct
import sys
import time

endpoint, work = sys.argv[1], sys.argv[2]
connection = socket.socket(socket.AF_UNIX)
for _ in range(100):
    try:
        connection.connect(endpoint)
        break
    except OSError:
        time.sleep(0.1)


def request(number, method, params):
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


request(1, "hello", {"protocol": 3})
request(2, "workspace.create", {"name": "api"})
invite = request(3, "group.invite", {})
print(invite["address"], invite["code"])
