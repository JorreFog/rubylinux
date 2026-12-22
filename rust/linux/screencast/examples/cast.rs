//! Shows what the desktop's screen cast delivers: `cast [mutter|kwin|portal] [OUTPUT] [SECONDS]`.
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use rubylight_linux_screencast::{Capture, Options, Way};
    use std::time::{Duration, Instant};
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let way = match arguments.first().map(String::as_str) {
        Some("mutter") => Some(Way::Mutter),
        Some("kwin") => Some(Way::Kwin),
        Some("portal") => Some(Way::Portal),
        _ => None,
    };
    let options = Options {
        connection: wayland_client::Connection::connect_to_env().ok(),
        output: arguments.get(1).filter(|name| *name != "-").cloned(),
        cursor: true,
        refresh_mhz: 60_000,
        permission: std::env::var_os("PERMISSION").map(Into::into),
        ..Options::default()
    };
    let started = Instant::now();
    let mut capture = match way {
        Some(way) => Capture::open_way(way, &options),
        None => Capture::open(&options),
    }?;
    println!("{} opened after {:?}", capture.protocol(), started.elapsed());
    let seconds = arguments.get(2).and_then(|s| s.parse().ok()).unwrap_or(3);
    let end = Instant::now() + Duration::from_secs(seconds);
    let (mut count, mut last, mut sums) = (0, 0, std::collections::HashSet::new());
    let mut intervals = Vec::new();
    while let Some(frame) = capture.next(Some(end))? {
        if count == 0 {
            println!(
                "first picture after {:?}: {}x{} {:08x} stride {} GPU buffer {}",
                started.elapsed(),
                frame.width(),
                frame.height(),
                frame.fourcc(),
                frame.stride(),
                frame.dmabuf().is_some()
            );
        }
        if let Some(bytes) = frame.bytes() {
            sums.insert(bytes.iter().step_by(97).map(|b| u64::from(*b)).sum::<u64>());
        }
        assert!(frame.presented_ns() >= last, "time went back");
        if last > 0 {
            intervals.push((frame.presented_ns() - last) / 1000);
        }
        last = frame.presented_ns();
        count += 1;
    }
    println!("{count} pictures in {seconds} s, {} different", sums.len());
    intervals.sort_unstable();
    if let (Some(middle), Some(most)) = (intervals.get(intervals.len() / 2), intervals.last()) {
        println!("between pictures: median {middle} us, most {most} us");
    }
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() {}
