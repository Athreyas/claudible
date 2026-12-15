class Claudible < Formula
  desc "Give Claude Code a voice: reads its replies aloud, skips the code"
  homepage "https://github.com/Athreyas/claudible"
  # The version and sha256 below are placeholders until a release exists.
  # scripts/update-formula.sh <version> <sha256> rewrites them in place.
  version "0.0.0" # claudible-formula: version
  url "https://github.com/Athreyas/claudible/releases/download/v0.0.0/claudible-0.0.0-aarch64-apple-darwin.tar.gz" # claudible-formula: url
  sha256 "0000000000000000000000000000000000000000000000000000000000000000" # claudible-formula: sha256
  license any_of: ["MIT", "Apache-2.0"]

  depends_on arch: :arm64
  depends_on :macos
  depends_on "espeak-ng"

  def install
    bin.install "claudible"
  end

  def caveats
    <<~EOS
      Run `claudible setup` once to connect claudible to Claude Code.
      It asks which voice to use and adds two hooks to ~/.claude/settings.json.
      Undo it any time with `claudible uninstall`.
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/claudible --version")
  end
end
