//! Native desktop integration for macOS.

use slint::winit_030::WinitWindowAccessor;
use std::io::Read;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

pub fn created(w: &slint::Window) -> bool {
    w.with_winit_window(|_| ()).is_some()
}

pub fn prepare(_: &slint::Window) {}

pub fn minimize(w: &slint::Window) {
    w.set_minimized(true);
}

pub fn raise(w: &slint::Window) {
    w.set_minimized(false);
    w.with_winit_window(|w| w.focus_window());
}

pub fn hide(w: &slint::Window) {
    let _ = w.hide();
}

pub fn scale(w: &slint::Window) -> f32 {
    w.with_winit_window(|w| w.scale_factor() as f32).unwrap_or(1.0)
}

pub fn wheel_px(_horizontal: bool) -> Option<f32> {
    None
}

pub fn work_area(w: &slint::Window) -> (i32, i32, i32, i32) {
    w.with_winit_window(|w| {
        let m = w.current_monitor()?;
        let (p, s) = (m.position(), m.size());
        Some((p.x, p.y, p.x + s.width as i32, p.y + s.height as i32))
    })
    .flatten()
    .unwrap_or_else(|| {
        let s = w.size();
        (0, 0, s.width as i32, s.height as i32)
    })
}

fn choose(script: &str, title: &str) -> Option<String> {
    let output = Command::new("/usr/bin/osascript").args(["-e", script, "--", title]).output().ok()?;
    let path = String::from_utf8(output.stdout).ok()?.trim_end_matches('\n').to_owned();
    (output.status.success() && !path.is_empty()).then_some(path)
}

pub fn pick_image(_: &slint::Window, title: &str) -> Option<String> {
    choose(
        r#"on run argv
        return POSIX path of (choose file with prompt (item 1 of argv) of type {"jpg", "jpeg", "png"})
    end run"#,
        title,
    )
}

pub fn pick_audio(_: &slint::Window, title: &str) -> Vec<String> {
    choose(r#"on run argv
        set paths to ""
        repeat with f in (choose file with prompt (item 1 of argv) of type {"mp3","flac","wav","m4a","aac","ogg","opus","wma"} with multiple selections allowed)
            set paths to paths & (POSIX path of f) & linefeed
        end repeat
        return paths
    end run"#, title).unwrap_or_default().lines().map(String::from).collect()
}

pub fn pick_folder(_: &slint::Window, title: &str, _: &str) -> Option<String> {
    choose(
        "on run argv
        return POSIX path of (choose folder with prompt (item 1 of argv))
    end run",
        title,
    )
}

pub fn open_url(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") || url.starts_with('/') {
        launch(&["--", url]);
    }
}

pub fn reveal_file(path: &str) {
    launch(&["-R", "--", path]);
}

fn launch(args: &[&str]) {
    if let Ok(mut child) = Command::new("/usr/bin/open").args(args).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

pub fn trim_memory() {}
pub fn release_memory() {}

pub fn system_light_theme() -> bool {
    !Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .is_ok_and(|o| o.stdout.starts_with(b"Dark"))
}

pub fn preferred_languages() -> Vec<String> {
    Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|s| s.trim().trim_end_matches(',').trim_matches('"'))
                .filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

fn home() -> PathBuf {
    std::env::home_dir().expect("No home directory")
}

pub fn config_base() -> PathBuf {
    home().join("Library/Application Support")
}
pub fn cache_base() -> PathBuf {
    home().join("Library/Caches")
}
pub fn music_dir() -> PathBuf {
    home().join("Music")
}

pub fn hostname() -> Option<String> {
    let out = Command::new("/bin/hostname").output().ok()?;
    Some(String::from_utf8(out.stdout).ok()?.trim().to_owned())
}

pub fn autostart_enabled() -> bool {
    false
}
pub fn set_autostart(on: bool) -> bool {
    !on
}
pub fn refresh_autostart() {}

thread_local! {
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
}

pub fn copy_text(text: &str) {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        if let Some(c) = c.as_mut() {
            let _ = c.set_text(text);
        }
    });
}

pub fn copy_image(width: u32, height: u32, rgba: &[u8]) {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        if let Some(c) = c.as_mut() {
            let image = arboard::ImageData { width: width as usize, height: height as usize, bytes: rgba.into() };
            let _ = c.set_image(image);
        }
    });
}

fn socket_path() -> PathBuf {
    std::env::temp_dir().join("yamusic-rs.sock")
}

static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

pub fn claim_instance() -> bool {
    let path = socket_path();
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            if UnixStream::connect(&path).is_ok() {
                return false;
            }
            let _ = std::fs::remove_file(&path);
            match UnixListener::bind(&path) {
                Ok(l) => l,
                Err(_) => return true,
            }
        }
        Err(_) => return true,
    };
    *LISTENER.lock().unwrap() = Some(listener);
    true
}

pub fn wake_existing() {
    use std::io::Write;
    if let Ok(mut s) = UnixStream::connect(socket_path()) {
        let _ = s.write_all(b"show");
    }
}

pub fn on_wake(f: impl Fn() + Send + 'static) {
    let Some(listener) = LISTENER.lock().unwrap().take() else { return };
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4];
            if s.read(&mut buf).is_ok_and(|n| n > 0) {
                f();
            }
        }
    });
}

pub fn cleanup() {
    let _ = std::fs::remove_file(socket_path());
}
