#!/bin/bash
# An experiment: whether Chromium stays open on ARM
clean(){ tr -cd "\11\12\40-\176" < $1 | grep -v "^$\|STRAWTO\|not in a known loc\|^[NSC]	\|PackageParser\|SystemProp\|cr_Chr\|DRI3" | cut -c1-230 | tail -$2; }
for i in 1 2 3; do python3 -B tests/apps/use.py --fresh --shots /tmp Chromium 2>&1 | grep -a "RESULT\|SCREEN" | cut -c1-700; done
A=$(find ~ /tmp . -name "org.chromium*.apk" 2>/dev/null | head -1); echo "apk $A"
for i in 1 2; do TEACAKE_LOG=/tmp/e.log target/debug/teacake open "$A"; sleep 25; echo "== log $i"; clean /tmp/e.log 60; flatpak kill io.github.Jimbambuli.ApkStarter; sleep 2; done
