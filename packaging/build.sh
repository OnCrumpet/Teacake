#!/bin/sh
# Builds static programs and packages for x86-64 and 64-bit ARM into dist/.
# Needs rustup's two musl targets and nfpm (https://nfpm.goreleaser.com).
# For a release, ENGINES is a folder with teacake-engine-MACHINE.flatpak for both:
# the program then takes only these, and they go into dist/ too. Needs flatpak and jq.
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
export VERSION
rm -rf dist
mkdir dist
[ -z "${ENGINES:-}" ] || ENGINES=$(realpath "$ENGINES")

if [ -n "${ENGINES:-}" ]; then
    cp "$ENGINES"/teacake-engine-*.flatpak dist/
    packaging/engines.sh dist >engines.json
    # Lets the list of updates offer these engines too.
    mv engines.json dist/
fi

for machine in x86_64 aarch64; do
    target=$machine-unknown-linux-musl
    TEACAKE_ENGINE_SHA256='' TEACAKE_ENGINE_COMMIT=''
    if [ -n "${ENGINES:-}" ]; then
        TEACAKE_ENGINE_SHA256=$(jq -r ".$machine.sha256" dist/engines.json)
        TEACAKE_ENGINE_COMMIT=$(jq -r ".$machine.commit" dist/engines.json)
    fi
    export TEACAKE_ENGINE_SHA256 TEACAKE_ENGINE_COMMIT
    # All dependencies are Rust, so Rust's own linker is enough for both.
    RUSTFLAGS="-C linker=rust-lld" cargo build --locked --release --target "$target"
    BINARY=target/$target/release/teacake
    case $machine in x86_64) ARCH=amd64 ;; aarch64) ARCH=arm64 ;; esac
    export BINARY ARCH
    for format in deb rpm archlinux; do
        nfpm package --config packaging/nfpm.yaml --packager "$format" --target dist/
    done
    folder=teacake-$VERSION-$machine
    mkdir "dist/$folder"
    cp "$BINARY" data/teacake.* packaging/install.sh LICENSE README.md "dist/$folder"
    tar -C dist -czf "dist/$folder.tar.gz" "$folder"
    rm -r "dist/${folder:?}"
done
(cd dist && sha256sum -- * >SHA256SUMS)
