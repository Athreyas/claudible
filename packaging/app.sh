#!/bin/bash
# Builds the Mac app for trying out.
#
#   packaging/app.sh             build it, in a new folder under target
#   packaging/app.sh --install   also put it in Applications and open it
#
# No certificate is used, nothing is uploaded and nothing is deleted. An app
# built on the same Mac opens like any other; a copy sent to another Mac is
# stopped by Gatekeeper until its owner allows it in System Settings.
set -euo pipefail

# The app's name and identifier live here and nowhere else in packaging.
# The identifier is a local one: the real one is chosen with the name.
NAME="Claudible"
ID="local.test.claudible"

cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

cargo build --release --locked --bin claudible
cargo build --release --locked --example iconset

out="$(mktemp -d "$target/app.XXXXXX")"
app="$out/$NAME.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
# Keeps the program's name: Claude Code's hooks are recognised by it.
cp "$target/release/claudible" "$app/Contents/MacOS/claudible"
"$target/release/examples/iconset" "$out/icon.iconset"
iconutil -c icns "$out/icon.iconset" -o "$app/Contents/Resources/AppIcon.icns"
cp LICENSE-MIT LICENSE-APACHE "$app/Contents/Resources/"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>$NAME</string>
	<key>CFBundleDisplayName</key><string>$NAME</string>
	<key>CFBundleIdentifier</key><string>$ID</string>
	<key>CFBundleExecutable</key><string>claudible</string>
	<key>CFBundleIconFile</key><string>AppIcon</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
	<key>CFBundleShortVersionString</key><string>$version</string>
	<key>CFBundleVersion</key><string>$version</string>
	<key>LSMinimumSystemVersion</key><string>11.0</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
	<key>LSUIElement</key><true/>
	<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint -s "$app/Contents/Info.plist"

# Ad hoc: seals the files so that macOS will run them, and names nobody.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "Built $app"

if [ "${1:-}" = "--install" ]; then
	dest="/Applications/$NAME.app"
	if [ -e "$dest" ]; then
		# Only an earlier test build is replaced, and it goes to the Trash.
		old="$(defaults read "$dest/Contents/Info" CFBundleIdentifier 2>/dev/null || true)"
		if [ "$old" != "$ID" ]; then
			echo "$dest is not a test build, so it was left alone. Move it away first." >&2
			exit 1
		fi
		mv "$dest" "$HOME/.Trash/$NAME $(date +%Y-%m-%d\ %H.%M.%S).app"
	fi
	ditto "$app" "$dest"
	open "$dest"
	echo "Opened $dest"
fi
