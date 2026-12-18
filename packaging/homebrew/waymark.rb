# Homebrew cask for the waymark-notes/homebrew-tap repo. After a release, set version and sha256
# (shasum -a 256 Waymark_<version>_universal.dmg) and commit it to the tap.
cask "waymark" do
  version "0.1.0"
  sha256 :no_check

  url "https://github.com/waymark-notes/waymark/releases/download/v#{version}/Waymark_#{version}_universal.dmg"
  name "Waymark"
  desc "Local-first Markdown notes for developers, with encrypted sync and an MCP server"
  homepage "https://github.com/waymark-notes/waymark"

  app "Waymark.app"

  # Unsigned build: clear the quarantine flag so Gatekeeper doesn't block the first launch.
  postflight do
    system_command "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "#{appdir}/Waymark.app"]
  end

  zap trash: "~/Library/Application Support/app.waymark.desktop"
end
