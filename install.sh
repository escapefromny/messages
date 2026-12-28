#!/usr/bin/env bash
#
# Build and install EscapeFromNY Messages locally.
#
#   ./install.sh            # build release binary and install (default)
#   ./install.sh install    # build release binary and install
#   ./install.sh --debug    # build debug binary and install
#   ./install.sh uninstall  # remove binary, desktop entry, and icon

set -euo pipefail

cd "$(dirname "$0")"

CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
if [ ! -x "$CARGO" ]; then
    CARGO=cargo
fi

BIN_NAME=efny-messages
APP_ID=org.escapefromny.Messages

action=install
profile=release
cargo_flags=(--release)

usage() {
    cat <<EOF >&2
usage: $0 [install | uninstall | --release | --debug | --remove | -h | --help]

  install, --release  build optimized release binary and install (default)
  --debug             build debug binary and install
  uninstall, --remove remove the installed binary, desktop launcher, and icon
EOF
    exit "${1:-2}"
}

while [ $# -gt 0 ]; do
    case $1 in
        install | --release)
            action=install
            profile=release
            cargo_flags=(--release)
            ;;
        --debug)
            action=install
            profile=debug
            cargo_flags=()
            ;;
        uninstall | --uninstall | --remove)
            action=uninstall
            ;;
        -h | --help)
            usage 0
            ;;
        *)
            echo "error: unknown option: $1" >&2
            usage 2
            ;;
    esac
    shift
done

bin_dir="${XDG_BIN_HOME:-$HOME/.local/bin}"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
program="$bin_dir/$BIN_NAME"
launcher="$data_dir/applications/$APP_ID.desktop"
icon="$data_dir/icons/hicolor/scalable/apps/$APP_ID.svg"

refresh_desktop() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$data_dir/applications" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache --quiet --ignore-theme-index "$data_dir/icons/hicolor" 2>/dev/null || true
    fi
}

if [ "$action" = uninstall ]; then
    rm -f "$program" "$launcher" "$icon"
    refresh_desktop
    echo "Removed $program, $launcher, and $icon"
    exit 0
fi

"$CARGO" build "${cargo_flags[@]}" --manifest-path client/Cargo.toml
target_dir="${CARGO_TARGET_DIR:-client/target}"
built="$target_dir/$profile/$BIN_NAME"

mkdir -p "$bin_dir" "$data_dir/applications" "$(dirname "$icon")"
# Swap by rename so a running instance's mapped binary is not overwritten in place.
cp "$built" "$program.new"
chmod 755 "$program.new"
mv -f "$program.new" "$program"

install -Dm644 "assets/icon/$APP_ID.svg" "$icon"
sed "s|^Exec=.*|Exec=\"$program\"|" "assets/$APP_ID.desktop" > "$launcher"
chmod 644 "$launcher"

refresh_desktop
echo "Installed $program ($profile), $launcher, and $icon"
