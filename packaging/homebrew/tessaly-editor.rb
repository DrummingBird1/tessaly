# Template: packaging/fill-manifests.sh replaces the @...@ placeholders.
cask "tessaly-editor" do
  version "@VERSION@"
  sha256 "@SHA256_MACOS_ARM64@"

  url "https://github.com/DrummingBird1/tessaly/releases/download/v#{version}/tessaly-editor-#{version}-macos-arm64.tar.gz"
  name "Tessaly Editor"
  desc "Editor of the Tessaly game and application engine"
  homepage "https://drummingbird1.github.io/tessaly/"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on arch: :arm64
  depends_on macos: ">= :ventura"

  binary "tessaly-editor-#{version}-macos-arm64/tessaly_editor", target: "tessaly-editor"

  caveats <<~EOS
    The sample project is in:
      #{staged_path}/tessaly-editor-#{version}-macos-arm64/demo
  EOS
end
