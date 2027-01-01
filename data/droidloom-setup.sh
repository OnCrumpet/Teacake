# Run as root by `teacake setup droidloom`, after the desktop asked for the
# password. Before this come:
# installer      Droidloom's own installer
# option         --gapps, --microg or empty
# start_over     yes, where Android starts over empty to take that in
# replaced       the package that makes room for it, or empty
# answer         what answers the package manager
# docker_fix     Teacake's file for Docker
# docker_file    where that goes, or empty
# data, state    the person's folders for data and state
set -e
exec 2>&1
if [ -n "$replaced" ]; then
    if command -v pacman >/dev/null; then
        pacman -R --noconfirm "$replaced"
    elif [ -e /run/ostree-booted ]; then
        rpm-ostree uninstall "$replaced"
    elif command -v apt-get >/dev/null; then
        apt-get remove -y "$replaced"
    elif command -v zypper >/dev/null; then
        zypper --non-interactive remove "$replaced"
    else
        dnf remove -y "$replaced"
    fi
fi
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
    # The old storage is renamed, not deleted. Android keeps it while what it
    # should take in still waits for a restart.
    if [ -n "$start_over" ] && [ -d "/usr/lib/droidloom/addons/${option#--}" ]; then
        "$helper" reset-storage --uid "$PKEXEC_UID"
    fi
fi
