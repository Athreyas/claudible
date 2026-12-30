#!/bin/bash
# Builds the Mac app.
#
#   packaging/app.sh             build it, in a new folder under target
#   packaging/app.sh --install   also put it in Applications and open it
#   packaging/app.sh --dmg       also make the disk image people download
#
# Without the settings below no certificate is used. Such an app opens like any
# other on the Mac that built it; a copy sent to another Mac is stopped by
# Gatekeeper until its owner allows it in System Settings.
#
#   APP_ID          the identifier, needed with a certificate
#   SIGN_IDENTITY   "Developer ID Application: ..." in the keychain
#   ESPEAK_NG       the `ship` folder made by packaging/espeak-ng.sh, to put
#                   espeak-ng in the app
#
# Nothing is uploaded and nothing is deleted.
set -euo pipefail

# The app's name and identifier live here and nowhere else in packaging.
NAME="Sezit"
LOCAL_ID="local.test.sezit"

id="${APP_ID:-$LOCAL_ID}"
identity="${SIGN_IDENTITY:--}"
if [ "$identity" != "-" ] && [ "$id" = "$LOCAL_ID" ]; then
	echo "Set APP_ID: a signed app needs its real identifier." >&2
	exit 1
fi

cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

cargo build --release --locked --bin sezit
cargo build --release --locked --example iconset

mkdir -p "$target"
out="$(mktemp -d "$target/app.XXXXXX")"
app="$out/$NAME.app"
res="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$res/licenses"
# Keeps the program's name: Claude Code's hooks are recognised by it.
cp "$target/release/sezit" "$app/Contents/MacOS/sezit"
"$target/release/examples/iconset" "$out/icon.iconset"
iconutil -c icns "$out/icon.iconset" -o "$res/AppIcon.icns"
cp LICENSE-MIT LICENSE-APACHE "$res/licenses/"
cp packaging/onnxruntime-LICENSE "$res/licenses/"
python3 packaging/notices.py >"$res/licenses/LIBRARIES"
if [ -n "${ESPEAK_NG:-}" ]; then
	mkdir "$app/Contents/Helpers" "$res/licenses/espeak-ng"
	cp "$ESPEAK_NG/espeak-ng" "$app/Contents/Helpers/espeak-ng"
	cp -R "$ESPEAK_NG/espeak-ng-data" "$res/espeak-ng-data"
	cp "$ESPEAK_NG/COPYING" "$ESPEAK_NG/SOURCE" "$res/licenses/espeak-ng/"
fi

cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>$NAME</string>
	<key>CFBundleDisplayName</key><string>$NAME</string>
	<key>CFBundleIdentifier</key><string>$id</string>
	<key>CFBundleExecutable</key><string>sezit</string>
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

# Inside out: the helper first, then the app that contains it. "-" is ad hoc:
# it seals the files so that macOS will run them, and names nobody. Both kinds
# run under the hardened runtime that notarization asks for, so a test build
# shows whether the app can live with it.
stamp=--timestamp
if [ "$identity" = "-" ]; then stamp=--timestamp=none; fi
sign() { codesign --force --options runtime "$stamp" --sign "$identity" "$1"; }
if [ -n "${ESPEAK_NG:-}" ]; then sign "$app/Contents/Helpers/espeak-ng"; fi
sign "$app"
codesign --verify --strict --deep "$app"
echo "Built $app"
# Only the natural voices need espeak-ng, and the app offers this too.
tools="/opt/homebrew/bin:/usr/local/bin:/opt/local/bin:$PATH"
if [ -z "${ESPEAK_NG:-}" ] && [ -z "$(echo dog | PATH="$tools" espeak-ng -q --ipa 2>/dev/null || true)" ]; then
	brew="$(PATH="$tools" command -v brew || true)"
	verb=install
	if [ -n "$brew" ] && "$brew" list espeak-ng >/dev/null 2>&1; then verb=reinstall; fi
	echo "The natural voices need espeak-ng, which is missing or doesn't work on this Mac. Until it does, the Mac's own voice reads."
	answer=n
	if [ -z "$brew" ]; then
		echo "Homebrew installs it, and isn't here either: get it from https://brew.sh first."
	elif [ -t 0 ]; then
		read -r -p "Have Homebrew $verb it now? [Y/n] " answer
	fi
	case "$answer" in
	"" | [Yy]*) "$brew" "$verb" espeak-ng || echo "That didn't work. The app offers it again under General." ;;
	*) echo "To do it later: brew $verb espeak-ng" ;;
	esac
fi

case "${1:-}" in
--dmg)
	mkdir "$out/dmg"
	ditto "$app" "$out/dmg/$NAME.app"
	ln -s /Applications "$out/dmg/Applications"
	dmg="$out/$NAME-$version.dmg"
	hdiutil create -quiet -volname "$NAME" -srcfolder "$out/dmg" -format UDZO "$dmg"
	if [ "$identity" != "-" ]; then codesign --timestamp --sign "$identity" "$dmg"; fi
	echo "Made $dmg"
	;;
--install)
	dest="/Applications/$NAME.app"
	if [ -e "$dest" ]; then
		# Only an earlier test build is replaced, and it goes to the Trash.
		old="$(defaults read "$dest/Contents/Info" CFBundleIdentifier 2>/dev/null || true)"
		if [ "$old" != "$LOCAL_ID" ]; then
			echo "$dest is not a test build, so it was left alone. Move it away first." >&2
			exit 1
		fi
		mv "$dest" "$HOME/.Trash/$NAME $(date +%Y-%m-%d\ %H.%M.%S).app"
	fi
	ditto "$app" "$dest"
	# A new process, even while an older copy is open: it takes over from it.
	open -n "$dest"
	echo "Opened $dest"
	;;
esac
