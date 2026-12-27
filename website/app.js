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

  // 2) Mobile Hamburger Menu
  const menuBtn = document.getElementById("navMenuBtn");
  const navLinks = document.getElementById("navLinks");
  if (menuBtn && navLinks) {
    menuBtn.addEventListener("click", () => {
      const open = navLinks.classList.toggle("open");
      menuBtn.setAttribute("aria-expanded", String(open));
    });
    navLinks.querySelectorAll("a").forEach((a) => {
      a.addEventListener("click", () => {
        navLinks.classList.remove("open");
        menuBtn.setAttribute("aria-expanded", "false");
      });
    });
  }

  // 3) Image Lightbox (click hero or gallery screenshot to zoom)
  const lightbox = document.getElementById("imgLightbox");
  const lightboxImg = document.getElementById("lightboxImg");
  const lightboxClose = document.getElementById("lightboxClose");
  if (lightbox && lightboxImg) {
    const closeLb = () => {
      lightbox.hidden = true;
      lightboxImg.src = "";
    };
    document.querySelectorAll(".shot-card img, .hero-preview img").forEach((img) => {
      img.addEventListener("click", () => {
        lightboxImg.src = img.currentSrc || img.src;
        lightboxImg.alt = img.alt || "";
        lightbox.hidden = false;
      });
    });
    lightboxClose?.addEventListener("click", closeLb);
    lightbox.addEventListener("click", (e) => {
      if (e.target === lightbox) closeLb();
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && !lightbox.hidden) closeLb();
    });
  }

  // 4) User Guide Tabs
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
