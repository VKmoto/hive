"""Ensures every .rs file in core/src ends with exactly one trailing LF."""

import os

base = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "core", "src")
for name in sorted(os.listdir(base)):
    if not name.endswith(".rs"):
        continue
    path = os.path.join(base, name)
    with open(path, "rb") as f:
        data = f.read()
    fixed = data.rstrip(b"\r\n") + b"\n"
    if fixed != data:
        with open(path, "wb") as f:
            f.write(fixed)
        print(name + ": fixed trailing newline")
    else:
        print(name + ": ok")