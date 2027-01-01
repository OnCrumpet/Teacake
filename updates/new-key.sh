#!/bin/sh
# Makes a key pair for signing the list of updates, in the current folder:
#   new-key.sh NUMBER
set -eu
umask 077
private=key-$1.private.pem public=key-$1.pem
if [ -e "$private" ] || [ -e "$public" ]; then echo "key $1 is there already" >&2; exit 1; fi
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$private"
openssl pkey -in "$private" -pubout -out "$public"
chmod 644 "$public"
echo "$public can be shown to everybody. Keep $private secret."
