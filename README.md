<div align="center">
  <img src="docs/favicon.svg" alt="PoQoL emblem" width="72" height="72" />
  <h1>Path of Quality of Life (PoQoL)</h1>
  <p><strong>A fast, lightweight native Path of Exile 2 overlay written in Rust &amp; Slint.</strong></p>

  <p>
    <a href="README.md">English</a> • <a href="README.ru.md"><strong>Русский</strong></a>
  </p>

  <p>
    <a href="https://github.com/MixailStormRage/POQOL/releases"><img src="https://img.shields.io/github/v/release/MixailStormRage/POQOL?include_prereleases&label=Release&color=d4b26f&style=flat-square" alt="Latest Release" /></a>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-2b3b4e?style=flat-square" alt="Windows 10/11 x64" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-556b49?style=flat-square" alt="GPL-3.0 License" /></a>
    <a href="https://poqol.msrfoundry.ru/"><img src="https://img.shields.io/badge/Website-poqol.msrfoundry.ru-8c6d3b?style=flat-square" alt="Website" /></a>
  </p>

  <p>
    <a href="https://poqol.msrfoundry.ru/"><strong>🌐 Website</strong></a> ·
    <a href="https://github.com/MixailStormRage/POQOL/releases/latest"><strong>⬇️ Download Latest</strong></a> ·
    <a href="https://github.com/MixailStormRage/POQOL/releases"><strong>📦 All Releases</strong></a> ·
    <a href="https://github.com/MixailStormRage/POQOL/issues"><strong>🐛 Issues &amp; Feedback</strong></a>
  </p>
</div>

---

**PoQoL** is built for Path of Exile 2 players who want price checks, regex generation, crafting mod pools, and trade whisper macros in a single **portable `.exe`** — without background Chromium browsers, Electron overhead, Overwolf installers, telemetry, or ads.

## Why PoQoL? (vs. Alternatives)

| Feature | PoQoL (Rust + Slint) | Electron / Overwolf Overlays |
| :--- | :--- | :--- |
| **Memory Footprint** | **~25–50 MB RAM** (native UI + static binary) | 150–350+ MB RAM (bundled Chromium / Overwolf runtime) |
| **Installation** | **Single portable `.exe`** — extract and run | Heavy installers, background services, or ad-supported clients |
| **Client Language Support** | **Native EN & RU** item parsing, mod pools, and regex | Often English-only or partial machine-translated overlays |
| **Price Check & Item Compare** | `poe.ninja/poe2` + Trade2 + **floating listing comparison card** | Often opens external browser or lacks direct stat deltas |
| **Rate-Limit Protection** | **Persistent `rate_limit_state.json`**, 45s query cache, `Load +10` pagination, cooldown timer | Easy to trigger 10-minute GGG API bans on rapid `Ctrl+D` checks |
| **Crafting & Stash Regex** | Built-in **Regex Generator** (EN/RU, 250-char limit) + **Offline Mod DB** | Separate websites in a browser (`alt-tab` required) |
| **Open Source & Privacy** | **100% GPL-3.0 open source**, zero telemetry, zero ads | Proprietary launchers or closed analytics modules |

---

## How It Works (Quick Start)

1. **Download & Extract:** Grab the latest portable archive `poqol-*-windows-x64.zip` from the [**Website**](https://poqol.msrfoundry.ru/) or [**GitHub Releases**](https://github.com/MixailStormRage/POQOL/releases) and extract `poqol.exe` into any folder.
2. **Display Mode:** Run **Path of Exile 2** in **Windowed Fullscreen** or **Windowed** mode *(exclusive fullscreen on Windows blocks third-party overlays)*.
3. **Launch `poqol.exe`:** Hover any item in-game and press **`Ctrl+D`** — the no-activate overlay reads the copied item text via clipboard and displays live pricing without stealing game focus.

### Default Global Hotkeys

All shortcuts can be customized and rebound live in **Settings**:

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+D` | **Price Check** the item under your cursor |
| `Ctrl+Shift+F` | Open the built-in **Regex Generator** |
| `Shift+Space` | Show / hide the overlay window |
| `Ctrl+Shift+T` | Toggle **Click-Through** mode |

---

## Walkthrough of Tabs

* **Price Check:** Shows `poe.ninja/poe2` instant unit/stack pricing for exchange items alongside live **Trade2** listings (`10` per batch + **`Load +10`** pagination up to 40 results without re-spending `Search` quota). Click any mod to toggle filters or adjust `min`/`max`, and **click any listed item** on the right to open a floating **PoE 2 comparison card** showing exact DPS / Defence / `iLvl` deltas against your item and highlighting shared mods (`★`). Includes persistent rate-limit tracking, 45s query caching, and an optional **`Auto-Search Trade2 on Hotkey`** toggle.
* **Regex:** Generate compact EN or RU regular expressions for **Waystones**, **Vendor searches**, **Precursor Tablets**, **Relics**, **Gems**, and **Equipment**, with `AND / OR / MIXED` logic, automatic Russian yo-fication (`е`/`ё`), character counter against the in-game `250`-character cap, saved presets, and 1-click paste (`Ctrl+F` → `Ctrl+V`).
* **Mods / Craft (Offline Mod DB):** Built-in compressed modifier database covering prefixes, suffixes, item level gates (`ilvl`), roll weights, approximate roll probabilities, and blocked mod-group highlighting — works completely offline and integrates directly into the Regex builder.
* **Trade (`Client.txt` Assistant):** Auto-detects PoE 2 `Client.txt` (Standalone & Steam) and tails whispers in real time without re-reading the file. Displays incoming/outgoing trades in a pinned mini-widget and full Trade tab, tracks when buyers join/leave your hideout, and sends localized `/invite`, `/tradewith`, `/kick`, and quick replies via single click.
* **Settings & Updater:** Switch leagues, UI locale (`EN` / `RU`), overlay themes (**Obsidian Gold**, **Midnight Slate**, **Crimson Vaal**), focus auto-hide, click-through on start, `Auto-Search Trade2`, hotkey bindings, `Client.txt` path, and check/download updates directly from **GitHub Releases**.
* **Status:** Real-time diagnostic panel showing foreground game detection, elevation / UIPI checks, overlay HWND flags, and hotkey registration status.

---

## Fair Play & GGG ToS Compliance

PoQoL strictly respects Path of Exile 2 Terms of Service:
* **No memory reading or process injection** — items are inspected solely from standard in-game `Ctrl+C` clipboard output.
* **Read-only log tailing** — `Client.txt` is monitored incrementally by byte offset.
* **1 click = 1 action** — chat macro buttons send a single command/message per user click.

---

## Requirements & Building from Source

### Runtime Requirements
* **OS:** Windows 10 or Windows 11 (x64)
* **Game Mode:** **Windowed Fullscreen** or **Windowed**

### Build from Source (Rust `1.95+`)
```bash
git clone https://github.com/MixailStormRage/POQOL.git
cd POQOL
cargo run --release
```

---

## Credits & License

* **Author & Maintainer:** [MixailStormRage](https://github.com/MixailStormRage)
* **Inspired by PoE 2 Community Tools:**
  * [Exiled Exchange 2](https://kvan7.github.io/Exiled-Exchange-2/) — overlay ergonomics and price-checking workflow
  * [poe2-regex-ru](https://vudirvp-sketch.github.io/poe2-regex-ru) — Russian regex generation logic and localization patterns
  * [PoE2DB](https://poe2db.tw/) — modifier pool structure reference

Distributed under the **GNU General Public License v3.0 (GPL-3.0)** — see [LICENSE](LICENSE).

*Path of Quality of Life (PoQoL) is an independent fan-made utility and is not affiliated with Grinding Gear Games.*
