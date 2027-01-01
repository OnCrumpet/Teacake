#!/bin/bash
# An experiment: why Chromium ends on ARM
sudo apt-get install -y -q gdb >/dev/null 2>&1
flatpak override --user --env=APK_STARTER_CONFINE=0 io.github.Jimbambuli.ApkStarter
python3 -B tests/apps/use.py --look --shots /tmp Chromium | cut -c1-300
A=$(find ~ /tmp . -name "org.chromium*.apk" 2>/dev/null | head -1); echo "apk $A"
clean(){ tr -cd "\11\12\40-\176" < $1 | grep -v "^$\|STRAWTO\|not in a known loc\|^[NSC]	" | cut -c1-260 | tail -$2; }
TEACAKE_LOG=/tmp/e.log target/debug/teacake open "$A"; sleep 25; echo "== log"; clean /tmp/e.log 70
flatpak kill io.github.Jimbambuli.ApkStarter; sleep 2
cat > /tmp/b.py <<'G'
import gdb
gdb.execute("set pagination off"); gdb.execute("set confirm off"); gdb.execute("handle all nostop noprint pass"); gdb.execute("handle SIGSEGV SIGABRT SIGBUS SIGILL SIGTRAP stop print pass")
for i in range(60):
    try: gdb.execute("continue")
    except gdb.error as e: print("END", e); break
    if not gdb.selected_inferior().pid: print("ENDED"); break
    print("--- STOP", i, gdb.selected_thread().name)
    for c in ("info registers", "x/6i $pc-12", "bt 25", "info symbol $pc", "info symbol $x30"):
        try: print(gdb.execute(c, to_string=True)[:3500])
        except gdb.error as e: print(c, e)
G
TEACAKE_LOG=/tmp/e2.log target/debug/teacake open "$A" &
for i in $(seq 300); do P=$(pgrep -f "^android-translation" | head -1); [ -n "$P" ] && break; sleep 0.05; done; echo "pid $P"
(for i in $(seq 200); do cp /proc/$P/maps /tmp/maps 2>/dev/null; sleep 0.2; done) &
sudo timeout -s INT 120 gdb -p $P -iex "set auto-load off" -ex "set sysroot /proc/$P/root" -batch -x /tmp/b.py 2>&1 | grep -av "^\[New\|^\[Thread\|warning\|^Reading" | cut -c1-230 | tail -400
echo "== log2"; clean /tmp/e2.log 40
echo "== maps"; grep "r-xp" /tmp/maps | cut -c1-200 | sed 's/ .* / /' | tail -150
