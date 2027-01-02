#!/usr/bin/env python3
"""Says in a few lines what the app tests on GitHub found.

    results.py [RUN | BRANCH]

Without a name: the newest run of the branch that is checked out. Prints the apps
that failed and why, and whether they also failed in the last run over all apps on
main. Puts their last picture and what the engine said into screens/RUN/. The logs
of a whole run are some 17 MB, so read those files instead. Needs the program gh.
"""

import base64
import json
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BAD = ("fails", "not tested")


def git(*command):
    return subprocess.run(["git", "-C", ROOT, *command], check=True, capture_output=True, text=True).stdout.strip()


REPOSITORY = re.search(r"([^/:]+/[^/]+?)(\.git)?$", git("remote", "get-url", "origin"))[1]


def api(path):
    answer = subprocess.run(["gh", "api", f"repos/{REPOSITORY}/actions/{path}"], capture_output=True)
    if answer.returncode:
        sys.exit(f"GitHub does not answer {path}: {answer.stderr.decode(errors='replace').strip()[-300:]}")
    return answer.stdout


def runs(branch):
    return json.loads(api(f"workflows/apps.yml/runs?branch={branch}&per_page=20"))["workflow_runs"]


def read(run):
    """The run's jobs, each with its name, state and log."""
    folder = ROOT / "screens" / str(run)
    folder.mkdir(parents=True, exist_ok=True)

    def one(job):
        path = folder / f"{job['id']}.log"
        if job["conclusion"] in (None, "skipped", "cancelled"):
            return job, ""
        if not path.exists():
            part = path.with_suffix(".part")
            part.write_bytes(api(f"jobs/{job['id']}/logs"))
            part.rename(path)
        # without the time at the start of each line
        return job, re.sub(r"(?m)^\ufeff?\S+Z ", "", path.read_text(errors="replace"))

    jobs = json.loads(api(f"runs/{run}/jobs?per_page=100"))["jobs"]
    with ThreadPoolExecutor(6) as pool:
        return folder, list(pool.map(one, jobs))


def results(log):
    """Each app's result, with the lines that came after it: pictures, and the engine's words."""
    found = []
    for line in log.splitlines():
        if line.startswith("RESULT {"):
            found.append((json.loads(line.removeprefix("RESULT ")), []))
        elif found and line.startswith(("SCREEN ", "LOG ")):
            found[-1][1].append(line)
    return found


def save(folder, result, lines):
    name = f"{result['name'].replace(' ', '-').replace('/', '-')}-{result['machine']}"
    for line in lines:
        if line.startswith("SCREEN ") and "-failed " in line:
            (folder / f"{name}.jpg").write_bytes(base64.b64decode(line.rsplit(" ", 1)[1]))
    said = [line.removeprefix("LOG ") for line in lines if line.startswith("LOG ")]
    (folder / f"{name}.txt").write_text("\n".join(said) + "\n")
    return name


def on_main(skip):
    """What failed in the last run over all apps on main, and the number of that run."""
    for run in runs("main"):
        if run["id"] == skip or run["conclusion"] not in ("success", "failure"):
            continue
        every = [result for _, log in read(run["id"])[1] for result, _ in results(log)]
        if len(every) > 100:  # not one whose engine was not built
            return run["id"], {(result["name"], result["machine"]) for result in every if result["result"] in BAD}
    return None, set()


def main():
    wanted = sys.argv[1] if len(sys.argv) > 1 else git("branch", "--show-current")
    if not wanted.isdigit():
        known = runs(wanted)
        if not known:
            sys.exit(f"no run of the app tests on {wanted}")
        wanted = known[0]["id"]
    run = json.loads(api(f"runs/{wanted}"))
    print(f"{run['html_url']}\n{run['head_branch']} {run['head_sha'][:7]}: {run['conclusion'] or run['status']}")
    folder, jobs = read(run["id"])
    bad, good = [], 0
    for job, log in jobs:
        found = results(log)
        good += sum(result["result"] == "works" for result, _ in found)
        bad += [entry for entry in found if entry[0]["result"] in BAD]
        if job["conclusion"] is None:
            print(f"{job['status']}: {job['name']}")
        elif job["conclusion"] == "failure" and not any(result["result"] in BAD for result, _ in found):
            lines = [line for line in log.splitlines() if not line.startswith(("SCREEN ", "##[group]", "##[endgroup]"))]
            # the clean-up after the step that failed says nothing
            end = next((i for i, line in enumerate(lines) if line.startswith(("##[error]", "Traceback "))), len(lines))
            print(f"failed before its end: {job['name']}", *(line[:300] for line in lines[max(0, end - 15) : end]), sep="\n    ")
    print(f"{good} work, {len(bad)} do not")
    if not bad:
        return
    other, known = on_main(run["id"])
    for result, lines in sorted(bad, key=lambda entry: (entry[0]["name"], entry[0]["machine"])):
        name = save(folder, result, lines)
        old = " [also in main's last run]" if (result["name"], result["machine"]) in known else ""
        print(f"- {name}: {result['result']}, {result.get('reason', '')[:200]} (after {result.get('steps_done', 0)} steps){old}")
    print(f"pictures and logs: {folder.relative_to(Path.cwd()) if folder.is_relative_to(Path.cwd()) else folder}/NAME.jpg, NAME.txt")
    if other:
        print(f"compared with main's run {other}")


if __name__ == "__main__":
    main()
