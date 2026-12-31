"""Check the signed updater payload without unpacking or executing it."""

import json
import plistlib
import struct
import sys
import tarfile
from pathlib import PurePosixPath


CPU_TYPES = {"aarch64-apple-darwin": 0x0100000C, "x86_64-apple-darwin": 0x01000007}


def verify(archive, target, version):
    root = "snout.app/Contents/"
    with tarfile.open(archive, "r:gz") as package:
        for member in package:
            path = PurePosixPath(member.name)
            if (not (member.isdir() or member.isfile()) or ".." in path.parts
                    or (path.as_posix() != "snout.app" and not path.is_relative_to(root))):
                raise ValueError(f"Unexpected updater entry: {member.name}")

        binary = package.getmember(root + "MacOS/snout-desktop")
        header = package.extractfile(binary).read(8)
        if not binary.mode & 0o111 or header != struct.pack("<II", 0xFEEDFACF, CPU_TYPES[target]):
            raise ValueError(f"Expected executable thin Mach-O for {target}")
        if not package.getmember(root + "_CodeSignature/CodeResources").size:
            raise ValueError("Missing signature resources")
        info = plistlib.loads(package.extractfile(root + "Info.plist").read())
        metadata = json.load(package.extractfile(root + "Resources/nsh/app.json"))
        if (info["CFBundleExecutable"] != "snout-desktop"
                or info["CFBundleVersion"] != version
                or info["CFBundleShortVersionString"] != version
                or info["CFBundleIdentifier"] != "io.github.snout.desktop"
                or metadata != {"id": info["CFBundleIdentifier"], "version": version}):
            raise ValueError("Inconsistent bundle and NSH metadata")
    print(f"Verified Snout {version} updater layout and Mach-O architecture: {target}")


if __name__ == "__main__":
    verify(*sys.argv[1:])
