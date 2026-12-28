#!/usr/bin/env bash
#
# Build and install Messages locally for development.
#
#   ./install.sh            # debug build (default)
#   ./install.sh --release  # release build
#   ./install.sh --remove   # uninstall
#
# macOS: installs /Applications/Messages.app and links ~/.local/bin/efny-messages.
# Linux: installs ~/.local/bin/efny-messages, the desktop entry, and hicolor icons.

set -euo pipefail

cd "$(dirname "$0")"

CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
if [ ! -x "$CARGO" ]; then
    CARGO=cargo
fi

BIN_NAME=efny-messages
APP_ID=org.escapefromny.Messages
APP_NAME="Messages.app"
SIZES="16 32 48 64 128 256 512"

profile=debug
cargo_flags=()
remove=0

usage() {
    cat <<EOF >&2
usage: $0 [--release | --debug | --remove | -h | --help]

  (default)   build debug binary and install for local development
  --release   build optimized release binary and install
  --debug     build debug binary and install
  --remove    remove the installed app, binary, launcher, and icons
EOF
    exit "${1:-2}"
}

while [ $# -gt 0 ]; do
    case $1 in
        --release | install)
            profile=release
            cargo_flags=(--release)
            ;;
        --debug)
            profile=debug
            cargo_flags=()
            ;;
        --remove | uninstall | --uninstall)
            remove=1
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

version=$(sed -n 's/^version = "\(.*\)"/\1/p' client/Cargo.toml | head -n 1)
bin_dir="${XDG_BIN_HOME:-$HOME/.local/bin}"
target_dir="${CARGO_TARGET_DIR:-client/target}"

install_macos() {
    local app="/Applications/$APP_NAME"
    local link="$bin_dir/$BIN_NAME"

    if [ "$remove" = 1 ]; then
        rm -rf "$app"
        if [ -L "$link" ] && [ "$(readlink "$link")" = "$app/Contents/MacOS/$BIN_NAME" ]; then
            rm -f "$link"
        fi
        echo "Removed $app"
        return
    fi

    "$CARGO" build "${cargo_flags[@]}" --manifest-path client/Cargo.toml
    local built="$target_dir/$profile/$BIN_NAME"

    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    # Swap by rename: macOS kills a running app whose binary is overwritten in place.
    cp "$built" "$app/Contents/MacOS/$BIN_NAME.new"
    chmod 755 "$app/Contents/MacOS/$BIN_NAME.new"
    mv -f "$app/Contents/MacOS/$BIN_NAME.new" "$app/Contents/MacOS/$BIN_NAME"

    local iconset="$target_dir/bundle/Messages.iconset"
    rm -rf "$iconset"
    mkdir -p "$iconset"
    for size in 16 32 128 256 512; do
        cp "assets/icon/mac-$size.png" "$iconset/icon_${size}x$size.png"
        cp "assets/icon/mac-$((size * 2)).png" "$iconset/icon_${size}x$size@2x.png"
    done
    iconutil --convert icns --output "$app/Contents/Resources/Messages.icns" "$iconset"

    cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>$BIN_NAME</string>
    <key>CFBundleIdentifier</key><string>$APP_ID</string>
    <key>CFBundleIconFile</key><string>Messages</string>
    <key>CFBundleName</key><string>Messages</string>
    <key>CFBundleDisplayName</key><string>Messages</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

    codesign --force --sign - "$app"

    mkdir -p "$bin_dir"
    ln -sf "$app/Contents/MacOS/$BIN_NAME" "$link"

    echo "Installed $app ($profile) and linked $link"
}

refresh_linux_desktop() {
    local data=$1
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$data/applications" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache --quiet --ignore-theme-index "$data/icons/hicolor" 2>/dev/null || true
    fi
}

install_linux() {
    local data="${XDG_DATA_HOME:-$HOME/.local/share}"
    local program="$bin_dir/$BIN_NAME"
    local launcher="$data/applications/$APP_ID.desktop"
    local legacy_svg="$data/icons/hicolor/scalable/apps/$APP_ID.svg"

    if [ "$remove" = 1 ]; then
        rm -f "$program" "$launcher" "$legacy_svg"
        for size in $SIZES; do
            rm -f "$data/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
        done
        refresh_linux_desktop "$data"
        echo "Removed $program and $launcher"
        return
    fi

    "$CARGO" build "${cargo_flags[@]}" --manifest-path client/Cargo.toml
    local built="$target_dir/$profile/$BIN_NAME"

    mkdir -p "$bin_dir" "$data/applications"
    # Swap by rename, since a running program can't be overwritten.
    cp "$built" "$program.new"
    chmod 755 "$program.new"
    mv -f "$program.new" "$program"

    rm -f "$legacy_svg"
    for size in $SIZES; do
        install -Dm644 "assets/icon/linux-$size.png" \
            "$data/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
    done

    sed "s|^Exec=.*|Exec=\"$program\"|" "assets/$APP_ID.desktop" > "$launcher"
    chmod 644 "$launcher"

    refresh_linux_desktop "$data"
    echo "Installed $program ($profile) and $launcher"
}

case "$(uname -s)" in
    Darwin) install_macos ;;
    Linux)  install_linux ;;
    *)      echo "error: unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac
