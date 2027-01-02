#!/usr/bin/env python3
"""Builds Teacake's engine, as a Flatpak file.

    build.py WORK_FOLDER OUTPUT.flatpak

Takes the commit below of the engine's repository and runs its own build.py.
Needs git, flatpak, flatpak-builder and python3-yaml. WORK_FOLDER keeps what is
built, so the next build only does what changed; the first one takes about an
hour.
"""

import subprocess
import sys
from pathlib import Path

SOURCE = "https://github.com/OnCrumpet/Teacake-Engine.git"
COMMIT = "0543849c697272c3bb21b6b6a02d09a7b3e4686a"


def main():
    work, output = (Path(path).resolve() for path in sys.argv[1:3])
    source = work / "engine"

    def git(*command):
        subprocess.run(["git", "-C", source, *command], check=True)

    source.mkdir(parents=True, exist_ok=True)
    git("init", "-q")
    # Only this commit: the whole history is 300 MB.
    git("fetch", "-q", "--depth=1", SOURCE, COMMIT)
    git("checkout", "-q", "--force", "--detach", COMMIT)
    git("clean", "-qfd")
    subprocess.run([source / "build.py", work, output], check=True)


if __name__ == "__main__":
    main()
