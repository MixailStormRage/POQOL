const translations = {
  en: {
    pageTitle: "Path of Quality of Life (PoQoL) — Native Path of Exile 2 Overlay",
    navFeatures: "Features",
    navArchitecture: "Architecture",
    navInstall: "Build & Setup",
    navCredits: "Credits",
    heroEyebrow: "Work in Progress • Free & Open Source (GPL-3.0)",
    heroTitle: "Path of Quality of Life",
    heroLead:
      "A lightweight, native Path of Exile 2 overlay built with Rust and Slint. Instant price checks, compact regex generation, modifier pool inspection, and trade whispers — without Chromium or Overwolf bloat.",
    ctaDownload: "Releases on GitHub",
    ctaSource: "View Source Code",
    releaseWip: "Status: Active Development (v0.1.0)",
    releaseLatestPrefix: "Latest Release:",
    releasePlatform: "Windows 10 / 11 (x64)",
    releaseLicense: "GPL-3.0 License",
    previewBadge: "NO-ACTIVATE",
    tabPrice: "Price Check",
    tabRegex: "Regex",
    tabMods: "Mod Pool",
    tabTrade: "Trade",
    previewItemSub: "Item Level: 82 • Body Armour • RU / EN",
    previewFloor: "Floor",
    previewMedian: "Median",
    previewListed: "Listed",
    previewRegexHint: "Auto-paste into PoE 2 search (Ctrl+F → Ctrl+V)",
    previewPrefixes: "Prefixes (2/3)",
    previewSuffixes: "Suffixes (2/3)",
    previewWhisperAge: "just now",
    metricRamVal: "~25–50 MB",
    metricRamLabel: "RAM footprint vs 150–300+ MB Electron overlays",
    metricLangVal: "EN + RU",
    metricLangLabel: "Native clipboard parsing for English & Russian clients",
    metricUiVal: "Rust + Slint",
    metricUiLabel: "Native GPU-accelerated UI with zero browser engine",
    metricArchVal: "7 Crates",
    metricArchLabel: "Modular, unit-tested Cargo workspace architecture",
    featuresTitle: "Everything you need in one lightweight overlay",
    featuresSub:
      "Designed around Path of Exile 2 workflows so you stay inside the game without alt-tabbing.",
    feat1Title: "Price Checker (Trade API)",
    feat1Desc:
      "Instant price lookup for the item under your cursor via hotkey, with mod checkboxes, min/max roll ranges, and strict rate-limit handling.",
    feat2Title: "EN & RU Client Support",
    feat2Desc:
      "Accurate item rarity, base type, implicit, explicit, and enchant parsing across both English and Russian PoE 2 clients.",
    feat3Title: "Built-in Regex Generator",
    feat3Desc:
      "Generate minimized regular expressions for waystones, stash tabs, vendors, and crafting bases with character-limit tracking and one-click auto-paste.",
    feat4Title: "Modifier Pool Viewer (Mod DB)",
    feat4Desc:
      "Browse available prefixes and suffixes for your item base, filter tiers by ilvl, inspect roll weights, and highlight blocked mod groups.",
    feat5Title: "Trade Assistant (Client.txt)",
    feat5Desc:
      "Real-time incoming trade whisper notifications in a compact widget with quick macro buttons (/invite, /tradewith, /kick).",
    feat6Title: "Zero Focus Steal",
    feat6Desc:
      "Native Win32 WS_EX_NOACTIVATE & WS_EX_TOPMOST overlay that stays above Windowed Fullscreen without interrupting gameplay controls.",
    archTitle: "Built for speed and maintainability",
    archSub:
      "Core domain logic is cleanly separated from the UI inside dedicated Cargo workspace crates.",
    stackHeading: "Technology Stack",
    stack1: "<strong>Language:</strong> Rust (Edition 2024, Cargo Workspace)",
    stack2: "<strong>Native UI:</strong> Slint (<code>winit</code> backend, <code>femtovg</code> + software fallback)",
    stack3: "<strong>Windows Layer:</strong> <code>windows-rs</code>, <code>global-hotkey</code>, <code>arboard</code>, <code>enigo</code>, <code>tray-icon</code>",
    stack4: "<strong>Async & API:</strong> <code>tokio</code>, <code>reqwest</code>, <code>serde</code>",
    stack5: "<strong>Parsing & Logs:</strong> <code>winnow</code>, <code>notify</code>",
    reqHeading: "Requirements & Build from Source",
    req1: "<strong>OS:</strong> Windows 10 or Windows 11 (x64)",
    req2: "<strong>Game Display Mode:</strong> <strong>Windowed Fullscreen</strong> or <strong>Windowed</strong> (exclusive fullscreen blocks overlays on Windows)",
    req3: "<strong>Rust Toolchain:</strong> Rust 1.95+ via <code>rustup</code> to build from source",
    copyBtn: "Copy",
    copiedBtn: "Copied!",
    creditsTitle: "Authors & Community Inspiration",
    creditsSub:
      "Maintained by MixailStormRage and inspired by the Path of Exile 2 open-source community.",
    credit1Desc: "Overlay workflow & price-checking UX inspiration",
    credit2Desc: "Russian regex generation logic & localization ideas",
    credit3Desc: "Modifier pool structure & crafting reference",
    footerLicense: "Licensed under GNU GPL-3.0",
    footerDisclaimer:
      "Path of Quality of Life (PoQoL) is a fan-made open-source utility and is not affiliated with Grinding Gear Games.",
  },
  ru: {
    pageTitle: "Path of Quality of Life (PoQoL) — Нативный оверлей для Path of Exile 2",
    navFeatures: "Возможности",
    navArchitecture: "Архитектура",
    navInstall: "Сборка и требования",
    navCredits: "Благодарности",
    heroEyebrow: "В активной разработке • Open Source (GPL-3.0)",
    heroTitle: "Path of Quality of Life",
    heroLead:
      "Лёгкий и быстрый нативный оверлей для Path of Exile 2 на Rust и Slint. Прайс-чекер, генератор regex, справочник модификаторов и трейд-ассистент — без Chromium и Overwolf в фоне.",
    ctaDownload: "Релизы на GitHub",
    ctaSource: "Исходный код",
    releaseWip: "Статус: Активная разработка (v0.1.0)",
    releaseLatestPrefix: "Последний релиз:",
    releasePlatform: "Windows 10 / 11 (x64)",
    releaseLicense: "Лицензия GPL-3.0",
    previewBadge: "БЕЗ ПЕРЕХВАТА ФОКУСА",
    tabPrice: "Прайс-чек",
    tabRegex: "Regex",
    tabMods: "Моды",
    tabTrade: "Трейд",
    previewItemSub: "Уровень предмета: 82 • Нательный доспех • RU / EN",
    previewFloor: "Минимум",
    previewMedian: "Медиана",
    previewListed: "Лотов",
    previewRegexHint: "Авто-вставка в поиск PoE 2 (Ctrl+F → Ctrl+V)",
    previewPrefixes: "Префиксы (2/3)",
    previewSuffixes: "Суффиксы (2/3)",
    previewWhisperAge: "только что",
    metricRamVal: "~25–50 МБ",
    metricRamLabel: "Потребление RAM против 150–300+ МБ у Electron-оверлеев",
    metricLangVal: "RU + EN",
    metricLangLabel: "Нативный парсинг предметов для русского и английского клиентов",
    metricUiVal: "Rust + Slint",
    metricUiLabel: "Нативный GPU-интерфейс без браузерного движка в фоне",
    metricArchVal: "7 крейтов",
    metricArchLabel: "Модульная и тестируемая архитектура Cargo Workspace",
    featuresTitle: "Всё нужное в одном лёгком оверлее",
    featuresSub:
      "Спроектирован под реальные сценарии игры в Path of Exile 2 — минимум лишних переключений окон.",
    feat1Title: "Прайс-чекер (Trade API)",
    feat1Desc:
      "Мгновенная оценка предмета под курсором по горячей клавише с выбором модов, диапазонами значений и аккуратным rate-limiter.",
    feat2Title: "Поддержка RU и EN клиентов",
    feat2Desc:
      "Точный разбор редкости, базы, implicit, explicit и enchant-модов для русской и английской локализаций игры.",
    feat3Title: "Встроенный Regex-генератор",
    feat3Desc:
      "Компактные регулярные выражения для путевых камней, сундука, вендоров и крафта с контролем лимита символов и авто-вставкой.",
    feat4Title: "Справочник модификаторов (Mod DB)",
    feat4Desc:
      "Просмотр доступных префиксов и суффиксов для выбранной базы, фильтрация тиров по ilvl, веса роллов и подсветка занятых групп.",
    feat5Title: "Трейд-ассистент (Client.txt)",
    feat5Desc:
      "Уведомления о входящих торговых сообщениях в компактном виджете с быстрыми кнопками-макросами (/invite, /tradewith, /kick).",
    feat6Title: "Не крадёт фокус у игры",
    feat6Desc:
      "Нативные Win32-флаги WS_EX_NOACTIVATE и WS_EX_TOPMOST держат оверлей поверх окна в режиме Windowed Fullscreen.",
    archTitle: "Создан ради скорости и чистоты архитектуры",
    archSub:
      "Вся бизнес-логика отделена от интерфейса в независимых крейтах Cargo Workspace.",
    stackHeading: "Стек технологий",
    stack1: "<strong>Язык:</strong> Rust (Edition 2024, Cargo Workspace)",
    stack2: "<strong>Нативный UI:</strong> Slint (бэкенд <code>winit</code>, рендерер <code>femtovg</code> + software fallback)",
    stack3: "<strong>Интеграция с Windows:</strong> <code>windows-rs</code>, <code>global-hotkey</code>, <code>arboard</code>, <code>enigo</code>, <code>tray-icon</code>",
    stack4: "<strong>Асинхронность и сеть:</strong> <code>tokio</code>, <code>reqwest</code>, <code>serde</code>",
    stack5: "<strong>Парсинг и логи:</strong> <code>winnow</code>, <code>notify</code>",
    reqHeading: "Требования и сборка из исходников",
    req1: "<strong>ОС:</strong> Windows 10 или Windows 11 (x64)",
    req2: "<strong>Режим экрана в игре:</strong> <strong>Оконный на весь экран (Windowed Fullscreen)</strong> или <strong>Оконный</strong> (эксклюзивный полноэкранный режим блокирует оверлеи)",
    req3: "<strong>Инструментарий Rust:</strong> Rust 1.95+ через <code>rustup</code> для локальной сборки",
    copyBtn: "Копировать",
    copiedBtn: "Скопировано!",
    creditsTitle: "Авторы и вдохновение",
    creditsSub:
      "Проект развивает MixailStormRage при вдохновении open-source инструментами сообщества Path of Exile 2.",
    credit1Desc: "Вдохновение по UX прайс-чекера и работе оверлея",
    credit2Desc: "Идеи русской локализации и логики генерации regex",
    credit3Desc: "Ориентир по структуре базы модификаторов и крафта",
    footerLicense: "Лицензия GNU GPL-3.0",
    footerDisclaimer:
      "Path of Quality of Life (PoQoL) — фанатский open-source инструмент и не связан с Grinding Gear Games.",
  },
};

let currentLang = "en";

function detectInitialLang() {
  const saved = localStorage.getItem("poqol-lang");
  if (saved === "ru" || saved === "en") return saved;
  return navigator.language && navigator.language.toLowerCase().startsWith("ru") ? "ru" : "en";
}

function applyLanguage(lang) {
  currentLang = lang;
  const dict = translations[lang] || translations.en;
  document.documentElement.lang = lang;
  document.title = dict.pageTitle;

  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.getAttribute("data-i18n");
    if (dict[key]) {
      el.textContent = dict[key];
    }
  });

  document.querySelectorAll("[data-i18n-html]").forEach((el) => {
    const key = el.getAttribute("data-i18n-html");
    if (dict[key]) {
      el.innerHTML = dict[key];
    }
  });

  document.querySelectorAll(".lang-btn").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.lang === lang);
  });

  localStorage.setItem("poqol-lang", lang);
  updateReleaseText();
}

let latestReleaseTag = null;

function updateReleaseText() {
  const statusEl = document.getElementById("release-status");
  if (!statusEl) return;
  const dict = translations[currentLang] || translations.en;
  if (latestReleaseTag) {
    statusEl.textContent = `${dict.releaseLatestPrefix} ${latestReleaseTag}`;
  } else {
    statusEl.textContent = dict.releaseWip;
  }
}

async function fetchLatestRelease() {
  try {
    const res = await fetch("https://api.github.com/repos/MixailStormRage/POQOL/releases/latest", {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!res.ok) return;
    const data = await res.json();
    if (data && data.tag_name) {
      latestReleaseTag = data.tag_name;
      const downloadBtn = document.getElementById("download-btn");
      if (downloadBtn && data.html_url) {
        downloadBtn.href = data.html_url;
      }
      updateReleaseText();
    }
  } catch {
    // Graceful fallback to WIP label when offline or no release exists yet
  }
}

function initTabs() {
  const tabs = document.querySelectorAll(".overlay-tab");
  const panels = document.querySelectorAll(".preview-panel");

  tabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const target = tab.dataset.tab;
      tabs.forEach((t) => {
        t.classList.toggle("active", t === tab);
        t.setAttribute("aria-selected", String(t === tab));
      });
      panels.forEach((p) => {
        p.classList.toggle("active", p.id === `panel-${target}`);
      });
    });
  });
}

function initCopyButton() {
  const btn = document.getElementById("copy-build-cmd");
  const code = document.getElementById("build-cmd");
  if (!btn || !code) return;

  btn.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(code.textContent.trim());
      const dict = translations[currentLang] || translations.en;
      btn.textContent = dict.copiedBtn;
      setTimeout(() => {
        btn.textContent = (translations[currentLang] || translations.en).copyBtn;
      }, 1800);
    } catch {
      // Ignore clipboard permission denial
    }
  });
}

document.addEventListener("DOMContentLoaded", () => {
  document.querySelectorAll(".lang-btn").forEach((btn) => {
    btn.addEventListener("click", () => applyLanguage(btn.dataset.lang));
  });

  applyLanguage(detectInitialLang());
  initTabs();
  initCopyButton();
  fetchLatestRelease();
});
