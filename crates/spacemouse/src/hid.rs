//! macOS and Windows: the device itself, through HIDAPI, opened shared so 3Dconnexion's own driver keeps working.

use std::collections::HashSet;
use std::ffi::CString;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::{AccessError, Decoder, Feed, LOGITECH, VENDOR, classify_error, is_puck};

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
    #[cfg(target_os = "macos")]
    api.set_open_exclusive(false);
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
    let found: Vec<_> = api
        .device_list()
        .filter(|d| is_puck(d.vendor_id(), d.product_id(), d.usage_page(), d.usage()))
        .map(|d| {
            let name = d.product_string().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("SpaceMouse").to_string();
            (d.path().to_owned(), name, d.vendor_id(), d.product_id())
        })
        .collect();
    refused.retain(|p| found.iter().any(|(path, ..)| path == p));
    if refused.is_empty() {
        feed.clear_refused();
    }
    for (path, name, vendor_id, product_id) in found {
        if with(open, |o| o.contains(&path)) {
            continue;
        }
        match api.open_path(&path) {
            Ok(device) => {
                refused.remove(&path);
                with(open, |o| o.insert(path.clone()));
                log::info!("SpaceMouse: {name} ({vendor_id:04x}:{product_id:04x})");
                let (feed, paths, decoder) = (feed.clone(), open.clone(), Decoder::new(product_id));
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
                    let msg = e.to_string();
                    let why = classify_error(&msg);
                    let hint = match why {
                        AccessError::InUse => " (held exclusively by another app or 3Dconnexion's driver)",
                        AccessError::Permission => " (blocked by OS input permission)",
                        AccessError::Other => "",
                    };
                    log::warn!("SpaceMouse: {name} ({vendor_id:04x}:{product_id:04x}) couldn't be opened{hint}: {msg}");
                    feed.refused(&name, why);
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
