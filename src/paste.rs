//! Auto-paste: a virtual keyboard on `/dev/uinput` plus target detection
//! through the niri IPC.
//!
//! X11 let us shell out to `xdotool key ctrl+v` and ask `xprop` what the
//! target window was. Under Wayland neither exists, so we synthesise the
//! keystroke one layer lower — through the kernel's uinput device, which
//! systemd's `uaccess` ACL already makes writable for the logged-in user —
//! and ask the compositor itself which window is focused.

use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, InputEvent, KeyCode, KeyEvent};
use std::process::Command;

/// Terminals bind Ctrl+V to something else (SIGQUIT, line kill, nothing), so
/// they need Ctrl+Shift+V. Everything else gets the standard Ctrl+V.
const TERMINAL_APP_IDS: &[&str] = &[
    "gnome-terminal",
    "gnome.terminal",
    "konsole",
    "xterm",
    "alacritty",
    "kitty",
    "urxvt",
    "rxvt",
    "terminator",
    "tilix",
    "foot",
    "wezterm",
    "guake",
    "yakuake",
    "termite",
    "xfce4-terminal",
    "mate-terminal",
    "lxterminal",
    "deepin-terminal",
    "qterminal",
    "blackbox",
    "ptyxis",
    "ghostty",
    "rio",
];

pub struct VirtualKeyboard {
    device: VirtualDevice,
}

impl VirtualKeyboard {
    /// Opens `/dev/uinput` and registers a keyboard capable of the three keys
    /// we ever press. Fails when the uaccess ACL is missing — the caller is
    /// expected to degrade to clipboard-only rather than treat this as fatal.
    pub fn open() -> Result<Self, String> {
        let mut keys = AttributeSet::<KeyCode>::new();
        keys.insert(KeyCode::KEY_LEFTCTRL);
        keys.insert(KeyCode::KEY_LEFTSHIFT);
        keys.insert(KeyCode::KEY_V);

        let device = VirtualDevice::builder()
            .map_err(|e| format!("/dev/uinput: {e}"))?
            .name("vooox virtual keyboard")
            .with_keys(&keys)
            .map_err(|e| format!("uinput keys: {e}"))?
            .build()
            .map_err(|e| format!("uinput build: {e}"))?;

        Ok(VirtualKeyboard { device })
    }

    /// Presses Ctrl+V, or Ctrl+Shift+V when `shift` is set. Modifiers are
    /// released in reverse order so no key is left stuck if the target
    /// application is slow to read its input queue.
    pub fn paste(&mut self, shift: bool) -> Result<(), String> {
        let mut events: Vec<InputEvent> = Vec::with_capacity(8);
        let key = |k: KeyCode, down: bool| -> InputEvent {
            KeyEvent::new(k, if down { 1 } else { 0 }).into()
        };

        events.push(key(KeyCode::KEY_LEFTCTRL, true));
        if shift {
            events.push(key(KeyCode::KEY_LEFTSHIFT, true));
        }
        events.push(key(KeyCode::KEY_V, true));
        events.push(key(KeyCode::KEY_V, false));
        if shift {
            events.push(key(KeyCode::KEY_LEFTSHIFT, false));
        }
        events.push(key(KeyCode::KEY_LEFTCTRL, false));

        self.device
            .emit(&events)
            .map_err(|e| format!("uinput emit: {e}"))
    }
}

/// The `app_id` of the currently focused window, via `niri msg -j
/// focused-window`. Returns None when niri isn't running or nothing is
/// focused — callers fall back to the non-terminal paste shortcut.
pub fn focused_app_id() -> Option<String> {
    let out = Command::new("niri")
        .args(["msg", "-j", "focused-window"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    value
        .get("app_id")?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

// ── clipboard ─────────────────────────────────────────────────────────────
//
// Wayland only lets a client set the selection if it can present a serial
// from a recent input event — in practice, if it has focus. The dictation
// overlay deliberately never takes focus, so GTK's clipboard API silently
// does nothing for us. `wl-copy` uses the wlr-data-control protocol instead,
// which is designed for exactly this case (clipboard managers, scripts) and
// needs no focus.

/// Puts `text` on the clipboard. Returns false when wl-copy is unavailable or
/// failed, so the caller can fall back to the GTK clipboard.
pub fn clipboard_set(text: &str) -> bool {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = match Command::new("wl-copy")
        .arg("--type")
        .arg("text/plain;charset=utf-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(text.as_bytes()).is_err() {
            return false;
        }
    }
    matches!(child.wait(), Ok(status) if status.success())
}

/// Clears the clipboard. Used when the previous contents weren't text and
/// therefore can't be restored verbatim.
pub fn clipboard_clear() -> bool {
    matches!(
        Command::new("wl-copy").arg("--clear").status(),
        Ok(status) if status.success()
    )
}

/// Current clipboard text, or None when empty or not text.
pub fn clipboard_get() -> Option<String> {
    let out = Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/plain;charset=utf-8"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

pub fn is_terminal(app_id: &str) -> bool {
    let lc = app_id.to_lowercase();
    TERMINAL_APP_IDS.iter().any(|t| lc.contains(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_terminals() {
        assert!(is_terminal("Alacritty"));
        assert!(is_terminal("kitty"));
        assert!(is_terminal("com.mitchellh.ghostty"));
        assert!(is_terminal("org.gnome.Terminal"));
    }

    #[test]
    fn does_not_flag_regular_apps() {
        assert!(!is_terminal("firefox"));
        assert!(!is_terminal("org.gnome.TextEditor"));
        assert!(!is_terminal(""));
    }
}
