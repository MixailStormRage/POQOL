# Path of Quality of Life (PoQoL)

[English](README.md) | [Русский](README.ru.md)

A lightweight, native **Path of Exile 2** overlay built with **Rust** and **Slint**.  
Designed as a fast, low-memory alternative to Electron and Overwolf overlays—no background browser engines, no bloat.

> [!NOTE]
> This project is currently a work in progress (WIP) and is distributed as free, open-source software under **GPL-3.0**.

---

## Features

* **Price Checker (Trade API):** Instant price checks for the item under your cursor via hotkey, with customizable mod filters and min/max value ranges.
* **EN & RU Client Support:** Accurate item and modifier parsing for both English and Russian game clients.
* **Built-in Regex Generator:** Generate compact regular expressions for stash tabs, waystones, vendors, and crafting bases—respecting in-game character limits with one-click auto-paste (`Ctrl+F` → `Ctrl+V`).
* **Modifier Pool Viewer (Craft / Mod DB):** Browse available prefixes and suffixes for any item base, filter tiers by `ilvl`, inspect roll weights, and highlight blocked mod groups.
* **Trade Assistant (`Client.txt`):** Real-time notifications for incoming trade whispers with quick macro buttons (`/invite`, `/tradewith`, `/kick`).

---

## Why Rust + Slint?

* **Minimal Footprint:** ~25–50 MB RAM in the background instead of 150–300+ MB used by Chromium/Electron-based tools.
* **Instant Response:** Native GPU-accelerated UI without IPC or JSON serialization overhead.
* **Modular Architecture:** Core logic (item parser, Trade API client, regex engine, mod database) is split into clean, testable Rust crates.

---

## Requirements

* **OS:** Windows 10 / 11 (x64)
* **Game Display Mode:** **Windowed Fullscreen** or **Windowed** (exclusive fullscreen in Windows blocks third-party overlays).

---

## Tech Stack

* **Language:** Rust (Cargo Workspace)
* **UI:** [Slint](https://slint.dev/) (`winit` backend)
* **Windows Integration:** `windows-rs`, `global-hotkey`, `arboard`, `enigo`
* **Async & Networking:** `tokio`, `reqwest`, `serde`
* **Parsing & File Watching:** `winnow`, `notify`

## Authors & Acknowledgments

* **Author & Maintainer:** [MixailStormRage](https://github.com/MixailStormRage)
* **Contributors:**
  * **Antigravity** (Google DeepMind AI Assistant) — architecture planning, documentation & Rust/Slint guidance
  * [All Contributors](../../graphs/contributors)

Inspired by community tools for Path of Exile 2:
* [Exiled Exchange 2](https://kvan7.github.io/Exiled-Exchange-2/) — overlay workflow & price-checking UX
* [poe2-regex-ru](https://vudirvp-sketch.github.io/poe2-regex-ru) — Russian regex generation logic & localization ideas
* [PoE2DB](https://poe2db.tw/) — modifier pool structure reference

---

## Building from Source

```bash
# Make sure you have an up-to-date Rust toolchain installed (rustup)
git clone https://github.com/<your-username>/path-of-quality-of-life.git
cd path-of-quality-of-life
cargo run --release
```

---

## License

This project is licensed under the **GNU General Public License v3.0 (GPL-3.0)** — see the [LICENSE](LICENSE) file for details.

---

*Path of Quality of Life is a fan-made utility and is not affiliated with Grinding Gear Games.*
