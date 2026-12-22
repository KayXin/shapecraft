//! Tablet access: ShapeCraft in a browser on the same network (iPad Safari first, then Chromium).
//!
//! A second copy of the app runs offscreen on a thread of its own, with a GPU device that has no window. A small page
//! (`client.html`) shows its frames and sends pen, touch, mouse and key input back over a WebSocket:
//! - frames: only the 64 px tiles that changed are sent. They go out as JPEG while things move, then as PNG once the
//!   screen has been still for a moment, so text ends up exact at the tablet's own pixel density;
//! - input: the pencil is a precise mouse that hovers; fingers turn, pan and pinch the view, tap to pick, two- and
//!   three-finger taps undo and redo, and a long press is a right-click (see `touch`).
//!
//! Preferences ▸ Tablet turns it on from the desktop app; `shapecraft --serve` runs it with no window at all (a
//! server, a VM, an LXC container). The page needs the pairing key from the link (or the QR code), kept afterwards
//! in a cookie and in the home-screen web app's start address.

mod frames;
mod http;
mod native;
mod session;
mod touch;

pub use native::{NativeTouch, Pointer, PointerPhase, PointerTool};

use std::cell::Cell;
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use shapecraft_kernel::Kernel;

use crate::Options;

/// The port asked for when nothing else is set (Preferences ▸ Tablet, `--serve`).
pub const DEFAULT_PORT: u16 = 8780;

thread_local! {
    static ON_TABLET: Cell<bool> = const { Cell::new(false) };
    /// A pen has touched or hovered this copy of the app (each tablet page has its own thread).
    static PEN_SEEN: Cell<bool> = const { Cell::new(false) };
    /// The pen was just lifted after a hold that opens the right-click menu.
    static MENU_HOLD: Cell<bool> = const { Cell::new(false) };
}

/// Whether a pen (Apple Pencil, a stylus) has been used here yet.
pub fn pen_seen() -> bool {
    PEN_SEEN.with(Cell::get)
}

pub(crate) fn mark_pen_seen() {
    PEN_SEEN.with(|c| c.set(true));
}

/// The app is on a touch screen of its own (Android): see `touch_ui`.
/// Preferences ▸ Tablet ▸ Pen: holding the pen still and letting go is a right-click (pens without a button).
static PEN_HOLD_MENU: AtomicBool = AtomicBool::new(true);
/// Held by the tests that hold a pen still: one of them turns the switch off, for all of them.
#[cfg(test)]
pub(crate) static PEN_HOLD_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn set_pen_hold_menu(on: bool) {
    PEN_HOLD_MENU.store(on, Ordering::Relaxed);
}

pub(crate) fn pen_hold_menu() -> bool {
    PEN_HOLD_MENU.load(Ordering::Relaxed)
}

pub(crate) fn set_menu_hold(on: bool) {
    MENU_HOLD.with(|c| c.set(on));
}

/// The click that just came is the pen let go after a hold, which asks for the menu: it opens or draws nothing itself.
pub(crate) fn menu_hold() -> bool {
    MENU_HOLD.with(Cell::get)
}

static TOUCH_SCREEN: AtomicBool = AtomicBool::new(false);
/// A hardware keyboard is attached (Android says so in its configuration).
static KEYBOARD: AtomicBool = AtomicBool::new(false);

/// Set once by an app that draws on a touch screen (Android).
pub fn set_touch_screen(on: bool) {
    TOUCH_SCREEN.store(on, Ordering::Relaxed);
}

/// A phone-sized screen: under 600 dp across its narrow side (#9).
static SMALL_SCREEN: AtomicBool = AtomicBool::new(false);

/// Set by an app that knows its screen is phone-sized (Android: smallest width under 600 dp).
pub fn set_small_screen(on: bool) {
    SMALL_SCREEN.store(on, Ordering::Relaxed);
}

/// A phone-sized touch screen: the Items panel starts folded away and, from the first run, the columns show
/// icons without labels, to keep the view clear.
pub fn small_screen() -> bool {
    touch_ui() && SMALL_SCREEN.load(Ordering::Relaxed)
}

/// A phone folded shut (the iPhone Duo's front screen) or held upright: fine for the projects screen, too small to
/// model on.
static FOLDED: AtomicBool = AtomicBool::new(false);

/// Set by an app that knows its screen just folded (or unfolded).
pub fn set_folded(on: bool) {
    FOLDED.store(on, Ordering::Relaxed);
}

/// Folded or upright on a phone (only on a touch screen): projects wait for the big screen.
pub fn folded() -> bool {
    touch_ui() && FOLDED.load(Ordering::Relaxed)
}

/// A phone that doesn't fold (an ordinary iPhone): upright is still the projects screen, but a project opens at once
/// and the app turns the phone on its side for it, instead of asking to open up.
static TURNS_TO_MODEL: AtomicBool = AtomicBool::new(false);

/// Set by an app on a phone that turns sideways for a project rather than unfolding.
pub fn set_turns_to_model(on: bool) {
    TURNS_TO_MODEL.store(on, Ordering::Relaxed);
}

/// A phone too small to model on (an ordinary iPhone): projects open to look at, turn and share, and editing waits
/// for a computer or a phone that opens up (the iPhone Duo).
static VIEW_ONLY: AtomicBool = AtomicBool::new(false);

/// Set by an app on a phone that only views projects.
pub fn set_view_only(on: bool) {
    VIEW_ONLY.store(on, Ordering::Relaxed);
}

/// Projects open read-only here: no tools, nothing that changes the model.
pub fn view_only() -> bool {
    touch_ui() && VIEW_ONLY.load(Ordering::Relaxed)
}

/// What a view-only phone says when something would change the model.
pub const VIEW_ONLY_NOTE: &str = "View only on this iPhone. Model on your computer or an iPhone Duo.";

/// Folded shut on a phone that opens up: a project waits until it's opened.
pub fn waits_to_unfold() -> bool {
    folded() && !TURNS_TO_MODEL.load(Ordering::Relaxed)
}

/// A corner of the screen the system keeps for itself (the iPhone Duo's clock, Wi-Fi and camera), in interface
/// points. The interface still draws under it; controls keep out.
static CORNER: Mutex<Option<egui::Rect>> = Mutex::new(None);

/// Set by an app that knows of a reserved corner (None when there's none, or it moved away on a turn).
pub fn set_reserved_corner(r: Option<egui::Rect>) {
    if let Ok(mut c) = CORNER.lock() {
        *c = r;
    }
}

/// Which of the regions a system keeps for itself, as (x, y, w, h) in a screen of `size`, is a phone's status corner: a
/// block narrow and short enough, touching the top or bottom and one side. The biggest comes first in `regions`. An
/// iPad (`pad`) has none: its status bar holds the date at one end and Wi-Fi and the battery at the other, so the
/// interface starts below all of it.
pub fn status_corner(pad: bool, size: (f32, f32), regions: &[(f32, f32, f32, f32)]) -> Option<(f32, f32, f32, f32)> {
    let (w, h) = size;
    // Folded shut (upright, 466 wide) the iPhone Duo's status block is 200 × 82 in the top right: a corner too.
    let narrow = if w > h { w / 3.0 } else { w / 2.0 };
    regions
        .iter()
        .copied()
        .filter(|_| !pad)
        .find(|&(x, y, rw, rh)| (y <= 1.0 || y + rh >= h - 1.0) && (x <= 1.0 || x + rw >= w - 1.0) && rw < narrow && rh < h / 4.0)
}

/// The reserved corner, if any (only on a touch screen).
pub fn reserved_corner() -> Option<egui::Rect> {
    if !touch_ui() {
        return None;
    }
    CORNER.lock().ok().and_then(|c| *c)
}

/// A sideways iPhone's status row: the top strip the clock sits in the middle of, which the app hands to the
/// interface (its corners are free) instead of insetting the whole top. Its height in interface points; things
/// centred at the top of the screen (cards, sheets) keep below it.
static STATUS_ROW: Mutex<f32> = Mutex::new(0.0);

/// Set by an app that gives its status row to the interface (0 when there's none).
pub fn set_status_row(h: f32) {
    if let Ok(mut c) = STATUS_ROW.lock() {
        *c = h;
    }
}

/// The status row's height (0 when there's none, and off touch screens).
pub fn status_row() -> f32 {
    if !touch_ui() {
        return 0.0;
    }
    STATUS_ROW.lock().map(|c| *c).unwrap_or(0.0)
}

/// The iPhone Duo's vertical bar (iOS 27.1): a column down one side holding the clock and Wi-Fi at its top, which
/// the projects screen fills with its own buttons. In interface points; the page still draws
/// under it.
static SIDE_BAR: Mutex<Option<egui::Rect>> = Mutex::new(None);

/// Set by an app whose system shows the vertical bar (None when it's off or folded away).
pub fn set_side_bar(r: Option<egui::Rect>) {
    if let Ok(mut c) = SIDE_BAR.lock() {
        *c = r;
    }
}

/// The vertical bar, if any (only on a touch screen).
pub fn side_bar() -> Option<egui::Rect> {
    if !touch_ui() {
        return None;
    }
    SIDE_BAR.lock().ok().and_then(|c| *c)
}

/// How far down controls along the right edge start: under a reserved corner at the top right, else `top`.
pub fn right_top(top: f32, right: f32) -> f32 {
    match reserved_corner() {
        Some(c) if c.right() >= right - 1.0 && c.top() <= top + 1.0 => top.max(c.bottom() + 6.0),
        _ => top,
    }
}

/// How far left controls along the top edge end: before a reserved corner at the top right, else `right`.
pub fn top_right(top: f32, right: f32) -> f32 {
    match reserved_corner() {
        Some(c) if c.right() >= right - 1.0 && c.top() <= top + 1.0 => right.min(c.left() - 4.0),
        _ => right,
    }
}

/// How far down controls along the left edge start: under a reserved corner at the top left, else `top`.
pub fn left_top(top: f32, left: f32) -> f32 {
    match reserved_corner() {
        Some(c) if c.left() <= left + 1.0 && c.top() <= top + 1.0 => top.max(c.bottom() + 6.0),
        _ => top,
    }
}

/// How far right controls along the top edge start: after a reserved corner at the top left, else `left`.
pub fn top_left(top: f32, left: f32) -> f32 {
    match reserved_corner() {
        Some(c) if c.left() <= left + 1.0 && c.top() <= top + 1.0 => left.max(c.right() + 4.0),
        _ => left,
    }
}

/// How far down controls along the left edge reach: above a reserved corner at the bottom left, else `bottom`.
pub fn left_bottom(bottom: f32, left: f32) -> f32 {
    match reserved_corner() {
        Some(c) if c.left() <= left + 1.0 && c.bottom() >= bottom - 1.0 => bottom.min(c.top() - 6.0),
        _ => bottom,
    }
}

/// How far down buttons may reach: above the home indicator's strip (the safe area's bottom on iOS), else `bottom`.
/// The view runs on under the strip, but a button there gets in the way of the swipe up to go home or switch apps;
/// Undo and Redo stay well up from the bottom edge on the iPhone Duo.
pub fn above_home_strip(ctx: &egui::Context, bottom: f32) -> f32 {
    let (screen, inset) = ctx.input(|i| (i.viewport_rect(), i.safe_area_insets().0.bottom));
    if inset > 0.0 && inset.is_finite() { bottom.min(screen.bottom() - inset) } else { bottom }
}

/// How far down controls along the right edge reach: above a reserved corner at the bottom right, else `bottom`.
pub fn right_bottom(bottom: f32, right: f32) -> f32 {
    match reserved_corner() {
        Some(c) if c.right() >= right - 1.0 && c.bottom() >= bottom - 1.0 => bottom.min(c.top() - 6.0),
        _ => bottom,
    }
}

/// Set when a hardware keyboard comes or goes.
pub fn set_keyboard(present: bool) {
    KEYBOARD.store(present, Ordering::Relaxed);
}

/// Touch is the main input (Android, or the tablet's copy): History starts closed, a tap on the project name renames
/// it, and shortcuts stay out of sight until a keyboard is attached.
pub fn touch_ui() -> bool {
    on_tablet() || TOUCH_SCREEN.load(Ordering::Relaxed)
}

/// This frame's click came from a finger. On a desktop's touch screen (a Linux or Windows convertible) egui-winit
/// sends the touch itself beside the pointer events it makes up from the first finger, so a tap can be told from a
/// mouse click and act as a tap does on a tablet (#110: a tap on a project card only picked it).
pub fn finger_tap(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Touch { phase: egui::TouchPhase::End, .. })))
}

/// Whether to show keyboard shortcuts beside tools and menu items: always with a mouse and keyboard, on a touch
/// screen only with a hardware keyboard.
pub fn shows_shortcuts() -> bool {
    !touch_ui() || KEYBOARD.load(Ordering::Relaxed)
}

/// This thread draws the tablet's copy of the app (no system menu bar, no window buttons, files through the page).
pub fn on_tablet() -> bool {
    ON_TABLET.with(Cell::get)
}

/// Tests: draw this thread as the tablet's copy (a touch screen), or not.
#[cfg(test)]
pub(crate) fn set_on_tablet_for_test(on: bool) {
    ON_TABLET.with(|t| t.set(on));
}

/// What Preferences ▸ Tablet shows about the running host.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub port: u16,
    /// Addresses to type or scan, with the pairing key: this computer's name first, then its network address.
    pub urls: Vec<String>,
    /// The browsers connected now (their user agents, shortened), one per device.
    pub clients: Vec<String>,
    /// Why the host stopped or couldn't start.
    pub error: Option<String>,
}

static STATUS: Mutex<Option<Status>> = Mutex::new(None);

/// The host's state as last reported (None: not running).
pub fn status() -> Option<Status> {
    STATUS.lock().ok().and_then(|s| s.clone())
}

fn set_status(f: impl FnOnce(&mut Status)) {
    if let Ok(mut s) = STATUS.lock()
        && let Some(s) = s.as_mut()
    {
        f(s);
    }
}

/// How many devices get a copy of the app each at once. One more ends the copy idle the longest.
const MAX_SESSIONS: usize = 4;

/// One device's copy of the app: its thread and the way to reach it.
struct Slot {
    to: Sender<session::ToSession>,
    thread: Option<JoinHandle<()>>,
    /// Shown in Preferences while a page is connected.
    agent: Option<String>,
    /// When a page last connected or left (the idle one longest goes first when there are too many).
    since: std::time::Instant,
}

/// What the connections and the drawing threads share.
pub(crate) struct Shared {
    stop: AtomicBool,
    token: String,
    /// Each device (the page's own id, kept in its storage) gets its own copy of the app.
    sessions: Mutex<Vec<(String, Slot)>>,
    kernel: Arc<dyn Kernel>,
    opts: Options,
    /// Files offered to the page for download, by the id in their address.
    downloads: Mutex<Vec<(String, std::path::PathBuf)>>,
    /// Where uploads and downloads are kept while the host runs.
    scratch: std::path::PathBuf,
}

impl Shared {
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Sends to a device's copy of the app, starting it first if `start` (a page connecting). The message comes back
    /// when there's none to send to (every copy has a page on it).
    fn to_session(self: &Arc<Self>, device: &str, msg: session::ToSession, start: bool) -> Result<(), session::ToSession> {
        let Ok(mut list) = self.sessions.lock() else { return Err(msg) };
        // Copies that ended (a panic, no GPU) make room.
        list.retain(|(_, s)| s.thread.as_ref().is_some_and(|t| !t.is_finished()));
        let msg = match list.iter().find(|(d, _)| d == device) {
            Some((_, slot)) => match slot.to.send(msg) {
                Ok(()) => return Ok(()),
                Err(e) => e.0,
            },
            None => msg,
        };
        if !start {
            return Err(msg);
        }
        list.retain(|(d, _)| d != device);
        if list.len() >= MAX_SESSIONS {
            // The copy with no page for the longest goes; it saves as the app does when it quits.
            let Some(k) = list.iter().enumerate().filter(|(_, (_, s))| s.agent.is_none()).min_by_key(|(_, (_, s))| s.since).map(|(k, _)| k)
            else {
                return Err(msg);
            };
            let (_, old) = list.remove(k);
            let _ = old.to.send(session::ToSession::End);
        }
        let (to, inbox) = std::sync::mpsc::channel();
        let _ = to.send(msg);
        let sh = self.clone();
        let id = device.to_string();
        let thread = std::thread::Builder::new().name("tablet-app".into()).spawn(move || {
            ON_TABLET.with(|t| t.set(true));
            // A failure here ends this device's copy, not the app that serves it.
            let (kernel, opts) = (sh.kernel.clone(), sh.opts.clone());
            let run = std::panic::AssertUnwindSafe(|| session::run(&sh, &id, inbox, kernel, opts));
            if std::panic::catch_unwind(run).is_err() {
                set_status(|s| s.error = Some("A tablet's copy of ShapeCraft stopped. Reload the page to start it again.".into()));
            }
            sh.connected(&id, None);
        });
        let Ok(thread) = thread else { return Ok(()) };
        list.push((device.to_string(), Slot { to, thread: Some(thread), agent: None, since: std::time::Instant::now() }));
        Ok(())
    }

    /// A device's page came (its agent) or went (None): Preferences lists the connected ones.
    fn connected(&self, device: &str, agent: Option<String>) {
        let Ok(mut list) = self.sessions.lock() else { return };
        if let Some((_, s)) = list.iter_mut().find(|(d, _)| d == device) {
            s.agent = agent;
            s.since = std::time::Instant::now();
        }
        let clients = list.iter().filter_map(|(_, s)| s.agent.clone()).collect();
        set_status(|s| s.clients = clients);
    }
}

/// A running host. Dropping it stops it.
pub struct Host {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    pub port: u16,
}

impl Host {
    /// Listens on `bind` and starts the tablet's copy of the app. `opts` are the desktop app's (same projects folder
    /// and preferences); the copy gets no control channel and no native menu.
    pub fn start(bind: SocketAddr, token: String, kernel: Arc<dyn Kernel>, opts: Options) -> std::io::Result<Host> {
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let scratch = std::env::temp_dir().join(format!("shapecraft-tablet-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&scratch);
        let opts = Options { control_port: None, native_menu: false, open: None, new_project: false, hosted: true, ..opts };
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            token: token.clone(),
            sessions: Mutex::new(Vec::new()),
            kernel,
            opts,
            downloads: Mutex::new(Vec::new()),
            scratch,
        });
        if let Ok(mut s) = STATUS.lock() {
            *s = Some(Status { port, urls: urls(bind, port, &token), clients: Vec::new(), error: None });
        }
        let mut threads = Vec::new();
        let sh = shared.clone();
        threads.push(std::thread::Builder::new().name("tablet-listen".into()).spawn(move || accept(&listener, &sh))?);
        Ok(Host { shared, threads, port })
    }

    /// Runs until the process ends (`--serve`).
    pub fn wait(mut self) {
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        // Each device's copy saves and ends (the listener is gone, so no new ones start).
        let copies: Vec<JoinHandle<()>> =
            self.shared.sessions.lock().map(|mut l| l.iter_mut().filter_map(|(_, s)| s.thread.take()).collect()).unwrap_or_default();
        for t in copies {
            let _ = t.join();
        }
        let _ = std::fs::remove_dir_all(&self.shared.scratch);
        if let Ok(mut s) = STATUS.lock() {
            *s = None;
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    while !shared.stopping() {
        match listener.accept() {
            Ok((stream, _)) => {
                let sh = shared.clone();
                let _ = std::thread::Builder::new().name("tablet-conn".into()).spawn(move || http::serve(stream, &sh));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(25)),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

/// A file name from elsewhere, made safe to write: no folders, nothing a file system minds.
pub fn safe_file_name(name: &str) -> String {
    http::safe_name(name)
}

/// A fresh pairing key: 12 characters a person can read off a screen if they have to (no 0/o, 1/l).
pub fn new_token() -> String {
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut seed = [0u8; 12];
    let from_os = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut seed));
    if from_os.is_err() {
        // Windows: the standard library's per-process random hash keys, mixed with the clock.
        use std::hash::{BuildHasher, Hasher};
        for (i, b) in seed.iter_mut().enumerate() {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_usize(i);
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
            *b = h.finish() as u8;
        }
    }
    seed.iter().map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char).collect()
}

/// The addresses a tablet can reach this host at, each with the key.
fn urls(bind: SocketAddr, port: u16, token: &str) -> Vec<String> {
    let hosts = if bind.ip().is_loopback() { vec!["localhost".to_string()] } else { lan_hosts(host_name(), lan_ip()) };
    hosts.into_iter().map(|h| format!("http://{h}:{port}/?k={token}")).collect()
}

/// The names to offer, best first (#110): `name.local` (multicast DNS answers it on every network: Bonjour on a Mac,
/// Avahi on Linux, Windows itself), then the address, then the bare name (only where the router's DNS knows it).
fn lan_hosts(name: Option<String>, ip: Option<String>) -> Vec<String> {
    let mut hosts = Vec::new();
    match name {
        Some(n) if !n.contains('.') => {
            hosts.push(format!("{n}.local"));
            hosts.extend(ip);
            hosts.push(n);
        }
        Some(n) => {
            hosts.push(n);
            hosts.extend(ip);
        }
        None => hosts.extend(ip),
    }
    hosts
}

/// This computer's network name, as `hostname` gives it.
fn host_name() -> Option<String> {
    let out = std::process::Command::new("hostname").output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    Some(name)
}

/// The address other devices on the network see: the one a datagram to a private address would leave from.
/// Nothing is sent.
fn lan_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("10.254.254.254:1").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

#[cfg(test)]
mod tests {
    /// #110: a finger's tap is told from a mouse click in the frame it ends.
    #[test]
    fn a_finger_tap_is_told_from_a_click() {
        let ctx = egui::Context::default();
        let at = egui::pos2(40.0, 40.0);
        let frame = |events: Vec<egui::Event>| {
            let mut tapped = false;
            let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| tapped = super::finger_tap(ui.ctx()));
            out.textures_delta.clear();
            tapped
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let touch = |phase| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: at, force: None };
        assert!(!frame(vec![egui::Event::PointerMoved(at), button(true)]));
        assert!(!frame(vec![button(false)]), "a mouse click");
        assert!(!frame(vec![touch(egui::TouchPhase::Start), egui::Event::PointerMoved(at), button(true)]), "still down");
        assert!(frame(vec![touch(egui::TouchPhase::End), button(false), egui::Event::PointerGone]), "a finger's tap");
    }

    use super::*;

    /// An iPad's date and its Wi-Fi and battery are blocks in both top corners. Taking one for a phone's status corner
    /// gave up the whole top inset, and the buttons at both ends went under the status bar.
    #[test]
    fn an_ipads_status_bar_is_no_corner_and_an_iphone_duos_is() {
        let ipad = [(0.0, 0.0, 170.0, 32.0), (1040.0, 0.0, 140.0, 32.0)];
        assert_eq!(status_corner(true, (1180.0, 820.0), &ipad), None);
        assert_eq!(status_corner(true, (820.0, 1180.0), &[(0.0, 0.0, 170.0, 32.0)]), None);
        let duo = (867.0, 0.0, 84.0, 124.0);
        assert_eq!(status_corner(false, (951.0, 669.0), &[duo, (880.0, 10.0, 20.0, 20.0)]), Some(duo));
        let folded = (266.0, 0.0, 200.0, 82.0);
        assert_eq!(status_corner(false, (466.0, 678.0), &[folded]), Some(folded));
        assert_eq!(status_corner(false, (951.0, 669.0), &[(0.0, 0.0, 951.0, 40.0)]), None, "a whole row is an inset");
    }

    #[test]
    fn tokens_are_readable_and_differ() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 12);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() && !"01lo".contains(c)));
        assert_ne!(a, b);
    }

    /// One HTTP GET, the status line back.
    fn get(port: u16, path: &str) -> String {
        use std::io::{Read, Write};
        let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) else { return String::new() };
        let _ = write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n");
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        String::from_utf8_lossy(&out).lines().next().unwrap_or("").to_string()
    }

    #[test]
    fn a_paired_page_gets_frames_and_an_unpaired_one_nothing() {
        let projects = std::env::temp_dir().join(format!("shapecraft-tablet-test-{}", std::process::id()));
        let opts = Options {
            projects_root: projects.clone(),
            control_port: None,
            open: None,
            new_project: false,
            native_menu: false,
            settings_file: None,
            hosted: false,
        };
        let kernel = Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let host = Host::start("127.0.0.1:0".parse().unwrap(), "testkey".into(), kernel, opts).unwrap();
        let port = host.port;
        assert!(get(port, "/").contains("403"), "no key, no page");
        assert!(get(port, "/?k=wrong").contains("403"));
        assert!(get(port, "/ws").contains("403"));
        assert!(get(port, "/?k=testkey").contains("200"));
        assert!(get(port, "/manifest.webmanifest?k=testkey").contains("200"));
        assert!(get(port, "/icon.png").contains("200"), "the home-screen icon needs no key");

        let stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        // (With every test drawing at once in software, as on CI, the first frame can take its time.)
        stream.set_read_timeout(Some(std::time::Duration::from_secs(120))).unwrap();
        let (mut ws, _) = tungstenite::client(format!("ws://127.0.0.1:{port}/ws?k=testkey"), stream).unwrap();
        ws.send(tungstenite::Message::text(r#"{"t":"hello","w":800,"h":600,"dpr":1}"#)).unwrap();
        // Without a graphics device (some CI machines) the copy says so instead of drawing.
        let frame = loop {
            match ws.read() {
                Ok(tungstenite::Message::Binary(b)) => break Some(b),
                Ok(_) => continue,
                Err(_) => break None,
            }
        };
        match frame {
            Some(b) => {
                assert_eq!(b[0], 1, "a frame message");
                let count = u16::from_le_bytes([b[5], b[6]]);
                assert!(count > 0, "the first frame covers the screen");
            }
            None => assert!(status().and_then(|s| s.error).is_some(), "no frame and no reason given"),
        }
        drop(ws);
        drop(host);
        assert!(status().is_none(), "stopped hosts leave no status behind");
        let _ = std::fs::remove_dir_all(projects);
    }

    /// Two devices each get their own copy; the same device again takes over its own and the old page is told so
    /// (it waits instead of reconnecting, so two tabs don't fight).
    #[test]
    fn each_device_gets_its_own_copy_and_a_second_tab_takes_over() {
        let projects = std::env::temp_dir().join(format!("shapecraft-tablet-test2-{}", std::process::id()));
        let opts = Options {
            projects_root: projects.clone(),
            control_port: None,
            open: None,
            new_project: false,
            native_menu: false,
            settings_file: None,
            hosted: false,
        };
        let kernel = Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let host = Host::start("127.0.0.1:0".parse().unwrap(), "testkey".into(), kernel, opts).unwrap();
        let port = host.port;
        let open = |d: &str| {
            let stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
            let (mut ws, _) = tungstenite::client(format!("ws://127.0.0.1:{port}/ws?d={d}&k=testkey"), stream).unwrap();
            ws.send(tungstenite::Message::text(r#"{"t":"hello","w":800,"h":600,"dpr":1}"#)).unwrap();
            ws
        };
        let first_frame = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>| loop {
            match ws.read() {
                Ok(tungstenite::Message::Binary(_)) => break true,
                Ok(_) => continue,
                Err(_) => break false,
            }
        };
        let mut a = open("ipad");
        if !first_frame(&mut a) {
            return; // no graphics device here (the other test checks the reason is given)
        }
        let mut b = open("phone");
        assert!(first_frame(&mut b), "a second device gets frames of its own");
        assert_eq!(host.shared.sessions.lock().unwrap().len(), 2);
        // (The status itself is one for the process, shared with the other test.)
        assert_eq!(host.shared.sessions.lock().unwrap().iter().filter(|(_, s)| s.agent.is_some()).count(), 2, "both listed");
        let _a2 = open("ipad");
        let told = loop {
            match a.read() {
                Ok(tungstenite::Message::Text(t)) if t.contains("taken") => break true,
                Ok(_) => continue,
                Err(_) => break false,
            }
        };
        assert!(told, "the old tab hears it was taken over");
        assert_eq!(host.shared.sessions.lock().unwrap().len(), 2, "same device, same copy");
        drop((a, b));
        drop(host);
        let _ = std::fs::remove_dir_all(projects);
    }

    /// A request that arrives a little after the connection still gets its answer.
    #[test]
    fn a_slow_request_still_gets_an_answer() {
        use std::io::{Read, Write};
        let projects = std::env::temp_dir().join(format!("shapecraft-tablet-test3-{}", std::process::id()));
        let opts = Options {
            projects_root: projects.clone(),
            control_port: None,
            open: None,
            new_project: false,
            native_menu: false,
            settings_file: None,
            hosted: false,
        };
        let kernel = Arc::new(shapecraft_kernel_occt::OcctKernel::new());
        let host = Host::start("127.0.0.1:0".parse().unwrap(), "testkey".into(), kernel, opts).unwrap();
        let mut s = std::net::TcpStream::connect(("127.0.0.1", host.port)).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        s.write_all(b"GET /icon.png HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut head = [0u8; 12];
        s.read_exact(&mut head).expect("an answer, not a dropped connection");
        assert_eq!(&head, b"HTTP/1.1 200");
        drop(host);
        let _ = std::fs::remove_dir_all(projects);
    }

    #[test]
    fn a_bare_name_is_offered_with_local_first() {
        let h = lan_hosts(Some("mipc".into()), Some("192.168.1.9".into()));
        assert_eq!(h, ["mipc.local", "192.168.1.9", "mipc"]);
        let h = lan_hosts(Some("mac.local".into()), Some("10.0.0.2".into()));
        assert_eq!(h, ["mac.local", "10.0.0.2"]);
        assert_eq!(lan_hosts(None, Some("10.0.0.2".into())), ["10.0.0.2"]);
    }

    #[test]
    fn loopback_hosts_say_localhost() {
        let u = urls("127.0.0.1:8780".parse().unwrap(), 8780, "abc");
        assert_eq!(u, vec!["http://localhost:8780/?k=abc".to_string()]);
    }
}
