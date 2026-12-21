# Homebrew cask for the waymark-notes/homebrew-tap repo. Each release attaches a copy of this file
# with the real version and sha256 filled in (see release.yml): commit that copy to the tap.
cask "waymark" do
  version "0.1.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000" # filled in by release.yml

  url "https://github.com/waymark-notes/waymark/releases/download/v#{version}/Waymark-#{version}.dmg"
  name "Waymark"
  desc "Local-first Markdown notes for developers, with encrypted sync and an MCP server"
  homepage "https://github.com/waymark-notes/waymark"

  depends_on macos: ">= :sequoia"

  app "Waymark.app"

  # Unsigned build: clear the quarantine flag so Gatekeeper doesn't block the first launch.
  postflight do
    system_command "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "#{appdir}/Waymark.app"]
  end

  zap trash: [
    "~/Library/Application Support/app.waymark.desktop",
    "~/Library/Preferences/app.waymark.mac.plist",
  ]
end
