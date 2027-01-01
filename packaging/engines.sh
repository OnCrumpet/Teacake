#!/bin/sh
# Says which engines are in a folder with teacake-engine-MACHINE.flatpak for
# both processors, as JSON: the commit by which Flatpak will know each one once
# it is installed, and the checksum of its file. Needs flatpak and jq.
set -eu
cd "$1"
for machine in x86_64 aarch64; do
    file=teacake-engine-$machine.flatpak
    imported=$(mktemp -d)
    mkdir -p "$imported/objects" "$imported/tmp" "$imported/refs/heads" "$imported/refs/mirrors" "$imported/refs/remotes"
    printf '[core]\nrepo_version=1\nmode=archive-z2\n' >"$imported/config"
    flatpak build-import-bundle "$imported" "$file" >/dev/null
    jq -n --arg machine "$machine" --arg sha256 "$(sha256sum "$file" | cut -d ' ' -f 1)" \
        --arg commit "$(cat "$imported/refs/heads/app/io.github.Jimbambuli.ApkStarter/$machine/teacake")" \
        '{$machine: {$commit, $sha256}}'
    rm -rf "$imported"
done | jq -s add
