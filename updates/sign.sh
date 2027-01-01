#!/bin/sh
# Signs a list with a private key (PEM), into the form that Teacake reads, and
# checks it against the public keys in this folder, which Teacake has built in.
#   sign.sh KEY LIST.json LIST.signed
set -eu
openssl dgst -sha256 -sign "$1" -out "$3.der" "$2"
known=
for key in "$(dirname "$0")"/key-*.pem; do
    [ -f "$key" ] || continue
    if openssl dgst -sha256 -verify "$key" -signature "$3.der" "$2" >/dev/null 2>&1; then known=$key; fi
done
if [ -z "$known" ]; then
    rm "$3.der"
    echo "Teacake does not know this key" >&2
    exit 1
fi
{ od -An -v -tx1 "$3.der" | tr -d ' \n'; echo; cat "$2"; } >"$3"
rm "$3.der"
