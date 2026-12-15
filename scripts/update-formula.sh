#!/usr/bin/env bash
# Rewrite the version, url and sha256 lines of the Homebrew formula.
# Usage: scripts/update-formula.sh <version> <sha256>
# Offline and idempotent: running it twice with the same arguments changes nothing.
set -euo pipefail

if [ "$#" -ne 2 ]; then
  echo "usage: $0 <version> <sha256>" >&2
  exit 2
fi
version="$1"
sha="$2"

if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-.][0-9A-Za-z.]+)?$ ]]; then
  echo "error: version '$version' is not like 0.1.0 or 0.1.0-rc.1" >&2
  exit 2
fi
if ! [[ "$sha" =~ ^[0-9a-f]{64}$ ]]; then
  echo "error: sha256 must be 64 lowercase hex characters" >&2
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
formula="${FORMULA:-$root/packaging/homebrew-claudible/Formula/claudible.rb}"
url="https://github.com/Athreyas/claudible/releases/download/v${version}/claudible-${version}-aarch64-apple-darwin.tar.gz"

# Lines are located by their trailing "# claudible-formula: <field>" marker.
V="$version" U="$url" S="$sha" perl -i -pe '
  s{^(\s*version ")[^"]*(".*# claudible-formula: version)}{$1$ENV{V}$2};
  s{^(\s*url ")[^"]*(".*# claudible-formula: url)}{$1$ENV{U}$2};
  s{^(\s*sha256 ")[^"]*(".*# claudible-formula: sha256)}{$1$ENV{S}$2};
' "$formula"

grep -q "version \"$version\"" "$formula" && grep -q "$url" "$formula" && grep -q "sha256 \"$sha\"" "$formula" \
  || { echo "error: formula markers not found in $formula" >&2; exit 1; }
echo "updated $formula to $version"
