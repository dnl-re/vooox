mod audio;
mod config;
mod crispasr;
mod dictation;
mod dictation_panel;
mod gpu;
mod history;
mod history_window;
mod layer_window;
mod models;
mod model_install;
mod paste;
mod paths;
mod python_deps;
mod recovery;
mod settings;
mod setup_window;
mod sidecar;
mod tray;
mod transcription;
mod whisper_client;
mod whisper_models;

use crate::config::Config;
use crate::dictation_panel::DictationPanel;
use crate::history::History;
use crate::tray::AppCommand;
use crossbeam_channel::bounded;
use glib;
use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{Application, ApplicationWindow};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Tests in several modules swap `HOME` / `XDG_*` to point at a tempdir.
/// Those are process-wide, so every such test has to hold the same lock —
/// one per module is not enough.
#[cfg(test)]
pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

// ── headless test-pipeline mode ───────────────────────────────────────────

async fn run_test_pipeline_async(wav_path: &str, model: Option<&str>) -> i32 {
    let wav = match std::fs::read(wav_path) {
        Ok(wav) => wav,
        Err(e) => {
            eprintln!("read {wav_path}: {e}");
            return 1;
        }
    };
    let mut config = Config::load();
    if let Some(model) = model.map(str::to_owned).or_else(|| std::env::var("VOOOX_MODEL").ok()) {
        config.model = model;
    }
    if let Ok(language) = std::env::var("VOOOX_LANGUAGE") {
        config.language = language;
    }
    if let Ok(force_cpu) = std::env::var("VOOOX_FORCE_CPU") {
        config.force_cpu = !matches!(force_cpu.trim(), "" | "0" | "false" | "False");
    }
    let mut engine = match transcription::Engine::start(&config).await {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("ASR setup: {e}");
            return 1;
        }
    };
    let result = engine.transcribe(wav, &config.language, |seg| print!("{seg} ")).await;
    match result {
        Ok(full) => { println!("\n--- full: {full}"); 0 }
        Err(e) => { eprintln!("transcribe error: {e}"); 1 }
    }
}

// ── entry point ───────────────────────────────────────────────────────────

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--test-pipeline") {
        let path = args.get(pos + 1).cloned().unwrap_or_else(|| {
            eprintln!("usage: vooox --test-pipeline <file.wav> [model]");
            std::process::exit(1);
        });
        let rt = tokio::runtime::Runtime::new().unwrap();
        let model = args.get(pos + 2).map(String::as_str);
        let code = rt.block_on(run_test_pipeline_async(&path, model));
        return glib::ExitCode::from(code as u8);
    }

    let skip_setup = args.iter().any(|a| a == "--skip-setup");

    // HANDLES_COMMAND_LINE routes every further `vooox …` invocation into this
    // process over the app's D-Bus name. That is the whole IPC: the niri
    // keybind runs `vooox --toggle`, the second process forwards it here and
    // exits. No socket, no PID file, no key listener.
    let app = Application::builder()
        .application_id("de.vooox.app")
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    app.connect_activate(move |app| {
        let uses_crispasr = crispasr::model(&Config::load().model).is_some();
        if !skip_setup && !uses_crispasr && !paths::setup_is_complete() {
            let app_for_done = app.clone();
            setup_window::show(app, move || build_ui(&app_for_done));
        } else {
            build_ui(app);
        }
    });

    let started = Cell::new(false);
    app.connect_command_line(move |app, cmdline| {
        let wants_toggle = cmdline
            .arguments()
            .iter()
            .any(|a| a.to_string_lossy() == "--toggle");

        if !started.get() {
            // First invocation: bring the app up. A `--toggle` that finds no
            // running instance starts vooox normally rather than doing nothing.
            started.set(true);
            app.activate();
        } else if wants_toggle {
            app.activate_action("toggle", None);
        } else {
            app.activate_action("settings", None);
        }
        glib::ExitCode::SUCCESS
    });

    app.run()
}

// ── GTK app ───────────────────────────────────────────────────────────────

fn build_ui(app: &Application) {
    let config = Rc::new(RefCell::new(Config::load()));

    let active_model = Rc::new(RefCell::new(None));

    let (tray_tx, tray_rx) = bounded::<AppCommand>(8);
    let tray_handle = tray::spawn_tray(tray_tx.clone());
    let history = Rc::new(RefCell::new(History::load()));
    let panel = Rc::new(DictationPanel::new(app));
    let dictation = match dictation::Dictation::new(
        app, panel, Rc::clone(&history), Rc::clone(&config), Rc::clone(&active_model), tray_handle.clone(),
    ) {
        Ok(dictation) => dictation,
        Err(error) => {
            show_error_dialog(app, &error);
            return;
        }
    };
    let toggle_action = gio::SimpleAction::new("toggle", None);
    let dictation_for_toggle = Rc::clone(&dictation);
    toggle_action.connect_activate(move |_, _| dictation_for_toggle.toggle());
    app.add_action(&toggle_action);

    let config_for_settings = Rc::clone(&config);
    let commands_for_settings = tray_tx.clone();
    let active_for_settings = Rc::clone(&active_model);
    let settings_action = gio::SimpleAction::new("settings", None);
    let app_ref = app.downgrade();
    settings_action.connect_activate(move |_, _| {
        if let Some(app) = app_ref.upgrade() {
            settings::SettingsWindow::new(&app, Rc::clone(&config), Rc::clone(&active_for_settings), tray_tx.clone(), false).show();
        }
    });
    app.add_action(&settings_action);

    let active_for_models = Rc::clone(&active_model);
    let model_settings = gio::SimpleAction::new("model-settings", None);
    let app_ref = app.downgrade();
    let config_for_models = Rc::clone(&config_for_settings);
    let commands_for_models = commands_for_settings.clone();
    model_settings.connect_activate(move |_, _| {
        if let Some(app) = app_ref.upgrade() {
            settings::SettingsWindow::new(&app, Rc::clone(&config_for_models), Rc::clone(&active_for_models), commands_for_models.clone(), true).show();
        }
    });
    app.add_action(&model_settings);

    {
        let app_clone = app.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
            while let Ok(cmd) = tray_rx.try_recv() {
                match cmd {
                    AppCommand::OpenSettings => app_clone.activate_action("settings", None),
                    AppCommand::OpenModelSettings => {
                        app_clone.activate_action("model-settings", None);
                    }
                    AppCommand::OpenHistory => {
                        history_window::open(&app_clone, Rc::clone(&history));
                    }
                    AppCommand::Toggle => dictation.toggle(),
                    AppCommand::SetModel(model, reply) => dictation.select_model(model, reply),
                    AppCommand::Quit => app_clone.quit(),
                }
            }

            glib::ControlFlow::Continue
        });
    }

    // Refresh the tray after downloads or when a GGUF is copied in manually.
    if let Some(tray) = tray_handle {
        let mut downloaded = models::downloaded();
        let model_refresh = glib::timeout_add_local(std::time::Duration::from_secs(2), move || {
            let current = models::downloaded();
            if current != downloaded {
                tray::set_downloaded(&tray, current.clone());
                downloaded = current;
            }
            glib::ControlFlow::Continue
        });
        let model_refresh = Cell::new(Some(model_refresh));
        app.connect_shutdown(move |_| {
            if let Some(source) = model_refresh.take() {
                source.remove();
            }
        });
    }

    let hold = Cell::new(Some(app.hold()));
    app.connect_shutdown(move |_| drop(hold.take()));
}

// ── utilities ─────────────────────────────────────────────────────────────

fn show_error_dialog(app: &Application, msg: &str) {
    let win = ApplicationWindow::builder()
        .application(app)
        .title("vooox — Fehler")
        .build();
    let lbl = gtk4::Label::new(Some(msg));
    lbl.set_wrap(true);
    lbl.set_max_width_chars(70);
    lbl.set_margin_top(16);
    lbl.set_margin_bottom(16);
    lbl.set_margin_start(16);
    lbl.set_margin_end(16);
    win.set_child(Some(&lbl));
    win.present();
}
