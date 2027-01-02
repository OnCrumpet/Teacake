#!/usr/bin/env python3
"""Uses real apps the way a person does and says which ones work.

    use.py [--shots DIR] [--look] [NAME...]

Opens each app of apps.toml with Teacake, follows its steps on the X display
(taps, typing, reading the screen with Tesseract) and prints a line of JSON.
--look only opens the apps and takes screenshots, to write the steps from.

Steps:
    tap TEXT        waits for the text and clicks it
    tap X Y         clicks at a place, in percent of the window
    hold X Y        presses there for a second
    drag X Y X Y    drags from the first place to the second
    last TEXT       like tap, where the text is more than once: the last one
    try TEXT        like tap, but goes on when the text does not come
    type TEXT       types with the keyboard
    key KEY         presses a key, by its X name
    see TEXT        waits until the text is on the screen; a|b takes either
    download TEXT   like see, with patience for a download of some minutes
    back X Y X Y TEXT  waits for the text; while it is missing, clicks the first
                    place and then the second: to another page and back
    gone TEXT       waits until it is not
    moves           the picture changes by itself, as in a game or a video;
                    moves 0.02: if only by so many percent, as with a clock
    changes X Y     clicks there, and the picture changes; also
                    "changes hold X Y" and "changes drag X Y X Y"
    wait SECONDS
"""

import argparse
import base64
import collections
import difflib
import itertools
import http.client
import json
import os
import platform
import re
import subprocess
import sys
import threading
import time
import tomllib
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import bundle

HERE = Path(__file__).resolve().parent
TEACAKE = os.environ.get("TEACAKE", str(HERE / "../../target/debug/teacake"))
ENGINE = "io.github.Jimbambuli.ApkStarter"
ABI = {"x86_64": "x86_64", "aarch64": "arm64-v8a"}[platform.machine()]
FIRST_WINDOW = 120
PATIENCE = 45
MICROG = "com.google.android.gms"
INSTALLED = Path("installed")                   # instead of an app's file: microG, which the engine installs itself


class Failed(Exception):
    pass


def run(*command, **options):
    return subprocess.run(command, capture_output=True, text=True, **options)


def teacake(*arguments):
    answer = run(TEACAKE, "--json", *arguments)
    try:
        return json.loads(answer.stdout)
    except ValueError:
        return {"ok": False, "error": {"code": "none", "message": answer.stderr[-300:]}}


# Files


def fetch(url, target):
    """Writes what is at the address to an open file. F-Droid is often busy, so more than once."""
    for pause in 5, 15, 45, 0:
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "teacake-tests"})
            with urllib.request.urlopen(request, timeout=60) as source:
                target.seek(0)
                target.truncate()
                while block := source.read(1 << 20):
                    target.write(block)
            return
        except (OSError, http.client.HTTPException) as problem:
            if not pause or getattr(problem, "code", 500) < 500:
                raise
            time.sleep(pause)


DAY = 24 * 60 * 60
# seconds before an app that could not be downloaded is tried again
LATER = (0, 120, 300)
DOWNLOADING = collections.defaultdict(threading.Lock)


def download(url, path):
    with DOWNLOADING[path]:
        if not path.exists():
            part = path.with_suffix(".part")
            with open(part, "wb") as target:
                fetch(url, target)
            part.rename(path)
    return path


def app_file_later(app, folder, pause):
    time.sleep(pause)
    return app_file(app, folder)


def app_file(app, folder):
    """The app's file; the newest one on F-Droid with code for this computer, or
    with code for `abi` only. When none fits, the newest one for 64-bit ARM, which
    needs a translator here, or the newest one, which cannot run."""
    if app["package"] == MICROG:
        return INSTALLED
    if "with" in app:
        app["with_file"] = app_file({"package": app["with"]}, folder)
    if url := app.get("url", {}):
        url = url if isinstance(url, str) else url.get(ABI)
        if url is None:
            return None
        return download(url, folder / f"{app['package']}-{url.rsplit('/', 1)[1]}")
    package, only = app["package"], app.get("abi")
    listed = folder / f"{package}.json"
    if not listed.exists() or time.time() - listed.stat().st_mtime > DAY:
        listed.unlink(missing_ok=True)
        download(f"https://f-droid.org/api/v1/packages/{package}", listed)
    versions = json.loads(listed.read_text())["packages"]
    first = arm = missing = None
    for version in versions[:8]:
        if version["versionCode"] in app.get("broken", []):
            continue  # a release that cannot work anywhere
        name = f"{package}_{version['versionCode']}.apk"
        try:
            path = download(f"https://f-droid.org/repo/{name}", folder / name)
        except urllib.error.HTTPError as error:
            # listed, but gone or not there yet while F-Droid publishes
            if error.code != 404:
                raise
            missing = error
            continue
        first = first or path
        abis = teacake("info", str(path)).get("data", {}).get("abis", [])
        if abis == [only] if only else not abis or ABI in abis:
            return path
        if arm is None and "arm64-v8a" in abis:
            arm = path
    if only:
        raise Failed(f"F-Droid has no version for {only} alone")
    if missing and not first:
        raise missing
    return arm or first


def microg(*command):
    """Has the engine set up or remove microG, its stand-in for Google's services."""
    answer = run("flatpak", "run", "--branch=teacake", "--env=APK_STARTER_MENU_ENTRIES=0", ENGINE, *command)
    if answer.returncode:
        raise Failed(f"microG, {command[0]}: {answer.stderr.strip()[-300:]}")


def allow_files(package):
    """Answers the engine's questions about files, location and camera beforehand, for the apps whose steps do not."""
    settings = Path.home() / ".var/app" / ENGINE / "data/settings.json"
    known = json.loads(settings.read_text()) if settings.exists() else {}
    known.setdefault("apps", {}).setdefault(package, {})["allowed"] = ["storage", "location", "camera"]
    settings.parent.mkdir(parents=True, exist_ok=True)
    settings.write_text(json.dumps(known))


# The screen


def shown(window):
    """Whether a window is on the screen: GTK keeps those of closed menus for the next time."""
    return "IsViewable" in run("xwininfo", "-id", window).stdout


def windows():
    """The windows the size of an app: id, x, y, width, height; topmost first."""
    found = []
    for line in run("xwininfo", "-root", "-tree").stdout.splitlines():
        match = re.match(r" +(0x[0-9a-f]+) (?:\"|\(has no name).*?(\d+)x(\d+)\+-?\d+\+-?\d+ +\+(-?\d+)\+(-?\d+)$", line)
        if match and int(match[2]) >= 200 and int(match[3]) >= 100 and shown(match[1]):
            found.append((match[1], int(match[4]), int(match[5]), int(match[2]), int(match[3])))
    return found


def picture(path):
    run("import", "-window", "root", str(path), check=True)
    return path


READINGS = [
    ("11", []),
    ("11", ["-lat", "40x40+8%"]),
    ("11", ["-negate", "-lat", "40x40+8%"]),
    ("6", []),
]


def words(path):
    """The words on the screen with their centres, in several readings: each way
    misses words that another one finds."""

    def read(way):
        mode, change = way
        big = path.with_suffix(f".{READINGS.index(way)}.png")
        run("convert", str(path), "-colorspace", "Gray", "-resize", "200%", *change, str(big), check=True)
        found = []
        # One thread for each: Tesseract's own threads mostly wait for each other.
        one = os.environ | {"OMP_THREAD_LIMIT": "1"}
        for line in run("tesseract", str(big), "-", "--psm", mode, "tsv", env=one).stdout.splitlines()[1:]:
            cells = line.split("\t")
            if len(cells) == 12 and cells[11].strip() and float(cells[10]) > 20:
                x, y, width, height = map(int, cells[6:10])
                found.append((cells[11].strip(), (x + width // 2) // 2, (y + height // 2) // 2))
        big.unlink()
        return found

    with ThreadPoolExecutor() as pool:
        return list(pool.map(read, READINGS))


def plain(text):
    return re.sub(r"[^\w]", "", text).lower()


def find(text, readings, last=False):
    """Where the text is, the first time or the last, forgiving small reading mistakes."""
    for choice, found in itertools.product(text.split("|"), readings):
        wanted = [plain(word) for word in choice.split() if plain(word)]
        places = range(len(found) - len(wanted) + 1)
        for i in reversed(places) if last else places:
            part = found[i : i + len(wanted)]
            if all(
                difflib.SequenceMatcher(None, want, plain(have)).ratio() >= (0.8 if len(want) > 3 else 1)
                for want, (have, _, _) in zip(wanted, part)
            ):
                return sum(x for _, x, _ in part) // len(part), sum(y for _, _, y in part) // len(part)
    return None


class Screen:
    def __init__(self, scratch):
        self.scratch = scratch
        self.mouse = (640, 450)

    def window(self):
        found = windows()
        # The engine's message about a crash is all there is then.
        if len(found) == 1 and found[0][3] < 700:
            if find("ended unexpectedly", words(picture(self.scratch / "dialog.png"))):
                raise Failed("crashed")
        if not found:
            raise Failed("the window is gone")
        return found[0]

    def place(self, x, y):
        _, left, top, width, height = self.window()
        return left + round(float(x) * width / 100), top + round(float(y) * height / 100)

    def move(self, x, y):
        """Moves the mouse there like a person does, across what lies between: apps may miss a mouse that jumps."""
        from_x, from_y = self.mouse
        steps = [word for i in range(1, 9)
                 for word in ("mousemove", str(from_x + (x - from_x) * i // 8), str(from_y + (y - from_y) * i // 8), "sleep", "0.01")]
        run("xdotool", *steps)
        self.mouse = (x, y)

    def click(self, x, y):
        self.move(x, y)
        run("xdotool", "sleep", "0.1", "click", "1")

    def wait_for(self, text, patience, there=True, last=False):
        end = time.monotonic() + patience
        while True:
            place = find(text, words(picture(self.scratch / "screen.png")), last)
            if bool(place) == there:
                return place
            if time.monotonic() > end:
                return None if there else False
            self.window()
            time.sleep(0.5)

    def photo(self, name):
        """A picture of the window alone."""
        window = self.window()
        area = f"{window[3]}x{window[4]}+{max(window[1], 0)}+{max(window[2], 0)}"
        path = self.scratch / f"{name}.png"
        run("import", "-window", "root", "-crop", area, "+repage", str(path), check=True)
        return path, window[3] * window[4]

    def difference(self, before):
        """How much of the window is different from an earlier photo, in percent."""
        path, size = self.photo("after")
        answer = run("compare", "-metric", "AE", "-fuzz", "4%", str(before[0]), str(path), "null:")
        return 100 * float(answer.stderr.split()[0]) / size

    def do(self, step):
        verb, _, rest = step.partition(" ")
        places = rest.split()
        numbers = bool(places) and all(re.fullmatch(r"[\d.]+", place) for place in places)
        if verb == "tap" and numbers:
            self.click(*self.place(*places))
        elif verb in ("tap", "last", "try"):
            place = self.wait_for(rest, 6 if verb == "try" else PATIENCE, last=verb == "last")
            if place:
                self.click(*place)
            elif verb != "try":
                raise Failed(f"no “{rest}” to tap")
        elif verb == "hold":
            x, y = self.place(*places)
            self.move(x, y)
            run("xdotool", "mousedown", "1", "sleep", "1", "mouseup", "1")
        elif verb == "drag":
            (x, y), (to_x, to_y) = self.place(*places[:2]), self.place(*places[2:])
            self.move(x, y)
            run("xdotool", "mousedown", "1")
            for i in range(1, 21):
                run("xdotool", "mousemove", str(x + (to_x - x) * i // 20), str(y + (to_y - y) * i // 20), "sleep", "0.02")
            run("xdotool", "mouseup", "1")
            self.mouse = (to_x, to_y)
        elif verb == "type":
            # A file dialog completes each folder's name, and takes a moment for it.
            for part in re.findall(r"[^/]*/|[^/]+", rest) if rest.startswith("~/") else [rest]:
                run("xdotool", "type", "--delay", "100", part)
                time.sleep(0.7 if part.endswith("/") else 0)
        elif verb == "key":
            run("xdotool", "key", rest)
        elif verb in ("see", "download"):
            if not self.wait_for(rest, 300 if verb == "download" else PATIENCE):
                raise Failed(f"“{rest}” did not appear")
        elif verb == "back":
            *places, text = rest.split(" ", 4)
            for _ in range(5):
                if self.wait_for(text, 8):
                    return
                self.click(*self.place(*places[:2]))
                time.sleep(2)
                self.click(*self.place(*places[2:]))
            raise Failed(f"“{text}” did not appear")
        elif verb == "gone":
            if self.wait_for(rest, PATIENCE, there=False) is False:
                raise Failed(f"“{rest}” stayed")
        elif verb == "moves":
            enough = float(rest or 0.2)
            for i in range(5):
                before = self.photo("before")
                time.sleep(2 + i * 0.17)  # not a whole number of a metronome's beats
                if self.difference(before) > enough:
                    break
                time.sleep(0.3)           # a picture that flips between two states may have been back in the first
                if self.difference(before) > enough:
                    break
            else:
                raise Failed("the picture stands still")
        elif verb == "changes":
            before = self.photo("before")
            if places[0] in ("hold", "drag"):
                self.do(rest)
            else:
                self.click(*self.place(*places))
            for _ in range(6):
                time.sleep(2)
                if self.difference(before) > 0.005:
                    break
            else:
                raise Failed(f"nothing happened after a click at {rest}")
        elif verb == "wait":
            time.sleep(float(rest))
        else:
            sys.exit(f"unknown step: {step}")
        time.sleep(1)


def close():
    run("flatpak", "kill", ENGINE)
    for _ in range(20):
        if not windows():
            break
        time.sleep(0.25)


def programs():
    """The windows that the window manager looks after."""
    return set(re.findall(r"0x[0-9a-f]+", run("xprop", "-root", "_NET_CLIENT_LIST").stdout))


def close_others(known):
    """Ends other programs that an app opened, such as a browser with a link: their windows would cover
    the next app, and a browser may take its time to come. Only on GitHub's machines, where no window
    is a person's."""
    if os.environ.get("GITHUB_ACTIONS"):
        for window in programs() - known:
            run("xdotool", "windowkill", window)


def install(path):
    """Installs the app that another one is tested with."""
    answer = teacake("open", str(path))
    if not answer["ok"]:
        raise Failed(answer["error"]["message"])
    for _ in range(4 * FIRST_WINDOW):
        if windows():
            break
        time.sleep(0.25)
    close()


def use(app, shots, file, look):
    name = app.get("name", app["package"])
    result = {"name": name, "package": app["package"], "kind": app.get("kind", ""), "machine": platform.machine()}
    screen, done = Screen(shots), []

    def shoot(label):
        picture(shots / f"{name.replace(' ', '-')}-{label}.png")

    try:
        path = file.result()
        if path is None:
            return result | {"result": "skipped", "reason": f"no version for {ABI}"}
        if app.get("parts"):
            if not bundle.possible():
                return result | {"result": "skipped", "reason": "the tools to split it are for x86-64 only"}
            path = bundle.split(path, download)
            # the same app in one file may be there from an earlier test
            teacake("uninstall", app["package"])
        if not app.get("asks"):
            allow_files(app["package"])
        if app.get("microg"):
            microg("--setup-microg")
        if "with" in app:
            install(app["with_file"])
        start = time.monotonic()
        answer = teacake("launch", app["package"]) if path == INSTALLED else teacake("open", str(path))
        if not answer["ok"]:
            raise Failed(answer["error"]["message"])
        result |= {key: answer["data"].get(key) for key in ("version_name", "abis", "engine")}
        while not windows():
            if time.monotonic() - start > FIRST_WINDOW:
                raise Failed("no window")
            time.sleep(0.25)
        result["window_after"] = round(time.monotonic() - start, 1)
        if look:
            for seconds in 5, 12:
                time.sleep(seconds)
                shoot(f"look{seconds}")
            screen.window()
            return result | {"result": "looked"}
        time.sleep(3)
        for step in app.get("steps", []):
            screen.do(step)
            done.append(step)
        screen.window()
        shoot("end")
        return result | {"result": "works"}
    except Failed as problem:
        shoot("failed")
        if run("pkill", "-QUIT", "-f", "^android-translation-layer").returncode == 0:
            time.sleep(4)
        return result | {"result": "fails", "reason": str(problem), "steps_done": len(done)}
    except (OSError, http.client.HTTPException, subprocess.CalledProcessError) as problem:
        return result | {"result": "not tested", "reason": str(problem)}
    finally:
        close()
        if "with" in app:
            teacake("uninstall", app["with"])
        if app.get("microg"):                           # the other apps are tested without it
            run("flatpak", "run", "--branch=teacake", "--env=APK_STARTER_MENU_ENTRIES=0", ENGINE, "--remove", MICROG, "--purge")


def engine_log(path):
    """What the engine and the app said about problems, their last words, and what the main thread and
    those that draw did if the app was still running (use() asks for that)."""
    text = path.read_text(errors="replace") if path.exists() else ""
    text, _, threads = text.partition("reacting to signal 3")
    lines = [line for line in text.splitlines() if "packed reloc" not in line]
    problem = r"bionic_linker|Exception|Error|FATAL|[Ff]atal|SIG[A-Z]|Caused|^\s+at |#\d\d pc "
    stacks = re.split(r'^.*?(?="[^"]+" (?:daemon )?prio=)', threads, flags=re.MULTILINE)
    wanted = [stack for name in ("main", "SDL", "GL", "Thread-", "pool-") for stack in stacks if stack.startswith(f'"{name}')]
    problems = [line for line in lines if re.search(problem, line)]
    if len(problems) > 100:                             # the first one is often the cause of all the others
        problems = problems[:50] + ["…"] + problems[-50:]
    chosen = problems + ["…"] + lines[-25:] + [line for stack in wanted[:6] for line in stack.splitlines()[:40]]
    return [f"LOG {line[:600]}" for line in chosen]


def quick(apps, commit):
    """The apps for a short test: a few that stand for all, and those whose test changed since the commit."""
    there = run("git", "-C", str(HERE), "show", f"{commit}:./apps.toml")
    if there.returncode:
        sys.exit(f"no apps.toml in {commit}: {there.stderr.strip()}")
    old = tomllib.loads(there.stdout)["app"]

    def test(app):
        return {key: value for key, value in app.items() if key != "quick"}

    old = [test(app) for app in old]
    return [app for app in apps if app.get("quick") or test(app) not in old]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--shots", type=Path, default=Path("screens"))
    parser.add_argument("--downloads", type=Path, default=Path("downloads"))
    parser.add_argument("--look", action="store_true")
    parser.add_argument("--log", action="store_true", help="print small pictures as base64, and why an app failed")
    parser.add_argument("--fresh", action="store_true", help="remove each app and its data first")
    parser.add_argument("--part", default="1/1", help="2/5: the second fifth of the apps")
    parser.add_argument("--quick", metavar="COMMIT", help="only the apps marked quick, and those whose test is another one in COMMIT")
    parser.add_argument("names", nargs="*")
    options = parser.parse_args()
    options.shots.mkdir(parents=True, exist_ok=True)
    options.downloads.mkdir(parents=True, exist_ok=True)
    log = options.shots.resolve() / "engine.log"
    os.environ["TEACAKE_LOG"] = str(log)
    apps = tomllib.loads((HERE / "apps.toml").read_text())["app"]
    if options.names:
        known = {name for app in apps for name in (app["package"], app.get("name"))}
        if unknown := set(options.names) - known:
            sys.exit(f"not in apps.toml: {', '.join(sorted(unknown))}")
        apps = [app for app in apps if {app["package"], app.get("name")} & set(options.names)]
    if options.quick:
        apps = quick(apps, options.quick)
    part, parts = map(int, options.part.split("/"))
    apps = apps[part - 1 :: parts]
    bad = 0
    # the next apps come while one is used: F-Droid sends some of them slower than they are tested
    pool = ThreadPoolExecutor(4)
    waiting = collections.deque((app, pool.submit(app_file, app, options.downloads), LATER) for app in apps)
    known = programs()
    while waiting:
        app, file, pauses = waiting.popleft()
        close_others(known)
        if options.fresh:
            teacake("uninstall", app["package"])
        result = use(app, options.shots, file, options.look)
        if result["result"] == "not tested" and pauses:
            # F-Droid can be out of reach for minutes: again after all others
            print(f"{result['name']} later: {result['reason']}", flush=True)
            again = pool.submit(app_file_later, app, options.downloads, pauses[0])
            waiting.append((app, again, pauses[1:]))
            continue
        bad += result["result"] in ("fails", "not tested")
        print("RESULT", json.dumps(result, ensure_ascii=False), flush=True)
        if options.log:
            for path in sorted(options.shots.glob(f"{result['name'].replace(' ', '-')}-*.png")):
                small = subprocess.run(
                    ["convert", str(path), "-resize", "640x", "-quality", "55", "jpg:-"], capture_output=True
                ).stdout
                print("SCREEN", path.stem, base64.b64encode(small).decode(), flush=True)
            if result["result"] == "fails":
                print(*engine_log(log), sep="\n", flush=True)
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
