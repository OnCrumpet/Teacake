# Run as root by `teacake setup droidloom --agreed`, after the desktop asked for
# the password. Before this come:
# installer      Droidloom's own installer
# option         --gapps, --microg or empty
# answer         what answers the package manager
# docker_fix     Teacake's file for Docker
# docker_file    where that goes, or empty
# data, state    the person's folders for data and state
set -e
exec 2>&1
yes "$answer" | DEBIAN_FRONTEND=noninteractive sh -c "$installer" install.sh ${option:+"$option"}
if [ -n "$docker_file" ]; then
    # Droidloom works without it, so this is no reason to fail.
    { mkdir -p "${docker_file%/*}" && printf '%s' "$docker_fix" >"$docker_file" &&
        systemctl daemon-reload; } || true
fi
# Droidloom's first start would ask for the password again. On image-based
# systems the helper comes with the next restart.
helper=/usr/lib/droidloom/droidloom-package-helper
if [ -x "$helper" ]; then
    "$helper" setup --uid "$PKEXEC_UID" --data-home "$data" --state-home "$state"
fi
