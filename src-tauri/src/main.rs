//! Binary entry point for the Ideal Goggles desktop application.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    ideal_goggles_desktop_lib::run();
}
