# Teacake: how to work here

Several people and Claude sessions change this repository at the same time. What Teacake is, for users, is in
[README.md](README.md). This page says what to run and what to leave alone, so that nobody has to find it out again.

| Where | What |
|---|---|
| `src/` | the launcher, in Rust: `open.rs` opens a file, `engine/` drives the engines, `signature/` checks who signed an app |
| `engine/` | how the engine is built that runs the apps. Where its source is: [engine/README.md](engine/README.md) |
| `tests/apps/` | uses real apps: `apps.toml` has each app's steps, `use.py` explains and follows them |
| `docs/INTERFACE.md` | the `--json` answers, which other programs rely on |
| `APPS.md` | written by `tests/apps/report.py`, never by hand |

## What needs the maintainer

- Publishing a release, always: each version anew.
- Changing repository settings, secrets or signing keys.

## Tests: the small one while you work, the large one once

| You changed | While you work | Once, at the end |
|---|---|---|
| `src/` | `cargo test NAME` | `cargo fmt --check; cargo clippy --locked --all-targets -- -D warnings; cargo test --locked` |
| how apps are opened | `tests/apps/here.sh Aegis` | the workflow "Real engines", which your push starts |
| steps of an app's test | `tests/apps/here.sh "Its name"` | your push, which tries the apps whose test changed |
| the engine | `tests/apps/here.sh --engine FILE.flatpak "An app"` | the workflow "Apps" by hand on your branch, without names: all apps |

- `tests/apps/here.sh` sets up what it needs, also in a new cloud session (two minutes, later seconds), and uses the
  engine of the newest release if none is installed. `--look` only takes pictures, to write an app's steps from.
  An app's picture is then in `screens/`, and what the engine said in `screens/engine.log`.
- The workflow "Apps" over all apps takes 12 machines for most of an hour, and the repository has few at a time. Collect
  changes, and push when a piece is finished. After a push to a branch it tries only the apps marked `quick` and those
  whose test changed; all of them after a merge.
- **Read its result with `tests/apps/results.py [RUN | BRANCH]`**, not from the logs: those are 17 MB. It says which apps
  failed, why, and whether they fail on main too, and it keeps their pictures.
- An app that fails only now and then has a fault, in the test or the engine. Find it, or say in the pull request that you
  saw it. Do not remove its test or run it until it passes.
- A commit that changes only documents takes `[skip ci]` at the end of its subject.

## Traps

- The engine's log has binary bytes: `grep` skips it without a word, `grep -a` reads it. Its last lines come only when an
  app closes by itself or by its window's button.
- `flatpak kill` with the engine's name, which every app test uses, also ends a build of the engine that runs for the
  same user ("exited with code 137"). Give the build an `XDG_RUNTIME_DIR` of its own.
- With less than about 3% of the disk free, Flatpak refuses an engine, and the old one stays. `teacake engines` tells
  which one is there.
- Apps that work with internet can show other pages without it, as in most cloud sessions. GitHub's machines have it.

## Commits and pull requests

- The subject says what is different for someone who uses Teacake, in plain words: "Icons drawn by several threads at once
  no longer crash apps (Renkin)".
- This repository is public. Put no personal or unannounced matters into files, commits or pull requests, and commit
  as Teacake: `git config user.name Teacake; git config user.email teacake@oncrumpet.com`.
- New things go into files of their own where they can; a new app goes at the top of `apps.toml`.
- Say what was tried and what was not.

## A release

1. On a branch: the version in `Cargo.toml` and `Cargo.lock`, and `packaging/notes/VERSION.md`, which says first what users
   must know or do. Merge it.
2. Wait for main's "Apps" run on that commit, and look at each app that fails.
3. Start the workflow "Build" on main with `release`. It makes a draft with all files; try one of them.
4. Ask the maintainer. After a yes start "Publish" with the version, which makes the draft public.
