#!/bin/sh
# systemd reads Teacake's file for Droidloom now, not only after a restart.
systemctl daemon-reload >/dev/null 2>&1 || :
