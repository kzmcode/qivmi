class Quiv < Formula
  desc "Gmail chat viewer for macOS (Tauri)"
  homepage "https://github.com/OWNER/quiv"
  url "https://github.com/OWNER/quiv/archive/refs/tags/v0.1.0.tar.gz"
  sha256 "PLACEHOLDER"
  license "MIT"

  # Build dependencies. Xcode Command Line Tools are also required
  # (`xcode-select --install`).
  depends_on "node" => :build
  depends_on "rust" => :build
  depends_on :macos
  depends_on macos: :ventura

  def install
    system "npm", "ci"
    system "npx", "tauri", "build", "--bundles", "app"
    prefix.install "src-tauri/target/release/bundle/macos/quiv.app"
    bin.install_symlink prefix/"quiv.app/Contents/MacOS/quiv"
  end

  def caveats
    <<~EOS
      Place the app in ~/Applications and finish the Gmail setup:

        quiv install-app
        quiv setup

      After `brew upgrade quiv`, run `quiv install-app` again.
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/quiv --version")
  end
end
