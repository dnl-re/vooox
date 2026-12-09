use crate::config::PanelMode;
use crate::models;
use crossbeam_channel::Sender;
use ksni::blocking::{Handle, TrayMethods};
use ksni::{menu, MenuItem, Tray};

#[derive(Clone)]
pub enum AppCommand {
    Toggle,
    OpenSettings,
    ShowPanel,
    OpenHistory,
    HidePanel,
    SetModel(String),
    SetPanelMode(PanelMode),
    Quit,
}

pub(crate) struct VoooxTray {
    tx: Sender<AppCommand>,
    recording: bool,
    panel_mode: PanelMode,
    model: Option<String>,
    loading: bool,
    downloaded: Vec<&'static str>,
}

impl VoooxTray {
    fn model_menu(&self) -> MenuItem<Self> {
        let submenu = models::menu_choices(&self.downloaded, self.model.as_deref())
            .map(|(id, label)| {
                MenuItem::Checkmark(menu::CheckmarkItem {
                    label,
                    checked: self.model.as_deref() == Some(id),
                    enabled: !self.recording && !self.loading,
                    activate: Box::new(move |tray: &mut Self| {
                        let _ = tray.tx.try_send(AppCommand::SetModel(id.into()));
                    }),
                    ..Default::default()
                })
            })
            .collect();

        MenuItem::SubMenu(menu::SubMenu {
            label: if self.loading {
                "Modell wird geladen …"
            } else {
                "Modell"
            }
            .into(),
            submenu,
            ..Default::default()
        })
    }
}

impl Tray for VoooxTray {
    fn id(&self) -> String {
        "vooox".into()
    }

    fn title(&self) -> String {
        if self.recording {
            "vooox — aufnehmen".into()
        } else {
            "vooox".into()
        }
    }

    fn icon_name(&self) -> String {
        if self.recording {
            "audio-input-microphone-high-symbolic".into()
        } else {
            "audio-input-microphone-symbolic".into()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mode = self.panel_mode;
        vec![
            MenuItem::Standard(menu::StandardItem {
                label: if self.recording {
                    "Aufnahme stoppen".into()
                } else {
                    "Aufnahme starten".into()
                },
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(AppCommand::Toggle);
                }),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(menu::StandardItem {
                label: "Einstellungen".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(AppCommand::OpenSettings);
                }),
                ..Default::default()
            }),
            MenuItem::Standard(menu::StandardItem {
                label: "Diktierfenster".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(AppCommand::ShowPanel);
                }),
                ..Default::default()
            }),
            MenuItem::Standard(menu::StandardItem {
                label: "Verlauf".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(AppCommand::OpenHistory);
                }),
                ..Default::default()
            }),
            self.model_menu(),
            MenuItem::SubMenu(menu::SubMenu {
                label: "Modus".into(),
                submenu: vec![
                    MenuItem::Checkmark(menu::CheckmarkItem {
                        label: "Diktierfenster".into(),
                        checked: mode == PanelMode::Window,
                        activate: Box::new(|t: &mut Self| {
                            let _ = t.tx.send(AppCommand::SetPanelMode(PanelMode::Window));
                        }),
                        ..Default::default()
                    }),
                    MenuItem::Checkmark(menu::CheckmarkItem {
                        label: "Nur Icon".into(),
                        checked: mode == PanelMode::Icon,
                        activate: Box::new(|t: &mut Self| {
                            let _ = t.tx.send(AppCommand::SetPanelMode(PanelMode::Icon));
                        }),
                        ..Default::default()
                    }),
                ],
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(menu::StandardItem {
                label: "Beenden".into(),
                activate: Box::new(|t: &mut Self| {
                    let _ = t.tx.send(AppCommand::Quit);
                }),
                ..Default::default()
            }),
        ]
    }
}

pub fn spawn_tray(tx: Sender<AppCommand>, initial_mode: PanelMode) -> Option<Handle<VoooxTray>> {
    let tray = VoooxTray {
        tx,
        recording: false,
        panel_mode: initial_mode,
        model: None,
        loading: true,
        downloaded: models::downloaded(),
    };
    match tray.spawn() {
        Ok(handle) => Some(handle),
        Err(e) => {
            eprintln!(
                "[tray] Could not register system tray: {e}\n\
                 → Install 'gnome-shell-extension-appindicator' for GNOME tray support."
            );
            None
        }
    }
}

pub fn set_recording(handle: &Handle<VoooxTray>, recording: bool) {
    handle.update(|t| t.recording = recording);
}

pub fn set_panel_mode(handle: &Handle<VoooxTray>, mode: PanelMode) {
    handle.update(|t| t.panel_mode = mode);
}

pub fn set_loading(handle: &Handle<VoooxTray>, loading: bool) {
    handle.update(|tray| tray.loading = loading);
}

pub fn set_model(handle: &Handle<VoooxTray>, model: Option<String>) {
    handle.update(|tray| {
        tray.model = model;
        tray.loading = false;
    });
}

pub fn set_downloaded(handle: &Handle<VoooxTray>, downloaded: Vec<&'static str>) {
    handle.update(move |tray| tray.downloaded = downloaded);
}
