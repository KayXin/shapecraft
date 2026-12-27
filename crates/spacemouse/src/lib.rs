//! 3D mice: 3Dconnexion's SpaceMouse family and the older ones sold under Logitech's vendor id.
//!
//! - [`report`]: raw HID reports → how far the puck is pushed and turned, and its buttons
//! - [`motion`]: that → steady movement, whatever the frame rate
//! - `hid` (macOS, Windows), `linux` (spacenavd's socket, else /dev/hidraw*): reading the device on threads of their own
//!
//! [`SpaceMouse`] is what the app holds: it keeps the latest state and calls back only when there is something to do.
//! Written from public descriptions only: the USB HID usage tables (Multi-axis Controller), report descriptors people
//! have posted, and the socket protocol as libspnav's BSD-licensed header states it. No vendor SDK, driver or code.

pub mod motion;
pub mod report;

#[cfg(any(target_os = "macos", windows))]
mod hid;
#[cfg(target_os = "linux")]
mod linux;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use motion::{Motion, Step};
pub use report::{Button, Decoder};

/// How far the puck is off its rest, each −1..1, as the hand moves it seen from in front of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axes {
    /// Pushed right, lifted, pulled towards the person.
    pub slide: [f64; 3],
    /// Turned about those same three directions, counter-clockwise looking against them (right-handed).
    pub turn: [f64; 3],
}

impl Axes {
    /// Off its rest by more than the dead zone.
    pub fn moved(&self) -> bool {
        self.slide.iter().chain(&self.turn).any(|v| motion::shape(*v) != 0.0)
    }
}

/// Why a connected SpaceMouse couldn't be opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccessError {
    /// System privacy or device permission refused access (macOS Input Monitoring, Linux udev).
    #[default]
    Permission,
    /// Another process (such as 3Dconnexion's driver) holds exclusive access to the device.
    InUse,
    /// Another OS error prevented opening the device.
    Other,
}

/// Classifies an OS/HID open error message into an [`AccessError`].
pub fn classify_error(msg: &str) -> AccessError {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("e00002c5")
        || lower.contains("exclusive")
        || lower.contains("sharing violation")
        || lower.contains("in use")
        || lower.contains("busy")
    {
        AccessError::InUse
    } else if lower.contains("e00002e2")
        || lower.contains("not permitted")
        || lower.contains("permission")
        || lower.contains("access is denied")
        || lower.contains("denied")
    {
        AccessError::Permission
    } else {
        AccessError::Other
    }
}

/// What Preferences says about the device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    NotFound,
    /// Its name.
    Connected(String),
    /// It's there, but the system wouldn't let it be opened.
    NoAccess(String, AccessError),
}

/// The state as of a [`SpaceMouse::poll`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub axes: Axes,
    /// Goes up with every report, so a puck held still can be told from one that went silent.
    pub seq: u64,
    /// How long the axes stand without another report, in seconds.
    pub hold: f64,
    /// Buttons pressed since the last poll.
    pub pressed: Vec<Button>,
}

/// More presses than this between two frames are noise.
const MAX_PRESSED: usize = 8;

/// A device being read. Ids only tell them apart.
type Source = u64;

type Wake = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct State {
    input: Input,
    /// What's open, newest last.
    open: Vec<(Source, String)>,
    refused: Option<(String, AccessError)>,
    /// The source the axes came from.
    from: Source,
    next: Source,
    /// spacenavd has the device: its reports count, the raw ones would say everything twice.
    daemon: bool,
}

struct Shared {
    state: Mutex<State>,
    listening: AtomicBool,
    wake: Wake,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The threads' end: where reports go.
#[derive(Clone)]
pub(crate) struct Feed(Arc<Shared>);

#[cfg_attr(not(any(target_os = "macos", windows, target_os = "linux")), allow(dead_code))]
impl Feed {
    pub(crate) fn opened(&self, name: &str, daemon: bool) -> Source {
        let id = {
            let mut s = self.0.state();
            s.next += 1;
            let id = s.next;
            s.open.push((id, name.to_string()));
            s.refused = None;
            s.daemon |= daemon;
            if daemon {
                s.input.axes = Axes::default();
            }
            id
        };
        (self.0.wake)();
        id
    }

    /// The device went away: whatever it was doing stops.
    pub(crate) fn closed(&self, id: Source, daemon: bool) {
        {
            let mut s = self.0.state();
            s.open.retain(|(o, _)| *o != id);
            if daemon {
                s.daemon = false;
            }
            if s.from == id {
                s.input.axes = Axes::default();
                s.input.seq += 1;
            }
        }
        (self.0.wake)();
    }

    pub(crate) fn refused(&self, name: &str, why: AccessError) {
        self.0.state().refused = Some((name.to_string(), why));
        (self.0.wake)();
    }

    pub(crate) fn clear_refused(&self) {
        if self.0.state().refused.take().is_some() {
            (self.0.wake)();
        }
    }

    pub(crate) fn axes(&self, id: Source, axes: Axes, hold: f64, daemon: bool) {
        let listening = self.0.listening.load(Ordering::Relaxed);
        {
            let mut s = self.0.state();
            if s.daemon && !daemon {
                return;
            }
            let axes = if listening { axes } else { Axes::default() };
            // At rest and staying there (or another device's idle chatter): nothing to say.
            if !axes.moved() && (!s.input.axes.moved() || s.from != id) {
                return;
            }
            s.from = id;
            s.input.axes = axes;
            s.input.hold = hold;
            s.input.seq += 1;
        }
        (self.0.wake)();
    }

    pub(crate) fn pressed(&self, button: Button, daemon: bool) {
        if !self.0.listening.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut s = self.0.state();
            if s.daemon && !daemon || s.input.pressed.len() >= MAX_PRESSED {
                return;
            }
            s.input.pressed.push(button);
        }
        (self.0.wake)();
    }

    /// A raw report from an open device, through its decoder.
    pub(crate) fn report(&self, id: Source, decoder: &mut Decoder, bytes: &[u8]) {
        let read = decoder.read(bytes);
        if let Some(axes) = read.axes {
            self.axes(id, axes, report::HOLD_S, false);
        }
        for b in read.pressed {
            self.pressed(b, false);
        }
    }
}

/// A 3D mouse, there or not. Dropping it leaves its threads to end with the program.
pub struct SpaceMouse {
    shared: Arc<Shared>,
    scripted: Decoder,
}

impl SpaceMouse {
    /// One that no device feeds: only [`Self::script`] and [`Self::script_report`] move it (tests, the control channel).
    pub fn idle(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Shared { state: Mutex::default(), listening: AtomicBool::new(true), wake: Box::new(wake) };
        Self { shared: Arc::new(shared), scripted: Decoder::default() }
    }

    /// Looks for devices from now on, on threads of its own, plugged in now or later. `wake` is called from them
    /// when the puck moves, comes to rest or a button goes down, and when a device comes or goes.
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let me = Self::idle(wake);
        me.shared.listening.store(false, Ordering::Relaxed);
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        {
            let feed = Feed(me.shared.clone());
            #[cfg(target_os = "linux")]
            let run = move || linux::run(&feed);
            #[cfg(not(target_os = "linux"))]
            let run = move || hid::run(&feed);
            if let Err(e) = std::thread::Builder::new().name("spacemouse".into()).spawn(run) {
                log::warn!("SpaceMouse: {e}");
            }
        }
        me
    }

    /// Whether the puck has anything to move right now. While it hasn't (another window in front, a dialog open),
    /// it's ignored and wakes nobody.
    pub fn listen(&self, on: bool) {
        if self.shared.listening.swap(on, Ordering::Relaxed) != on && !on {
            let mut s = self.shared.state();
            s.input.axes = Axes::default();
            s.input.pressed.clear();
        }
    }

    pub fn poll(&self) -> Input {
        let mut s = self.shared.state();
        let pressed = std::mem::take(&mut s.input.pressed);
        Input { pressed, ..s.input.clone() }
    }

    pub fn status(&self) -> Status {
        let s = self.shared.state();
        match (s.open.last(), &s.refused) {
            (Some((_, name)), _) => Status::Connected(name.clone()),
            (None, Some((name, why))) => Status::NoAccess(name.clone(), *why),
            (None, None) => Status::NotFound,
        }
    }

    /// Holds the puck like this for `hold` seconds.
    pub fn script(&self, axes: Axes, hold: f64) {
        Feed(self.shared.clone()).axes(0, axes, hold, true);
    }

    pub fn script_press(&self, button: Button) {
        Feed(self.shared.clone()).pressed(button, true);
    }

    /// A raw HID report, as a two-button SpaceMouse would send it.
    pub fn script_report(&mut self, bytes: &[u8]) {
        Feed(self.shared.clone()).report(0, &mut self.scripted, bytes);
    }
}

/// 3Dconnexion's own vendor id.
pub const VENDOR: u16 = 0x256f;
/// Logitech's, which 3Dconnexion's devices carried before; only the models in [`report::LOGITECH_3D`] are theirs.
pub const LOGITECH: u16 = 0x046d;

/// Whether a HID interface is a 3D mouse's puck: the right maker and model, and a Multi-axis Controller (Generic
/// Desktop, usage 8), so no ordinary mouse or keyboard is ever opened, nor a receiver's mouse and keyboard halves.
pub fn is_puck(vendor: u16, product: u16, usage_page: u16, usage: u16) -> bool {
    (usage_page, usage) == (1, 8) && is_ours(vendor, product)
}

pub(crate) fn is_ours(vendor: u16, product: u16) -> bool {
    vendor == VENDOR || vendor == LOGITECH && report::LOGITECH_3D.contains(&product)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn counted() -> (SpaceMouse, Arc<AtomicUsize>) {
        let n = Arc::new(AtomicUsize::new(0));
        let m = n.clone();
        let wake = move || {
            m.fetch_add(1, Ordering::Relaxed);
        };
        (SpaceMouse::idle(wake), n)
    }

    const RIGHT: Axes = Axes { slide: [0.8, 0.0, 0.0], turn: [0.0; 3] };

    #[test]
    fn only_pucks_are_opened() {
        assert!(is_puck(VENDOR, 0xc635, 1, 8));
        assert!(is_puck(LOGITECH, 0xc626, 1, 8));
        // A receiver's mouse half, a CadMouse, a Logitech receiver, even one claiming the usage.
        assert!(!is_puck(VENDOR, 0xc652, 1, 2));
        assert!(!is_puck(VENDOR, 0xc651, 1, 2));
        assert!(!is_puck(LOGITECH, 0xc52b, 1, 2));
        assert!(!is_puck(LOGITECH, 0xc52b, 1, 8));
        assert!(!is_puck(0x045e, 0xc626, 1, 8));
    }

    #[test]
    fn nothing_connected_is_quiet() {
        let (m, wakes) = counted();
        assert_eq!(m.status(), Status::NotFound);
        assert_eq!(m.poll(), Input::default());
        for _ in 0..100 {
            m.script(Axes::default(), 1.0);
        }
        m.script(Axes { slide: [0.01, 0.0, 0.0], turn: [0.0; 3] }, 1.0);
        assert_eq!(wakes.load(Ordering::Relaxed), 0, "a puck at rest wakes nobody");
    }

    #[test]
    fn it_wakes_for_motion_and_for_coming_to_rest() {
        let (m, wakes) = counted();
        m.script(RIGHT, 1.0);
        assert_eq!((wakes.load(Ordering::Relaxed), m.poll().axes), (1, RIGHT));
        m.script(Axes::default(), 1.0);
        m.script(Axes::default(), 1.0);
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
        assert!(!m.poll().axes.moved());
    }

    #[test]
    fn not_listening_it_forgets() {
        let (m, wakes) = counted();
        m.script(RIGHT, 1.0);
        m.script_press(Button::Fit);
        m.listen(false);
        assert_eq!((m.poll().axes, m.poll().pressed), (Axes::default(), vec![]));
        let before = wakes.load(Ordering::Relaxed);
        m.script(RIGHT, 1.0);
        m.script_press(Button::Fit);
        assert_eq!(wakes.load(Ordering::Relaxed), before);
        m.listen(true);
        assert_eq!(m.poll().pressed, vec![]);
        m.script(RIGHT, 1.0);
        assert!(m.poll().axes.moved());
    }

    #[test]
    fn a_device_pulled_out_stops() {
        let (m, _) = counted();
        let feed = Feed(m.shared.clone());
        let id = feed.opened("SpaceMouse Compact", false);
        assert_eq!(m.status(), Status::Connected("SpaceMouse Compact".into()));
        feed.axes(id, RIGHT, 0.25, false);
        assert!(m.poll().axes.moved());
        feed.closed(id, false);
        assert!(!m.poll().axes.moved());
        assert_eq!(m.status(), Status::NotFound);
        feed.refused("SpaceMouse Compact", AccessError::Permission);
        assert_eq!(m.status(), Status::NoAccess("SpaceMouse Compact".into(), AccessError::Permission));
        feed.refused("SpaceMouse Compact", AccessError::InUse);
        assert_eq!(m.status(), Status::NoAccess("SpaceMouse Compact".into(), AccessError::InUse));
        feed.clear_refused();
        assert_eq!(m.status(), Status::NotFound);
    }

    #[test]
    fn os_errors_classify_exclusive_vs_permission() {
        assert_eq!(
            classify_error(
                "hid_open_path: failed to open IOHIDDevice from mach entry: (0xE00002C5) (iokit/common) exclusive access and device already open"
            ),
            AccessError::InUse,
        );
        assert_eq!(
            classify_error("hid_open_path: failed to open IOHIDDevice from mach entry: (0xE00002E2) (iokit/common) not permitted"),
            AccessError::Permission,
        );
        assert_eq!(classify_error("Access is denied."), AccessError::Permission);
        assert_eq!(classify_error("device mach entry not found"), AccessError::Other);
    }

    #[test]
    fn with_spacenavd_the_raw_reports_dont_count_twice() {
        let (m, _) = counted();
        let feed = Feed(m.shared.clone());
        let raw = feed.opened("SpaceMouse Compact", false);
        let daemon = feed.opened("spacenavd", true);
        feed.axes(raw, RIGHT, 0.25, false);
        feed.pressed(Button::Fit, false);
        assert_eq!(m.poll(), Input::default());
        feed.axes(daemon, RIGHT, 2.0, true);
        assert!(m.poll().axes.moved());
        feed.closed(daemon, true);
        feed.axes(raw, RIGHT, 0.25, false);
        assert!(m.poll().axes.moved());
    }

    #[test]
    fn presses_dont_pile_up() {
        let (m, _) = counted();
        (0..100).for_each(|_| m.script_press(Button::Views));
        assert_eq!(m.poll().pressed.len(), MAX_PRESSED);
        assert!(m.poll().pressed.is_empty());
    }
}
