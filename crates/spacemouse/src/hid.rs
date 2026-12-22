//! macOS and Windows: the device itself, through HIDAPI, opened shared so 3Dconnexion's own driver keeps working.

use std::collections::HashSet;
use std::ffi::CString;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::{Decoder, Feed, LOGITECH, VENDOR, is_puck};

/// How often to look for a device: while there is none, and for another once there is one.
const LOOK: Duration = Duration::from_secs(3);
const LOOK_MORE: Duration = Duration::from_secs(10);

type Paths = Arc<Mutex<HashSet<CString>>>;

fn with<T>(paths: &Paths, f: impl FnOnce(&mut HashSet<CString>) -> T) -> T {
    f(&mut paths.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Looks for pucks for as long as the app runs.
pub(crate) fn run(feed: &Feed) {
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            log::warn!("SpaceMouse: {e}");
            return;
        }
    };
    let open = Paths::default();
    let mut refused = HashSet::new();
    loop {
        look(&mut api, feed, &open, &mut refused);
        std::thread::sleep(if with(&open, |o| o.is_empty()) { LOOK } else { LOOK_MORE });
    }
}

fn look(api: &mut HidApi, feed: &Feed, open: &Paths, refused: &mut HashSet<CString>) {
    let _ = api.reset_devices();
    for vendor in [VENDOR, LOGITECH] {
        // (None there is an error to HIDAPI.)
        let _ = api.add_devices(vendor, 0);
    }
    for d in api.device_list().filter(|d| is_puck(d.vendor_id(), d.product_id(), d.usage_page(), d.usage())) {
        let path = d.path().to_owned();
        if with(open, |o| o.contains(&path)) {
            continue;
        }
        let name = d.product_string().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("SpaceMouse").to_string();
        match api.open_path(&path) {
            Ok(device) => {
                refused.remove(&path);
                with(open, |o| o.insert(path.clone()));
                log::info!("SpaceMouse: {name} ({:04x}:{:04x})", d.vendor_id(), d.product_id());
                let (feed, paths, decoder) = (feed.clone(), open.clone(), Decoder::new(d.product_id()));
                let at = path.clone();
                let started = std::thread::Builder::new()
                    .name("spacemouse-read".into())
                    .spawn(move || read(&device, &feed, &name, decoder, &paths, &at));
                if started.is_err() {
                    with(open, |o| o.remove(&path));
                }
            }
            Err(e) => {
                if refused.insert(path) {
                    log::warn!("SpaceMouse: {name} couldn't be opened: {e}");
                    feed.refused(&name);
                }
            }
        }
    }
}

/// Waits for one device's reports until it's gone.
fn read(device: &HidDevice, feed: &Feed, name: &str, mut decoder: Decoder, open: &Paths, path: &CString) {
    let id = feed.opened(name, false);
    let mut buf = [0u8; 64];
    loop {
        match device.read(&mut buf) {
            Ok(0) => std::thread::sleep(Duration::from_millis(5)),
            Ok(n) => feed.report(id, &mut decoder, buf.get(..n).unwrap_or_default()),
            Err(_) => break,
        }
    }
    log::info!("SpaceMouse: {name} is gone");
    feed.closed(id, false);
    with(open, |o| o.remove(path));
}
