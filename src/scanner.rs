//! Reads a USB barcode scanner straight from the kernel input layer.
//!
//! A keyboard-wedge scanner types into whatever window has focus on the machine
//! it is plugged into. When the scanner lives on the server but the browser runs
//! on a phone or a laptop, those keystrokes land nowhere useful. Reading
//! `/dev/input` directly closes that gap: the scan is posted to the local API and
//! every open page sees it through `/api/scan/last`.

use crate::config::Config;
use std::sync::Arc;

/// Linux key codes from `input-event-codes.h`, plus the reader's limits.
#[cfg(target_os = "linux")]
mod evdev {
    pub const EV_KEY: u16 = 0x01;
    pub const KEY_RIGHTSHIFT: u16 = 54;
    pub const KEY_LEFTSHIFT: u16 = 42;
    pub const KEY_ENTER: u16 = 28;
    pub const KEY_KPENTER: u16 = 96;
    pub const KEY_BACKSPACE: u16 = 14;

    /// How long a pause ends a partial scan. A real scan arrives in milliseconds,
    /// so anything this slow was a mistyped character rather than a barcode.
    pub const SCAN_GAP: std::time::Duration = std::time::Duration::from_secs(2);

    /// Longest code accepted from the device, matching the scan endpoint's limit.
    pub const MAX_CODE_LEN: usize = 64;
}

/// Turn on the bridge when `SCANNER_DEVICE` is configured.
pub fn spawn(config: Arc<Config>) {
    let Some(spec) = config
        .scanner_device
        .clone()
        .filter(|s| !s.trim().is_empty())
    else {
        return;
    };

    bridge(config, spec);
}

#[cfg(target_os = "linux")]
fn bridge(config: Arc<Config>, spec: String) {
    use tokio::sync::mpsc;

    let (tx, rx) = mpsc::channel::<String>(16);

    // Resolution happens in the reader thread so the scanner can be plugged in
    // after the service has started.
    if let Err(error) = std::thread::Builder::new()
        .name("spoolodex-scanner".to_string())
        .spawn(move || reader_loop(spec, tx))
    {
        tracing::error!(%error, "could not start the scanner reader thread");
        return;
    }

    let port = config.port;
    tokio::spawn(async move { submit_loop(rx, port).await });
}

#[cfg(not(target_os = "linux"))]
fn bridge(_config: Arc<Config>, spec: String) {
    tracing::warn!(%spec, "SCANNER_DEVICE only works on Linux; ignoring it");
}

/// A full path is used as-is. Anything else is matched against the names in
/// `/dev/input/by-id`, so `0483_0115` or `event-kbd` both find the device.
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

/// Map a key code to the character a scanner would have typed.
#[cfg(target_os = "linux")]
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

/// Blocking reader. Waits for the scanner to appear, and reopens it if the
/// device is unplugged and plugged back in.
#[cfg(target_os = "linux")]
fn reader_loop(spec: String, tx: tokio::sync::mpsc::Sender<String>) {
    use crate::scanner::evdev::*;
    use std::io::Read;

    // `struct input_event` is a timeval followed by type/code/value. Only the
    // tail is needed, and its width depends on the pointer size.
    const RECORD: usize = if cfg!(target_pointer_width = "64") {
        24
    } else {
        16
    };

    tracing::info!(%spec, "scanner bridge waiting for a device");

    let mut shift = false;
    let mut buffer = String::new();
    let mut last_event = std::time::Instant::now();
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
        let mut raw = [0u8; 24];

        loop {
            let record = &mut raw[..RECORD];
            if file.read_exact(record).is_err() {
                tracing::warn!(path = %path.display(), "scanner device closed; waiting");
                break;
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

            if code == KEY_LEFTSHIFT || code == KEY_RIGHTSHIFT {
                shift = value != 0;
                continue;
            }
            // 0 is a release and 2 an autorepeat; only presses matter.
            if value != 1 {
                continue;
            }

            let now = std::time::Instant::now();
            if now.duration_since(last_event) > SCAN_GAP {
                buffer.clear();
            }
            last_event = now;

            if code == KEY_ENTER || code == KEY_KPENTER {
                let scanned = buffer.trim().to_string();
                buffer.clear();
                if scanned.is_empty() {
                    continue;
                }
                if tx.blocking_send(scanned).is_err() {
                    return;
                }
                continue;
            }

            if code == KEY_BACKSPACE {
                buffer.pop();
                continue;
            }

            if let Some(ch) = key_char(code, shift) {
                if buffer.len() < MAX_CODE_LEN {
                    buffer.push(ch);
                }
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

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
    fn resolves_a_full_path_and_a_by_id_fragment() {
        // A path that does not exist resolves to nothing rather than opening it.
        assert!(resolve_device("/dev/input/definitely-not-here").is_none());
        // On a machine with no such device there is simply no match.
        assert!(resolve_device("nothing-matches-this").is_none());
    }
}
