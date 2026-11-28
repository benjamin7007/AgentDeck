use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;

const SHORTCUT: &str = if cfg!(target_os = "macos") {
    "Cmd+Shift+Space"
} else {
    "Ctrl+Shift+Space"
};
const MAX_HISTORY_ENTRIES: usize = 30;
const MAX_HISTORY_TEXT_BYTES: usize = 64 * 1024;
const NO_TARGET: &str =
    "Open Quick Access with its global shortcut from the destination app to paste.";
const FOCUS_CHANGED: &str =
    "The destination app is no longer focused. Open Quick Access from it again.";

#[derive(Default)]
struct History {
    enabled: bool,
    generation: u64,
    last_seen: Option<[u8; 32]>,
    entries: VecDeque<String>,
}

impl History {
    fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.clear();
            self.last_seen = None;
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    fn observe(&mut self, generation: u64, text: String) -> bool {
        if !self.enabled
            || self.generation != generation
            || text.len() > MAX_HISTORY_TEXT_BYTES
            || text.trim().is_empty()
        {
            return false;
        }
        let fingerprint = Sha256::digest(text.as_bytes()).into();
        if self.last_seen.replace(fingerprint) == Some(fingerprint) {
            return false;
        }
        self.entries.retain(|entry| entry != &text);
        self.entries.push_front(text);
        self.entries.truncate(MAX_HISTORY_ENTRIES);
        true
    }
}

#[derive(Default)]
pub struct PromptDesktop {
    shortcut_available: bool,
    session: Mutex<PasteSession>,
    history: Mutex<History>,
}

#[derive(Default)]
struct PasteSession {
    target: Option<platform::Target>,
    pasting: bool,
}

impl PromptDesktop {
    fn status(&self) -> PromptDesktopStatus {
        let paste_available = lock(&self.session).target.is_some() && platform::supports_paste();
        PromptDesktopStatus {
            shortcut: SHORTCUT,
            shortcut_available: self.shortcut_available,
            paste_available,
            history_enabled: lock(&self.history).enabled,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptDesktopStatus {
    shortcut: &'static str,
    shortcut_available: bool,
    paste_available: bool,
    history_enabled: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let shortcut_available = register_shortcut(app);
    app.manage(PromptDesktop {
        shortcut_available,
        ..Default::default()
    });
    tauri::async_runtime::spawn(watch_history(app.clone()));
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn register_shortcut(app: &AppHandle) -> bool {
    use tauri_plugin_global_shortcut::{Builder, ShortcutState};

    if !platform::supports_shortcut() {
        return false;
    }
    let Ok(builder) = Builder::new().with_shortcut("CommandOrControl+Shift+Space") else {
        return false;
    };
    let plugin = builder
        .with_handler(|app, _, event| {
            if event.state == ShortcutState::Pressed {
                let app_for_main = app.clone();
                let _ = app.run_on_main_thread(move || open_quick_access(&app_for_main));
            }
        })
        .build();
    if let Err(error) = app.plugin(plugin) {
        log::warn!("Prompt shortcut could not be registered: {error}");
        return false;
    }
    true
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn register_shortcut(_: &AppHandle) -> bool {
    false
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn open_quick_access(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let window_focused = window.is_focused().unwrap_or(true);
    // Capture before showing or focusing AgentDeck so a failed launch cannot retarget a paste.
    let state = app.state::<PromptDesktop>();
    {
        let mut session = lock(&state.session);
        if session.pasting {
            return;
        }
        session.target = if window_focused {
            None
        } else {
            platform::capture()
        };
    }

    let _ = window.emit("prompt-quick-open", ());
    crate::restore_main_window(app);
}

async fn watch_history(app: AppHandle) {
    loop {
        tokio::time::sleep(Duration::from_millis(750)).await;
        let state = app.state::<PromptDesktop>();
        let generation = {
            let history = lock(&state.history);
            if !history.enabled {
                continue;
            }
            history.generation
        };
        // X11 clipboard reads can wait on the owner, which may be our own WebView.
        let read_app = app.clone();
        let text =
            tauri::async_runtime::spawn_blocking(move || read_app.clipboard().read_text()).await;
        if let Ok(Ok(text)) = text {
            let changed = lock(&state.history).observe(generation, text);
            if changed {
                let _ = app.emit("prompt-clipboard-history-change", ());
            }
        }
    }
}

#[tauri::command]
pub fn prompt_desktop_status(state: State<'_, PromptDesktop>) -> PromptDesktopStatus {
    state.status()
}

#[tauri::command]
pub fn prompt_desktop_set_history(
    state: State<'_, PromptDesktop>,
    enabled: bool,
) -> Result<PromptDesktopStatus, String> {
    lock(&state.history).set_enabled(enabled);
    Ok(state.status())
}

#[tauri::command]
pub fn prompt_desktop_history(state: State<'_, PromptDesktop>) -> Result<Vec<String>, String> {
    Ok(lock(&state.history).entries.iter().cloned().collect())
}

#[tauri::command]
pub fn prompt_desktop_clear_history(state: State<'_, PromptDesktop>) -> Result<(), String> {
    lock(&state.history).clear();
    Ok(())
}

#[tauri::command]
pub async fn prompt_desktop_dismiss(
    app: AppHandle,
    state: State<'_, PromptDesktop>,
) -> Result<(), String> {
    let target = lock(&state.session).target.take();
    let Some(target) = target else {
        return Ok(());
    };

    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    if window.is_focused().unwrap_or(false) {
        window.hide().map_err(|error| error.to_string())?;
        platform::activate(target);
    }
    Ok(())
}

#[tauri::command]
pub async fn prompt_desktop_paste(
    app: AppHandle,
    state: State<'_, PromptDesktop>,
    text: String,
) -> Result<(), String> {
    if text.is_empty() {
        return Err("There is no text to paste.".into());
    }
    if !platform::supports_paste() {
        return Err("Automatic paste is unavailable on this desktop.".into());
    }
    let target = {
        let mut session = lock(&state.session);
        let target = session.target.take().ok_or(NO_TARGET)?;
        session.pasting = true;
        target
    };
    let result = tauri::async_runtime::spawn_blocking(move || paste_into(&app, target, text)).await;
    lock(&state.session).pasting = false;
    result.map_err(|_| "Could not complete the paste.".to_string())?
}

fn paste_into(app: &AppHandle, target: platform::Target, text: String) -> Result<(), String> {
    let window = app.get_webview_window("main").ok_or(NO_TARGET)?;
    if !window.is_focused().unwrap_or(false) {
        return Err(FOCUS_CHANGED.into());
    }

    // Keep the selected text on the clipboard for a manual retry if focus or injection fails.
    app.clipboard()
        .write_text(text)
        .map_err(|_| "Could not write to the clipboard.".to_string())?;
    if !window.is_focused().unwrap_or(false) {
        return Err(FOCUS_CHANGED.into());
    }
    window.hide().map_err(|error| error.to_string())?;
    platform::activate(target);

    for _ in 0..20 {
        if platform::is_active(target) {
            let result = platform::paste(target);
            if result.is_err() {
                crate::restore_main_window(app);
            }
            return result;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    crate::restore_main_window(app);
    Err(FOCUS_CHANGED.into())
}

#[cfg(target_os = "linux")]
mod platform {
    use x11rb::{
        connection::{Connection, RequestConnection},
        protocol::{
            xproto::{self, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask},
            xtest::{self, ConnectionExt as _},
        },
        rust_connection::RustConnection,
    };

    use super::FOCUS_CHANGED;

    pub type Target = u32;

    pub fn supports_shortcut() -> bool {
        std::env::var_os("DISPLAY").is_some()
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
            && std::env::var_os("XDG_SESSION_TYPE").as_deref() != Some("wayland".as_ref())
    }

    pub fn supports_paste() -> bool {
        supports_shortcut()
    }

    fn active_window(connection: &RustConnection, root: u32) -> Option<Target> {
        let atom = connection
            .intern_atom(true, b"_NET_ACTIVE_WINDOW")
            .ok()?
            .reply()
            .ok()?
            .atom;
        if atom == 0 {
            return None;
        }
        let property = connection
            .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        let window = property.value32()?.next()?;
        (window != 0).then_some(window)
    }

    pub fn capture() -> Option<Target> {
        let (connection, screen) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots[screen].root;
        connection
            .extension_information(xtest::X11_EXTENSION_NAME)
            .ok()??;
        let target = active_window(&connection, root)?;
        let pid_atom = connection
            .intern_atom(true, b"_NET_WM_PID")
            .ok()?
            .reply()
            .ok()?
            .atom;
        if pid_atom != 0 {
            let property = connection
                .get_property(false, target, pid_atom, AtomEnum::CARDINAL, 0, 1)
                .ok()?
                .reply()
                .ok()?;
            if property.value32().and_then(|mut iter| iter.next()) == Some(std::process::id()) {
                return None;
            }
        }
        Some(target)
    }

    pub fn activate(target: Target) {
        let Ok((connection, screen)) = x11rb::connect(None) else {
            return;
        };
        let root = connection.setup().roots[screen].root;
        if !matches!(active_window(&connection, root), Some(window) if window == target) {
            let _ = request_activation(&connection, root, target);
        }
    }

    fn request_activation(connection: &RustConnection, root: u32, target: Target) -> Option<()> {
        let atom = connection
            .intern_atom(true, b"_NET_ACTIVE_WINDOW")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let message = ClientMessageEvent::new(32, target, atom, [1, 0, 0, 0, 0]);
        connection
            .send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            )
            .ok()?
            .check()
            .ok()
    }

    pub fn is_active(target: Target) -> bool {
        x11rb::connect(None)
            .ok()
            .is_some_and(|(connection, screen)| {
                active_window(&connection, connection.setup().roots[screen].root) == Some(target)
                    && focus_is_in(&connection, target) == Some(true)
            })
    }

    fn focus_is_in(connection: &RustConnection, target: Target) -> Option<bool> {
        let mut window = connection.get_input_focus().ok()?.reply().ok()?.focus;
        while window > 1 {
            if window == target {
                return Some(true);
            }
            window = connection.query_tree(window).ok()?.reply().ok()?.parent;
        }
        Some(false)
    }

    fn send_paste(connection: &RustConnection, root: u32) -> Option<()> {
        let setup = connection.setup();
        let first = setup.min_keycode;
        let mapping = connection
            .get_keyboard_mapping(first, setup.max_keycode - first + 1)
            .ok()?
            .reply()
            .ok()?;
        let columns = usize::from(mapping.keysyms_per_keycode);
        if columns == 0 {
            return None;
        }
        let keycode = |keysym| {
            mapping
                .keysyms
                .chunks_exact(columns)
                .position(|key| key[0] == keysym)
                .map(|index| first + index as u8)
        };
        let control = keycode(0xffe3)?; // XK_Control_L
        let v = keycode(u32::from(b'v'))?;
        let modifiers = connection.get_modifier_mapping().ok()?.reply().ok()?;
        let pressed = connection.query_keymap().ok()?.reply().ok()?.keys;
        // Preserve physically held keys instead of injecting a modified shortcut or releasing them.
        let per_modifier = usize::from(modifiers.keycodes_per_modifier());
        if modifiers
            .keycodes
            .iter()
            .enumerate()
            .filter(|(index, key)| **key != 0 && *index / per_modifier != 1)
            .any(|(_, key)| pressed[usize::from(*key / 8)] & (1 << (*key % 8)) != 0)
        {
            return None;
        }
        for (event, keycode) in [
            (xproto::KEY_PRESS_EVENT, control),
            (xproto::KEY_PRESS_EVENT, v),
            (xproto::KEY_RELEASE_EVENT, v),
            (xproto::KEY_RELEASE_EVENT, control),
        ] {
            connection
                .xtest_fake_input(event, keycode, 0, root, 0, 0, 0)
                .ok()?
                .check()
                .ok()?;
        }
        connection.flush().ok()
    }

    pub fn paste(target: Target) -> Result<(), String> {
        let unavailable = || "Could not send the paste shortcut on X11.".to_string();
        let (connection, screen) = x11rb::connect(None).map_err(|_| unavailable())?;
        let root = connection.setup().roots[screen].root;
        // Hold the server only across the final focus check and key dispatch.
        // The X server also releases the grab if this connection closes unexpectedly.
        connection.grab_server().map_err(|_| unavailable())?;
        let result = if active_window(&connection, root) == Some(target)
            && focus_is_in(&connection, target) == Some(true)
        {
            send_paste(&connection, root).ok_or_else(unavailable)
        } else {
            Err(FOCUS_CHANGED.into())
        };
        if let Ok(ungrab) = connection.ungrab_server() {
            let _ = ungrab.check();
        }
        result
    }
}

#[cfg(windows)]
mod platform {
    use std::{mem::size_of, ptr};
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYEVENTF_KEYUP, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_V,
            },
            WindowsAndMessaging::{
                GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
            },
        },
    };

    use super::FOCUS_CHANGED;

    #[derive(Clone, Copy, PartialEq)]
    pub struct Target {
        window: usize,
        process_id: u32,
    }

    pub fn supports_shortcut() -> bool {
        true
    }

    pub fn supports_paste() -> bool {
        true
    }

    pub fn capture() -> Option<Target> {
        let mut process_id = 0;
        // SAFETY: GetWindowThreadProcessId receives a valid out pointer; HWND is opaque.
        let window = unsafe {
            let window = GetForegroundWindow();
            GetWindowThreadProcessId(window, ptr::addr_of_mut!(process_id));
            window
        };
        (!window.is_null() && process_id != 0 && process_id != std::process::id()).then_some(
            Target {
                window: window as usize,
                process_id,
            },
        )
    }

    pub fn activate(target: Target) {
        if !is_active(target) {
            // SAFETY: HWND is opaque. Check its PID before activating to reject stale handles.
            unsafe {
                let window = target.window as HWND;
                let mut process_id = 0;
                GetWindowThreadProcessId(window, ptr::addr_of_mut!(process_id));
                if process_id == target.process_id {
                    SetForegroundWindow(window);
                }
            }
        }
    }

    pub fn is_active(target: Target) -> bool {
        capture() == Some(target)
    }

    pub fn paste(target: Target) -> Result<(), String> {
        let key = |code, flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: code,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let inputs = [
            key(VK_CONTROL, 0),
            key(VK_V, 0),
            key(VK_V, KEYEVENTF_KEYUP),
            key(VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        for modifier in [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN] {
            // SAFETY: GetAsyncKeyState accepts a virtual key code.
            if unsafe { GetAsyncKeyState(i32::from(modifier)) } < 0 {
                return Err("Release the modifier keys before pasting.".into());
            }
        }
        if !is_active(target) {
            return Err(FOCUS_CHANGED.into());
        }
        // SAFETY: inputs is an initialized array of INPUT records with the Win32 ABI.
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent == inputs.len() as u32 {
            Ok(())
        } else {
            Err("Windows could not send the paste shortcut to the destination app.".into())
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use core_graphics::event::{CGEvent, CGEventFlags};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication, NSWorkspace};

    use super::FOCUS_CHANGED;

    pub type Target = i32;
    const ANSI_V: u16 = 0x09; // kVK_ANSI_V in the macOS virtual keycodes

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    pub fn supports_shortcut() -> bool {
        true
    }

    pub fn supports_paste() -> bool {
        // SAFETY: This system permission query has no input arguments.
        unsafe { AXIsProcessTrusted() }
    }

    pub fn capture() -> Option<Target> {
        let process = NSWorkspace::sharedWorkspace()
            .frontmostApplication()?
            .processIdentifier();
        (process > 0 && process as u32 != std::process::id()).then_some(process)
    }

    pub fn activate(target: Target) {
        if !is_active(target) {
            if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(target)
            {
                let _ = app.activateWithOptions(NSApplicationActivationOptions::empty());
            }
        }
    }

    pub fn is_active(target: Target) -> bool {
        capture() == Some(target)
    }

    pub fn paste(target: Target) -> Result<(), String> {
        let unavailable = |_| "Could not create the macOS paste shortcut.".to_string();
        let source =
            CGEventSource::new(CGEventSourceStateID::CombinedSessionState).map_err(unavailable)?;
        let down =
            CGEvent::new_keyboard_event(source.clone(), ANSI_V, true).map_err(unavailable)?;
        let up = CGEvent::new_keyboard_event(source, ANSI_V, false).map_err(unavailable)?;
        if !is_active(target) {
            return Err(FOCUS_CHANGED.into());
        }
        for event in [down, up] {
            event.set_flags(CGEventFlags::CGEventFlagCommand);
            event.post_to_pid(target);
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    pub type Target = ();

    pub fn supports_paste() -> bool {
        false
    }

    pub fn activate(_: Target) {}

    pub fn is_active(_: Target) -> bool {
        false
    }

    pub fn paste(_: Target) -> Result<(), String> {
        Err("Automatic paste is unavailable on this desktop.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_history_is_opt_in_and_bounded() {
        let mut history = History::default();
        assert!(!history.observe(0, "secret".into()));
        history.set_enabled(true);

        let generation = history.generation;
        assert!(!history.observe(0, "previous sample".into()));
        assert!(!history.observe(generation, " ".into()));
        assert!(!history.observe(generation, "a".repeat(MAX_HISTORY_TEXT_BYTES + 1)));
        for i in 0..=MAX_HISTORY_ENTRIES {
            assert!(history.observe(generation, i.to_string()));
        }
        assert_eq!(history.entries.len(), MAX_HISTORY_ENTRIES);
        assert!(history.observe(generation, "1".into()));
        assert_eq!(history.entries[0], "1");
        assert_eq!(
            history.entries.iter().filter(|entry| *entry == "1").count(),
            1
        );

        history.set_enabled(false);
        assert!(history.entries.is_empty());
        assert_eq!(history.last_seen, None);
        assert!(!history.observe(history.generation, "secret".into()));
    }

    #[test]
    fn clearing_history_drops_in_flight_and_unchanged_clipboard_samples() {
        let mut history = History::default();
        history.set_enabled(true);
        let generation = history.generation;
        assert!(history.observe(generation, "one".into()));

        history.clear();
        assert!(history.entries.is_empty());
        assert!(!history.observe(generation, "pending".into()));
        assert!(!history.observe(history.generation, "one".into()));
        assert!(history.observe(history.generation, "two".into()));
    }
}
