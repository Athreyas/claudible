#!/bin/bash
# Builds espeak-ng, the program that turns text into sounds for the natural
# voices, so that the Mac app can carry it and nobody needs Homebrew.
#
#   packaging/espeak-ng.sh <new folder>
#
# espeak-ng is GPL-3.0-or-later. The app runs it as a separate program and
# ships its licence; its source, the file fetched here, goes out beside every
# download. Needs cmake and git.
set -euo pipefail
VERSION=1.52.0
SHA256=bb4338102ff3b49a81423da8a1a158b420124b055b60fa76cfb4b18677130a23
URL="https://github.com/espeak-ng/espeak-ng/archive/refs/tags/$VERSION.tar.gz"

out="${1:?give me a new folder}"
mkdir "$out"
out="$(cd "$out" && pwd)"
curl -fsSL "$URL" -o "$out/espeak-ng-$VERSION-source.tar.gz"
echo "$SHA256  $out/espeak-ng-$VERSION-source.tar.gz" | shasum -a 256 -c -
tar -xzf "$out/espeak-ng-$VERSION-source.tar.gz" -C "$out"
# Text to phonemes only: no sound output, no other synthesizers.
cmake -S "$out/espeak-ng-$VERSION" -B "$out/build" \
	-DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0 \
	-DBUILD_SHARED_LIBS=OFF -DUSE_LIBPCAUDIO=OFF -DUSE_MBROLA=OFF
cmake --build "$out/build" -j 4
mkdir "$out/ship"
cp "$out/build/src/espeak-ng" "$out/ship/espeak-ng"
cp -R "$out/build/espeak-ng-data" "$out/ship/espeak-ng-data"
cp "$out/espeak-ng-$VERSION/COPYING" "$out/ship/COPYING"
echo "The app runs espeak-ng $VERSION as a separate program. Its source: $URL" >"$out/ship/SOURCE"
# Nothing outside macOS itself may be needed to run it.
if otool -L "$out/ship/espeak-ng" | tail -n +2 | grep -v "/usr/lib/\|/System/"; then
	echo "espeak-ng needs a library that is not part of macOS" >&2
	exit 1
fi
echo dog | ESPEAK_DATA_PATH="$out/ship/espeak-ng-data" "$out/ship/espeak-ng" -q -v en-us --ipa
