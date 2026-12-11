use crate::audio::{self, Recorder};
use crate::config::Config;
use crate::dictation_panel::DictationPanel;
use crate::history::{self, History, HistoryEntry};
use crate::transcription::{Transcript, Worker};
use crate::tray::{self, VoooxTray};
use crossbeam_channel::{Receiver, TryRecvError};
use gtk4::gio::prelude::ApplicationExt;
use gtk4::Application;
use gtk4::prelude::*;
use crate::recovery::{self, Checkpoint, Metadata};
use ksni::blocking::Handle;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activity {
    Unavailable,
    Loading,
    Idle,
    Recording,
    Paused,
    Processing,
}

struct Recording {
    recorder: Recorder,
    language: String,
    preview: Option<glib::SourceId>,
    checkpoint: Checkpoint,
    checkpoint_monitor: glib::SourceId,
}

pub struct Dictation {
    app: Application,
    panel: Rc<DictationPanel>,
    history: Rc<RefCell<History>>,
    config: Rc<RefCell<Config>>,
    active_model: Rc<RefCell<Option<String>>>,
    tray: Option<Handle<VoooxTray>>,
    worker: Worker,
    activity: Cell<Activity>,
    recording: RefCell<Option<Recording>>,
}

impl Dictation {
    pub fn new(
        app: &Application,
        panel: Rc<DictationPanel>,
        history: Rc<RefCell<History>>,
        config: Rc<RefCell<Config>>,
        active_model: Rc<RefCell<Option<String>>>,
        tray: Option<Handle<VoooxTray>>,
    ) -> Result<Rc<Self>, String> {
        let dictation = Rc::new(Self {
            app: app.clone(),
            panel,
            history,
            config,
            active_model,
            tray,
            worker: Worker::spawn()?,
            activity: Cell::new(Activity::Unavailable),
            recording: RefCell::new(None),
        });
        let weak = Rc::downgrade(&dictation);
        dictation.panel.connect_pause(move || {
            if let Some(dictation) = weak.upgrade() {
                dictation.toggle_pause();
            }
        });
        let worker = dictation.worker.clone();
        app.connect_shutdown(move |_| worker.shutdown());
        let config = dictation.config.borrow().clone();
        dictation.load_model(config, false);
        Ok(dictation)
    }

    pub fn select_model(
        self: &Rc<Self>,
        model: String,
        reply: Option<crossbeam_channel::Sender<Result<(), String>>>,
    ) {
        match self.activity.get() {
            Activity::Unavailable => {}
            Activity::Idle if self.active_model.borrow().as_deref() == Some(model.as_str()) => {
                if let Some(reply) = reply {
                    let _ = reply.send(Ok(()));
                }
                return;
            }
            Activity::Idle => {}
            _ => {
                let error = "Ein Modellwechsel ist möglich, sobald das Diktat fertig ist.";
                if let Some(reply) = reply {
                    let _ = reply.send(Err(error.into()));
                } else {
                    self.report_error(error);
                }
                return;
            }
        }
        let mut config = self.config.borrow().clone();
        config.model = model;
        self.load_model_with_reply(config, true, reply);
    }

    fn load_model(self: &Rc<Self>, config: Config, persist: bool) {
        self.load_model_with_reply(config, persist, None);
    }

    fn load_model_with_reply(
        self: &Rc<Self>,
        config: Config,
        persist: bool,
        reply: Option<crossbeam_channel::Sender<Result<(), String>>>,
    ) {
        self.activity.set(Activity::Loading);
        if let Some(tray) = &self.tray {
            tray::set_loading(tray, true);
        }
        let updates = self.worker.select(config, persist);
        let dictation = Rc::clone(self);
        glib::timeout_add_local(Duration::from_millis(50), move || {
            match updates.try_recv() {
                Ok(selection) => {
                    let active = selection.active_model;
                    *dictation.active_model.borrow_mut() = active.clone();
                    if let Some(tray) = &dictation.tray {
                        tray::set_model(tray, active.clone());
                    }
                    dictation.activity.set(if active.is_some() {
                        Activity::Idle
                    } else {
                        Activity::Unavailable
                    });
                    if let Some(error) = selection.error.clone() {
                        if let Some(reply) = &reply {
                            let _ = reply.send(Err(error));
                        } else {
                            dictation.report_error(&error);
                        }
                    } else if let Some(model) = active.filter(|_| persist) {
                        let mut config = dictation.config.borrow_mut();
                        config.model = model;
                        if let Err(error) = config.save() {
                            dictation.report_error(&format!(
                                "Modellauswahl konnte nicht gespeichert werden: {error}"
                            ));
                        }
                    }
                    if selection.error.is_none() && !persist { dictation.offer_recovery(); }
                    if selection.error.is_none() {
                        if let Some(reply) = &reply {
                            let _ = reply.send(Ok(()));
                        }
                    }
                }
                Err(TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(TryRecvError::Disconnected) => {
                    dictation.activity.set(Activity::Unavailable);
                    *dictation.active_model.borrow_mut() = None;
                    if let Some(tray) = &dictation.tray {
                        tray::set_model(tray, None);
                    }
                    if let Some(reply) = &reply {
                        let _ = reply.send(Err("Der Transkriptionsdienst wurde beendet.".into()));
                    } else {
                        dictation.report_error("Der Transkriptionsdienst wurde beendet.");
                    }
                }
            }
            glib::ControlFlow::Break
        });
    }

    pub fn toggle(self: &Rc<Self>) {
        match self.activity.get() {
            Activity::Idle => self.start(),
            Activity::Recording | Activity::Paused => self.stop(),
            Activity::Unavailable => self.report_error(
                "Kein Modell aktiv. Wähle ein Modell im Tray oder in den Einstellungen.",
            ),
            Activity::Loading | Activity::Processing => {}
        }
    }

    fn toggle_pause(&self) {
        let recording = self.recording.borrow();
        let Some(recording) = recording.as_ref() else { return };
        let (result, paused) = match self.activity.get() {
            Activity::Recording => (recording.recorder.pause(), true),
            Activity::Paused => (recording.recorder.resume(), false),
            _ => return,
        };
        match result {
            Ok(()) => {
                self.activity.set(if paused { Activity::Paused } else { Activity::Recording });
                self.panel.set_paused(paused);
            }
            Err(error) => self.report_error(&format!("Aufnahme konnte nicht umgeschaltet werden: {error}")),
        }
    }

    fn start(self: &Rc<Self>) {
        let config = self.config.borrow();
        let device = config
            .microphone
            .as_deref()
            .and_then(audio::find_device_by_name)
            .or_else(audio::default_input_device);
        let Some(device) = device else {
            self.report_error("Kein Mikrofon verfügbar. Prüfe die Mikrofoneinstellungen.");
            return;
        };
        match Recorder::start(&device) {
            Ok(recorder) => {
                let metadata = Metadata { sample_rate: recorder.sample_rate, channels: recorder.channels, language: config.language.clone(), model: config.model.clone() };
                let checkpoint = match Checkpoint::start(recorder.shared_samples(), metadata) {
                    Ok(checkpoint) => checkpoint,
                    Err(error) => { self.report_error(&format!("Aufnahme kann nicht abgesichert werden: {error}")); return; }
                };
                self.activity.set(Activity::Recording);
                self.panel.show_recording(&device);
                if let Some(tray) = &self.tray {
                    tray::set_recording(tray, true);
                }
                let preview = config.show_preview.then(|| self.start_preview());
                let weak = Rc::downgrade(self);
                let mut warned = false;
                let checkpoint_monitor = glib::timeout_add_local(Duration::from_secs(1), move || {
                    let Some(dictation) = weak.upgrade() else { return glib::ControlFlow::Break };
                    let failed = dictation.recording.borrow().as_ref().is_some_and(|r| r.checkpoint.failed());
                    if failed && !warned {
                        warned = true;
                        dictation.report_error("Die laufende Audiosicherung ist fehlgeschlagen. Bitte beende das Diktat; bisher gesicherte Abschnitte bleiben erhalten.");
                    }
                    glib::ControlFlow::Continue
                });
                self.recording.replace(Some(Recording {
                    recorder,
                    checkpoint,
                    checkpoint_monitor,
                    language: config.language.clone(),
                    preview,
                }));
            }
            Err(error) => self.report_error(&error.to_string()),
        }
    }

    fn stop(self: &Rc<Self>) {
        let stopped_at = Instant::now();
        let Some(recording) = self.recording.borrow_mut().take() else {
            return;
        };
        recording.checkpoint_monitor.remove();
        if let Some(preview) = recording.preview {
            preview.remove();
        }
        let mut config = self.config.borrow().clone();
        config.language = recording.language;
        self.activity.set(Activity::Processing);
        self.panel.show_processing();
        if let Some(tray) = &self.tray {
            tray::set_recording(tray, false);
        }

        let sample_rate = recording.recorder.sample_rate;
        let channels = recording.recorder.channels;
        // Stop input before flushing the final checkpoint.
        let samples = recording.recorder.stop();
        let recovery_path = match recording.checkpoint.finish() {
            Ok(path) => Some(path),
            Err(error) => { self.report_error(&format!("Audiosicherung unvollständig: {error}")); None }
        };
        let samples = match std::sync::Arc::try_unwrap(samples) {
            Ok(samples) => samples.into_inner().unwrap_or_default(),
            Err(samples) => samples.lock().unwrap().clone(),
        };
        let recording_ms =
            samples.len() as u64 * 1000 / u64::from(sample_rate) / u64::from(channels);
        let wav = mono_wav(&samples, sample_rate, channels);
        let updates = self.worker.transcribe(wav, config.language.clone());
        self.show_final_result(updates, config, stopped_at, recording_ms, recovery_path);
    }

    fn start_preview(self: &Rc<Self>) -> glib::SourceId {
        let dictation = Rc::clone(self);
        let mut pending: Option<Receiver<Transcript>> = None;
        let mut last_sample_count = 0;
        glib::timeout_add_local(Duration::from_millis(200), move || {
            if let Some(updates) = &pending {
                match updates.try_recv() {
                    Ok(Ok(text)) => dictation.panel.set_preview(&text),
                    Err(TryRecvError::Empty) => return glib::ControlFlow::Continue,
                    _ => {}
                }
                pending = None;
            }

            if dictation.activity.get() != Activity::Recording { return glib::ControlFlow::Continue; }
            let recording = dictation.recording.borrow();
            if let Some(recording) = recording.as_ref() {
                let recorder = &recording.recorder;
                let new_samples = 3 * recorder.sample_rate as usize * recorder.channels as usize;
                if recorder.sample_count() >= last_sample_count + new_samples {
                    let (samples, rate, channels) = recorder.peek_samples();
                    last_sample_count = samples.len();
                    let wav = mono_wav(&samples, rate, channels);
                    pending = Some(dictation.worker.transcribe(wav, recording.language.clone()));
                }
            }
            glib::ControlFlow::Continue
        })
    }

    fn show_final_result(
        self: &Rc<Self>,
        updates: Receiver<Transcript>,
        config: Config,
        stopped_at: Instant,
        recording_ms: u64,
        recovery_path: Option<std::path::PathBuf>,
    ) {
        let dictation = Rc::clone(self);
        glib::timeout_add_local(Duration::from_millis(50), move || {
            let result = match updates.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(TryRecvError::Disconnected) => {
                    Err("Der Transkriptionsdienst wurde beendet.".into())
                }
            };
            let text_ready_ms = stopped_at.elapsed().as_millis() as u64;
            let text = result.unwrap_or_else(|error| {
                dictation.report_error(&error);
                String::new()
            });

            let handoff_ms = dictation.panel.finish(&text, config.auto_paste, stopped_at);
            if !text.is_empty() {
                let saved = dictation.history.borrow_mut().push(HistoryEntry {
                    text,
                    recording_ms: Some(recording_ms),
                    text_ready_ms: Some(text_ready_ms),
                    handoff_ms,
                    timestamp: history::now_rfc3339(),
                    model: config.model.clone(),
                    language: config.language.clone(),
                });
                match saved {
                    Ok(()) => if let Some(path) = &recovery_path { if let Err(e) = recovery::discard(path) { dictation.report_error(&format!("Audiosicherung konnte nicht entfernt werden: {e}")); } },
                    Err(e) => dictation.report_error(&format!("Verlauf konnte nicht gespeichert werden; die Audiosicherung bleibt erhalten: {e}")),
                }
            }
            dictation.activity.set(Activity::Idle);
            glib::ControlFlow::Break
        });
    }

    fn offer_recovery(self: &Rc<Self>) {
        let path = match recovery::pending() {
            Ok(paths) => match paths.into_iter().next() { Some(path) => path, None => return },
            Err(error) => { self.report_error(&format!("Audiosicherungen konnten nicht gelesen werden: {error}")); return; }
        };
        self.recover(&path);
    }

    fn recover(self: &Rc<Self>, path: &std::path::Path) {
        if self.activity.get() != Activity::Idle { self.report_error("Bitte warte, bis das aktuelle Diktat abgeschlossen ist."); return; }
        let (metadata, samples) = match recovery::read(path) {
            Ok(data) => data,
            Err(e) => { self.report_error(&format!("Sicherung konnte nicht geöffnet werden: {e}")); return; }
        };
        let updates = self.worker.transcribe(mono_wav(&samples, metadata.sample_rate, metadata.channels), metadata.language.clone());
        self.activity.set(Activity::Processing);
        self.panel.show_processing();
        let path = path.to_owned();
        let dictation = Rc::clone(self);
        glib::timeout_add_local(Duration::from_millis(50), move || {
            let result = match updates.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(TryRecvError::Disconnected) => Err("Der Transkriptionsdienst wurde beendet.".into()),
            };
            dictation.activity.set(Activity::Idle);
            let text = match result {
                Ok(text) if !text.trim().is_empty() => text,
                Ok(_) => { dictation.panel.finish("", false, Instant::now()); dictation.report_error("Die Aufnahme ergab keinen Text. Die Sicherung bleibt erhalten."); return glib::ControlFlow::Break; },
                Err(e) => { dictation.panel.finish("", false, Instant::now()); dictation.report_error(&format!("Wiederherstellung fehlgeschlagen; die Sicherung bleibt erhalten: {e}")); return glib::ControlFlow::Break; }
            };
            dictation.panel.finish("", false, Instant::now());
            let entry = HistoryEntry { text: text.clone(), timestamp: history::now_rfc3339(), model: dictation.active_model.borrow().clone().unwrap_or_default(), language: metadata.language.clone(), recording_ms: Some(samples.len() as u64 * 1000 / u64::from(metadata.sample_rate) / u64::from(metadata.channels)), text_ready_ms: None, handoff_ms: None };
            dictation.show_recovered_dialog(path.clone(), entry);
            glib::ControlFlow::Break
        });
    }

    fn show_recovered_dialog(self: &Rc<Self>, path: std::path::PathBuf, entry: HistoryEntry) {
        let dialog = gtk4::Dialog::builder()
            .application(&self.app)
            .title("Unterbrochenes Diktat")
            .modal(true)
            .default_width(520)
            .resizable(false)
            .build();
        let content = dialog.content_area();
        content.set_spacing(12);
        content.set_margin_top(20);
        content.set_margin_bottom(20);
        content.set_margin_start(20);
        content.set_margin_end(20);
        let heading = gtk4::Label::new(Some("Dein letztes Diktat wurde unterbrochen. Hier ist der wiederhergestellte Text:"));
        heading.set_xalign(0.0);
        heading.set_wrap(true);
        content.append(&heading);
        let preview = gtk4::Label::new(Some(&entry.text));
        preview.set_xalign(0.0);
        preview.set_selectable(true);
        preview.set_wrap(true);
        preview.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        preview.set_max_width_chars(60);
        preview.set_lines(8);
        preview.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        content.append(&preview);
        dialog.add_button("Verwerfen", gtk4::ResponseType::Reject);
        dialog.add_button("Text kopieren", gtk4::ResponseType::Accept);
        let dictation = Rc::clone(self);
        dialog.connect_response(move |dialog, response| {
            match response {
                gtk4::ResponseType::Reject => {
                    if let Err(e) = recovery::discard(&path) {
                        dictation.report_error(&format!("Sicherung konnte nicht verworfen werden: {e}"));
                        return;
                    }
                }
                gtk4::ResponseType::Accept => {
                    if !crate::paste::clipboard_set(&entry.text) {
                        if let Some(display) = gtk4::gdk::Display::default() {
                            display.clipboard().set_text(&entry.text);
                        } else {
                            dictation.report_error("Der Text konnte nicht in die Zwischenablage kopiert werden.");
                            return;
                        }
                    }
                    if let Err(e) = dictation.history.borrow_mut().push(entry.clone()) {
                        dictation.report_error(&format!("Text wurde kopiert, konnte aber nicht im Verlauf gespeichert werden; die Audiosicherung bleibt erhalten: {e}"));
                        return;
                    }
                    if let Err(e) = recovery::discard(&path) {
                        dictation.report_error(&format!("Text wurde kopiert, aber die Audiosicherung konnte nicht entfernt werden: {e}"));
                        return;
                    }
                }
                _ => { dialog.close(); return; }
            }
            dialog.close();
            dictation.offer_recovery();
        });
        dialog.present();
    }

    fn report_error(&self, error: &str) {
        eprintln!("[asr] {error}");
        crate::show_error_dialog(&self.app, error);
    }
}

fn mono_wav(samples: &[f32], sample_rate: u32, channels: u16) -> Vec<u8> {
    let mono = audio::to_mono(samples, channels);
    audio::to_wav_bytes(&mono, sample_rate, 1)
}
