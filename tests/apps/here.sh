#!/bin/bash
# Tries apps on this computer as GitHub does it, on a screen of its own that nobody sees.
#
#     tests/apps/here.sh [--engine FILE.flatpak] [use.py's options] [NAME...]
#
# Without an engine here it takes the one of the newest release, which lacks later fixes. With --engine it installs
# that file. Each app starts without the data of an earlier try. Pictures go to screens/, apps to downloads/, and the
# clips of media.sh to the home folder. Made for Debian and Ubuntu, such as cloud sessions: it installs what is missing.
set -euo pipefail
cd "$(dirname "$0")/../.."
id=io.github.Jimbambuli.ApkStarter
engine=
if [ "${1:-}" = --engine ]; then
    engine=$(realpath "$2")
    shift 2
fi
mkdir -p screens downloads
log=$PWD/screens/setup.log
: >"$log"
quietly() {
    "$@" >>"$log" 2>&1 || { tail -n 20 "$log"; echo "failed: $*" >&2; exit 1; }
}

missing=()
for tool in flatpak xvfb-run openbox convert dbus-run-session xwininfo xdotool tesseract ffmpeg pulseaudio pacat xdg-user-dirs-update xdg-open; do
    command -v "$tool" >/dev/null || missing+=("$tool")
done
if [ "${#missing[@]}" -gt 0 ]; then
    sudo=$([ "$(id -u)" = 0 ] || echo sudo)
    quietly $sudo apt-get update -q
    quietly $sudo apt-get install -y -q flatpak xvfb openbox imagemagick dbus-x11 x11-utils xdotool tesseract-ocr \
        ffmpeg pulseaudio pulseaudio-utils xdg-user-dirs xdg-utils
fi
quietly cargo build --locked

has_engine() {
    flatpak list --user --app --columns=application,branch | grep -q "^$id.*teacake"
}
if [ -z "$engine" ] && ! has_engine; then
    engine=downloads/engine.flatpak
    [ -s "$engine" ] || quietly curl -fL --retry 3 -o "$engine" \
        "https://github.com/OnCrumpet/Teacake/releases/latest/download/teacake-engine-$(uname -m).flatpak"
fi
if [ -n "$engine" ]; then
    quietly flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
    quietly flatpak install --user --noninteractive --reinstall --bundle "$engine"
fi
# As on GitHub: without a graphics card, x86 draws as with one.
[ "$(uname -m)" = aarch64 ] || flatpak override --user --env=GSK_RENDERER=gl "$id"
[ -e ~/Videos/testclip.mp4 ] || quietly tests/apps/media.sh

# Flatpak asks the system's bus, which containers do not start, and which can leave a dead socket behind.
if ! dbus-send --system --dest=org.freedesktop.DBus --print-reply /org/freedesktop/DBus org.freedesktop.DBus.ListNames >/dev/null 2>&1; then
    [ "$(id -u)" = 0 ] || { echo "the system's D-Bus does not run" >&2; exit 1; }
    mkdir -p /run/dbus
    rm -f /run/dbus/pid /run/dbus/system_bus_socket
    quietly dbus-daemon --system --fork
fi
# Flatpak needs this folder outside of /tmp, which its sandbox replaces.
if [ ! -d "${XDG_RUNTIME_DIR:-/none}" ] || [[ $XDG_RUNTIME_DIR == /tmp/* ]]; then
    XDG_RUNTIME_DIR=/run/user/$(id -u)
    export XDG_RUNTIME_DIR
    mkdir -p -m 700 "$XDG_RUNTIME_DIR"
fi
# What the desktop's parts say goes to the log, and only use.py's own words to the terminal.
exec 3>&1 4>&2 >>"$log" 2>&1
# Some apps save a file in the folder that the desktop's file dialog was started in: a new one each time.
here=$PWD
export here
cd "$(mktemp -d)"
# In a group of its own, so that nothing stays behind when this script is stopped, such as by `timeout`.
setsid xvfb-run -a --server-args="-screen 0 1280x900x24" dbus-run-session -- bash -c '
    openbox & started=$!
    # Players wait for a sound output. This one plays to nobody; the silence next to it keeps it prompt.
    if ! pactl info >/dev/null 2>&1; then
        pulseaudio -n --exit-idle-time=-1 -L module-native-protocol-unix -L module-null-sink & started="$started $!"
        for _ in $(seq 50); do pactl info >/dev/null 2>&1 && break; sleep 0.1; done
        pacat --latency-msec=20 /dev/zero & started="$started $!"
    fi
    status=0
    "$here/tests/apps/use.py" --fresh --shots "$here/screens" --downloads "$here/downloads" "$@" >&3 2>&4 || status=$?
    kill $started 2>/dev/null
    exit $status
' - "$@" &
group=$!
trap 'flatpak kill "$id"; kill -- "-$group"; exit 143' INT TERM
status=0
wait "$group" || status=$?
exit "$status"
