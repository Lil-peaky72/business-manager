#!/usr/bin/env python3
"""Writes the vendor's notice channel into a Windows installer that GitHub built.

    BM_NOTICE_CHANNEL=<name> python3 scripts/fill-windows-installer.py <built.exe> <finished.exe>

So the channel does not have to be on GitHub. The installer must be built with
`src-tauri/unfilled.conf.json`, which leaves the program inside it uncompressed.
Fill it before signing, because this changes the file.
"""
import os
import struct
import sys
import zlib

SLOT = b"bm-" + b"0" * 61
# The installer checks itself when it starts. The first part is left out of that sum.
SUM_FROM = 512


def total(data: bytes) -> int:
    return zlib.crc32(memoryview(data)[SUM_FROM:-4])


def main() -> None:
    built, finished = sys.argv[1:3]
    name = os.environ["BM_NOTICE_CHANNEL"].strip().encode()
    if not 20 <= len(name) <= len(SLOT) or not name.replace(b"-", b"").replace(b"_", b"").isalnum():
        sys.exit("The channel name needs 20 to 64 letters and numbers.")
    with open(built, "rb") as file:
        data = file.read()
    if b"NullsoftInst" not in data or struct.unpack("<I", data[-4:])[0] != total(data):
        sys.exit("This is not a complete installer, or it is signed already.")
    if data.count(SLOT) != 1:
        sys.exit(f"The installer has {data.count(SLOT)} places for the channel name, not one.")
    data = data.replace(SLOT, name.ljust(len(SLOT)))
    with open(finished, "wb") as file:
        file.write(data[:-4] + struct.pack("<I", total(data)))
    print("The channel name is in the installer.")


main()
