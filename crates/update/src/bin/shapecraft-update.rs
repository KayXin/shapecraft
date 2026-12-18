//! ShapeCraft's update helper: `shapecraft-update <plan.json>`. ShapeCraft starts it right before it closes; it waits,
//! puts the downloaded update in place and starts ShapeCraft again (crates/update/src/helper.rs).

// No console window on Windows: it runs while nobody watches, and says what happened in update.log.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    let Some(plan) = std::env::args_os().nth(1) else {
        eprintln!("usage: shapecraft-update <plan.json> (ShapeCraft starts it when it installs an update)");
        std::process::exit(2);
    };
    std::process::exit(shapecraft_update::helper::main_with(std::path::Path::new(&plan)));
}
