use crate::audio;
use crate::config::{Config, PanelMode};
use crate::history::{History, HistoryEntry};
use crate::layer_window;
use crate::paste::{self, VirtualKeyboard};
use crate::models;
use crate::tray::AppCommand;
use crossbeam_channel::Sender;
use std::collections::VecDeque;
use std::rc::Rc;
use std::cell::{Cell, RefCell};
use glib;
use gtk4::prelude::*;
use gtk4::{
    gio, Application, ApplicationWindow, Box as GtkBox, CssProvider, DrawingArea, Label, LevelBar,
    MenuButton, Orientation, ScrolledWindow, Separator, TextView,
};

const CSS: &str = r#"
.status-rec  { color: #ff4444; font-weight: bold; }
.status-proc { color: #ffaa00; font-weight: bold; }
.status-idle { color: #888888; }
.copy-btn-done { background-color: #26a269; color: white; }
.history-time  { font-size: 11px; color: #888888; }
.toast { color: #26a269; font-size: 14px; }
window.dictation-window { background: transparent; }
.panel-root {
    border-radius: 12px;
    border: 1px solid alpha(currentColor, 0.12);
}

/* ── icon mode (pill) ───────────────────────────────────────────── */
.panel-pill {
    background-color: rgba(20, 20, 20, 0.95);
    border-radius: 20px;
    padding: 6px 14px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: #dddddd;
}
.icon-transcript-preview {
    color: #f5f5f5;
    background-color: rgba(22, 22, 24, 0.68);
    border-radius: 12px;
    padding: 7px 12px;
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.85);
    font-size: 13px;
    font-style: italic;
}
.pill-dot {
    color: #ff4444;
    font-size: 16px;
    font-weight: bold;
    animation: pill-pulse 1s ease-in-out infinite;
}
@keyframes pill-pulse {
    0%   { opacity: 0.35; }
    50%  { opacity: 1.0;  }
    100% { opacity: 0.35; }
}
.pill-dot-proc {
    color: #ffaa00;
    animation: none;
    opacity: 1.0;
}
.pill-dot-done {
    color: #26a269;
    animation: none;
    opacity: 1.0;
}
.pill-timer {
    color: #cccccc;
    font-size: 12px;
    font-family: monospace;
}
"#;

const PILL_W: i32 = 150;
const PILL_H: i32 = 40;
const PREVIEW_WIDTH: i32 = 400;
const PREVIEW_HORIZONTAL_PADDING: i32 = 24;
const PREVIEW_LINES: usize = 3;
const WIN_W: i32 = 480;
const WIN_H: i32 = 260;
const WAVE_BARS: usize = 14;
const WAVE_W: i32 = 80;
const WAVE_H: i32 = 22;

pub struct DictationPanel {
    window: ApplicationWindow,
    // window-mode children
    window_layout: GtkBox,
    status_label: Label,
    timer_label: Label,
    level_bar: LevelBar,
    text_view: TextView,
    toast_label: Label,
    // icon-mode (pill) children
    icon_layout: GtkBox,
    icon_preview: Label,
    pill_dot: Label,
    pill_waveform: DrawingArea,
    pill_phase: Rc<Cell<PillPhase>>,
    pill_timer: Label,
    // shared state
    level_meter: Rc<RefCell<Option<audio::LevelMeter>>>,
    level_history: Rc<RefCell<VecDeque<f32>>>,
    timer_source: Rc<RefCell<Option<glib::SourceId>>>,
    timer_seconds: Rc<RefCell<u32>>,
    base_text: Rc<RefCell<String>>,
    mode: Rc<Cell<PanelMode>>,
    mode_action: gio::SimpleAction,
    model_action: gio::SimpleAction,
    model_menu: gio::Menu,
    processing_started_at: Rc<Cell<Option<std::time::Instant>>>,
    /// Virtual keyboard on /dev/uinput, opened once at startup. None when the
    /// device isn't writable — auto-paste then degrades to clipboard-only.
    virtual_kb: Rc<RefCell<Option<VirtualKeyboard>>>,
    /// Set by [`arm_auto_paste`] before stop_recording is called; consumed
    /// by [`finish`] to decide whether to simulate Ctrl+V.
    pending_auto_paste: Rc<Cell<bool>>,
}

impl DictationPanel {
    pub fn new(
        app: &Application,
        cmd_tx: Sender<AppCommand>,
        config: Rc<RefCell<Config>>,
    ) -> Self {
        install_css();
        let initial_mode = config.borrow().panel_mode;

        // ── widgets ───────────────────────────────────────────────────────
        let status_label = build_status_label();
        let timer_label = build_timer_label();
        let level_bar = build_level_bar();
        let model_menu = gio::Menu::new();
        let menu_btn = build_menu_button(&model_menu);
        let header_box = build_header_box(&status_label, &timer_label, &level_bar, &menu_btn);

        let text_view = build_text_view();
        let text_scroll = ScrolledWindow::builder()
            .vexpand(true)
            .min_content_height(80)
            .build();
        text_scroll.set_child(Some(&text_view));

        let toast_label = build_toast_label();
        let window_layout = build_window_layout(&header_box, &text_scroll, &toast_label);

        let level_history: Rc<RefCell<VecDeque<f32>>> = Rc::new(RefCell::new(
            std::iter::repeat(0.0).take(WAVE_BARS).collect(),
        ));
        let pill_phase: Rc<Cell<PillPhase>> = Rc::new(Cell::new(PillPhase::Recording));
        let waveform = build_waveform_area(Rc::clone(&level_history), Rc::clone(&pill_phase));
        let pill_dot = build_pill_dot();
        let pill_timer = build_pill_timer();
        // Prototype: keep a short, readable tail of the live transcript above the pill.
        let icon_preview = Label::builder()
            .css_classes(["icon-transcript-preview"])
            .halign(gtk4::Align::Center)
            .xalign(0.0)
            .width_request(PREVIEW_WIDTH)
            .visible(false)
            .build();
        let icon_layout = GtkBox::new(Orientation::Vertical, 6);
        icon_layout.set_halign(gtk4::Align::Center);
        icon_layout.append(&icon_preview);
        icon_layout.append(&build_pill_layout(&pill_dot, &waveform, &pill_timer));

        // ── window ────────────────────────────────────────────────────────
        let outer = GtkBox::new(Orientation::Vertical, 0);
        outer.append(&window_layout);
        outer.append(&icon_layout);
        let window = build_window(app, initial_mode, &outer);
        set_initial_layout_visibility(initial_mode, &window_layout, &icon_layout);

        // ── actions, gestures, lifecycle ──────────────────────────────────
        let (mode_action, model_action) = wire_kebab_actions(&window, &cmd_tx, initial_mode);
        wire_close_request(&window);

        // Overlay layer surface, anchored bottom-center. Done before the first
        // present() so the compositor never sees a plain toplevel.
        layer_window::init_overlay(&window);
        layer_window::set_editable(&window, initial_mode == PanelMode::Window);

        let virtual_kb = match VirtualKeyboard::open() {
            Ok(kb) => Some(kb),
            Err(e) => {
                eprintln!("[auto-paste] no virtual keyboard: {e} — clipboard only");
                None
            }
        };

        DictationPanel {
            window,
            window_layout,
            status_label,
            timer_label,
            level_bar,
            text_view,
            toast_label,
            icon_layout,
            icon_preview,
            pill_dot,
            pill_waveform: waveform,
            pill_phase,
            pill_timer,
            level_meter: Rc::new(RefCell::new(None)),
            level_history,
            timer_source: Rc::new(RefCell::new(None)),
            timer_seconds: Rc::new(RefCell::new(0)),
            base_text: Rc::new(RefCell::new(String::new())),
            mode: Rc::new(Cell::new(initial_mode)),
            mode_action,
            model_action,
            model_menu,
            processing_started_at: Rc::new(Cell::new(None)),
            virtual_kb: Rc::new(RefCell::new(virtual_kb)),
            pending_auto_paste: Rc::new(Cell::new(false)),
        }
    }

    pub fn set_model_loading(&self) {
        self.status_label.set_text("Modell wird geladen …");
        self.model_action.set_enabled(false);
    }

    pub fn set_active_model(&self, model: Option<&str>) {
        self.model_action.set_state(&model.unwrap_or_default().to_variant());
        self.model_action.set_enabled(true);
        self.refresh_model_menu(&models::downloaded());
        self.status_label.set_text(if model.is_some() { "○ Bereit" } else { "Kein Modell aktiv" });
    }

    pub fn refresh_model_menu(&self, downloaded: &[&str]) {
        let active = self.model_action.state().and_then(|state| state.get::<String>());
        self.model_menu.remove_all();
        for (id, label) in models::menu_choices(downloaded, active.as_deref()) {
            let item = gio::MenuItem::new(Some(&label), None);
            item.set_action_and_target_value(Some("panel.model"), Some(&id.to_variant()));
            self.model_menu.append_item(&item);
        }
    }

    /// Switch between Window and Icon modes. Idempotent.
    pub fn apply_mode(&self, mode: PanelMode) {
        if self.mode.get() == mode {
            return;
        }
        self.mode.set(mode);
        self.mode_action.set_state(&mode.as_str().to_variant());

        layer_window::set_editable(&self.window, mode == PanelMode::Window);

        match mode {
            PanelMode::Window => {
                self.icon_layout.set_visible(false);
                self.window_layout.set_visible(true);
                self.window.set_default_size(WIN_W, WIN_H);
            }
            PanelMode::Icon => {
                self.window_layout.set_visible(false);
                self.icon_layout.set_visible(true);
                self.window.set_default_size(PILL_W, PILL_H);
                self.set_pill_dot_state(PillDot::Recording);
                self.pill_phase.set(PillPhase::Recording);
            }
        }
    }

    fn set_pill_dot_state(&self, state: PillDot) {
        self.pill_dot.remove_css_class("pill-dot-proc");
        self.pill_dot.remove_css_class("pill-dot-done");
        match state {
            PillDot::Recording => { /* base .pill-dot class only — pulses red */ }
            PillDot::Processing => self.pill_dot.add_css_class("pill-dot-proc"),
        }
    }

    pub fn show_recording(&self, device: &cpal::Device) {
        self.icon_preview.set_visible(false);
        if let Some(id) = self.timer_source.borrow_mut().take() {
            id.remove();
        }

        // Window-mode text-view append/replace logic
        if self.mode.get() == PanelMode::Window {
            if self.text_view.has_focus() {
                let buf = self.text_view.buffer();
                let mut existing: String =
                    buf.text(&buf.start_iter(), &buf.end_iter(), false).into();
                if !existing.is_empty() && !existing.ends_with(' ') {
                    existing.push(' ');
                    buf.insert(&mut buf.end_iter(), " ");
                }
                *self.base_text.borrow_mut() = existing;
            } else {
                self.text_view.buffer().set_text("");
                *self.base_text.borrow_mut() = String::new();
            }
        } else {
            // Icon mode starts each transcript without a previous text prefix.
            self.text_view.buffer().set_text("");
            *self.base_text.borrow_mut() = String::new();
        }

        // window-mode status
        self.status_label.set_text("● Aufnahme");
        self.status_label.remove_css_class("status-proc");
        self.status_label.remove_css_class("status-idle");
        self.status_label.add_css_class("status-rec");

        // icon-mode visuals
        self.set_pill_dot_state(PillDot::Recording);
        self.pill_phase.set(PillPhase::Recording);
        // reset waveform history
        {
            let mut hist = self.level_history.borrow_mut();
            for v in hist.iter_mut() {
                *v = 0.0;
            }
        }
        self.pill_timer.set_text("00:00");

        // start level meter — drives BOTH the LevelBar (window mode)
        // and the DrawingArea history (icon mode)
        *self.level_meter.borrow_mut() = None;
        match audio::LevelMeter::start(device) {
            Ok(meter) => {
                *self.level_meter.borrow_mut() = Some(meter);

                // 50 ms: update the window-mode LevelBar.
                let meter_rc = Rc::clone(&self.level_meter);
                let bar = self.level_bar.clone();
                glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
                    match meter_rc.borrow().as_ref() {
                        Some(m) => {
                            bar.set_value(m.get() as f64);
                            glib::ControlFlow::Continue
                        }
                        None => {
                            bar.set_value(0.0);
                            glib::ControlFlow::Break
                        }
                    }
                });

                // 70 ms: shift the waveform history and redraw the pill.
                let meter_rc = Rc::clone(&self.level_meter);
                let hist = Rc::clone(&self.level_history);
                let area = self.pill_waveform.clone();
                glib::timeout_add_local(std::time::Duration::from_millis(70), move || {
                    let Some(level) = meter_rc.borrow().as_ref().map(|m| m.get()) else {
                        return glib::ControlFlow::Break;
                    };
                    let mut h = hist.borrow_mut();
                    if h.len() == WAVE_BARS {
                        h.pop_front();
                    }
                    h.push_back(level);
                    drop(h);
                    area.queue_draw();
                    glib::ControlFlow::Continue
                });
            }
            Err(e) => eprintln!("[panel] level meter: {e}"),
        }

        // 1-second timer (both modes)
        *self.timer_seconds.borrow_mut() = 0;
        self.timer_label.set_text("00:00");
        self.pill_timer.set_text("00:00");
        let secs_rc = Rc::clone(&self.timer_seconds);
        let lbl = self.timer_label.clone();
        let pill_lbl = self.pill_timer.clone();
        let id = glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            let mut s = secs_rc.borrow_mut();
            *s += 1;
            let txt = format!("{:02}:{:02}", *s / 60, *s % 60);
            lbl.set_text(&txt);
            pill_lbl.set_text(&txt);
            glib::ControlFlow::Continue
        });
        *self.timer_source.borrow_mut() = Some(id);

        gtk4::prelude::GtkWindowExt::set_focus(&self.window, None::<&gtk4::Widget>);
        self.window.present();
    }

    pub fn show_processing(&self) {
        *self.level_meter.borrow_mut() = None;
        if let Some(id) = self.timer_source.borrow_mut().take() {
            id.remove();
        }
        self.status_label.set_text("⏳ Verarbeitung…");
        self.status_label.remove_css_class("status-rec");
        self.status_label.remove_css_class("status-idle");
        self.status_label.add_css_class("status-proc");

        // icon-mode: switch waveform to traveling sine wave in orange.
        self.set_pill_dot_state(PillDot::Processing);
        self.pill_phase.set(PillPhase::Processing);
        self.processing_started_at.set(Some(std::time::Instant::now()));
        self.start_processing_animation();
    }

    /// Drive the pill waveform with a traveling sine wave during processing.
    fn start_processing_animation(&self) {
        let hist = Rc::clone(&self.level_history);
        let area = self.pill_waveform.clone();
        let phase = Rc::clone(&self.pill_phase);
        let start = std::time::Instant::now();
        glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
            if phase.get() != PillPhase::Processing {
                return glib::ControlFlow::Break;
            }
            let t = start.elapsed().as_secs_f32();
            {
                let mut h = hist.borrow_mut();
                let count = h.len();
                for (i, slot) in h.iter_mut().enumerate() {
                    // sine wave moving left→right, normalized to 0..1
                    let phase_offset = i as f32 / count.max(1) as f32 * std::f32::consts::TAU;
                    let v = (t * 5.5 - phase_offset).sin() * 0.5 + 0.5;
                    // shape into draw_func's expected linear-level scale —
                    // pre-square so sqrt() in draw_func produces a clean curve
                    let amp = 0.18 + 0.62 * v; // ~0.18..0.80
                    *slot = amp * amp;
                }
            }
            area.queue_draw();
            glib::ControlFlow::Continue
        });
    }

    pub fn text_view_text(&self) -> String {
        let buf = self.text_view.buffer();
        buf.text(&buf.start_iter(), &buf.end_iter(), false).into()
    }

    pub fn set_preview(&self, text: &str) {
        self.set_transcript(text);
        let text = text.trim();
        let layout = self.icon_preview.create_pango_layout(Some(text));
        let preview = last_preview_lines(text, &layout);
        self.icon_preview.set_text(&preview);
        self.icon_preview.set_visible(!preview.is_empty());
    }

    pub fn set_transcript(&self, text: &str) {
        let base = self.base_text.borrow();
        let full = format!("{}{}", *base, text);
        self.text_view.buffer().set_text(&full);
    }

    pub fn append_segment(&self, seg: &str) {
        let buf = self.text_view.buffer();
        let existing = buf.text(&buf.start_iter(), &buf.end_iter(), false);
        let to_insert = if existing.is_empty()
            || existing.ends_with(' ')
            || seg.starts_with(' ')
        {
            seg.to_string()
        } else {
            format!(" {seg}")
        };
        buf.insert(&mut buf.end_iter(), &to_insert);
    }

    pub fn finish(&self, full_text: &str, cfg: &Config, history: Rc<RefCell<History>>) {
        self.icon_preview.set_visible(false);
        self.status_label.set_text("○ Bereit");
        self.status_label.remove_css_class("status-proc");
        self.status_label.remove_css_class("status-rec");
        self.status_label.add_css_class("status-idle");
        self.timer_label.set_text("");

        // Keep the processing animation visible for at least 600 ms so the
        // user actually sees it even if whisper returns very quickly.
        let min_processing = std::time::Duration::from_millis(600);
        let remaining = self
            .processing_started_at
            .get()
            .and_then(|t| min_processing.checked_sub(t.elapsed()))
            .unwrap_or(std::time::Duration::ZERO);

        if full_text.is_empty() {
            if self.mode.get() == PanelMode::Icon {
                let panel_window = self.window.clone();
                let phase = Rc::clone(&self.pill_phase);
                let dot = self.pill_dot.clone();
                glib::timeout_add_local_once(remaining, move || {
                    phase.set(PillPhase::Recording);
                    dot.remove_css_class("pill-dot-proc");
                    dot.remove_css_class("pill-dot-done");
                    panel_window.set_visible(false);
                });
            }
            return;
        }

        let auto_paste = self.pending_auto_paste.replace(false);
        self.toast_label.set_text(if auto_paste {
            "✓ Eingefügt"
        } else {
            "✓ In Zwischenablage kopiert"
        });
        let lbl = self.toast_label.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
            lbl.set_text("");
        });

        // Clipboard handling goes through wl-copy rather than GTK: a Wayland
        // client may only set the selection while it holds focus, and this
        // panel deliberately never does (see layer_window.rs). wl-copy uses
        // wlr-data-control, which has no such requirement.
        if auto_paste {
            // Save the user's existing clipboard contents, paste the
            // transcript, then restore the original once the paste has
            // landed — so dictating doesn't clobber what the user had.
            //
            // Only text can be preserved this way; anything else (image,
            // files) is cleared afterwards instead.
            let prev = paste::clipboard_get();
            if !set_clipboard(full_text) {
                eprintln!("[clipboard] could not set contents — is wl-clipboard installed?");
            }

            // Give the compositor a moment to hand over selection ownership
            // before the paste keystroke asks for it back.
            let handover = remaining + std::time::Duration::from_millis(150);
            schedule_auto_paste(Rc::clone(&self.virtual_kb), handover);

            let restore_after = handover + std::time::Duration::from_millis(800);
            glib::timeout_add_local_once(restore_after, move || match prev {
                Some(t) => {
                    paste::clipboard_set(&t);
                }
                None => {
                    paste::clipboard_clear();
                }
            });
        } else if !set_clipboard(full_text) {
            eprintln!("[clipboard] could not set contents — is wl-clipboard installed?");
        }

        // icon-mode: hold processing animation for min duration, then play
        // the green-sweep "done" animation, which hides the pill at its end.
        if self.mode.get() == PanelMode::Icon {
            let dot = self.pill_dot.clone();
            let phase = Rc::clone(&self.pill_phase);
            let timer_lbl = self.pill_timer.clone();
            let hist = Rc::clone(&self.level_history);
            let area = self.pill_waveform.clone();
            let panel_window = self.window.clone();
            glib::timeout_add_local_once(remaining, move || {
                // Stop the processing animation timer.
                phase.set(PillPhase::Done);
                dot.remove_css_class("pill-dot-proc");
                dot.add_css_class("pill-dot-done");
                timer_lbl.set_text("");
                start_done_animation(hist, area, phase, dot, panel_window);
            });
        }

        let entry = HistoryEntry {
            text: full_text.to_string(),
            timestamp: crate::history::now_rfc3339(),
            model: cfg.model.clone(),
            language: cfg.language.clone(),
        };
        history.borrow_mut().push(entry);
    }

    /// Arm auto-paste for the next [`finish`] call. Consumed (cleared) by
    /// finish; harmless to set repeatedly.
    pub fn arm_auto_paste(&self, on: bool) {
        self.pending_auto_paste.set(on);
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }
}

#[derive(Clone, Copy)]
enum PillDot {
    Recording,
    Processing,
}

/// Green "done" sweep across the pill waveform:
/// a single bright peak travels left→right, leaving a settled trail
/// behind it, then everything fades to zero and the pill hides.
fn start_done_animation(
    hist: Rc<RefCell<VecDeque<f32>>>,
    area: DrawingArea,
    phase: Rc<Cell<PillPhase>>,
    dot: Label,
    win: ApplicationWindow,
) {
    let start = std::time::Instant::now();
    let sweep_dur = 0.55_f32;
    let fade_dur = 0.45_f32;
    let total_dur = sweep_dur + fade_dur;

    glib::timeout_add_local(std::time::Duration::from_millis(35), move || {
        if phase.get() != PillPhase::Done {
            return glib::ControlFlow::Break;
        }
        let t = start.elapsed().as_secs_f32();
        if t >= total_dur {
            win.set_visible(false);
            dot.remove_css_class("pill-dot-done");
            phase.set(PillPhase::Recording);
            area.queue_draw();
            return glib::ControlFlow::Break;
        }

        let n = {
            let h = hist.borrow();
            h.len().max(1) as f32
        };
        let mut h = hist.borrow_mut();
        for (i, slot) in h.iter_mut().enumerate() {
            let i_f = i as f32;
            let v: f32 = if t < sweep_dur {
                let progress = t / sweep_dur * n;
                // Triangle pulse around `progress`, width ~1.4 bars.
                let dist = (progress - i_f).abs();
                let pulse = (1.0_f32 - dist / 1.4).max(0.0);
                // Bars already passed by the sweep settle at ~0.45.
                let settled: f32 = if progress > i_f + 0.4 { 0.45 } else { 0.0 };
                pulse.max(settled)
            } else {
                let fade_t = ((t - sweep_dur) / fade_dur).clamp(0.0, 1.0);
                0.45 * (1.0 - fade_t)
            };
            // draw_func applies sqrt(); pre-square so the on-screen height
            // tracks `v` linearly.
            *slot = v * v;
        }
        drop(h);
        area.queue_draw();
        glib::ControlFlow::Continue
    });
}

#[derive(Clone, Copy, PartialEq)]
enum PillPhase {
    Recording,
    Processing,
    Done,
}

/// Puts text on the clipboard, preferring wl-copy and falling back to GTK.
/// The GTK path only works while the app happens to hold focus, but it beats
/// silently dropping the transcript when wl-clipboard isn't installed.
fn set_clipboard(text: &str) -> bool {
    if paste::clipboard_set(text) {
        return true;
    }
    if let Some(display) = gtk4::gdk::Display::default() {
        display.clipboard().set_text(text);
        return true;
    }
    false
}

/// After processing is visibly done, press the paste shortcut in whatever
/// window currently has focus. Best-effort: does nothing when the virtual
/// keyboard could not be opened.
///
/// There is no refocusing step any more — the panel is a layer surface with
/// `keyboard-interactivity=none`, so the target window never lost focus in
/// the first place.
fn schedule_auto_paste(
    kb: Rc<RefCell<Option<VirtualKeyboard>>>,
    after: std::time::Duration,
) {
    // Wait until at least the min-processing window has elapsed so the user
    // sees the "Verarbeitung" indicator finish before the text appears.
    glib::timeout_add_local_once(after, move || {
        let shift = paste::focused_app_id()
            .map(|id| paste::is_terminal(&id))
            .unwrap_or(false);
        let mut slot = kb.borrow_mut();
        let Some(kb) = slot.as_mut() else {
            eprintln!("[auto-paste] no virtual keyboard — text is in the clipboard");
            return;
        };
        if let Err(e) = kb.paste(shift) {
            eprintln!("[auto-paste] {e}");
        }
    });
}

// ─── widget builders ────────────────────────────────────────────────────────

fn install_css() {
    let provider = CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn build_status_label() -> Label {
    let lbl = Label::new(Some("○ Bereit"));
    lbl.add_css_class("status-idle");
    lbl
}

fn build_timer_label() -> Label {
    let lbl = Label::new(Some(""));
    lbl.set_hexpand(true);
    lbl.set_xalign(1.0);
    lbl
}

fn build_level_bar() -> LevelBar {
    let bar = LevelBar::new();
    bar.set_min_value(0.0);
    bar.set_max_value(1.0);
    bar.set_size_request(100, -1);
    bar.set_valign(gtk4::Align::Center);
    bar
}

fn build_menu_button(model_menu: &gio::Menu) -> MenuButton {
    let menu_model = build_menu_model(model_menu);
    let btn = MenuButton::builder()
        .icon_name("view-more-symbolic")
        .menu_model(&menu_model)
        .valign(gtk4::Align::Center)
        .build();
    btn.add_css_class("flat");
    btn
}

fn build_menu_model(model_menu: &gio::Menu) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append(Some("Verlauf"), Some("panel.history"));
    menu.append(Some("Einstellungen"), Some("panel.settings"));

    menu.append_section(Some("Modell"), model_menu);

    let modes = gio::Menu::new();
    for (label, value) in [("Diktierfenster", "window"), ("Nur Icon", "icon")] {
        let item = gio::MenuItem::new(Some(label), None);
        item.set_action_and_target_value(Some("panel.mode"), Some(&value.to_variant()));
        modes.append_item(&item);
    }
    menu.append_section(Some("Modus"), &modes);

    let actions = gio::Menu::new();
    actions.append(Some("Fenster schließen"), Some("panel.close"));
    actions.append(Some("App beenden"), Some("panel.quit"));
    menu.append_section(None, &actions);

    menu
}

fn build_header_box(
    status: &Label,
    timer: &Label,
    level: &LevelBar,
    menu_btn: &MenuButton,
) -> GtkBox {
    let header = GtkBox::new(Orientation::Horizontal, 8);
    header.set_margin_top(8);
    header.set_margin_bottom(8);
    header.set_margin_start(12);
    header.set_margin_end(12);
    header.append(status);
    header.append(timer);
    header.append(level);
    header.append(menu_btn);
    header
}

fn build_text_view() -> TextView {
    let tv = TextView::new();
    tv.set_editable(true);
    tv.set_wrap_mode(gtk4::WrapMode::WordChar);
    tv.set_left_margin(12);
    tv.set_right_margin(12);
    tv.set_top_margin(8);
    tv.set_bottom_margin(8);
    tv
}

fn build_toast_label() -> Label {
    let lbl = Label::new(None);
    lbl.add_css_class("toast");
    lbl.set_hexpand(true);
    lbl.set_xalign(0.5);
    lbl.set_margin_top(4);
    lbl.set_margin_bottom(4);
    lbl
}

fn build_window_layout(header: &GtkBox, scroll: &ScrolledWindow, toast: &Label) -> GtkBox {
    let layout = GtkBox::new(Orientation::Vertical, 0);
    layout.add_css_class("background");
    layout.add_css_class("panel-root");
    layout.append(header);
    layout.append(&Separator::new(Orientation::Horizontal));
    layout.append(scroll);
    layout.append(toast);
    layout
}

fn last_preview_lines(text: &str, layout: &gtk4::pango::Layout) -> String {
    use gtk4::pango::{WrapMode, SCALE};

    layout.set_width((PREVIEW_WIDTH - PREVIEW_HORIZONTAL_PADDING) * SCALE);
    layout.set_wrap(WrapMode::WordChar);
    let lines = layout.lines_readonly();

    // Preserve Pango's wrapped lines explicitly. Ellipsizing from the start
    // can otherwise keep only the final line of an overflowing label.
    lines[lines.len().saturating_sub(PREVIEW_LINES)..]
        .iter()
        .map(|line| {
            let start = line.start_index() as usize;
            text[start..start + line.length() as usize].trim_end()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn build_pill_dot() -> Label {
    let dot = Label::new(Some("●"));
    dot.add_css_class("pill-dot");
    dot.set_valign(gtk4::Align::Center);
    dot
}

fn build_pill_timer() -> Label {
    let lbl = Label::new(Some("00:00"));
    lbl.add_css_class("pill-timer");
    lbl.set_valign(gtk4::Align::Center);
    lbl
}

fn build_pill_layout(dot: &Label, waveform: &DrawingArea, timer: &Label) -> GtkBox {
    let layout = GtkBox::new(Orientation::Horizontal, 10);
    layout.add_css_class("panel-pill");
    layout.set_valign(gtk4::Align::Center);
    layout.set_halign(gtk4::Align::Center);
    layout.append(dot);
    layout.append(waveform);
    layout.append(timer);
    layout
}

fn build_waveform_area(
    history: Rc<RefCell<VecDeque<f32>>>,
    phase: Rc<Cell<PillPhase>>,
) -> DrawingArea {
    let area = DrawingArea::new();
    area.set_content_width(WAVE_W);
    area.set_content_height(WAVE_H);
    area.set_size_request(WAVE_W, WAVE_H);
    area.set_valign(gtk4::Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        let hist = history.borrow();
        let n = hist.len().max(1);
        let bar_w = (w as f64 / n as f64) * 0.55;
        let gap = (w as f64 / n as f64) - bar_w;
        let center_y = h as f64 / 2.0;
        match phase.get() {
            PillPhase::Recording => cr.set_source_rgba(1.0, 0.32, 0.32, 0.95),
            PillPhase::Processing => cr.set_source_rgba(1.0, 0.68, 0.18, 0.95),
            PillPhase::Done => cr.set_source_rgba(0.15, 0.75, 0.40, 0.95),
        }
        for (i, &lvl) in hist.iter().enumerate() {
            // Audio levels are logarithmic — sqrt() lifts quiet speech into
            // a visible range while still letting peaks ride high.
            let l = lvl.clamp(0.0, 1.0) as f64;
            let scaled = (l.sqrt() * 2.2).min(1.0);
            let bar_h = (scaled * h as f64 * 0.9).max(2.0);
            let x = i as f64 * (bar_w + gap) + gap * 0.5;
            let y = center_y - bar_h / 2.0;
            let r = (bar_w / 2.0).min(bar_h / 2.0);
            cr.move_to(x + r, y);
            cr.line_to(x + bar_w - r, y);
            cr.arc(x + bar_w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
            cr.line_to(x + bar_w, y + bar_h - r);
            cr.arc(x + bar_w - r, y + bar_h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
            cr.line_to(x + r, y + bar_h);
            cr.arc(x + r, y + bar_h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
            cr.line_to(x, y + r);
            cr.arc(x + r, y + r, r, std::f64::consts::PI, std::f64::consts::PI * 1.5);
            cr.close_path();
            let _ = cr.fill();
        }
    });
    area
}

fn build_window(app: &Application, mode: PanelMode, child: &GtkBox) -> ApplicationWindow {
    let (w, h) = if mode == PanelMode::Icon { (PILL_W, PILL_H) } else { (WIN_W, WIN_H) };
    let win = ApplicationWindow::builder()
        .application(app)
        .title("vooox")
        .default_width(w)
        .default_height(h)
        .decorated(false)
        .build();
    win.add_css_class("dictation-window");
    win.set_child(Some(child));
    win
}

fn set_initial_layout_visibility(mode: PanelMode, window_layout: &GtkBox, icon_layout: &GtkBox) {
    let (window_visible, pill_visible) = match mode {
        PanelMode::Window => (true, false),
        PanelMode::Icon => (false, true),
    };
    window_layout.set_visible(window_visible);
    icon_layout.set_visible(pill_visible);
}

// ─── action wiring ──────────────────────────────────────────────────────────

/// Wires the kebab-menu's `panel.*` actions to outgoing AppCommands.
/// Returns the stateful actions so their radio state follows the app's selection.
fn wire_kebab_actions(
    window: &ApplicationWindow,
    cmd_tx: &Sender<AppCommand>,
    initial_mode: PanelMode,
) -> (gio::SimpleAction, gio::SimpleAction) {
    let action_group = gio::SimpleActionGroup::new();

    for (name, cmd) in [
        ("history", AppCommand::OpenHistory),
        ("settings", AppCommand::OpenSettings),
        ("close", AppCommand::HidePanel),
        ("quit", AppCommand::Quit),
    ] {
        let action = gio::SimpleAction::new(name, None);
        let tx = cmd_tx.clone();
        let cmd_clone = cmd.clone();
        action.connect_activate(move |_, _| { let _ = tx.send(cmd_clone.clone()); });
        action_group.add_action(&action);
    }

    let model_action = gio::SimpleAction::new_stateful(
        "model",
        Some(glib::VariantTy::STRING),
        &"".to_variant(),
    );
    let tx = cmd_tx.clone();
    model_action.connect_activate(move |_, param| {
        if let Some(model) = param.and_then(|p| p.get::<String>()) {
            let _ = tx.try_send(AppCommand::SetModel(model));
        }
    });
    action_group.add_action(&model_action);

    let mode_action = gio::SimpleAction::new_stateful(
        "mode",
        Some(glib::VariantTy::STRING),
        &initial_mode.as_str().to_variant(),
    );
    let tx = cmd_tx.clone();
    mode_action.connect_activate(move |action, param| {
        if let Some(s) = param.and_then(|p| p.get::<String>()) {
            if let Some(m) = PanelMode::from_str(&s) {
                action.set_state(&s.to_variant());
                let _ = tx.send(AppCommand::SetPanelMode(m));
            }
        }
    });
    action_group.add_action(&mode_action);

    window.insert_action_group("panel", Some(&action_group));
    (mode_action, model_action)
}

fn wire_close_request(window: &ApplicationWindow) {
    window.connect_close_request(move |win| {
        win.set_visible(false);
        glib::Propagation::Stop
    });
}

