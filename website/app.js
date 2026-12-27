(() => {
  // 1) Dark / Light theme toggle
  const root = document.documentElement;
  const toggleBtn = document.getElementById("themeToggle");
  const saved = localStorage.getItem("khc_site_theme") || "dark";
  const applyTheme = (t) => {
    root.setAttribute("data-theme", t);
    localStorage.setItem("khc_site_theme", t);
    if (toggleBtn) toggleBtn.textContent = t === "dark" ? "☀ Sáng" : "🌙 Tối";
  };
  applyTheme(saved);
  toggleBtn?.addEventListener("click", () => {
    applyTheme(root.getAttribute("data-theme") === "dark" ? "light" : "dark");
  });

  // 2) Interactive Hero Mockup Tabs
  const mockData = {
    dashboard: [
      { t: "⚡ Tạo USB Boot 1 Chạm", d: "UEFI Secure Boot + Legacy BIOS · Dual-Partition" },
      { t: "🛡 Tự Chẩn Đoán Lỗi Win", d: "Quét winload · Registry · RegBack · BSOD Minidump" },
      { t: "⛨ Cứu File $MFT & .khcimg", d: "Lọc đuôi file · Cây thư mục gốc · SHA-256 fail-closed" },
      { t: "▤ Phân Vùng & Cài Win LAN", d: "Resize · MBR→GPT · FAT32→NTFS · HTTP/PXE Server" },
    ],
    rescue: [
      { t: "🔑 Xóa Pass SAM (WinPE)", d: "Xóa trắng mật khẩu Local + tự sao lưu SAM.khc_bak" },
      { t: "🩹 Gỡ Windows Update lỗi", d: "DISM /Get-Packages & /Remove-Package offline" },
      { t: "⚙ Tắt Driver gây BSOD", d: "Đọc SYSTEM hive offline → chuyển Start=4 an toàn" },
      { t: "💿 Gắn ảnh ảo VHDX / ISO", d: "Mount 1 chạm ngay trong WinPE để lấy dữ liệu" },
    ],
    forensics: [
      { t: "📂 NTFS $MFT Dry-Run", d: "Xem trước file xóa, lọc .docx/.pdf/.jpg rồi mới cứu" },
      { t: "📦 Sao ảnh LZ4 + Incremental", d: "Bỏ vùng trống · TAG_SAME chỉ chép block thay đổi" },
      { t: "🔧 Cứu GPT CRC32 & MBR", d: "Khôi phục LBA 1 từ Backup · Backup MBR 512B + SHA-256" },
      { t: "🐧 Soi Linux ext2/3/4 & Hex", d: "Đọc Superblock 0xEF53 & soi Hex LBA 0/1 chỉ đọc" },
    ],
    diag: [
      { t: "🔥 Stress CPU & RAM 3 vòng", d: "Khóa trang vật lý · Biểu đồ 60 FPS phát hiện lỗi RAM" },
      { t: "💾 Đo SSD Unbuffered & SMART", d: "Đo tốc độ thật không ảo cache · Nhiệt độ & độ mòn" },
      { t: "🎧 Test Ngoại vi đầy đủ", d: "Màn 6 màu · Phím 104 · Chuột Double-click · Loa/Mic/Cam" },
      { t: "📄 Xuất Biên Bản HTML", d: "Chấm điểm sức khỏe máy tự động để bàn giao khách" },
    ],
  };

  const mockBody = document.getElementById("mockBody");
  const renderMock = (key) => {
    if (!mockBody || !mockData[key]) return;
    mockBody.innerHTML = `<div class="mock-grid">${mockData[key]
      .map((item) => `<div class="mock-tile"><strong>${item.t}</strong><span>${item.d}</span></div>`)
      .join("")}</div>`;
  };
  renderMock("dashboard");

  document.querySelectorAll(".mock-tab").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".mock-tab").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      renderMock(btn.dataset.mock);
    });
  });

  // 3) User Guide Tabs
  document.querySelectorAll(".guide-tab").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".guide-tab").forEach((b) => b.classList.remove("active"));
      document.querySelectorAll(".guide-panel").forEach((p) => p.classList.remove("active"));
      btn.classList.add("active");
      const panel = document.getElementById(`guide-${btn.dataset.guide}`);
      panel?.classList.add("active");
    });
  });

  // 4) Copy command buttons
  document.querySelectorAll(".copy-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const text = btn.dataset.copy || "";
      try {
        await navigator.clipboard.writeText(text);
        const orig = btn.textContent;
        btn.textContent = "Đã chép ✓";
        setTimeout(() => (btn.textContent = orig), 1500);
      } catch {
        btn.textContent = "Chọn thủ công";
      }
    });
  });

  // 5) Live FAQ search filter
  const faqInput = document.getElementById("faqSearch");
  faqInput?.addEventListener("input", () => {
    const q = faqInput.value.trim().toLowerCase();
    document.querySelectorAll(".faq-item").forEach((item) => {
      const match = !q || item.textContent.toLowerCase().includes(q);
      item.style.display = match ? "" : "none";
      if (q && match) item.setAttribute("open", "");
    });
  });

  // 6) Floating Back-to-Top button
  const backToTop = document.getElementById("backToTop");
  if (backToTop) {
    const syncTopBtn = () => {
      backToTop.classList.toggle("visible", window.scrollY > 320);
    };
    window.addEventListener("scroll", syncTopBtn, { passive: true });
    syncTopBtn();
    backToTop.addEventListener("click", () => {
      window.scrollTo({ top: 0, behavior: "smooth" });
    });
  }
})();
