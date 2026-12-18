//! ShapeCraft desktop app.
//!
//! Flags: `--control PORT` (JSON-lines control channel on 127.0.0.1), `--open DIR`, `--new`,
//! `--projects DIR` (where projects live; default ~/Documents/ShapeCraft, or $SHAPECRAFT_PROJECTS),
//! `--graphics auto|vulkan|metal|dx12|cpu|opengl` (this run only, over Preferences ▸ ShapeCraft ▸ Graphics),
//! `--serve [ADDR:]PORT` (no window: serve ShapeCraft to browsers on the network, for a server, VM or container; the
//! pairing key is $SHAPECRAFT_KEY, else the one in Preferences ▸ Tablet, else a new one, printed with the address).

// No console window beside the app on Windows; debug builds keep it for their logs.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod linux;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use shapecraft_ui::settings::Settings;
use shapecraft_ui::{Options, ShapeCraftApp, crash_log, graphics, system_theme, window_chrome};

fn main() -> anyhow::Result<()> {
    let result = run();
    // A measurement left running past its budget would crash the normal way out (OCCT's statics go first).
    shapecraft_kernels::finish_process(i32::from(result.is_err()));
    result
}

fn run() -> anyhow::Result<()> {
    crash_log::install();
    settle_graphics_on_exit();
    shapecraft_ui::app_log::install();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    // The geometry kernel: --kernel (or SHAPECRAFT_KERNEL), else Preferences ▸ Advanced. The pure-Rust one is in
    // testing, so unless --projects says otherwise it gets a projects folder of its own and never touches real work.
    let settings_file = Settings::default_path();
    let saved = settings_file.as_deref().map(Settings::load).unwrap_or_default();
    let from_prefs = (!args.iter().any(|a| a == "--kernel" || a.starts_with("--kernel=")) && std::env::var("SHAPECRAFT_KERNEL").is_err())
        .then(|| saved.kernel.clone());
    let kernel = match from_prefs {
        Some(name) => shapecraft_kernels::make(&name).or_else(|_| shapecraft_kernels::make(shapecraft_kernels::names()[0])),
        None => shapecraft_kernels::chosen(&args),
    }
    .map_err(anyhow::Error::msg)?;
    let trial = kernel.name() != shapecraft_kernels::names()[0];
    let projects_root = value("--projects").map(PathBuf::from).unwrap_or_else(|| {
        let root = Options::default_root();
        if trial {
            root.with_file_name(format!("ShapeCraft ({} kernel)", kernel.name().to_uppercase().replace("RUST", "Rust")))
        } else {
            root
        }
    });
    let opts = Options {
        projects_root,
        control_port: value("--control").and_then(|p| p.parse().ok()),
        open: value("--open").map(PathBuf::from),
        new_project: args.iter().any(|a| a == "--new"),
        native_menu: true,
        settings_file,
        hosted: false,
    };
    if let Some(i) = args.iter().position(|a| a == "--serve") {
        let spec = args.get(i + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default();
        return serve(&spec, opts, &saved, kernel);
    }
    // Files to open: Windows and Linux pass a double-clicked file as an argument; macOS sends it as an event.
    let openable = |a: &&String| {
        let p = Path::new(a.as_str());
        p.is_file()
            && p.extension().and_then(|e| e.to_str()).is_some_and(|e| shapecraft_ui::OPENS.iter().any(|k| k.eq_ignore_ascii_case(e)))
    };
    shapecraft_ui::open_files(args.iter().filter(openable).map(PathBuf::from).collect());
    #[cfg(target_os = "macos")]
    shapecraft_ui::set_opened_files(winit::platform::macos::take_opened_files);
    let flag = value("--graphics");
    let forced = flag.as_deref().and_then(graphics::parse).map(str::to_string);
    if let (Some(f), None) = (&flag, &forced) {
        graphics::unknown_flag(f);
    }
    let choice = forced.clone().unwrap_or(saved.graphics);
    let viewport = egui::ViewportBuilder::default()
        .with_title("ShapeCraft")
        .with_inner_size([1600.0, 1000.0])
        .with_min_inner_size([1000.0, 640.0])
        // Our own title bar, drawn under the window buttons.
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false)
        // Linux desktops match a window to its launcher and icon by this.
        .with_app_id("shapecraft")
        .with_decorations(!window_chrome::OWN_FRAME);
    let viewport = match icon() {
        Some(icon) => viewport.with_icon(icon),
        None => viewport,
    };
    // The menus' address for the desktop's global menu, before the window opens.
    #[cfg(target_os = "linux")]
    linux::announce_menus();
    let run = |pass: &[&'static str], opts: Options| {
        let wgpu_options = graphics::configuration(&choice, &saved.gpu, pass);
        let native = eframe::NativeOptions { viewport: viewport.clone(), wgpu_options, ..Default::default() };
        let kernel = kernel.clone();
        eframe::run_native(
            "ShapeCraft",
            native,
            Box::new(move |cc| {
                system_theme::watch(&cc.egui_ctx);
                let app = ShapeCraftApp::new(kernel, opts, &cc.egui_ctx);
                #[cfg(target_os = "linux")]
                let app = linux::Desktop::new(app);
                #[cfg(target_os = "macos")]
                let app = MacApp(app);
                Ok(Box::new(app))
            }),
        )
    };
    // A path that can't start must not lock anyone out of the app that could change it.
    let mut first_failure = None;
    for pass in graphics::launch_passes(&choice, forced.is_some()) {
        let result = run(&pass, opts.clone());
        // Back here on its own, so whatever this path did, it didn't take the process down.
        graphics::settled();
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                // Without a window system no pass can run, and a second try would only report that it was the second.
                let no_windows = matches!(e, eframe::Error::WinitEventLoop(_));
                first_failure.get_or_insert(e);
                if no_windows {
                    break;
                }
            }
        }
    }
    let reason = first_failure.map_or_else(|| "no graphics path to try".to_string(), |e| e.to_string());
    graphics::report_failure(&reason);
    Err(anyhow::anyhow!(reason))
}

/// Any orderly end of the process counts as the graphics path having settled. On a Mac, Quit from the Dock, a log out or an
/// update calls `exit()` from inside the event loop, so `run_native` never returns; a quit in the first seconds then
/// looked like a driver crash, and Metal, the only path that draws there, was skipped from then on (#111). A crash in
/// native code runs no exit handlers, so it still leaves the marker behind.
#[cfg(unix)]
fn settle_graphics_on_exit() {
    unsafe extern "C" {
        fn atexit(callback: extern "C" fn()) -> std::ffi::c_int;
    }
    extern "C" fn on_exit() {
        graphics::settled();
    }
    // SAFETY: `atexit` only stores the function pointer; `on_exit` removes a file and never unwinds.
    unsafe {
        atexit(on_exit);
    }
}

#[cfg(not(unix))]
fn settle_graphics_on_exit() {}

/// The app on a Mac, which ends the process as soon as its own way out (saving, the last backup) is done (#113). After
/// that the window system tears the window down, and on newer macOS that teardown raises an Objective-C exception
/// (removing a theme observer that is already gone), so every Quit left a crash report behind.
#[cfg(target_os = "macos")]
struct MacApp(ShapeCraftApp);

#[cfg(target_os = "macos")]
impl eframe::App for MacApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.0.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.0.ui(ui, frame);
    }

    fn on_exit(&mut self) {
        self.0.on_exit();
        // The exit handlers still run (the graphics path counts as settled); OCCT's statics are spared if a measurement
        // is still going.
        shapecraft_kernels::finish_process(0);
        std::process::exit(0);
    }
}

/// Runs only the tablet host, with no window, until the process is stopped.
fn serve(spec: &str, opts: Options, saved: &Settings, kernel: Arc<dyn shapecraft_kernel::Kernel>) -> anyhow::Result<()> {
    use shapecraft_ui::tablet;
    let port = if saved.tablet_port == 0 { tablet::DEFAULT_PORT } else { saved.tablet_port };
    let addr: std::net::SocketAddr = if spec.is_empty() {
        ([0, 0, 0, 0], port).into()
    } else if let Ok(p) = spec.parse::<u16>() {
        ([0, 0, 0, 0], p).into()
    } else {
        spec.parse().map_err(|_| anyhow::anyhow!("--serve takes a port (8780) or an address and port (0.0.0.0:8780)"))?
    };
    let key = std::env::var("SHAPECRAFT_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .or_else(|| (!saved.tablet_key.is_empty()).then(|| saved.tablet_key.clone()))
        .unwrap_or_else(tablet::new_token);
    let host = tablet::Host::start(addr, key, kernel, opts)?;
    println!("ShapeCraft is serving on port {}. Open this in a browser on the same network:", host.port);
    for url in tablet::status().map(|s| s.urls).unwrap_or_default() {
        println!("  {url}");
    }
    host.wait();
    Ok(())
}

/// The app icon (assets/icon). macOS gets the variant drawn on Apple's icon grid, so it sits right in the Dock.
fn icon() -> Option<egui::IconData> {
    #[cfg(target_os = "macos")]
    let bytes: &[u8] = include_bytes!("../../../assets/icon/png/shapecraft-mac-512.png");
    #[cfg(not(target_os = "macos"))]
    let bytes: &[u8] = include_bytes!("../../../assets/icon/png/shapecraft-256.png");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgba).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None;
    }
    rgba.truncate(info.buffer_size());
    Some(egui::IconData { rgba, width: info.width, height: info.height })
}
