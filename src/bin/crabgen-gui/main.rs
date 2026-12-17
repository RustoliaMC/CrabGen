//! Native desktop launcher for `CrabGen`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> crabgen_gui::Result {
    crabgen_gui::run()
}
