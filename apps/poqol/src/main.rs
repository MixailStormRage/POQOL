#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Context;
use core_types::AppConfig;
use slint::ComponentHandle;
use tracing::info;
use tracing_subscriber::EnvFilter;

mod ui {
    #![allow(clippy::all, clippy::todo, missing_debug_implementations)]
    slint::include_modules!();
}

use ui::AppWindow;

fn init_tracing() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,poqol=debug"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .init();
}

fn main() -> anyhow::Result<()> {
    init_tracing();

    let config = AppConfig::default();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        league = %config.league,
        locale = config.locale.code(),
        "Starting Path of Quality of Life (PoQoL)"
    );

    let window = AppWindow::new().context("failed to initialize Slint AppWindow")?;
    window.set_app_version(env!("CARGO_PKG_VERSION").into());

    let weak_window = window.as_weak();
    window.on_close_requested(move || {
        if let Some(win) = weak_window.upgrade()
            && let Err(err) = win.hide()
        {
            tracing::error!(error = %err, "failed to hide window");
        }
    });

    window.run().context("Slint event loop exited with error")?;
    Ok(())
}
