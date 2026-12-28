class KhcBoot < Formula
  desc "Open-Source Pure Rust Cross-Platform PC Diagnostics, OS Deploy & Rescue Suite"
  homepage "https://github.com/npst6/khc-boot"
  version "3.9.0"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/npst6/khc-boot/releases/download/v#{version}/khc-boot-macos-arm64"
    else
      url "https://github.com/npst6/khc-boot/releases/download/v#{version}/khc-boot-macos-x64"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "https://github.com/npst6/khc-boot/releases/download/v#{version}/khc-boot-linux-arm64"
    else
      url "https://github.com/npst6/khc-boot/releases/download/v#{version}/khc-boot-linux-x64"
    end
  end

  def install
    bin.install Dir["khc-boot-*"].first => "khc-boot"
  end

  test do
    assert_match "KHC Boot v#{version}", shell_output("#{bin}/khc-boot --version")
  end
end
