# Using Teacake from another program

Run `teacake --json COMMAND ...`. It prints one JSON object on one line to
standard output, never asks anything, and shows nothing on the desktop.

    {"ok": true, "data": ...}
    {"ok": false, "error": {"code": "incompatible", "message": "..."}}

`message` is for people and can change. `code` and the exit status are fixed:

| Exit status | `code` | Meaning |
|---|---|---|
| 0 | | Done |
| 1 | `general` | Anything not below, such as a folder that cannot be written |
| 2 | | Wrong usage, or a command that this version does not have yet; plain text on standard error, no JSON |
| 3 | `bad_file` | The file is missing or not an Android app |
| 4 | `no_engine` | No engine is installed, or not the chosen one |
| 5 | `engine_start` | The engine did not start |
| 6 | `install` | The engine did not install the app |
| 7 | `incompatible` | The app cannot run on this computer, or parts are missing |
| 8 | `launch` | The app did not start |
| 9 | `not_installed` | No engine has the app |
| 10 | `bad_signature` | The file is not signed, or was changed after that |
| 11 | `other_signer` | The app is installed from another signer. Only removing it, with its data, makes room for this file |
| 12 | `no_google_play` | There is no Google Play that can open |
| 13 | `no_wayland` | The engine needs a Wayland session, and this is none |
| 14 | `needs_new_storage` | Android has already started without what setup should add |
| 15 | `cancelled` | The person closed the password window, or said no |

New fields can appear in `data`. Existing ones stay.

## Commands

Engines are named `droidloom` and `apk-starter`.

**`open FILE [--engine ENGINE] [--no-launch]`** installs the app if this file
was not installed before, and starts it. It returns when the app has started,
not when it ends. The first start of an engine can take minutes.

    {"package": "org.videolan.vlc", "label": "VLC", "version_name": "3.7.2",
     "version_code": 13070200, "abis": ["x86_64"], "parts": 1,
     "has_game_data": false, "has_window": true, "engine": "droidloom", "installed": true}

`installed` is false when the app was there and only started. An app without a
window of its own (`has_window`), such as an add-on for another app, is only
installed.

Before it installs a file, it checks the signature as Android does, over all of
the file. It refuses a file without a valid one, and an update that is not
signed by the signer of the installed app. No option turns this off.

**`info FILE`** has the same fields without `engine` and `installed`, and adds
`compatible`: whether this computer can run the app's code, and `signature`:

    {"valid": true, "scheme": "v3", "signers": ["dec73429ce25..."]}
    {"valid": false, "reason": "..."}

`signers` are the SHA-256 checksums of the signers' certificates, as F-Droid's
index has them. A valid signature says that nobody changed the file since that
signer made it, not who that is: compare it with one that you know. For apps
that changed their key, it is the first one. `info` reads the whole file for
this, which takes seconds for one of gigabytes.

**`launch PACKAGE [LINK] [--engine ENGINE]`** and
**`uninstall PACKAGE [--keep-data] [--engine ENGINE]`** return `package` and
`engine`. With `--keep-data`, what the app saved stays for when it is installed
again, by the same signer only. A later `uninstall` without it removes that too.

An app that was installed in APK Starter with Teacake's fixes never starts in one
without them: `open`, `launch` and its menu entry then fail with `no_engine`.

**`list [--no-start]`** returns `[{"package", "label", "engine", "icon", "game"}]`:

- `icon`: the path of a PNG on this computer, or null
- `game`: whether the app calls itself a game, by its Android category or the older
  `isGame` flag. Null while that is not known: for an app in Droidloom it is read
  once while Android runs, and remembered

It starts Droidloom if that is installed and stopped. With `--no-start` it reads the menu
entries that Droidloom keeps for its apps instead. That is quick enough to ask
again every second or two, for example to see when an app from Google Play is
there. Nothing changes in Android while it is stopped, so the answer holds then
too. Apps without a menu entry are missing, and after Android started over its old
apps are listed until its next start. If `launch` fails with `not_installed`, the
app is gone: offer to install it again.

**`google-play [--engine ENGINE]`** tells whether Google Play can be used, without
starting Android:

    {"engine": "apk-starter", "state": "ready", "problem": null, "running": false, "start_over": false}

- `engine`: the engine that the rest is about. Without `--engine` that is the one
  where Google Play can open, and where none can, `droidloom`, as in 0.1.4. To offer
  Google Play, better ask with `--engine apk-starter`: adding it there needs no
  administrator, no graphics card and no certain desktop
- `state`: `not_added` (for Droidloom: its package `droidloom-gapps` is missing);
  `ready`; and only for Droidloom `no_droidloom`, `microg` (Droidloom has microG
  instead, which has no store) and `needs_new_storage` (it is installed, but Android
  was set up without it)
- `problem`: why the engine cannot run it here whatever is installed: `processor`,
  and only for Droidloom `no_graphics` and `no_wayland`; or null
- `running`: whether Droidloom's Android runs now
- `start_over`: whether `setup droidloom --with google-play` needs `--start-over`,
  since Android already has apps or data without it. Ask the person first, in words
  such as: "Google Play needs a fresh Android. Your Android apps in Droidloom and
  their data will no longer be there. A copy of the old data is kept." Always false
  for APK Starter, whose apps and data stay

It does not tell whether somebody is signed in, or whether Google accepts this
computer. Google Play says so itself when it opens.

**`google-play PACKAGE [--engine ENGINE]`** opens the app's page in Google Play, where
the person signs in, installs, pays and updates. It returns `package` and `engine` when
the engine has taken the request, not when something was installed.

**`engines`** returns `[{"id", "label", "installed", "chosen", "version",
"build", "fixes", "matches", "services"}]`. The last five are null when they are not known:

- `version`: the engine's own version, such as `0.9.6`
- `build`: the exact build, for APK Starter as a Flatpak: its commit there
- `fixes`: whether it is APK Starter with Teacake's fixes. Only that one keeps
  apps apart from each other and from your files. Always null for Droidloom
- `matches`: whether it is the build that belongs to this version of Teacake.
  When it is false, run `setup`. Null for Droidloom and when Teacake was not
  taken from a release
- `services`: what apps find that use Google's services: `google_play`, `microg`
  (an open-source stand-in), or null for none or not known

`open` uses the engine that is there and never renews it, so look at `matches`
after an update of Teacake.

**`setup ENGINE [--official] [--with google-play|microg] [--agreed] [--start-over]`**
installs an engine and returns `engine`, and `restart`: whether the computer has to
restart before the engine is there. For APK
Starter that is the build with Teacake's fixes that belongs to this version, also
in place of an older one. It does nothing when that is there. When it cannot be
downloaded, setup fails with `no_engine`; it takes the official APK Starter, which
has no fixes, only with `--official`. Droidloom needs an administrator, so its
setup asks in a terminal, and fails with `no_engine` where there is none.

`--with` adds Google Play or microG to Droidloom, one of them; it takes the place
of the other. Android takes that in only before its first start. Later, `setup` fails
with `needs_new_storage` and changes nothing, unless `--start-over` lets Android
start empty. The old storage is renamed and stays in `/var/lib/droidloom`, where it
takes up space. Where `restart` is true, run the same `setup` again after the restart.
APK Starter can have either at any time, without an administrator and with all apps
and data staying. Google Play takes the place of microG's stand-in for it there, and
the rest of microG works behind it. What is
switched on in its menu entry "microG settings" counts for every app, and so does
a Google sign-in, which apps use without seeing its password. Push messages need
"Google device registration" and "Cloud Messaging" there, which are off at first and
which Google Play switches on. Uninstalling `com.google.android.gms` with its data
removes all of microG, Google Play and the sign-in.

`setup apk-starter --with google-play` installs Google's own software. In a terminal it
asks first; another program adds `--agreed` after the person has said yes to this:

- Google Play is Google's own software under Google's terms, which is not open source,
  and Google has not approved it here. It connects to Google when it opens.
- Teacake downloads Google's file from MindTheGapps on GitHub, which publishes it for
  Android systems without Google, and checks Google's signature. Teacake itself
  contains none of it.

`setup droidloom --agreed` needs no terminal: it runs Droidloom's own installer, and
the desktop's window asks for the password once. Add it only after your program has
told the person what comes and the person has said yes:

- Android and Droidloom, about 1.3 GB to download, from Droidloom's package
  repository, which stays on the computer for updates. On Arch Linux its installer
  updates the whole system.
- With `google-play`, Google's own software under Google's terms, which is not open
  source and connects to Google also before somebody signs in. It comes from
  Droidloom's repository, not from Teacake, and Google has not approved it.

It can take many minutes, and prints nothing until it is done. Do not end it after the
password: that can leave the system's packages half installed.

**`use ENGINE|auto [--app PACKAGE]`** sets the engine for one app or all.
