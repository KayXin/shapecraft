//! Prints what a 3D mouse does: `cargo run -p shapecraft-spacemouse --example watch [SECONDS]`.

use std::time::{Duration, Instant};

fn main() {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(30u64);
    let mouse = shapecraft_spacemouse::SpaceMouse::start(|| {});
    mouse.listen(true);
    let (began, mut last) = (Instant::now(), None);
    while began.elapsed() < Duration::from_secs(seconds) {
        let now = (mouse.status(), mouse.poll());
        if last.as_ref() != Some(&now) {
            println!("{:6.2}s  {:?}  {:?}", began.elapsed().as_secs_f32(), now.0, now.1);
            last = Some(now);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
