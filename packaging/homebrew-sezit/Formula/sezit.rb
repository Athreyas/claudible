class Sezit < Formula
  desc "Give Claude Code a voice: reads its replies aloud, skips the code"
  homepage "https://github.com/Athreyas/sezit"
  # The version and sha256 below are placeholders until a release exists.
  # scripts/update-formula.sh <version> <sha256> rewrites them in place.
  version "0.0.0" # sezit-formula: version
  url "https://github.com/Athreyas/sezit/releases/download/v0.0.0/sezit-0.0.0-aarch64-apple-darwin.tar.gz" # sezit-formula: url
  sha256 "0000000000000000000000000000000000000000000000000000000000000000" # sezit-formula: sha256
  license any_of: ["MIT", "Apache-2.0"]

  depends_on arch: :arm64
  depends_on :macos
  depends_on "espeak-ng"

  def install
    bin.install "sezit"
  end

  def caveats
    <<~EOS
      Run `sezit setup` once to connect sezit to Claude Code.
      It asks which voice to use and adds two hooks to ~/.claude/settings.json.
      Undo it any time with `sezit uninstall`.
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/sezit --version")
  end
end
