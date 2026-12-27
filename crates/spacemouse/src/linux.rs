//! Linux: spacenavd if it runs (it holds the device and has its own settings), else the device itself through
//! /dev/hidraw*. Both are plain files to us: no library, nothing new to install.
//!
//! spacenavd's socket sends events of eight native 32-bit integers to whoever connects: 0 a motion (x, y, z, rx, ry, rz
//! and the time since the last), 1 a button down and 2 up (its number). Its x points right, y up and z away from
//! the person (libspnav's spnav.h and proto.h, BSD).

use std::collections::HashSet;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::{AccessError, Axes, Button, Decoder, Feed, is_ours};

const LOOK: Duration = Duration::from_secs(3);
/// spacenavd may say nothing while the puck is held perfectly still, but sends zeros when it's let go.
const DAEMON_HOLD_S: f64 = 2.0;
const DAEMON_FULL: f64 = 350.0;

/// Looks for spacenavd and for pucks for as long as the app runs.
pub(crate) fn run(feed: &Feed) {
    let mut raw = Raw::default();
    loop {
        match sockets(|k| std::env::var_os(k).map(PathBuf::from)).iter().find_map(|p| UnixStream::connect(p).ok()) {
            // It comes back when the daemon stops.
            Some(socket) => daemon(socket, feed),
            None => raw.look(Path::new("/sys/class/hidraw"), Path::new("/dev"), feed),
        }
        std::thread::sleep(LOOK);
    }
}

/// Where spacenavd listens: where the person says, for this user, for everyone.
fn sockets(env: impl Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    let own = env("SPNAV_SOCKET").filter(|p| !p.as_os_str().is_empty());
    let user = env("XDG_RUNTIME_DIR").filter(|p| p.is_absolute()).map(|d| d.join("spnav.sock"));
    own.into_iter().chain(user).chain(["/run/spnav.sock".into(), "/var/run/spnav.sock".into()]).collect()
}

/// Reads spacenavd's events until it goes away.
fn daemon(mut socket: impl Read, feed: &Feed) {
    log::info!("SpaceMouse: through spacenavd");
    let id = feed.opened("spacenavd", true);
    let mut event = [0u8; 32];
    while socket.read_exact(&mut event).is_ok() {
        let word = |i: usize| {
            let b = event.get(i * 4..i * 4 + 4).and_then(|b| b.try_into().ok()).unwrap_or_default();
            i32::from_ne_bytes(b)
        };
        match word(0) {
            0 => {
                let v = |i: usize| (f64::from(word(i)) / DAEMON_FULL).clamp(-1.0, 1.0);
                feed.axes(id, Axes { slide: [v(1), v(2), -v(3)], turn: [v(4), v(5), -v(6)] }, DAEMON_HOLD_S, true);
            }
            1 => {
                if let Ok(n) = u8::try_from(word(1)) {
                    feed.pressed(Button::from_index(n, false), true);
                }
            }
            _ => {}
        }
    }
    log::info!("SpaceMouse: spacenavd is gone");
    feed.closed(id, true);
}

#[derive(Default)]
struct Raw {
    open: Arc<Mutex<HashSet<PathBuf>>>,
    /// Said once each, until they're unplugged.
    refused: HashSet<PathBuf>,
}

impl Raw {
    /// Opens the pucks that aren't open yet, each on a thread of its own.
    fn look(&mut self, sys: &Path, dev: &Path, feed: &Feed) {
        let found = pucks(sys);
        self.refused.retain(|p| found.iter().any(|f| dev.join(&f.node) == *p));
        if self.refused.is_empty() {
            feed.clear_refused();
        }
        for f in found {
            let path = dev.join(&f.node);
            if !self.open.lock().unwrap_or_else(PoisonError::into_inner).insert(path.clone()) {
                continue;
            }
            let forget = |open: &Mutex<HashSet<PathBuf>>, path: &Path| {
                open.lock().unwrap_or_else(PoisonError::into_inner).remove(path);
            };
            let file = match File::open(&path) {
                Ok(file) => file,
                Err(e) => {
                    forget(&self.open, &path);
                    if self.refused.insert(path.clone()) {
                        let hint = if e.kind() == ErrorKind::PermissionDenied {
                            ". It needs spacenavd, or the udev rule in docs/3d-mouse.md"
                        } else {
                            ""
                        };
                        let why = match e.kind() {
                            ErrorKind::PermissionDenied => AccessError::Permission,
                            ErrorKind::ResourceBusy => AccessError::InUse,
                            _ => AccessError::Other,
                        };
                        log::warn!("SpaceMouse: {} at {} couldn't be opened: {e}{hint}", f.name, path.display());
                        feed.refused(&f.name, why);
                    }
                    continue;
                }
            };
            self.refused.remove(&path);
            log::info!("SpaceMouse: {} ({:04x}) at {}", f.name, f.product, path.display());
            let (feed, open, at) = (feed.clone(), self.open.clone(), path.clone());
            let started = std::thread::Builder::new().name("spacemouse-read".into()).spawn(move || {
                read(file, &feed, &f);
                forget(&open, &at);
            });
            if started.is_err() {
                forget(&self.open, &path);
            }
        }
    }
}

/// Waits for one device's reports until it's gone.
fn read(mut file: impl Read, feed: &Feed, f: &Found) {
    let id = feed.opened(&f.name, false);
    let mut decoder = Decoder::new(f.product);
    let mut buf = [0u8; 64];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => feed.report(id, &mut decoder, buf.get(..n).unwrap_or_default()),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    log::info!("SpaceMouse: {} is gone", f.name);
    feed.closed(id, false);
}

#[derive(Debug, PartialEq)]
struct Found {
    /// `hidraw3`
    node: String,
    name: String,
    product: u16,
}

/// The pucks among the system's HID devices, from what sysfs says of them (readable by everyone, so an ordinary
/// mouse or keyboard isn't even opened to find out).
fn pucks(sys: &Path) -> Vec<Found> {
    let Ok(all) = std::fs::read_dir(sys) else { return Vec::new() };
    let mut found: Vec<Found> = all
        .flatten()
        .filter_map(|e| {
            let device = e.path().join("device");
            let text = std::fs::read_to_string(device.join("uevent")).ok()?;
            let line = |k: &str| text.lines().find_map(|l| l.strip_prefix(k));
            // "0003:0000256F:0000C635": bus, vendor, product.
            let mut ids = line("HID_ID=")?.split(':').skip(1).map(|v| u32::from_str_radix(v, 16).ok().and_then(|v| u16::try_from(v).ok()));
            let (vendor, product) = (ids.next()??, ids.next()??);
            if !is_ours(vendor, product) || !multi_axis(&std::fs::read(device.join("report_descriptor")).ok()?) {
                return None;
            }
            let name = line("HID_NAME=").map(str::trim).filter(|n| !n.is_empty()).unwrap_or("SpaceMouse").to_string();
            Some(Found { node: e.file_name().into_string().ok()?, name, product })
        })
        .collect();
    found.sort_by(|a, b| a.node.cmp(&b.node));
    found
}

/// Whether a report descriptor has a Multi-axis Controller (Generic Desktop, usage 8) among its top collections.
fn multi_axis(descriptor: &[u8]) -> bool {
    let (mut page, mut usage, mut depth) = (0u32, 0u32, 0u32);
    let mut rest = descriptor;
    while let Some((&head, tail)) = rest.split_first() {
        // A long item: its length, its tag, its data.
        if head == 0xfe {
            let len = tail.first().map_or(0, |n| usize::from(*n) + 2);
            rest = tail.get(len..).unwrap_or_default();
            continue;
        }
        let len = [0, 1, 2, 4][usize::from(head & 3)];
        let Some(data) = tail.get(..len) else { return false };
        let value = data.iter().rev().fold(0u32, |v, b| v << 8 | u32::from(*b));
        rest = &tail[len..];
        match head & 0xfc {
            0x04 => page = value,
            // (A four-byte usage carries its page.)
            0x08 => usage = if len == 4 { value } else { page << 16 | value },
            0xa0 => {
                if depth == 0 && usage == 0x0001_0008 {
                    return true;
                }
                depth += 1;
                usage = 0;
            }
            0xc0 => (depth, usage) = (depth.saturating_sub(1), 0),
            0x80 | 0x90 | 0xb0 => usage = 0,
            _ => {}
        }
    }
    false
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{SpaceMouse, Status};
    use std::io::Write;
    use std::os::unix::net::UnixListener;
    use std::time::Instant;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("shapecraft-spacemouse-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn until(what: &str, f: impl Fn() -> bool) {
        let began = Instant::now();
        while !f() {
            assert!(began.elapsed() < Duration::from_secs(10), "waited for {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn event(v: [i32; 8]) -> Vec<u8> {
        v.iter().flat_map(|v| v.to_ne_bytes()).collect()
    }

    #[test]
    fn spacenavd_moves_presses_and_vanishes() {
        let dir = scratch("daemon");
        let path = dir.join("spnav.sock");
        let server = UnixListener::bind(&path).unwrap();
        let mouse = SpaceMouse::idle(|| {});
        let feed = Feed(mouse.shared.clone());
        let client = std::thread::spawn(move || daemon(UnixStream::connect(&path).unwrap(), &feed));
        let (mut to, _) = server.accept().unwrap();
        until("the connection", || mouse.status() == Status::Connected("spacenavd".into()));

        // Right, up and away; a tilt back, a turn counter-clockwise, a lean. In two pieces, as a socket may.
        let motion = event([0, 350, 175, 175, 175, 350, 175, 16]);
        to.write_all(&motion[..10]).unwrap();
        to.flush().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert!(!mouse.poll().axes.moved(), "half an event is no event");
        to.write_all(&motion[10..]).unwrap();
        until("the motion", || mouse.poll().axes.moved());
        assert_eq!(mouse.poll().axes, Axes { slide: [1.0, 0.5, -0.5], turn: [0.5, 1.0, -0.5] });

        // Events it doesn't know, and a button that can't be, pass by; the release of one isn't a press.
        for e in [[9, 1, 1, 1, 1, 1, 1, 1], [1, -1, 0, 0, 0, 0, 0, 0], [2, 0, 0, 0, 0, 0, 0, 0], [1, 1, 0, 0, 0, 0, 0, 0]] {
            to.write_all(&event(e)).unwrap();
        }
        let pressed = std::cell::RefCell::new(Vec::new());
        until("the button", || {
            pressed.borrow_mut().extend(mouse.poll().pressed);
            !pressed.borrow().is_empty()
        });
        assert_eq!(pressed.into_inner(), vec![Button::Views]);
        assert!(mouse.poll().axes.moved());

        // Gone in the middle of a movement: it stops.
        drop(to);
        client.join().unwrap();
        assert!(!mouse.poll().axes.moved());
        assert_eq!(mouse.status(), Status::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn where_the_daemon_listens() {
        let env = |k: &str| match k {
            "SPNAV_SOCKET" => Some(PathBuf::from("/x/y.sock")),
            "XDG_RUNTIME_DIR" => Some(PathBuf::from("/run/user/1000")),
            _ => None,
        };
        let p: Vec<String> = sockets(env).iter().map(|p| p.display().to_string()).collect();
        assert_eq!(p, ["/x/y.sock", "/run/user/1000/spnav.sock", "/run/spnav.sock", "/var/run/spnav.sock"]);
        assert_eq!(sockets(|_| Some(PathBuf::new())).len(), 2);
    }

    /// The start of a SpaceNavigator's descriptor, as people have posted it.
    const PUCK: &[u8] = &[
        0x05, 0x01, 0x09, 0x08, 0xa1, 0x01, 0xa1, 0x00, 0x85, 0x01, 0x16, 0xa2, 0xfe, 0x26, 0x5e, 0x01, 0x09, 0x30, 0x81, 0x06, 0xc0, 0xc0,
    ];
    const MOUSE: &[u8] = &[0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x09, 0x08, 0xa1, 0x02, 0xc0, 0xc0, 0xc0];

    #[test]
    fn descriptors() {
        assert!(multi_axis(PUCK));
        assert!(multi_axis(&[MOUSE, PUCK].concat()), "a receiver's second half");
        assert!(!multi_axis(MOUSE), "a usage 8 further in isn't the device");
        assert!(multi_axis(&[0x0b, 0x08, 0x00, 0x01, 0x00, 0xa1, 0x01]));
        assert!(!multi_axis(&[]));
        for cut in 0..5 {
            assert!(!multi_axis(&PUCK[..cut]));
        }
        assert!(!multi_axis(&[0xfe]) && !multi_axis(&[0xfe, 200, 1]) && !multi_axis(&[0xff; 9]));
    }

    fn device(sys: &Path, node: &str, id: &str, name: &str, descriptor: &[u8]) {
        let d = sys.join(node).join("device");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("uevent"), format!("DRIVER=hid-generic\nHID_ID={id}\nHID_NAME={name}\nHID_UNIQ=\n")).unwrap();
        std::fs::write(d.join("report_descriptor"), descriptor).unwrap();
    }

    #[test]
    fn only_pucks_are_found() {
        let dir = scratch("sys");
        assert_eq!(pucks(&dir.join("missing")), vec![]);
        device(&dir, "hidraw0", "0003:0000046D:0000C52B", "Logitech USB Receiver", MOUSE);
        device(&dir, "hidraw1", "0003:0000256F:0000C652", "3Dconnexion Universal Receiver", MOUSE);
        device(&dir, "hidraw2", "0003:0000256F:0000C635", "3Dconnexion SpaceMouse Compact", PUCK);
        device(&dir, "hidraw3", "0003:0000046D:0000C626", "3Dconnexion SpaceNavigator", PUCK);
        device(&dir, "hidraw4", "nonsense", "", PUCK);
        device(&dir, "hidraw5", "0003:0000046D:0000C077", "Logitech Mouse", PUCK);
        std::fs::create_dir_all(dir.join("hidraw6")).unwrap();
        let names: Vec<_> = pucks(&dir).into_iter().map(|f| (f.node, f.product)).collect();
        assert_eq!(names, [("hidraw2".to_string(), 0xc635), ("hidraw3".to_string(), 0xc626)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A device that can't be opened is said once; once it can, it's read, and its end is noticed.
    #[test]
    fn a_device_comes_and_goes() {
        let dir = scratch("raw");
        let (sys, dev) = (dir.join("sys"), dir.join("dev"));
        std::fs::create_dir_all(&dev).unwrap();
        let mouse = SpaceMouse::idle(|| {});
        let feed = Feed(mouse.shared.clone());
        let mut raw = Raw::default();
        raw.look(&sys, &dev, &feed);
        assert_eq!(mouse.status(), Status::NotFound);
        device(&sys, "hidraw2", "0003:0000256F:0000C635", "SpaceMouse Compact", PUCK);
        raw.look(&sys, &dev, &feed);
        raw.look(&sys, &dev, &feed);
        assert_eq!(mouse.status(), Status::NoAccess("SpaceMouse Compact".into(), AccessError::Permission));
        assert_eq!(raw.refused.len(), 1);
        // (A plain file ends where a device would wait: one report, then gone.)
        std::fs::write(dev.join("hidraw2"), [3, 1, 0]).unwrap();
        raw.look(&sys, &dev, &feed);
        until("the button", || mouse.poll().pressed == vec![Button::Fit]);
        until("its end", || raw.open.lock().unwrap().is_empty());
        assert_eq!(mouse.status(), Status::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
