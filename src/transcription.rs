use crate::config::Config;
use crate::crispasr::{self, CrispClient};
use crate::sidecar::{self, ManagedChild};
use crate::whisper_client::{self, WhisperClient};
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::time::Duration;

pub struct Engine {
    // Stop the server before dropping its scratch directory.
    _child: ManagedChild,
    client: Client,
    model: String,
    language: String,
}

enum Client {
    Whisper(WhisperClient),
    Crisp(CrispClient),
}

impl Engine {
    pub async fn start(config: &Config) -> Result<Self, String> {
        if let Some(model) = crispasr::model(&config.model) {
            crispasr::validate_language(&config.language)?;
            let (child, client) = CrispClient::start(&model.path(), config.force_cpu).await?;
            return Ok(Self {
                client: Client::Crisp(client),
                _child: child,
                model: config.model.clone(),
                language: config.language.clone(),
            });
        }

        let (child, port) = sidecar::spawn_whisper(Some(config.force_cpu))?;
        whisper_client::wait_for_ready(port, 60).await?;
        let client = WhisperClient::new(port);
        client.set_config(&config.model, &config.language).await?;
        Ok(Self {
            client: Client::Whisper(client),
            _child: child,
            model: config.model.clone(),
            language: config.language.clone(),
        })
    }

    async fn prepare(&self) -> Result<(), String> {
        if let Client::Whisper(client) = &self.client {
            tokio::time::timeout(Duration::from_secs(90), client.prepare_model())
                .await
                .map_err(|_| "Whisper war nach 90 Sekunden noch nicht bereit")??;
        }
        Ok(())
    }

    pub async fn transcribe(
        &mut self,
        wav: Vec<u8>,
        language: &str,
        mut on_segment: impl FnMut(String),
    ) -> Result<String, String> {
        match &self.client {
            Client::Whisper(client) => {
                if self.language != language {
                    client.set_config(&self.model, language).await?;
                    self.language = language.to_string();
                }
                client.transcribe(&wav, on_segment).await
            }
            Client::Crisp(client) => {
                let text = client.transcribe(wav, language).await?;
                if !text.is_empty() {
                    on_segment(text.clone());
                }
                Ok(text)
            }
        }
    }
}

pub struct Selection {
    pub active_model: Option<String>,
    pub error: Option<String>,
}

pub enum Update {
    Segment(String),
    Finished(Result<String, String>),
}

enum Request {
    Shutdown(Sender<()>),
    Select {
        config: Config,
        prepare: bool,
        reply: Sender<Selection>,
    },
    Transcribe {
        wav: Vec<u8>,
        language: String,
        preview: bool,
        reply: Sender<Update>,
    },
}

/// Serializes model changes and requests. The same thread owns the server
/// for its entire lifetime, including long-running previews.
#[derive(Clone)]
pub struct Worker(Sender<Request>);

impl Worker {
    pub fn spawn() -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let (sender, receiver) = unbounded();
        std::thread::Builder::new()
            .name("vooox-asr".into())
            .spawn(move || {
                let mut active = None;
                while let Ok(request) = receiver.recv() {
                    runtime.block_on(handle_request(&mut active, request));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self(sender))
    }

    pub fn shutdown(&self) {
        let (reply, completed) = unbounded();
        if self.0.send(Request::Shutdown(reply)).is_ok() {
            // An active transcription may take longer. Linux still stops the
            // child when Vooox exits if the worker has not become idle yet.
            let _ = completed.recv_timeout(Duration::from_secs(1));
        }
    }

    pub fn select(&self, config: Config, prepare: bool) -> Receiver<Selection> {
        let (reply, updates) = unbounded();
        let _ = self.0.send(Request::Select {
            config,
            prepare,
            reply,
        });
        updates
    }

    pub fn transcribe(&self, wav: Vec<u8>, language: String, preview: bool) -> Receiver<Update> {
        let (reply, updates) = unbounded();
        let _ = self.0.send(Request::Transcribe {
            wav,
            language,
            preview,
            reply,
        });
        updates
    }
}

async fn handle_request(active: &mut Option<(Config, Engine)>, request: Request) {
    match request {
        Request::Shutdown(reply) => {
            drop(active.take());
            let _ = reply.send(());
        }
        Request::Select {
            config,
            prepare,
            reply,
        } => {
            let error = select_model(active, config, prepare).await.err();
            let active_model = active.as_ref().map(|(cfg, _)| cfg.model.clone());
            let _ = reply.send(Selection {
                active_model,
                error,
            });
        }
        Request::Transcribe {
            wav,
            language,
            preview,
            reply,
        } => {
            let result = match active {
                Some((_, engine)) => {
                    engine
                        .transcribe(wav, &language, |text| {
                            if !preview {
                                let _ = reply.send(Update::Segment(text));
                            }
                        })
                        .await
                }
                None => Err("Kein Transkriptionsmodell aktiv".into()),
            };
            let _ = reply.send(Update::Finished(result));
        }
    }
}

async fn select_model(
    active: &mut Option<(Config, Engine)>,
    config: Config,
    prepare: bool,
) -> Result<(), String> {
    if let Some(model) = crispasr::model(&config.model) {
        crispasr::validate_language(&config.language)?;
        let path = model.path();
        if !path.is_file() {
            return Err(format!("CrispASR-Modell fehlt: {}", path.display()));
        }
    }

    // Stop the previous process before loading the new model to free GPU
    // memory. Keep the previous configuration for rollback.
    let previous = active.take().map(|(config, _)| config);
    let load = async {
        let engine = Engine::start(&config).await?;
        if prepare {
            engine.prepare().await?;
        }
        Ok::<_, String>(engine)
    };
    match load.await {
        Ok(engine) => {
            *active = Some((config, engine));
            Ok(())
        }
        Err(error) => {
            if let Some(previous) = previous {
                match Engine::start(&previous).await {
                    Ok(engine) => *active = Some((previous, engine)),
                    Err(restore) => {
                        return Err(format!(
                            "{error}\nWiederherstellung fehlgeschlagen: {restore}"
                        ))
                    }
                }
            }
            Err(error)
        }
    }
}
