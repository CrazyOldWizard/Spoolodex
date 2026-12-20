//! Reads a USB barcode scanner straight from the kernel input layer.
//!
//! A keyboard-wedge scanner types into whatever window has focus on the machine
//! it is plugged into. When the scanner lives on the server but the browser runs
//! on a phone or a laptop, those keystrokes land nowhere useful. Reading
//! `/dev/input` directly closes that gap: the scan is posted to the local API and
//! every open page sees it through `/api/scan/last`.
//!
//! Without an explicit `scanner_device`, auto-discovery watches every USB
//! keyboard device in `/dev/input/by-id`. A wired scanner and its wireless
//! dongle can enumerate as completely different devices — even with the same
//! vendor and product ID — so selecting by make or USB ID is not reliable.
//! Auto mode only accepts fast, Enter-terminated bursts, so a regular keyboard
//! attached to the same machine does not submit its typing as scans.

use crate::config::Config;
use std::sync::Arc;

/// Linux key codes from `input-event-codes.h`, plus the reader's limits.
#[cfg(any(target_os = "linux", test))]
mod evdev {
    #[cfg(target_os = "linux")]
    pub const EV_KEY: u16 = 0x01;
    pub const KEY_RIGHTSHIFT: u16 = 54;
    pub const KEY_LEFTSHIFT: u16 = 42;
    pub const KEY_ENTER: u16 = 28;
    pub const KEY_KPENTER: u16 = 96;
    pub const KEY_BACKSPACE: u16 = 14;

    /// How long a pause ends a partial scan. A real scan arrives in milliseconds,
    /// so anything this slow was a mistyped character rather than a barcode.
    pub const SCAN_GAP_MS: u64 = 2000;

    /// Longest code accepted from the device, matching the scan endpoint's limit.
    pub const MAX_CODE_LEN: usize = 64;

    /// What makes an automatic keyboard burst look like a scan rather than a
    /// person typing. These match the browser's keyboard-wedge capture.
    pub const MIN_SCAN_LEN: usize = 3;
    pub const MAX_MS_PER_CHAR: u64 = 60;
}

/// How the bridge chooses which input device(s) to read.
#[derive(Debug)]
enum Selection {
    /// One path or `/dev/input/by-id` name, as requested by `scanner_device`.
    One(String),
    /// Every USB HID keyboard device, including ones plugged in later.
    All,
}

/// Turn on the bridge when a device is configured, or when auto-discovery is on.
pub fn spawn(config: Arc<Config>) {
    let explicit = config
        .scanner_device
        .as_deref()
        .map(str::trim)
        .filter(|spec| !spec.is_empty());

    let selection = if let Some(spec) = explicit {
        Some(Selection::One(spec.to_string()))
    } else if config.scanner_auto {
        Some(Selection::All)
    } else {
        None
    };
    if let Some(selection) = selection {
        bridge(config, selection);
    }
}

#[cfg(target_os = "linux")]
fn bridge(config: Arc<Config>, selection: Selection) {
    use tokio::sync::mpsc;

    let (tx, rx) = mpsc::channel::<String>(16);

    let spawned = match selection {
        Selection::One(spec) => std::thread::Builder::new()
            .name("spoolodex-scanner".to_string())
            .spawn(move || reader_loop(spec, tx)),
        Selection::All => std::thread::Builder::new()
            .name("spoolodex-scanner".to_string())
            .spawn(move || auto_reader_loop(tx)),
    };
    if let Err(error) = spawned {
        tracing::error!(%error, "could not start the scanner reader thread");
        return;
    }

    let port = config.port;
    tokio::spawn(async move { submit_loop(rx, port).await });
}

#[cfg(not(target_os = "linux"))]
fn bridge(_config: Arc<Config>, selection: Selection) {
    match selection {
        Selection::One(spec) => {
            tracing::warn!(%spec, "SCANNER_DEVICE only works on Linux; ignoring it");
        }
        Selection::All => {
            tracing::warn!("SCANNER_AUTO only works on Linux; ignoring it");
        }
    }
}

/// A full path is used as-is. Anything else is matched against the names in
/// `/dev/input/by-id`, so `SMART_SI_USB` or `event-kbd` both find the device.
#[cfg(target_os = "linux")]
fn resolve_device(spec: &str) -> Option<std::path::PathBuf> {
    if spec.contains('/') {
        let path = std::path::PathBuf::from(spec);
        return path.exists().then_some(path);
    }

    let needle = spec.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }

    let entries = std::fs::read_dir("/dev/input/by-id").ok()?;
    let mut matches: Vec<std::path::PathBuf> = entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains(&needle)
        })
        .map(|entry| entry.path())
        .collect();

    // Sorted so the choice is stable across restarts.
    matches.sort();
    matches.into_iter().next()
}

/// True for the by-id name of a keyboard-capable input node. HID scanners,
/// including the dongles that receive them, advertise themselves this way.
#[cfg(any(target_os = "linux", test))]
fn is_scanner_candidate_name(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| name == "event-kbd" || name.ends_with("-event-kbd"))
}

/// Keyboard event nodes currently advertised under `dir`, with aliases to the
/// same underlying `/dev/input/eventN` collapsed to one stable path.
#[cfg(target_os = "linux")]
fn keyboard_links(dir: &std::path::Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    use std::collections::HashSet;

    let mut links: Vec<std::path::PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().is_some_and(is_scanner_candidate_name))
        .collect();
    links.sort();

    let mut seen_targets = HashSet::new();
    links.retain(|path| {
        std::fs::canonicalize(path)
            .map(|target| seen_targets.insert(target))
            .unwrap_or(false)
    });
    Ok(links)
}

/// Map a key code to the character a scanner would have typed.
#[cfg(any(target_os = "linux", test))]
fn key_char(code: u16, shift: bool) -> Option<char> {
    let (plain, shifted) = match code {
        2 => ('1', '!'),
        3 => ('2', '@'),
        4 => ('3', '#'),
        5 => ('4', '$'),
        6 => ('5', '%'),
        7 => ('6', '^'),
        8 => ('7', '&'),
        9 => ('8', '*'),
        10 => ('9', '('),
        11 => ('0', ')'),
        12 => ('-', '_'),
        13 => ('=', '+'),
        16 => ('q', 'Q'),
        17 => ('w', 'W'),
        18 => ('e', 'E'),
        19 => ('r', 'R'),
        20 => ('t', 'T'),
        21 => ('y', 'Y'),
        22 => ('u', 'U'),
        23 => ('i', 'I'),
        24 => ('o', 'O'),
        25 => ('p', 'P'),
        26 => ('[', '{'),
        27 => (']', '}'),
        30 => ('a', 'A'),
        31 => ('s', 'S'),
        32 => ('d', 'D'),
        33 => ('f', 'F'),
        34 => ('g', 'G'),
        35 => ('h', 'H'),
        36 => ('j', 'J'),
        37 => ('k', 'K'),
        38 => ('l', 'L'),
        39 => (';', ':'),
        40 => ('\'', '"'),
        41 => ('`', '~'),
        43 => ('\\', '|'),
        44 => ('z', 'Z'),
        45 => ('x', 'X'),
        46 => ('c', 'C'),
        47 => ('v', 'V'),
        48 => ('b', 'B'),
        49 => ('n', 'N'),
        50 => ('m', 'M'),
        51 => (',', '<'),
        52 => ('.', '>'),
        53 => ('/', '?'),
        57 => (' ', ' '),
        // Keypad, which some scanners use for digits.
        71 => ('7', '7'),
        72 => ('8', '8'),
        73 => ('9', '9'),
        74 => ('-', '-'),
        75 => ('4', '4'),
        76 => ('5', '5'),
        77 => ('6', '6'),
        78 => ('+', '+'),
        79 => ('1', '1'),
        80 => ('2', '2'),
        81 => ('3', '3'),
        82 => ('0', '0'),
        83 => ('.', '.'),
        98 => ('/', '/'),
        _ => return None,
    };

    Some(if shift { shifted } else { plain })
}

/// A USB keyboard reports a scan as a quick run of key presses and releases,
/// then Enter. Keeping this state per input device lets several keyboards be
/// read at once without their partial buffers mixing.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Default)]
struct Decoder {
    shift: bool,
    buffer: String,
    started_ms: Option<u64>,
    last_event_ms: Option<u64>,
}

#[cfg(any(target_os = "linux", test))]
impl Decoder {
    fn new() -> Self {
        Self::default()
    }

    /// Feed one `EV_KEY` record. Returns a complete scan on Enter, if one is
    /// eligible. `now_ms` is measured on any monotonic clock; only differences
    /// matter. An explicit device accepts any speed, as it did before; automatic
    /// discovery only accepts scan-shaped bursts.
    fn feed(&mut self, code: u16, value: i32, now_ms: u64, auto: bool) -> Option<String> {
        use evdev::*;

        if code == KEY_LEFTSHIFT || code == KEY_RIGHTSHIFT {
            self.shift = value != 0;
            return None;
        }
        // 0 is a release and 2 an autorepeat; only presses matter.
        if value != 1 {
            return None;
        }

        if self
            .last_event_ms
            .is_some_and(|last| now_ms.saturating_sub(last) > SCAN_GAP_MS)
        {
            self.buffer.clear();
            self.started_ms = None;
        }
        self.last_event_ms = Some(now_ms);

        if code == KEY_ENTER || code == KEY_KPENTER {
            let scanned = self.buffer.trim().to_string();
            let started_ms = self.started_ms.take();
            self.buffer.clear();
            if scanned.is_empty() {
                return None;
            }
            if auto {
                let started_ms = started_ms?;
                let length = scanned.chars().count();
                let fast_enough = now_ms.saturating_sub(started_ms)
                    <= MAX_MS_PER_CHAR.saturating_mul(length as u64);
                if !(MIN_SCAN_LEN..=MAX_CODE_LEN).contains(&length) || !fast_enough {
                    return None;
                }
            }
            return Some(scanned);
        }

        if code == KEY_BACKSPACE {
            self.buffer.pop();
            return None;
        }

        if let Some(ch) = key_char(code, self.shift) {
            if self.buffer.is_empty() {
                self.started_ms = Some(now_ms);
            }
            if self.buffer.len() < MAX_CODE_LEN {
                self.buffer.push(ch);
            }
        }
        None
    }
}

/// Blocking reader for one explicitly configured device. Waits for the scanner
/// to appear, and reopens it if it is unplugged and plugged back in.
#[cfg(target_os = "linux")]
fn reader_loop(spec: String, tx: tokio::sync::mpsc::Sender<String>) {
    tracing::info!(%spec, "scanner bridge waiting for a device");

    let mut reported_missing = false;

    loop {
        let Some(path) = resolve_device(&spec) else {
            if !reported_missing {
                tracing::warn!(
                    %spec,
                    "no matching device in /dev/input/by-id yet; retrying every 5s"
                );
                reported_missing = true;
            }
            std::thread::sleep(std::time::Duration::from_secs(5));
            continue;
        };
        reported_missing = false;

        let mut file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "cannot open scanner device");
                std::thread::sleep(std::time::Duration::from_secs(5));
                continue;
            }
        };

        tracing::info!(path = %path.display(), "scanner device opened");
        let mut decoder = Decoder::new();

        match pump_events(&mut file, &mut decoder, false, &tx) {
            ReadEnd::Shutdown => return,
            ReadEnd::Closed => {
                tracing::warn!(path = %path.display(), "scanner device closed; waiting");
            }
        }

        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

/// Reads key events from an open evdev node until it goes away or the submit
/// task has stopped.
#[cfg(target_os = "linux")]
enum ReadEnd {
    Closed,
    Shutdown,
}

#[cfg(target_os = "linux")]
fn pump_events(
    file: &mut std::fs::File,
    decoder: &mut Decoder,
    auto: bool,
    tx: &tokio::sync::mpsc::Sender<String>,
) -> ReadEnd {
    use evdev::*;
    use std::io::Read;

    // `struct input_event` is a timeval followed by type/code/value. Only the
    // tail is needed, and its width depends on the pointer size.
    const RECORD: usize = if cfg!(target_pointer_width = "64") {
        24
    } else {
        16
    };

    let started = std::time::Instant::now();
    let mut raw = [0u8; 24];

    loop {
        let record = &mut raw[..RECORD];
        if file.read_exact(record).is_err() {
            return ReadEnd::Closed;
        }

        let kind = u16::from_ne_bytes([record[RECORD - 8], record[RECORD - 7]]);
        if kind != EV_KEY {
            continue;
        }

        let code = u16::from_ne_bytes([record[RECORD - 6], record[RECORD - 5]]);
        let value = i32::from_ne_bytes([
            record[RECORD - 4],
            record[RECORD - 3],
            record[RECORD - 2],
            record[RECORD - 1],
        ]);
        let now_ms = started.elapsed().as_millis() as u64;

        if let Some(scanned) = decoder.feed(code, value, now_ms, auto) {
            if tx.blocking_send(scanned).is_err() {
                return ReadEnd::Shutdown;
            }
        }
    }
}

/// Watches for keyboard devices appearing and disappearing. One long-lived
/// worker owns each `/dev/input/by-id` name, so a device may come back as a
/// different `/dev/input/eventN` and the same worker will reopen it.
#[cfg(target_os = "linux")]
fn auto_reader_loop(tx: tokio::sync::mpsc::Sender<String>) {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::thread::JoinHandle;

    let mut workers: HashMap<PathBuf, JoinHandle<()>> = HashMap::new();
    let mut reported_empty = false;
    let mut reported_list_error = false;

    tracing::info!("scanner auto-discovery watching /dev/input/by-id for keyboard devices");

    loop {
        workers.retain(|_, handle| !handle.is_finished());

        match keyboard_links(Path::new("/dev/input/by-id")) {
            Ok(paths) => {
                reported_list_error = false;
                if paths.is_empty() {
                    if !reported_empty {
                        tracing::info!(
                            "no keyboard input devices yet; scanner auto-discovery is still watching"
                        );
                        reported_empty = true;
                    }
                } else {
                    reported_empty = false;
                    for path in paths {
                        if workers.contains_key(&path) {
                            continue;
                        }
                        let worker_path = path.clone();
                        let worker_tx = tx.clone();
                        match std::thread::Builder::new()
                            .name("spoolodex-scanner".to_string())
                            .spawn(move || reader_auto(worker_path, worker_tx))
                        {
                            Ok(handle) => {
                                tracing::info!(
                                    path = %path.display(),
                                    "scanner auto-discovery added keyboard device"
                                );
                                workers.insert(path, handle);
                            }
                            Err(error) => {
                                tracing::warn!(
                                    %error,
                                    path = %path.display(),
                                    "could not start an automatic scanner reader"
                                );
                            }
                        }
                    }
                }
            }
            Err(error) => {
                if !reported_list_error {
                    tracing::warn!(
                        %error,
                        "cannot list /dev/input/by-id for scanner auto-discovery; retrying every second"
                    );
                    reported_list_error = true;
                }
            }
        }

        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// Reads scanner-shaped bursts from one auto-discovered keyboard. Regular
/// keyboard typing is seen at the input layer too, but the cadence filter in
/// `Decoder` keeps it from being posted to the API.
#[cfg(target_os = "linux")]
fn reader_auto(path: std::path::PathBuf, tx: tokio::sync::mpsc::Sender<String>) {
    let mut reported_unavailable = false;

    loop {
        let mut file = match std::fs::File::open(&path) {
            Ok(file) => {
                reported_unavailable = false;
                tracing::info!(
                    path = %path.display(),
                    "scanner auto-discovery opened keyboard device"
                );
                file
            }
            Err(error) => {
                if !reported_unavailable {
                    tracing::warn!(
                        %error,
                        path = %path.display(),
                        "cannot open keyboard device for scanner auto-discovery; retrying every 5s"
                    );
                    reported_unavailable = true;
                }
                std::thread::sleep(std::time::Duration::from_secs(5));
                continue;
            }
        };

        let mut decoder = Decoder::new();
        match pump_events(&mut file, &mut decoder, true, &tx) {
            ReadEnd::Shutdown => return,
            ReadEnd::Closed => {
                tracing::warn!(
                    path = %path.display(),
                    "keyboard device closed; waiting for it to return"
                );
            }
        }

        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

/// Posts each completed scan to the local API, carrying the open session so a
/// spool-then-bin pair closes properly.
#[cfg(target_os = "linux")]
async fn submit_loop(mut rx: tokio::sync::mpsc::Receiver<String>, port: u16) {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default();
    let url = format!("http://127.0.0.1:{port}/api/scan");

    let mut session: Option<String> = None;

    while let Some(code) = rx.recv().await {
        let body = serde_json::json!({ "code": code, "session_id": session });
        let outcome = client.post(&url).json(&body).send().await;

        let value: serde_json::Value = match outcome {
            Ok(response) => response.json().await.unwrap_or_default(),
            Err(error) => {
                tracing::warn!(%error, "scanner could not reach the local API");
                session = None;
                continue;
            }
        };

        let action = value
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        let message = value.get("message").and_then(|v| v.as_str()).unwrap_or("");

        // Only a held spool keeps the session alive.
        session = if action == "awaiting_bin" {
            value
                .get("session_id")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        } else {
            None
        };

        tracing::info!(%code, action, %message, "scanner submitted a scan");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn maps_letters_digits_and_punctuation() {
        assert_eq!(key_char(31, false), Some('s'));
        assert_eq!(key_char(31, true), Some('S'));
        assert_eq!(key_char(11, false), Some('0'));
        assert_eq!(key_char(12, false), Some('-'));
        assert_eq!(key_char(2, false), Some('1'));
        assert_eq!(key_char(98, false), Some('/'));
        assert_eq!(key_char(999, false), None);
    }

    #[test]
    fn only_keyboard_event_links_are_candidates() {
        assert!(is_scanner_candidate_name(OsStr::new(
            "usb-SMART_SI_USB_8888456789-if02-event-kbd"
        )));
        assert!(is_scanner_candidate_name(OsStr::new(
            "usb-0483_0115-event-kbd"
        )));
        assert!(is_scanner_candidate_name(OsStr::new("event-kbd")));
        assert!(!is_scanner_candidate_name(OsStr::new(
            "usb-0483_0115-event-mouse"
        )));
        assert!(!is_scanner_candidate_name(OsStr::new(
            "usb-0483_0115-event-kbd-extra"
        )));
    }

    fn decode_sp_zero(step_ms: u64, auto: bool) -> Option<String> {
        use evdev::*;

        // Shift down, S, S up, P, P up, Shift up, minus, zero, Enter.
        let events = [
            (KEY_LEFTSHIFT, 1),
            (31, 1),
            (31, 0),
            (25, 1),
            (25, 0),
            (KEY_LEFTSHIFT, 0),
            (12, 1),
            (12, 0),
            (11, 1),
            (11, 0),
            (KEY_ENTER, 1),
            (KEY_ENTER, 0),
        ];
        let mut decoder = Decoder::new();
        let mut complete = None;
        for (index, (code, value)) in events.into_iter().enumerate() {
            if let Some(code) = decoder.feed(code, value, 100 + index as u64 * step_ms, auto) {
                complete = Some(code);
            }
        }
        complete
    }

    #[test]
    fn reads_a_fast_shifted_scan() {
        assert_eq!(decode_sp_zero(4, true).as_deref(), Some("SP-0"));
    }

    #[test]
    fn auto_mode_ignores_slow_typing_but_explicit_mode_keeps_it() {
        assert_eq!(decode_sp_zero(200, true), None);
        assert_eq!(decode_sp_zero(200, false).as_deref(), Some("SP-0"));
    }

    #[test]
    fn auto_mode_requires_a_three_character_code() {
        use evdev::*;

        let mut decoder = Decoder::new();
        assert_eq!(decoder.feed(30, 1, 100, true), None);
        assert_eq!(decoder.feed(30, 0, 101, true), None);
        assert_eq!(decoder.feed(48, 1, 104, true), None);
        assert_eq!(decoder.feed(KEY_ENTER, 1, 108, true), None);

        let mut decoder = Decoder::new();
        for (index, code) in [30, 48, 46].into_iter().enumerate() {
            assert_eq!(decoder.feed(code, 1, 100 + index as u64 * 4, true), None);
        }
        assert_eq!(
            decoder.feed(KEY_ENTER, 1, 112, true).as_deref(),
            Some("abc")
        );
    }

    #[test]
    fn a_code_is_capped_at_the_endpoint_limit() {
        use evdev::*;

        let mut decoder = Decoder::new();
        for index in 0..70 {
            assert_eq!(decoder.feed(30, 1, 100 + index, true), None);
        }
        let code = decoder
            .feed(KEY_ENTER, 1, 200, true)
            .expect("a capped scan");
        assert_eq!(code.len(), MAX_CODE_LEN);
        assert!(code.chars().all(|ch| ch == 'a'));
    }

    #[test]
    fn backspace_edits_the_current_burst() {
        use evdev::*;

        let mut decoder = Decoder::new();
        for (index, code) in [30, 48, 46, KEY_BACKSPACE, 48].into_iter().enumerate() {
            decoder.feed(code, 1, 100 + index as u64 * 4, true);
        }
        assert_eq!(
            decoder.feed(KEY_ENTER, 1, 124, true).as_deref(),
            Some("abb")
        );
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::*;

    #[test]
    fn resolves_a_full_path_and_a_by_id_fragment() {
        // A path that does not exist resolves to nothing rather than opening it.
        assert!(resolve_device("/dev/input/definitely-not-here").is_none());
        // On a machine with no such device there is simply no match.
        assert!(resolve_device("nothing-matches-this").is_none());
    }
}
