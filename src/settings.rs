use crate::audio;
use crate::config::Config;
use crate::{crispasr, gpu, model_install, models, sidecar};
use crate::tray::AppCommand;
use crossbeam_channel::Sender;
use crate::whisper_client::WhisperClient;
use crate::whisper_models;
use glib;
use gtk4::prelude::*;
use gtk4::{
    Application, ApplicationWindow, Box as GtkBox, Button, CheckButton, ComboBoxText,
    Label, LevelBar, ListBox, ListBoxRow, Notebook, Orientation, ScrolledWindow, Separator,
    Spinner, TextBuffer, TextView, ToggleButton,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

pub struct SettingsWindow {
    window: ApplicationWindow,
}

impl SettingsWindow {
    pub fn new(app: &Application, config: Rc<RefCell<Config>>, active_model: Rc<RefCell<Option<String>>>, commands: Sender<AppCommand>, show_models: bool) -> Self {
        let window = ApplicationWindow::builder()
            .application(app)
            .title("vooox — Einstellungen")
            .default_width(840)
            .default_height(620)
            .build();

        let notebook = Notebook::new();
        notebook.append_page(
            &build_general_tab(Rc::clone(&config)),
            Some(&Label::new(Some("Allgemein"))),
        );
        notebook.append_page(
            &build_microphone_tab(&window, Rc::clone(&config)),
            Some(&Label::new(Some("Mikrofon"))),
        );
        notebook.append_page(
            &build_model_tab(Rc::clone(&config), active_model, commands),
            Some(&Label::new(Some("Modelle"))),
        );
        notebook.append_page(
            &build_shortcut_tab(),
            Some(&Label::new(Some("Tastenkürzel"))),
        );

        if show_models {
            notebook.set_current_page(Some(2));
        }

        let save_btn = Button::with_label("Speichern & schließen");
        {
            let config = Rc::clone(&config);
            let win = window.clone();
            save_btn.connect_clicked(move |_| {
                if let Err(e) = config.borrow().save() {
                    eprintln!("[settings] save error: {e}");
                }
                win.close();
            });
        }

        let vbox = GtkBox::new(Orientation::Vertical, 8);
        vbox.set_margin_top(8);
        vbox.set_margin_bottom(8);
        vbox.set_margin_start(8);
        vbox.set_margin_end(8);
        vbox.append(&notebook);
        vbox.append(&save_btn);
        window.set_child(Some(&vbox));

        SettingsWindow { window }
    }

    pub fn show(&self) {
        self.window.present();
    }
}

// ── Mikrofon-Tab ──────────────────────────────────────────────────────────

fn build_microphone_tab(window: &ApplicationWindow, config: Rc<RefCell<Config>>) -> GtkBox {
    let vbox = GtkBox::new(Orientation::Vertical, 6);
    vbox.set_margin_top(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);

    let devices = audio::list_input_devices();
    if devices.is_empty() {
        vbox.append(&Label::new(Some("Keine Eingabegeräte gefunden.")));
        return vbox;
    }

    let list = ListBox::new();
    let scroll = ScrolledWindow::builder().vexpand(true).build();

    // if nothing configured yet, pre-select "pulse" (PipeWire follows GNOME default)
    let configured = config.borrow().microphone.clone();
    let effective = configured.clone().or_else(|| {
        if devices.iter().any(|d| d.name == "pulse") {
            Some("pulse".into())
        } else {
            devices.first().map(|d| d.name.clone())
        }
    });
    if configured.is_none() {
        if let Some(ref name) = effective {
            config.borrow_mut().microphone = Some(name.clone());
        }
    }

    // Tab-scoped registry of every per-row level meter cell. On window close
    // we walk this list and set each one to None so the cpal streams stop
    // even if the user forgot to toggle the test button off.
    type MeterCell = Rc<RefCell<Option<audio::LevelMeter>>>;
    let active_meters: Rc<RefCell<Vec<MeterCell>>> = Rc::new(RefCell::new(Vec::new()));

    // radio group: first CheckButton is the group leader; others join via set_group
    let mut group_leader: Option<CheckButton> = None;

    for dev_info in devices {
        let name = dev_info.name.clone();
        let row = ListBoxRow::new();
        let hbox = GtkBox::new(Orientation::Horizontal, 8);
        hbox.set_margin_top(4);
        hbox.set_margin_bottom(4);
        hbox.set_margin_start(8);
        hbox.set_margin_end(8);

        let check = CheckButton::new();
        if let Some(ref leader) = group_leader {
            check.set_group(Some(leader));
        } else {
            group_leader = Some(check.clone());
        }
        check.set_active(effective.as_deref() == Some(&name));
        {
            let cfg = Rc::clone(&config);
            let n = name.clone();
            check.connect_toggled(move |btn| {
                if btn.is_active() {
                    cfg.borrow_mut().microphone = Some(n.clone());
                }
            });
        }

        let name_lbl = Label::new(Some(&dev_info.display));
        name_lbl.set_hexpand(true);
        name_lbl.set_xalign(0.0);

        let level_bar = LevelBar::new();
        level_bar.set_min_value(0.0);
        level_bar.set_max_value(1.0);
        level_bar.set_size_request(120, -1);

        let test_btn = ToggleButton::with_label("Pegel testen");
        let meter_cell: MeterCell = Rc::new(RefCell::new(None));
        active_meters.borrow_mut().push(Rc::clone(&meter_cell));
        {
            let n = name.clone();
            let meter_cell = Rc::clone(&meter_cell);
            let bar = level_bar.clone();
            test_btn.connect_toggled(move |btn| {
                if btn.is_active() {
                    let Some(device) = audio::find_device_by_name(&n) else {
                        eprintln!("[settings] device gone: {n}");
                        btn.set_active(false);
                        return;
                    };
                    match audio::LevelMeter::start(&device) {
                        Ok(meter) => {
                            *meter_cell.borrow_mut() = Some(meter);
                            let mc = Rc::clone(&meter_cell);
                            let b = bar.clone();
                            glib::timeout_add_local(
                                std::time::Duration::from_millis(50),
                                move || match mc.borrow().as_ref() {
                                    Some(m) => {
                                        b.set_value((m.get() as f64 * 8.0).min(1.0));
                                        glib::ControlFlow::Continue
                                    }
                                    None => {
                                        b.set_value(0.0);
                                        glib::ControlFlow::Break
                                    }
                                },
                            );
                        }
                        Err(e) => {
                            eprintln!("[settings] level meter {n}: {e}");
                            btn.set_active(false);
                        }
                    }
                } else {
                    *meter_cell.borrow_mut() = None;
                    bar.set_value(0.0);
                }
            });
        }

        hbox.append(&check);
        hbox.append(&name_lbl);
        hbox.append(&test_btn);
        hbox.append(&level_bar);
        row.set_child(Some(&hbox));
        list.append(&row);
    }

    // Stop any still-running level meters when the settings window closes.
    {
        let am = Rc::clone(&active_meters);
        window.connect_close_request(move |_| {
            for cell in am.borrow().iter() {
                *cell.borrow_mut() = None;
            }
            glib::Propagation::Proceed
        });
    }

    scroll.set_child(Some(&list));
    vbox.append(&scroll);
    vbox
}

fn activate_model(
    id: String,
    commands: &Sender<AppCommand>,
    combo: &ComboBoxText,
    activate: &Button,
    delete: &Button,
    spinner: &Spinner,
    status: &Label,
    refresh: impl Fn() + 'static,
) {
    let (reply, updates) = crossbeam_channel::bounded(1);
    if commands.try_send(AppCommand::SetModel(id, Some(reply))).is_err() {
        status.set_text("Modellwechsel konnte nicht gestartet werden.");
        return;
    }
    combo.set_sensitive(false);
    activate.set_sensitive(false);
    delete.set_sensitive(false);
    spinner.set_visible(true);
    spinner.start();
    status.set_text("Modell wird aktiviert …");

    let combo = combo.clone();
    let spinner = spinner.clone();
    let status = status.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        let result = match updates.try_recv() {
            Ok(result) => result,
            Err(crossbeam_channel::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(crossbeam_channel::TryRecvError::Disconnected) => Err("Modellwechsel wurde abgebrochen.".into()),
        };
        spinner.stop();
        spinner.set_visible(false);
        combo.set_sensitive(true);
        refresh();
        match result {
            Ok(()) => status.set_text("Modell aktiv."),
            Err(error) => status.set_text(&format!("Aktivierung fehlgeschlagen: {error}")),
        }
        glib::ControlFlow::Break
    });
}

fn model_action(active: bool, downloaded: bool, needs_runtime: bool) -> (&'static str, bool) {
    if active {
        ("Aktiv", false)
    } else if downloaded && !needs_runtime {
        ("Modell verwenden", true)
    } else {
        ("Herunterladen und verwenden", true)
    }
}

// ── Modell-Tab ───────────────────────────────────────────────────────────

fn build_model_tab(config: Rc<RefCell<Config>>, active_model: Rc<RefCell<Option<String>>>, commands: Sender<AppCommand>) -> GtkBox {
    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);

    let model_lbl = Label::new(Some("Modell:"));
    model_lbl.set_xalign(0.0);
    let model_combo = ComboBoxText::new();
    for (id, label) in models::choices() {
        model_combo.append(Some(id), &label);
    }
    model_combo.set_active_id(Some(&config.borrow().model));

    // Download status + buttons live below the dropdown and refresh whenever
    // the user changes the selection.
    let status_lbl = Label::new(None);
    status_lbl.set_xalign(0.0);
    status_lbl.set_wrap(true);

    let size_lbl = Label::new(None);
    size_lbl.set_xalign(0.0);
    size_lbl.set_wrap(true);

    let activate_btn = Button::with_label("Modell verwenden");
    let delete_btn = Button::with_label("Modell löschen");
    let spinner = Spinner::new();
    spinner.set_visible(false);

    let action_row = GtkBox::new(Orientation::Horizontal, 8);
    action_row.append(&activate_btn);
    action_row.append(&delete_btn);
    action_row.append(&spinner);

    let refresh_state = {
        let status_lbl = status_lbl.clone();
        let size_lbl = size_lbl.clone();
        let activate_btn = activate_btn.clone();
        let delete_btn = delete_btn.clone();
        let model_combo = model_combo.clone();
        let active_model = Rc::clone(&active_model);
        move || {
            let Some(id) = model_combo.active_id() else { return };
            let downloaded = models::downloaded().contains(&id.as_str());
            let active = active_model.borrow().as_deref() == Some(id.as_str());
            status_lbl.set_text(if active { "Aktiv" } else if downloaded {
                "Heruntergeladen"
            } else {
                "Nicht heruntergeladen"
            });
            if let Some(model) = crispasr::model(&id) {
                size_lbl.set_text(&format!("Größe: {:.2} GB", model.size as f64 / 1_000_000_000.0));
            } else {
                size_lbl.set_text(&format!("Größe: {}", whisper_models::size_label(&id)));
            }
            let needs_runtime = crispasr::model(&id).is_some()
                && !model_install::runtime_binary().is_file();
            let (label, enabled) = model_action(active, downloaded, needs_runtime);
            activate_btn.set_label(label);
            activate_btn.set_sensitive(enabled);
            delete_btn.set_sensitive(downloaded && !active);
        }
    };
    refresh_state();

    {
        let widget = vbox.downgrade();
        let spinner = spinner.downgrade();
        let active_model = Rc::clone(&active_model);
        let refresh_state = refresh_state.clone();
        let mut last_active = active_model.borrow().clone();
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            let (Some(_widget), Some(spinner)) = (widget.upgrade(), spinner.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            let current = active_model.borrow().clone();
            if current != last_active && !spinner.is_visible() {
                last_active = current;
                refresh_state();
            }
            glib::ControlFlow::Continue
        });
    }

    {
        let refresh_state = refresh_state.clone();
        model_combo.connect_changed(move |_| refresh_state());
    }

    {
        let model_combo = model_combo.clone();
        let activate_btn = activate_btn.clone();
        let delete_btn = delete_btn.clone();
        let status_lbl = status_lbl.clone();
        let spinner = spinner.clone();
        let refresh_state = refresh_state.clone();
        let commands = commands.clone();
        activate_btn.clone().connect_clicked(move |_| {
            let Some(id) = model_combo.active_id().map(|id| id.to_string()) else { return };
            let requires_runtime = crispasr::model(&id).is_some()
                && !model_install::runtime_binary().is_file();
            if models::downloaded().contains(&id.as_str()) && !requires_runtime {
                activate_model(id, &commands, &model_combo, &activate_btn, &delete_btn, &spinner, &status_lbl, refresh_state.clone());
                return;
            }

            activate_btn.set_sensitive(false);
            delete_btn.set_sensitive(false);
            model_combo.set_sensitive(false);
            spinner.set_visible(true);
            spinner.start();
            status_lbl.set_text("Download wird vorbereitet …");

            let (tx, rx) = mpsc::channel::<model_install::Progress>();
            let download_id = id.clone();
            std::thread::spawn(move || {
                let result = if let Some(model) = crispasr::model(&download_id) {
                    model_install::install(model, &tx)
                } else {
                    let _ = tx.send(model_install::Progress::Preparing("Whisper-Modell wird heruntergeladen …"));
                    match tokio::runtime::Runtime::new() {
                        Ok(runtime) => runtime.block_on(async {
                            let (_child, port) = sidecar::spawn_whisper(Some(true))?;
                            crate::whisper_client::wait_for_ready(port, 60).await?;
                            WhisperClient::new(port).ensure_model(&download_id).await
                        }),
                        Err(error) => Err(format!("Download konnte nicht gestartet werden: {error}")),
                    }
                };
                let _ = tx.send(model_install::Progress::Finished(result));
            });

            let model_combo = model_combo.clone();
            let status_lbl = status_lbl.clone();
            let spinner = spinner.clone();
            let activate_btn = activate_btn.clone();
            let delete_btn = delete_btn.clone();
            let refresh_state = refresh_state.clone();
            let commands = commands.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
                while let Ok(update) = rx.try_recv() {
                    match update {
                        model_install::Progress::Downloading { name, bytes, total } => {
                            status_lbl.set_text(&format!(
                                "{name} wird heruntergeladen: {:.0} / {:.0} MB",
                                bytes as f64 / 1_000_000.0, total as f64 / 1_000_000.0
                            ));
                        }
                        model_install::Progress::Preparing(message) => status_lbl.set_text(message),
                        model_install::Progress::Finished(result) => {
                            spinner.stop();
                            spinner.set_visible(false);
                            model_combo.set_sensitive(true);
                            refresh_state();
                            match result {
                                Ok(()) => {
                                    activate_model(id.clone(), &commands, &model_combo, &activate_btn, &delete_btn, &spinner, &status_lbl, refresh_state.clone());
                                }
                                Err(error) => status_lbl.set_text(&format!("Einrichtung fehlgeschlagen: {error}")),
                            }
                            return glib::ControlFlow::Break;
                        }
                    }
                }
                glib::ControlFlow::Continue
            });
        });
    }

    {
        let model_combo = model_combo.clone();
        let status_lbl = status_lbl.clone();
        let refresh_state = refresh_state.clone();
        let active_model = Rc::clone(&active_model);
        delete_btn.connect_clicked(move |_| {
            let Some(id) = model_combo.active_id() else { return };
            if active_model.borrow().as_deref() == Some(id.as_str()) {
                status_lbl.set_text("Aktiviere zuerst ein anderes Modell.");
                return;
            }
            let result = if let Some(model) = crispasr::model(&id) {
                std::fs::remove_file(model.path())
            } else {
                whisper_models::delete_cache(&id)
            };
            refresh_state();
            match result {
                Ok(()) => status_lbl.set_text("Modell gelöscht."),
                Err(error) => status_lbl.set_text(&format!("Löschen fehlgeschlagen: {error}")),
            }
        });
    }

    let lang_lbl = Label::new(Some("Sprache:"));
    lang_lbl.set_xalign(0.0);
    let lang_combo = ComboBoxText::new();
    for (id, label) in &[
        ("auto", "Automatisch erkennen"),
        ("de", "Deutsch"),
        ("en", "Englisch"),
        ("fr", "Französisch"),
        ("es", "Spanisch"),
        ("it", "Italienisch"),
        ("pt", "Portugiesisch"),
        ("nl", "Niederländisch"),
        ("pl", "Polnisch"),
        ("ru", "Russisch"),
        ("zh", "Chinesisch"),
        ("ja", "Japanisch"),
    ] {
        lang_combo.append(Some(id), label);
    }
    lang_combo.set_active_id(Some(&config.borrow().language));
    {
        let cfg = Rc::clone(&config);
        lang_combo.connect_changed(move |cb| {
            if let Some(l) = cb.active_id() {
                cfg.borrow_mut().language = l.to_string();
            }
        });
    }

    vbox.append(&model_lbl);
    vbox.append(&model_combo);
    vbox.append(&status_lbl);
    vbox.append(&size_lbl);
    vbox.append(&action_row);
    vbox.append(&Separator::new(Orientation::Horizontal));
    vbox.append(&build_gpu_section(Rc::clone(&config)));
    vbox.append(&Separator::new(Orientation::Horizontal));
    vbox.append(&lang_lbl);
    vbox.append(&lang_combo);
    vbox
}

// ── GPU-Sektion für faster-whisper ───────────────────────────────────

fn build_gpu_section(config: Rc<RefCell<Config>>) -> GtkBox {
    let section = GtkBox::new(Orientation::Vertical, 6);

    let heading = Label::new(None);
    heading.set_markup("<b>GPU-Beschleunigung</b>");
    heading.set_xalign(0.0);

    let status_lbl = Label::new(None);
    status_lbl.set_xalign(0.0);
    status_lbl.set_wrap(true);
    status_lbl.set_use_markup(true);

    let detail_lbl = Label::new(None);
    detail_lbl.set_xalign(0.0);
    detail_lbl.set_wrap(true);

    let install_btn = Button::with_label(&format!(
        "GPU-Unterstützung installieren ({})",
        gpu::estimated_download_label()
    ));
    let force_cpu_btn = CheckButton::with_label(
        "GPU deaktivieren und immer auf CPU rechnen (z. B. für Akkulaufzeit)",
    );
    force_cpu_btn.set_active(config.borrow().force_cpu);

    // Log-View ist initial versteckt; wird beim Klick auf Install eingeblendet.
    let log_buffer = TextBuffer::new(None);
    let log_view = TextView::with_buffer(&log_buffer);
    log_view.set_editable(false);
    log_view.set_monospace(true);
    let log_scroll = ScrolledWindow::builder()
        .height_request(160)
        .child(&log_view)
        .build();
    log_scroll.set_visible(false);

    let spinner = Spinner::new();
    spinner.set_visible(false);

    let action_row = GtkBox::new(Orientation::Horizontal, 8);
    action_row.append(&install_btn);
    action_row.append(&spinner);

    // Update der UI basierend auf Hardware-Detection + venv-Zustand.
    let refresh = {
        let status_lbl = status_lbl.clone();
        let detail_lbl = detail_lbl.clone();
        let install_btn = install_btn.clone();
        let force_cpu_btn = force_cpu_btn.clone();
        move || {
            let hw = gpu::detect_hardware();
            let active = gpu::libs_active_in_venv();
            let wheels = gpu::wheels_installed();

            match (&hw, active, wheels) {
                (gpu::NvidiaHardware::None, _, _) => {
                    status_lbl.set_markup("Verarbeitung: <b>CPU</b>");
                    detail_lbl.set_text(
                        "Keine NVIDIA-GPU im System gefunden — vooox läuft auf der CPU.",
                    );
                    install_btn.set_visible(false);
                    force_cpu_btn.set_visible(false);
                }
                (gpu::NvidiaHardware::NoDriver, _, _) => {
                    status_lbl.set_markup("Verarbeitung: <b>CPU</b> (Treiber fehlt)");
                    detail_lbl.set_text(
                        "NVIDIA-Karte erkannt, aber der proprietäre Treiber ist nicht installiert. \
                         Installiere ihn über deinen Paketmanager (z. B. `nvidia-driver-535`) \
                         und starte den Rechner neu.",
                    );
                    install_btn.set_visible(false);
                    force_cpu_btn.set_visible(false);
                }
                (gpu::NvidiaHardware::DriverTooOld { driver }, _, _) => {
                    status_lbl
                        .set_markup(&format!("Verarbeitung: <b>CPU</b> (Treiber {driver} zu alt)"));
                    detail_lbl.set_text(
                        "Der NVIDIA-Treiber muss mindestens Version 525 sein, um CUDA 12 zu \
                         unterstützen. Aktualisiere ihn über deinen Paketmanager.",
                    );
                    install_btn.set_visible(false);
                    force_cpu_btn.set_visible(false);
                }
                (gpu::NvidiaHardware::Ok { driver }, true, _) => {
                    status_lbl.set_markup(&format!(
                        "Verarbeitung: <b>GPU (CUDA)</b> — Treiber {driver}",
                    ));
                    detail_lbl.set_text(
                        "GPU-Beschleunigung ist aktiv. Bei größeren Modellen (medium / large-v3) \
                         macht das einen spürbaren Unterschied.",
                    );
                    install_btn.set_visible(false);
                    force_cpu_btn.set_visible(true);
                }
                (gpu::NvidiaHardware::Ok { driver }, false, true) => {
                    // Wheels da, aber ctranslate2 sieht nichts — meist
                    // Treiber-Library-Mismatch oder force-cpu noch aus dem
                    // vorigen Sidecar.
                    status_lbl.set_markup(&format!(
                        "Verarbeitung: <b>CPU</b> (Treiber {driver}, CUDA-Libraries installiert)",
                    ));
                    detail_lbl.set_text(
                        "Die CUDA-Pakete sind installiert, vooox nutzt aber gerade die CPU. \
                         Falls die GPU-Deaktivierung aus ist: vooox neu starten — der Sidecar \
                         läuft noch mit der alten Konfiguration.",
                    );
                    install_btn.set_visible(false);
                    force_cpu_btn.set_visible(true);
                }
                (gpu::NvidiaHardware::Ok { driver }, false, false) => {
                    status_lbl.set_markup(&format!(
                        "Verarbeitung: <b>CPU</b> — GPU verfügbar (Treiber {driver})",
                    ));
                    detail_lbl.set_text(
                        "Du kannst die CUDA-Libraries jetzt nachinstallieren, um Transkriptionen \
                         deutlich zu beschleunigen. Nach der Installation vooox einmal neu \
                         starten.",
                    );
                    install_btn.set_visible(true);
                    install_btn.set_sensitive(true);
                    force_cpu_btn.set_visible(false);
                }
            }
        }
    };
    refresh();

    // Force-CPU-Toggle: speichert Config; greift beim nächsten Sidecar-Start.
    {
        let cfg = Rc::clone(&config);
        let refresh = refresh.clone();
        force_cpu_btn.connect_toggled(move |btn| {
            cfg.borrow_mut().force_cpu = btn.is_active();
            refresh();
        });
    }

    // Install-Button → CUDA-Wheels installieren mit Live-Log.
    {
        let spinner = spinner.clone();
        let log_buffer = log_buffer.clone();
        let log_view = log_view.clone();
        let log_scroll = log_scroll.clone();
        let detail_lbl = detail_lbl.clone();
        let refresh = refresh.clone();
        install_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            spinner.set_visible(true);
            spinner.start();
            log_scroll.set_visible(true);
            log_buffer.set_text("");
            detail_lbl.set_text(
                "Lade CUDA- und cuDNN-Libraries herunter — kann ein paar Minuten dauern.",
            );

            let (tx, rx) = mpsc::channel::<gpu::InstallMsg>();
            gpu::spawn_cuda_install_thread(tx);

            let spinner = spinner.clone();
            let log_buffer = log_buffer.clone();
            let log_view = log_view.clone();
            let detail_lbl = detail_lbl.clone();
            let refresh = refresh.clone();
            let btn = btn.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                let mut done = false;
                let mut had_error = false;
                while let Ok(m) = rx.try_recv() {
                    match m {
                        gpu::InstallMsg::Line(line) => append_gpu_log(&log_buffer, &log_view, &line),
                        gpu::InstallMsg::Done => {
                            done = true;
                            break;
                        }
                        gpu::InstallMsg::Error(e) => {
                            append_gpu_log(
                                &log_buffer,
                                &log_view,
                                &format!("\n✗ FEHLER: {e}"),
                            );
                            had_error = true;
                            done = true;
                            break;
                        }
                    }
                }
                if done {
                    spinner.stop();
                    spinner.set_visible(false);
                    if had_error {
                        btn.set_label("Erneut versuchen");
                        btn.set_sensitive(true);
                        detail_lbl.set_text(
                            "Installation fehlgeschlagen — Details siehe Log oben.",
                        );
                    } else {
                        append_gpu_log(&log_buffer, &log_view, "");
                        append_gpu_log(
                            &log_buffer,
                            &log_view,
                            "✓ CUDA-Libraries installiert. vooox neu starten, damit der \
                             Sidecar die GPU benutzt.",
                        );
                        detail_lbl.set_text(
                            "Fertig — vooox einmal neu starten, dann läuft die Transkription \
                             auf der GPU.",
                        );
                        refresh();
                    }
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        });
    }

    section.append(&heading);
    section.append(&status_lbl);
    section.append(&detail_lbl);
    section.append(&action_row);
    section.append(&log_scroll);
    section.append(&force_cpu_btn);
    section
}

fn append_gpu_log(buf: &TextBuffer, view: &TextView, line: &str) {
    let mut iter = buf.end_iter();
    if buf.char_count() > 0 {
        buf.insert(&mut iter, "\n");
    }
    let line_start = buf.create_mark(None, &iter, true);
    buf.insert(&mut iter, line);
    view.scroll_to_mark(&line_start, 0.0, true, 0.0, 1.0);
    buf.delete_mark(&line_start);
}

// ── Shortcut-Tab ──────────────────────────────────────────────────────────

fn build_shortcut_tab() -> GtkBox {
    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);

    let info = Label::new(Some(
        "Unter Wayland vergibt der Compositor die Tastenkürzel, nicht die Anwendung. \
         Trage den folgenden Block in ~/.config/niri/config.kdl ein (im Abschnitt \
         binds) und passe die Taste nach Belieben an. niri lädt die Datei beim \
         Speichern automatisch neu.",
    ));
    info.set_xalign(0.0);
    info.set_wrap(true);

    let snippet_view = TextView::new();
    snippet_view.set_editable(false);
    snippet_view.set_monospace(true);
    snippet_view.buffer().set_text(NIRI_BIND_SNIPPET);

    let scroll = ScrolledWindow::builder()
        .min_content_height(90)
        .vexpand(false)
        .build();
    scroll.set_child(Some(&snippet_view));

    let copy_btn = Button::with_label("In die Zwischenablage kopieren");
    copy_btn.connect_clicked(|btn| {
        if let Some(display) = gtk4::gdk::Display::default() {
            display.clipboard().set_text(NIRI_BIND_SNIPPET);
            btn.set_label("✓ Kopiert");
            let b = btn.clone();
            glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || {
                b.set_label("In die Zwischenablage kopieren");
            });
        }
    });

    vbox.append(&info);
    vbox.append(&scroll);
    vbox.append(&copy_btn);
    vbox
}

const NIRI_BIND_SNIPPET: &str = "\
binds {
    Mod+Shift+Space { spawn \"vooox\" \"--toggle\"; }
}";

// ── Allgemein-Tab ─────────────────────────────────────────────────────────

fn build_general_tab(config: Rc<RefCell<Config>>) -> GtkBox {
    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);

    let autostart_btn = CheckButton::with_label("Automatisch beim Login starten");
    autostart_btn.set_active(config.borrow().autostart);
    {
        let cfg = Rc::clone(&config);
        autostart_btn.connect_toggled(move |btn| {
            cfg.borrow_mut().autostart = btn.is_active();
        });
    }
    vbox.append(&autostart_btn);

    let preview_btn = CheckButton::with_label("Transkriptionsvorschau während der Aufnahme anzeigen");
    preview_btn.set_active(config.borrow().show_preview);
    {
        let cfg = Rc::clone(&config);
        preview_btn.connect_toggled(move |btn| {
            cfg.borrow_mut().show_preview = btn.is_active();
        });
    }
    vbox.append(&preview_btn);

    vbox.append(&Separator::new(Orientation::Horizontal));

    let paste_lbl = Label::new(Some("Automatisches Einfügen"));
    paste_lbl.set_xalign(0.0);
    paste_lbl.add_css_class("heading");

    let paste_desc = Label::new(Some(
        "Nach der Transkription wird der Text direkt im fokussierten Fenster \
         eingefügt — über eine virtuelle Tastatur auf /dev/uinput. Terminals \
         bekommen Strg+Umschalt+V, alle anderen Fenster Strg+V. Ohne diese \
         Option landet der Text nur in der Zwischenablage.",
    ));
    paste_desc.set_xalign(0.0);
    paste_desc.set_wrap(true);

    let paste_btn = CheckButton::with_label("Text automatisch einfügen");
    paste_btn.set_active(config.borrow().auto_paste);
    {
        let cfg = Rc::clone(&config);
        paste_btn.connect_toggled(move |btn| {
            cfg.borrow_mut().auto_paste = btn.is_active();
        });
    }

    vbox.append(&paste_lbl);
    vbox.append(&paste_desc);
    vbox.append(&paste_btn);

    vbox
}


#[cfg(test)]
mod model_action_tests {
    use super::model_action;

    #[test]
    fn only_a_loaded_model_is_marked_active() {
        assert_eq!(model_action(true, true, false), ("Aktiv", false));
        assert_eq!(model_action(false, true, false), ("Modell verwenden", true));
        assert_eq!(model_action(false, false, false), ("Herunterladen und verwenden", true));
        assert_eq!(model_action(false, true, true), ("Herunterladen und verwenden", true));
    }
}
