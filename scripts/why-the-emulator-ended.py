"""Says in which part of the emulator it crashed, from the files that it leaves."""
import pathlib
import sys

from minidump.minidumpfile import MinidumpFile

for folder in map(pathlib.Path, sys.argv[1:]):
    for file in folder.rglob("*.dmp"):
        dump = MinidumpFile.parse(str(file))
        record = dump.exception.exception_records[0].ExceptionRecord
        place = record.ExceptionAddress
        parts = [part.name for part in dump.modules.modules if part.baseaddress <= place < part.baseaddress + part.size]
        print(file, record.ExceptionCode, hex(place), parts or "in code that was made while running")
