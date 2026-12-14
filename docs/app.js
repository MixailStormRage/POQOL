const fallbackRelease = {
  version: "1.0.1-beta",
  tag: "v1.0.1-beta",
  assetName: "poqol-v1.0.1-beta-windows-x64.zip",
  isExe: false,
  zipUrl:
    "https://github.com/MixailStormRage/POQOL/releases/download/v1.0.1-beta/poqol-v1.0.1-beta-windows-x64.zip",
  shaUrl:
    "https://github.com/MixailStormRage/POQOL/releases/download/v1.0.1-beta/poqol-v1.0.1-beta-windows-x64.zip.sha256",
  releaseUrl: "https://github.com/MixailStormRage/POQOL/releases/tag/v1.0.1-beta",
  sizeBytes: 10930562,
};

let activeRelease = { ...fallbackRelease };

const translations = {
  en: {
    pageTitle: "Path of Quality of Life (PoQoL) — Native Path of Exile 2 Overlay",
    navFeatures: "Features",
    navHow: "How It Works",
    navCompare: "Compare",
    navDownload: "Download",
    navDownloadBtn: "Download",
    heroEyebrow: "Portable Windows .exe • Free & Open Source (GPL-3.0)",
    heroTitle: "Path of Quality of Life",
    heroLead:
      "A lightweight, native Path of Exile 2 overlay written in Rust and Slint. Price check and compare items side-by-side, build RU/EN stash regexes, inspect offline crafting mod pools, and handle trade whispers — with zero Chromium, Overwolf, or bloatware.",
    ctaDownload: "Download for Windows",
    ctaReleases: "All Releases",
    releaseLatestPrefix: "Latest:",
    releaseExePrefix: "Portable .exe:",
    releaseSizePrefix: "Portable ZIP:",
    releasePlatform: "Windows 10 / 11 (x64)",
    releasePortable: "No Installer Needed",
    previewBadge: "NO-ACTIVATE",
    tabPrice: "Price Check",
    tabRegex: "Regex",
    tabMods: "Mod Pool",
    tabTrade: "Trade",
    previewItemSub: "iLvl 82 • Physical & Elemental DPS • RU / EN",
    previewCompareDelta: "+50.0 DPS vs yours",
    previewCompareMatch: "★ 2 matching mods",
    previewFloor: "Floor",
    previewMedian: "Median",
    previewListed: "Quota Safe",
    previewRegexHint: "Auto-paste into PoE 2 search (Ctrl+F → Ctrl+V)",
    previewPrefixes: "Prefixes (2/3)",
    previewSuffixes: "Suffixes (2/3)",
    previewWhisperAge: "just now",
    metricRamVal: "~25–50 MB",
    metricRamLabel: "RAM footprint vs 150–350+ MB Electron overlays",
    metricBloatVal: "Zero Bloat",
    metricBloatLabel: "Single portable .exe — no Overwolf, no Chromium, no ads",
    metricLangVal: "EN + RU",
    metricLangLabel: "Native parsing, mod pools, and regex for English & Russian clients",
    metricToSVal: "ToS Safe",
    metricToSLabel: "Clipboard & Client.txt only, strictly 1 click = 1 action",
    featuresTitle: "Everything you need in one lightweight overlay",
    featuresSub:
      "Designed around real Path of Exile 2 workflows so you stay in-game instead of alt-tabbing to five browser tabs.",
    feat1Title: "Price Check & Listing Compare",
    feat1Desc:
      "Instant poe.ninja rates plus live Trade2 listings (10 per request + Load +10 pagination). Click any listed item to preview its mods and compare DPS, defenses, and iLvl against yours.",
    feat2Title: "Rate-Limit Shield",
    feat2Desc:
      "Persistent cooldown tracking saved to disk, 45s query caching, auto-search debounce, and an optional manual-search mode to help avoid 10-minute GGG API lockouts.",
    feat3Title: "Built-in RU & EN Regex",
    feat3Desc:
      "Compact regular expressions for waystones, vendors, tablets, relics, and gear with 250-char limit tracking, yo-fication (е/ё), presets, and 1-click paste.",
    feat4Title: "Offline Modifier Pool DB",
    feat4Desc:
      "Inspect prefixes and suffixes for any item base completely offline — filter tiers by ilvl, view roll weights and odds, and spot blocked mod groups while crafting.",
    feat5Title: "Trade Assistant (Client.txt)",
    feat5Desc:
      "Streams Client.txt without re-reading the file, shows incoming/outgoing whispers in a mini-widget, tracks hideout joins, and sends /invite, /tradewith, /kick in one click.",
    feat6Title: "Native Window, Themes & Updater",
    feat6Desc:
      "Zero focus steal above Windowed Fullscreen, 3 built-in color themes, live hotkey rebinding, and built-in GitHub Releases update checks.",
    howTitle: "How PoQoL works in practice",
    howSub:
      "No account logins required, no memory reading, and under a minute from download to your first price check.",
    step1Title: "Download & Launch",
    step1Desc:
      "Download poqol.exe directly and start Path of Exile 2 in Windowed Fullscreen or Windowed mode. PoQoL sits silently in the tray (~25–50 MB RAM) and auto-hides when you switch away from the game.",
    step2Title: "Price Check (Ctrl+D)",
    step2Desc:
      "Hover an item in-game and press Ctrl+D. PoQoL reads the clipboard text, scales Q20 stats, queries poe.ninja and Trade2, and lets you click any listing to compare mods and stat deltas side-by-side.",
    step3Title: "Craft & Regex (Ctrl+Shift+F)",
    step3Desc:
      "Open Mod Pool to check available affixes and weights by ilvl, send desired mod fragments straight into the Regex tab, and paste the optimized string into stash or vendor search in one click.",
    step4Title: "Whisper & Trade Safely",
    step4Desc:
      "When a buyer whispers you in EN or RU, a compact trade bar pops up with buyer hideout status and 1-click chat macros (/invite, /tradewith, /kick, quick reply) strictly following 1 click = 1 action.",
    compareTitle: "How it compares to other PoE 2 overlays",
    compareSub:
      "Built from scratch in Rust so players don’t have to sacrifice FPS, RAM, or Russian localization just to check item prices.",
    cmpColFeature: "Capability",
    cmpColPoqol: "PoQoL (Rust + Slint)",
    cmpColAlt: "Electron / Overwolf Alternatives",
    cmpRow1Name: "Background Memory",
    cmpRow1Poqol: "~25–50 MB RAM, native binary",
    cmpRow1Alt: "150–350+ MB RAM (bundled browser runtime)",
    cmpRow2Name: "Distribution",
    cmpRow2Poqol: "Standalone poqol.exe, no installer or background agents",
    cmpRow2Alt: "Large installers, Overwolf platform, or auto-start services",
    cmpRow3Name: "EN & RU Clients",
    cmpRow3Poqol: "First-class RU & EN parser, regex & mod DB",
    cmpRow3Alt: "Mostly EN-focused or incomplete localization support",
    cmpRow4Name: "Listing Comparison",
    cmpRow4Poqol: "Click any listing for full item card + stat deltas",
    cmpRow4Alt: "Flat price list or opens external browser window",
    cmpRow5Name: "Rate-Limit Protection",
    cmpRow5Poqol: "Disk-persisted limits, 45s cache, Load +10 batches",
    cmpRow5Alt: "In-memory limits reset on restart; heavier fetch bursts",
    cmpRow6Name: "Regex & Offline Craft DB",
    cmpRow6Poqol: "Built directly into the overlay (offline)",
    cmpRow6Alt: "Requires separate browser tools (poe2db / regex sites)",
    dlSectionTitle: "Download PoQoL for Windows",
    dlSectionSub: "Ready-to-run standalone executable — download poqol.exe and launch it anywhere.",
    dlPanelHeading: "Portable Windows Release",
    req1: "<strong>OS:</strong> Windows 10 or Windows 11 (x64)",
    req2: "<strong>Game Display Mode:</strong> <strong>Windowed Fullscreen</strong> or <strong>Windowed</strong> (exclusive fullscreen blocks overlays on Windows)",
    reqSafe: "<strong>GGG ToS Safe:</strong> Clipboard &amp; read-only <code>Client.txt</code>, no memory access",
    panelDownloadBtn: "Download poqol.exe",
    shaLinkText: "SHA-256 Checksum ↗",
    hotkeysHeading: "Default Hotkeys & Source Build",
    hkPrice: "Price Check item",
    hkRegex: "Regex Generator",
    hkToggle: "Show / Hide",
    hkClick: "Click-Through",
    copyBtn: "Copy",
    copiedBtn: "Copied!",
    stackNote:
      "Built with <strong>Rust 2024</strong> + <strong>Slint</strong> (<code>winit</code>, <code>windows-rs</code>, <code>tokio</code>, <code>reqwest</code>, <code>winnow</code>, <code>notify</code>).",
    creditsTitle: "Author & Community Inspiration",
    creditsSub:
      "Created and maintained by MixailStormRage and inspired by the Path of Exile 2 open-source community.",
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
    navHow: "Как работает",
    navCompare: "Сравнение",
    navDownload: "Скачать",
    navDownloadBtn: "Скачать",
    heroEyebrow: "Портативный .exe для Windows • Open Source (GPL-3.0)",
    heroTitle: "Path of Quality of Life",
    heroLead:
      "Лёгкий нативный оверлей для Path of Exile 2 на Rust и Slint. Проверка цен и сравнение лотов рядом с вашим предметом, RU/EN regex-фильтры, офлайн-база крафт-модов и трейд-ассистент — без Chromium, Overwolf и лишнего мусора.",
    ctaDownload: "Скачать для Windows",
    ctaReleases: "Все релизы",
    releaseLatestPrefix: "Актуальная версия:",
    releaseExePrefix: "Портативный .exe:",
    releaseSizePrefix: "Архив ZIP:",
    releasePlatform: "Windows 10 / 11 (x64)",
    releasePortable: "Без установки",
    previewBadge: "БЕЗ ПЕРЕХВАТА ФОКУСА",
    tabPrice: "Прайс-чек",
    tabRegex: "Regex",
    tabMods: "Моды",
    tabTrade: "Трейд",
    previewItemSub: "Ур. 82 • Физический и стихийный DPS • RU / EN",
    previewCompareDelta: "+50.0 DPS к вашему",
    previewCompareMatch: "★ 2 общих мода",
    previewFloor: "Минимум",
    previewMedian: "Медиана",
    previewListed: "Бережёт квоту",
    previewRegexHint: "Авто-вставка в поиск PoE 2 (Ctrl+F → Ctrl+V)",
    previewPrefixes: "Префиксы (2/3)",
    previewSuffixes: "Суффиксы (2/3)",
    previewWhisperAge: "только что",
    metricRamVal: "~25–50 МБ",
    metricRamLabel: "Потребление RAM против 150–350+ МБ у Electron-оверлеев",
    metricBloatVal: "Без лишнего",
    metricBloatLabel: "Один портативный .exe — без Overwolf, Chromium и рекламы",
    metricLangVal: "RU + EN",
    metricLangLabel: "Нативный парсинг, база модов и regex для русского и английского клиентов",
    metricToSVal: "По правилам",
    metricToSLabel: "Только буфер обмена и Client.txt, строго 1 клик = 1 действие",
    featuresTitle: "Всё нужное в одном лёгком оверлее",
    featuresSub:
      "Спроектирован под реальные задачи игроков в Path of Exile 2, чтобы не сворачивать игру в пять вкладок браузера.",
    feat1Title: "Прайс-чекер и сравнение лотов",
    feat1Desc:
      "Цены с poe.ninja плюс лоты Trade2 (10 за запрос + кнопка Load +10). Кликните по любому лоту, чтобы открыть карточку вещи и увидеть дельту DPS, защиты и iLvl против вашей.",
    feat2Title: "Защита от rate limit",
    feat2Desc:
      "Сохранение счётчика лимитов на диск, кэш запросов на 45 с, дебаунс автопоиска и опциональный ручной режим для защиты от 10-минутных банов API GGG.",
    feat3Title: "Встроенный Regex (RU и EN)",
    feat3Desc:
      "Компактные регулярные выражения для карт, торговцев, плиток, реликвий и экипировки с лимитом 250 символов, ёфикацией (е/ё), пресетами и вставкой в 1 клик.",
    feat4Title: "Офлайн-база модов (Mod DB)",
    feat4Desc:
      "Просмотр префиксов и суффиксов для любой базы без интернета — фильтр тиров по ilvl, веса роллов, шансы и подсветка уже занятых групп при крафте.",
    feat5Title: "Трейд-ассистент (Client.txt)",
    feat5Desc:
      "Читает Client.txt по смещению без перечитывания файла, показывает сделки в мини-виджете, отмечает вход покупателя в убежище и шлёт /invite, /tradewith, /kick в 1 клик.",
    feat6Title: "Нативное окно, темы и апдейтер",
    feat6Desc:
      "Не крадёт фокус поверх Windowed Fullscreen, 3 темы оформления, переназначение хоткеев на лету и встроенная проверка релизов на GitHub.",
    howTitle: "Как PoQoL работает на практике",
    howSub:
      "Не требует авторизации, не лезет в память игры и готов к работе меньше чем за минуту после скачивания.",
    step1Title: "Скачайте и запустите",
    step1Desc:
      "Скачайте poqol.exe и запустите PoE 2 в режиме Windowed Fullscreen или Windowed. Оверлей работает в трее (~25–50 МБ RAM) и сам скрывается вне игры.",
    step2Title: "Проверяйте цену (Ctrl+D)",
    step2Desc:
      "Наведите на предмет и нажмите Ctrl+D. PoQoL разберёт текст, посчитает Q20, покажет цену poe.ninja / Trade2 и откроет мини-карточку чужого лота по клику для сравнения с вашим.",
    step3Title: "Крафтите и ищите (Ctrl+Shift+F)",
    step3Desc:
      "Откройте Mod Pool для проверки весов и тиров по ilvl, отправьте нужные моды в Regex и вставьте готовую строку в поиск сундука или торговца одним кликом.",
    step4Title: "Торгуйте безопасно",
    step4Desc:
      "При входящем шёпоте на RU или EN появляется компактная панель со статусом покупателя в убежище и 1-клик макросами (/invite, /tradewith, /kick, быстрый ответ).",
    compareTitle: "Сравнение с другими оверлеями",
    compareSub:
      "Написан с нуля на Rust, чтобы не жертвовать FPS, оперативной памятью и полноценной русской локализацией.",
    cmpColFeature: "Возможность",
    cmpColPoqol: "PoQoL (Rust + Slint)",
    cmpColAlt: "Аналоги на Electron / Overwolf",
    cmpRow1Name: "Память в фоне",
    cmpRow1Poqol: "~25–50 МБ RAM, нативный бинарник",
    cmpRow1Alt: "150–350+ МБ RAM (встроенный браузерный движок)",
    cmpRow2Name: "Распространение",
    cmpRow2Poqol: "Один файл poqol.exe без установщика, служб и рекламы",
    cmpRow2Alt: "Крупные установщики, Overwolf или фоновые агенты",
    cmpRow3Name: "Поддержка RU и EN",
    cmpRow3Poqol: "Нативный парсинг, база модов и regex для RU/EN",
    cmpRow3Alt: "Обычно фокус на EN или частичный перевод",
    cmpRow4Name: "Сравнение лотов",
    cmpRow4Poqol: "Карточка чужой вещи с модами и дельтами по клику",
    cmpRow4Alt: "Просто список цен или переход во внешний браузер",
    cmpRow5Name: "Защита от rate limit",
    cmpRow5Poqol: "Сохранение лимитов на диск, кэш 45 с, пачки +10",
    cmpRow5Alt: "Сброс счётчика при перезапуске и тяжёлые запросы",
    cmpRow6Name: "Regex и Mod DB",
    cmpRow6Poqol: "Встроены прямо в оверлей (работают офлайн)",
    cmpRow6Alt: "Нужны отдельные сайты в браузере (poe2db / regex)",
    dlSectionTitle: "Скачать PoQoL для Windows",
    dlSectionSub: "Готовый портативный .exe — скачайте и запустите из любой папки без установки.",
    dlPanelHeading: "Портативная сборка Windows",
    req1: "<strong>ОС:</strong> Windows 10 или Windows 11 (x64)",
    req2: "<strong>Режим экрана в игре:</strong> <strong>Windowed Fullscreen</strong> или <strong>Windowed</strong> (эксклюзивный fullscreen блокирует оверлеи)",
    reqSafe: "<strong>Правила GGG:</strong> Только буфер обмена и чтение <code>Client.txt</code>, без доступа к памяти",
    panelDownloadBtn: "Скачать poqol.exe",
    shaLinkText: "Контрольная сумма SHA-256 ↗",
    hotkeysHeading: "Горячие клавиши и сборка из кода",
    hkPrice: "Прайс-чек предмета",
    hkRegex: "Regex-генератор",
    hkToggle: "Показать / скрыть",
    hkClick: "Клик сквозь окно",
    copyBtn: "Копировать",
    copiedBtn: "Скопировано!",
    stackNote:
      "Стек: <strong>Rust 2024</strong> + <strong>Slint</strong> (<code>winit</code>, <code>windows-rs</code>, <code>tokio</code>, <code>reqwest</code>, <code>winnow</code>, <code>notify</code>).",
    creditsTitle: "Автор и вдохновение",
    creditsSub:
      "Создан и поддерживается MixailStormRage при вдохновении open-source инструментами сообщества Path of Exile 2.",
    credit1Desc: "Идеи UX прайс-чекера и сценариев оверлея",
    credit2Desc: "Логика русской генерации regex-фильтров",
    credit3Desc: "Структура пулов модификаторов и крафта",
    footerLicense: "Лицензия GNU GPL-3.0",
    footerDisclaimer:
      "Path of Quality of Life (PoQoL) — фанатская open-source утилита и не связана с Grinding Gear Games.",
  },
};

let currentLang = "en";

function detectInitialLang() {
  const saved = localStorage.getItem("poqol-lang");
  if (saved === "ru" || saved === "en") return saved;
  return navigator.language && navigator.language.toLowerCase().startsWith("ru") ? "ru" : "en";
}

function applyReleaseLinksAndMeta() {
  const dict = translations[currentLang] || translations.en;
  const verText = activeRelease.version || activeRelease.tag;
  const mb = (activeRelease.sizeBytes / (1024 * 1024)).toFixed(1);

  document.querySelectorAll("[data-download-zip]").forEach((el) => {
    el.href = activeRelease.zipUrl;
    if (activeRelease.assetName) {
      el.setAttribute("download", activeRelease.assetName);
    }
  });

  const releasesBtn = document.getElementById("releases-btn");
  if (releasesBtn && activeRelease.releaseUrl) {
    releasesBtn.href = activeRelease.releaseUrl;
  }

  const shaLink = document.getElementById("sha-link");
  if (shaLink && activeRelease.shaUrl) {
    shaLink.href = activeRelease.shaUrl;
  }

  const heroPill = document.getElementById("hero-version-pill");
  if (heroPill) heroPill.textContent = verText;

  const panelPill = document.getElementById("panel-version-pill");
  if (panelPill) panelPill.textContent = verText;

  const statusEl = document.getElementById("release-status");
  if (statusEl) {
    statusEl.textContent = `${dict.releaseLatestPrefix} ${verText}`;
  }

  const sizeEl = document.getElementById("release-size");
  if (sizeEl && activeRelease.sizeBytes > 0) {
    const unit = currentLang === "ru" ? "МБ" : "MB";
    const prefix = activeRelease.isExe ? dict.releaseExePrefix : dict.releaseSizePrefix;
    sizeEl.textContent = `${prefix} ~${mb} ${unit}`;
  }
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
  applyReleaseLinksAndMeta();
}

async function fetchLatestRelease() {
  try {
    const res = await fetch(
      "https://api.github.com/repos/MixailStormRage/POQOL/releases?per_page=10",
      {
        headers: { Accept: "application/vnd.github+json" },
      }
    );
    if (!res.ok) return;
    const releases = await res.json();
    if (!Array.isArray(releases)) return;

    const latest = releases.find(
      (r) =>
        !r.draft &&
        Array.isArray(r.assets) &&
        r.assets.some(
          (a) => !a.name.endsWith(".sha256") && (a.name.endsWith(".exe") || a.name.endsWith(".zip"))
        )
    );
    if (!latest) return;

    const downloadAsset =
      latest.assets.find((a) => a.name.endsWith(".exe") && !a.name.endsWith(".sha256")) ||
      latest.assets.find((a) => a.name.endsWith(".zip") && !a.name.endsWith(".sha256"));
    if (!downloadAsset) return;

    const shaAsset =
      latest.assets.find((a) => a.name === `${downloadAsset.name}.sha256`) ||
      latest.assets.find((a) => a.name.endsWith(".sha256"));

    activeRelease = {
      version: latest.name || latest.tag_name,
      tag: latest.tag_name,
      assetName: downloadAsset.name,
      isExe: downloadAsset.name.endsWith(".exe"),
      zipUrl: downloadAsset.browser_download_url,
      shaUrl: shaAsset ? shaAsset.browser_download_url : fallbackRelease.shaUrl,
      releaseUrl: latest.html_url || fallbackRelease.releaseUrl,
      sizeBytes: downloadAsset.size || fallbackRelease.sizeBytes,
    };
    applyReleaseLinksAndMeta();
  } catch {
    // Graceful fallback to embedded release metadata when offline or API-limited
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
