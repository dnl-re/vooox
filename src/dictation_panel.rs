use crate::audio;
use crate::layer_window;
use crate::paste::{self, VirtualKeyboard};
use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box as GtkBox, CssProvider, DrawingArea, Label, Orientation,
};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

const CSS: &str = r#"
window.dictation-window { background: transparent; }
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
const WAVE_BARS: usize = 14;
const WAVE_W: i32 = 80;
const WAVE_H: i32 = 22;

pub struct DictationPanel {
    window: ApplicationWindow,
    icon_preview: Label,
    pill_dot: Label,
    pill_waveform: DrawingArea,
    pill_phase: Rc<Cell<PillPhase>>,
    pill_timer: Label,
    level_meter: Rc<RefCell<Option<audio::LevelMeter>>>,
    level_history: Rc<RefCell<VecDeque<f32>>>,
    timer_source: Rc<RefCell<Option<glib::SourceId>>>,
    processing_started_at: Rc<Cell<Option<Instant>>>,
    /// Virtual keyboard on /dev/uinput, opened once at startup. None when the
    /// device isn't writable — auto-paste then degrades to clipboard-only.
    virtual_kb: Rc<RefCell<Option<VirtualKeyboard>>>,
}

impl DictationPanel {
    pub fn new(app: &Application) -> Self {
        install_css();

        let level_history: Rc<RefCell<VecDeque<f32>>> = Rc::new(RefCell::new(
            std::iter::repeat(0.0).take(WAVE_BARS).collect(),
        ));
        let pill_phase: Rc<Cell<PillPhase>> = Rc::new(Cell::new(PillPhase::Recording));
        let waveform = build_waveform_area(Rc::clone(&level_history), Rc::clone(&pill_phase));
        let pill_dot = build_pill_dot();
        let pill_timer = build_pill_timer();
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

        let window = ApplicationWindow::builder()
            .application(app)
            .title("vooox")
            .default_width(PILL_W)
            .default_height(PILL_H)
            .decorated(false)
            .build();
        window.add_css_class("dictation-window");
        window.set_child(Some(&icon_layout));
        layer_window::init_overlay(&window);
        window.connect_close_request(|window| {
            window.set_visible(false);
            glib::Propagation::Stop
        });

        let virtual_kb = match VirtualKeyboard::open() {
            Ok(kb) => Some(kb),
            Err(e) => {
                eprintln!("[auto-paste] no virtual keyboard: {e} — clipboard only");
                None
            }
        };

        DictationPanel {
            window,
            icon_preview,
            pill_dot,
            pill_waveform: waveform,
            pill_phase,
            pill_timer,
            level_meter: Rc::new(RefCell::new(None)),
            level_history,
            timer_source: Rc::new(RefCell::new(None)),
            processing_started_at: Rc::new(Cell::new(None)),
            virtual_kb: Rc::new(RefCell::new(virtual_kb)),
        }
    }

    pub fn show_recording(&self, device: &cpal::Device) {
        self.icon_preview.set_visible(false);
        if let Some(id) = self.timer_source.borrow_mut().take() {
            id.remove();
        }

        self.processing_started_at.set(None);
        self.pill_dot.remove_css_class("pill-dot-proc");
        self.pill_dot.remove_css_class("pill-dot-done");
        self.pill_phase.set(PillPhase::Recording);
        // reset waveform history
        {
            let mut hist = self.level_history.borrow_mut();
            for v in hist.iter_mut() {
                *v = 0.0;
            }
        }
        self.pill_timer.set_text("00:00");

        match audio::LevelMeter::start(device) {
            Ok(meter) => {
                *self.level_meter.borrow_mut() = Some(meter);

                let meter_rc = Rc::clone(&self.level_meter);
                let hist = Rc::clone(&self.level_history);
                let area = self.pill_waveform.clone();
                glib::timeout_add_local(Duration::from_millis(70), move || {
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

        let mut seconds = 0;
        let timer = self.pill_timer.clone();
        let id = glib::timeout_add_local(Duration::from_secs(1), move || {
            seconds += 1;
            timer.set_text(&format!("{:02}:{:02}", seconds / 60, seconds % 60));
            glib::ControlFlow::Continue
        });
        *self.timer_source.borrow_mut() = Some(id);

        self.window.present();
    }

    pub fn show_processing(&self) {
        *self.level_meter.borrow_mut() = None;
        if let Some(id) = self.timer_source.borrow_mut().take() {
            id.remove();
        }
        self.pill_dot.add_css_class("pill-dot-proc");
        self.pill_phase.set(PillPhase::Processing);
        self.processing_started_at.set(Some(Instant::now()));
        self.start_processing_animation();
    }

    /// Drive the pill waveform with a traveling sine wave during processing.
    fn start_processing_animation(&self) {
        let hist = Rc::clone(&self.level_history);
        let area = self.pill_waveform.clone();
        let phase = Rc::clone(&self.pill_phase);
        let start = Instant::now();
        glib::timeout_add_local(Duration::from_millis(40), move || {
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

    pub fn set_preview(&self, text: &str) {
        let text = text.trim();
        let layout = self.icon_preview.create_pango_layout(Some(text));
        let preview = last_preview_lines(text, &layout);
        self.icon_preview.set_text(&preview);
        self.icon_preview.set_visible(!preview.is_empty());
    }

    pub fn finish(&self, full_text: &str, auto_paste: bool) {
        self.icon_preview.set_visible(false);
        let started_at = self.processing_started_at.get();
        let remaining = started_at
            .and_then(|start| Duration::from_millis(600).checked_sub(start.elapsed()))
            .unwrap_or_default();

        let processing_started_at = Rc::clone(&self.processing_started_at);
        let window = self.window.clone();
        let phase = Rc::clone(&self.pill_phase);
        let dot = self.pill_dot.clone();
        let timer = self.pill_timer.clone();
        let history = Rc::clone(&self.level_history);
        let waveform = self.pill_waveform.clone();
        let has_text = !full_text.is_empty();
        glib::timeout_add_local_once(remaining, move || {
            // A new recording can start before this completion animation runs.
            if processing_started_at.get() != started_at {
                return;
            }
            dot.remove_css_class("pill-dot-proc");
            if has_text {
                phase.set(PillPhase::Done);
                dot.add_css_class("pill-dot-done");
                timer.set_text("");
                start_done_animation(history, waveform, phase, dot, window);
            } else {
                phase.set(PillPhase::Recording);
                window.set_visible(false);
            }
        });

        if !has_text {
            return;
        }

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
            let handover = remaining + Duration::from_millis(150);
            schedule_auto_paste(Rc::clone(&self.virtual_kb), handover);

            let restore_after = handover + Duration::from_millis(800);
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
    }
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
    let start = Instant::now();
    let sweep_dur = 0.55_f32;
    let fade_dur = 0.45_f32;
    let total_dur = sweep_dur + fade_dur;

    glib::timeout_add_local(Duration::from_millis(35), move || {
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
fn schedule_auto_paste(kb: Rc<RefCell<Option<VirtualKeyboard>>>, after: Duration) {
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
            cr.arc(
                x + bar_w - r,
                y + bar_h - r,
                r,
                0.0,
                std::f64::consts::FRAC_PI_2,
            );
            cr.line_to(x + r, y + bar_h);
            cr.arc(
                x + r,
                y + bar_h - r,
                r,
                std::f64::consts::FRAC_PI_2,
                std::f64::consts::PI,
            );
            cr.line_to(x, y + r);
            cr.arc(
                x + r,
                y + r,
                r,
                std::f64::consts::PI,
                std::f64::consts::PI * 1.5,
            );
            cr.close_path();
            let _ = cr.fill();
        }
    });
    area
}
