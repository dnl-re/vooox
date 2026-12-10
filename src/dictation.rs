use crate::audio::{self, Recorder};
use crate::config::Config;
use crate::dictation_panel::DictationPanel;
use crate::history::{self, History, HistoryEntry};
use crate::transcription::{Transcript, Worker};
use crate::tray::{self, VoooxTray};
use crossbeam_channel::{Receiver, TryRecvError};
use gtk4::gio::prelude::ApplicationExt;
use gtk4::Application;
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
    Processing,
}

struct Recording {
    recorder: Recorder,
    language: String,
    preview: Option<glib::SourceId>,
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
            Activity::Recording => self.stop(),
            Activity::Unavailable => self.report_error(
                "Kein Modell aktiv. Wähle ein Modell im Tray oder in den Einstellungen.",
            ),
            Activity::Loading | Activity::Processing => {}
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
                self.activity.set(Activity::Recording);
                self.panel.show_recording(&device);
                if let Some(tray) = &self.tray {
                    tray::set_recording(tray, true);
                }
                let preview = config.show_preview.then(|| self.start_preview());
                self.recording.replace(Some(Recording {
                    recorder,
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
        let samples = recording.recorder.stop_and_take();
        let recording_ms =
            samples.len() as u64 * 1000 / u64::from(sample_rate) / u64::from(channels);
        let wav = mono_wav(&samples, sample_rate, channels);
        let updates = self.worker.transcribe(wav, config.language.clone());
        self.show_final_result(updates, config, stopped_at, recording_ms);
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
                dictation.history.borrow_mut().push(HistoryEntry {
                    text,
                    recording_ms: Some(recording_ms),
                    text_ready_ms: Some(text_ready_ms),
                    handoff_ms,
                    timestamp: history::now_rfc3339(),
                    model: config.model.clone(),
                    language: config.language.clone(),
                });
            }
            dictation.activity.set(Activity::Idle);
            glib::ControlFlow::Break
        });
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
