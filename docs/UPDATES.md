# Updates between versions

Teacake gets newer engines and settings for single apps without a new version
of itself. Both are in one list:

    updates/apps.json, engine/  ->  workflow "Updates"  ->  branch "updates": list.signed  ->  every Teacake

The list is a text that is the same for everybody. Teacake always fetches the
whole of it, so GitHub, which has it, learns an internet address and that
Teacake is used there, but not which apps somebody has.

## What Teacake does with it

- After an app was opened, a process of its own waits 30 seconds and fetches the
  list: once a day at most, hourly while that fails, and not over a connection
  that is paid by use. Nothing runs while no app is opened.
- Before the first time, a notification tells the person and has a button to turn it
  off. At the earliest an hour later something goes online. Installing the engine from
  Teacake's own question or in a terminal tells it too, and a choice makes it needless.
  Where no notification can be shown, updates wait for one of these.
- It takes a list only with a signature (ECDSA, P-256, SHA-256) by a key that is
  built in, and never an older one than it has.
- If the list has another engine for this version of Teacake, it downloads that
  engine, compares its checksum and installs it. Flatpak swaps it in one step;
  apps that are open stay with the old one until they are closed.
- It replaces only engines that Teacake installed, not one that you built.
- A new version of Teacake uses the engine that it was released with until a list
  names that version.
- `teacake update --automatic off` ends all of this. `teacake update` does it once.

## Settings for single apps

`updates/apps.json` has them by package name. All are optional:

    {
      "com.example.game": {"engine": "droidloom", "window": "420x900"}
    }

- `engine`: the engine to try first, `droidloom` or `apk-starter`. It counts only
  for an app that is not installed yet, and after the person's own choices. If that
  engine is not there or cannot open the app, the other one is used.
- `window`: the size of the app's first window in APK Starter. Later starts have
  the size that the window had last.

Correct the engine where you can: that helps every app. This list is for the rest.
Nothing in it can loosen what keeps apps apart; please leave it that way when you
add a setting. Teacake ignores settings that it does not know.

## Publishing

Merge the change to `main`, then start the workflow "Updates" there:

| `engine` | What goes out |
|---|---|
| `keep` | Only `updates/apps.json` |
| `new` | An engine built from `engine/` too, if all app tests pass on both processors |
| a release, such as `engine-3` or `v0.1.3` | That engine again, to take back a bad one |

`needs` is the oldest version of Teacake that works with the engine. Older ones
keep the engine that they have. The last job waits for approval, then everybody
gets the list within about a day of using Teacake. A release without the
file `engines.json`, as up to 0.1.2, cannot be offered.

## The signing key

Whoever has it can put an engine on every computer with Teacake, so:

1. `updates/new-key.sh 1` makes a key pair: `key-1.pem`, which is public, and
   `key-1.private.pem`. Make a second pair the same way, with `2`.
2. On GitHub, under Settings, Environments, make the environment `updates`. Add the
   owner as required reviewer, allow only the branch `main`, and save the content of
   `key-1.private.pem` there as the secret `UPDATE_KEY`. Delete the file.
3. Keep `key-2.private.pem` offline. It is for the day when the first is lost or stolen.
4. Put both public files into `updates/` and name them in `KEYS` in `src/updates.rs`.

Until step 4 is in a release, Teacake fetches no list. It then still replaces the
engine of the version before by its own.

If the first key is stolen, put the second one into `UPDATE_KEY` and publish a list. A
Teacake that has seen it takes none from the first key again. Then make a third.
