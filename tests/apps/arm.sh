#!/bin/bash
# An experiment: why Chromium's page processes end on ARM
sudo apt-get install -y -q gdb >/dev/null 2>&1
flatpak override --user --env=APK_STARTER_CONFINE=0 io.github.Jimbambuli.ApkStarter
python3 -B tests/apps/use.py --look --shots /tmp Chromium | cut -c1-300
A=$(find ~ /tmp . -name "org.chromium*.apk" 2>/dev/null | head -1); echo "apk $A"
clean(){ tr -cd "\11\12\40-\176" < $1 | grep -v "^$\|STRAWTO\|not in a known loc\|^[NSC]	\|PackageParser\|SystemProp" | cut -c1-260 | tail -$2; }
cat > /tmp/b.py <<'G'
import gdb
gdb.execute("set pagination off"); gdb.execute("set confirm off"); gdb.execute("handle all nostop noprint pass"); gdb.execute("handle SIGSEGV SIGABRT SIGBUS SIGILL stop print pass"); gdb.execute("handle SIGTRAP nopass")
pid = gdb.selected_inferior().pid
for i in range(40):
    try: gdb.execute("continue")
    except gdb.error as e: print("END", e); break
    if not gdb.selected_inferior().pid: print("ENDED"); break
    print("--- STOP", i, pid, gdb.selected_thread().name)
    maps = []
    for l in open(f"/proc/{pid}/maps"):
        p = l.split(); a, b = (int(x, 16) for x in p[0].split("-")); maps.append((a, b, int(p[2], 16), p[5] if len(p) > 5 else "anon", p[1]))
    def where(a):
        for s, e, o, n, m in maps:
            if s <= a < e: return f"{n.split('/')[-1]}+{a-s+o:x} {m}"
        return "?"
    def reg(r): return int(gdb.parse_and_eval("(unsigned long)$" + r))
    for r in [f"x{n}" for n in range(31)] + ["sp", "pc"]: print(r, hex(reg(r)), where(reg(r)))
    for c in ("p $_siginfo.si_signo", "p $_siginfo._sifields._sigfault", "x/8i $pc-16", "info symbol $pc", "info symbol $x30", "bt 12"):
        try: print(gdb.execute(c, to_string=True)[:1500])
        except gdb.error as e: print(c, e)
    fp = reg("x29")
    for n in range(40):
        try: fp, lr = (int(x) for x in (gdb.parse_and_eval(f"*(unsigned long*){fp}"), gdb.parse_and_eval(f"*(unsigned long*){fp+8}")))
        except gdb.error: break
        print("  frame", hex(lr), where(lr & 0xffffffffffff))
        if not fp: break
G
TEACAKE_LOG=/tmp/e2.log target/debug/teacake open "$A" &
seen=" "
for i in $(seq 400); do
  for P in $(pgrep -f "sandboxed_process\|android-translation\|chrome.fdroid"); do
    case "$seen" in *" $P "*) continue;; esac; seen="$seen$P "
    [ "$(readlink /proc/$P/exe 2>/dev/null | grep -c android-translation)" = 1 ] || sudo readlink /proc/$P/exe | grep -q android-translation || continue
    (sudo timeout -s INT 70 gdb -p $P -iex "set auto-load off" -iex "set auto-solib-add off" -ex "set sysroot /proc/$P/root" -batch -x /tmp/b.py > /tmp/g.$P 2>&1) &
  done; sleep 0.1
done
sleep 30
for f in /tmp/g.*; do echo "== $f"; grep -a "STOP\|END" $f | head -5; grep -aq "STOP" $f && grep -av "^\[New\|^\[Thread\|warning\|^Reading" $f | cut -c1-200 | head -260; done
echo "== log2"; clean /tmp/e2.log 60
