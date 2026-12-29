//! Desktop entry. Native startup and services are selected at compile time.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(any(target_os = "macos", windows)))]
compile_error!(
    "The desktop target supports macOS and Windows. Use -p snaprust-core for portable builds."
);

mod app;
mod capture;
mod events;
mod frame;
mod output;
mod paint;
mod platform;
mod ui;
use snaprust_core::selection;

fn main() {
    platform::run();
}
