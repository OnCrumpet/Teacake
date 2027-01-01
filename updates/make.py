#!/usr/bin/env python3
"""Makes the next list of updates from the one before it, unsigned.

    make.py PREVIOUS APPS.json [--engine TAG ENGINES.json VERSION...]

PREVIOUS is the list that is published now, with its signature, or an empty
file. Each VERSION of Teacake then gets the engines of the release TAG; the
others keep theirs. docs/UPDATES.md tells the rest.
"""

import argparse
import json
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("previous", type=Path)
parser.add_argument("apps", type=Path)
parser.add_argument("--engine", nargs="+", metavar=("TAG", "ENGINES"))
arguments = parser.parse_args()

signed = arguments.previous.read_text()
before = json.loads(signed.split("\n", 1)[1]) if signed else {"serial": 0, "engines": {}}
engines = before["engines"]
if arguments.engine:
    tag, builds, *versions = arguments.engine
    if not versions:
        parser.error("no version of Teacake to give the engine to")
    release = {"tag": tag, "builds": json.loads(Path(builds).read_text())}
    engines |= {version: release for version in versions}
new = {
    "serial": before["serial"] + 1,
    "engines": engines,
    "apps": json.loads(arguments.apps.read_text()),
}
print(json.dumps(new, indent=1, sort_keys=True))
