use crate::paths;
use crate::sidecar::{kill_with_parent, ManagedChild};
use reqwest::multipart::{Form, Part};
use serde::Deserialize;
use std::io::Read;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub struct CrispModel {
    pub id: &'static str,
    pub label: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

pub const MODELS: &[CrispModel] = &[
    CrispModel {
        id: "cohere-transcribe-2-q8_0",
        label: "Cohere Transcribe 2 · Q8_0",
        file: "cohere-transcribe-2-q8_0.gguf",
        url: "https://huggingface.co/cstr/cohere-transcribe-2.0-GGUF/resolve/main/cohere-transcribe-2-q8_0.gguf",
        sha256: "4f9e7fa9b5af1f4f993d6984f2218ffa38502a8578dc821f99aecefbea561820",
        size: 2_313_732_064,
    },
    CrispModel {
        id: "cohere-transcribe-2-nano-q8_0",
        label: "Cohere Transcribe 2 Nano · Q8_0",
        file: "cohere-transcribe-2-nano-q8_0.gguf",
        url: "https://huggingface.co/cstr/cohere-transcribe-2.0-nano-GGUF/resolve/main/cohere-transcribe-2-nano-q8_0.gguf",
        sha256: "190d17c4cc5eb57cea55d4b8dae41ec1c033c6f7e8a7bd1efcd526d0cc4e9037",
        size: 504_498_240,
    },
];

impl CrispModel {
    pub fn path(&self) -> PathBuf {
        paths::data_dir().join("models").join(self.file)
    }
}

pub fn model(id: &str) -> Option<&'static CrispModel> {
    MODELS.iter().find(|model| model.id == id)
}

pub fn validate_language(language: &str) -> Result<(), String> {
    match language {
        "auto" | "ar" | "de" | "el" | "en" | "es" | "fr" | "it" | "ja" | "ko" | "nl" | "pl"
        | "pt" | "vi" | "zh" => Ok(()),
        _ => Err(format!(
            "Cohere Transcribe 2 unterstützt die Sprache {language:?} nicht. Wähle eine andere Sprache oder die automatische Erkennung."
        )),
    }
}

#[derive(Deserialize)]
struct Transcript {
    text: String,
}

pub struct CrispClient {
    http: reqwest::Client,
    url: String,
    token: String,
    scratch: tempfile::TempDir,
}

impl CrispClient {
    pub async fn start(model: &Path, force_cpu: bool) -> Result<(ManagedChild, Self), String> {
        let model = model
            .canonicalize()
            .map_err(|e| format!("CrispASR-Modell {}: {e}", model.display()))?;
        if !model.is_file() {
            return Err(format!(
                "CrispASR-Modell {} ist keine Datei",
                model.display()
            ));
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let mut random = [0; 24];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut random))
            .map_err(|e| format!("CrispASR API-Schlüssel: {e}"))?;
        let token = random
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let http = reqwest::Client::builder()
            .no_proxy()
            // The desktop worker's runtime pauses between requests. CrispASR
            // can close an idle socket while the client cannot observe EOF.
            .pool_max_idle_per_host(0)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .build()
            .map_err(|e| e.to_string())?;
        // CrispASR decodes HTTP uploads through files. Give it a private,
        // writable directory for the lifetime of this server.
        let scratch = tempfile::Builder::new()
            .prefix("vooox-crispasr-")
            .tempdir()
            .map_err(|e| format!("Temporäres CrispASR-Verzeichnis: {e}"))?;
        let client = Self {
            http,
            url: format!("http://127.0.0.1:{port}"),
            token,
            scratch: scratch,
        };

        let binary = std::env::var_os("VOOOX_CRISPASR").unwrap_or_else(|| {
            let managed = crate::model_install::runtime_binary();
            if managed.is_file() {
                managed.into_os_string()
            } else {
                "crispasr".into()
            }
        });
        let mut command = Command::new(&binary);
        command
            .args(["--server", "--host", "127.0.0.1", "--port"])
            .arg(port.to_string())
            .arg("-m")
            .arg(model)
            .env("CRISPASR_API_KEYS", &client.token)
            .env("CRISPASR_SCRATCH_DIR", client.scratch.path());
        if force_cpu {
            command.arg("--no-gpu");
        }
        kill_with_parent(&mut command);
        // CrispASR v0.8.57 needs an explicit port. Authentication distinguishes
        // our server from any other process that binds the port in this gap.
        drop(listener);
        let mut child =
            ManagedChild(command.spawn().map_err(|e| {
                format!("CrispASR konnte nicht gestartet werden ({binary:?}): {e}")
            })?);
        client.wait_until_ready(&mut child).await?;
        Ok((child, client))
    }

    async fn wait_until_ready(&self, child: &mut ManagedChild) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(90);
        while Instant::now() < deadline {
            if let Some(status) = child.0.try_wait().map_err(|e| e.to_string())? {
                return Err(format!("CrispASR wurde beim Laden beendet ({status})"));
            }
            let response = self
                .http
                .get(format!("{}/v1/models", self.url))
                .bearer_auth(&self.token)
                .timeout(Duration::from_secs(1))
                .send()
                .await;
            if response.is_ok_and(|response| response.status().is_success()) {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        Err("CrispASR war nach 90 Sekunden noch nicht bereit".into())
    }

    pub async fn transcribe(&self, wav: Vec<u8>, language: &str) -> Result<String, String> {
        validate_language(language)?;
        let file = Part::bytes(wav)
            .file_name("dictation.wav")
            .mime_str("audio/wav")
            .map_err(|e| e.to_string())?;
        let form = Form::new()
            .part("file", file)
            .text("language", language.to_owned());
        let response = self
            .http
            .post(format!("{}/v1/audio/transcriptions", self.url))
            .bearer_auth(&self.token)
            .timeout(Duration::from_secs(600))
            .multipart(form)
            .send()
            .await
            .map_err(|error| {
                let mut message = format!("CrispASR: {error}");
                let mut cause = std::error::Error::source(&error);
                while let Some(error) = cause {
                    message.push_str(&format!("\n{error}"));
                    cause = error.source();
                }
                message
            })?;
        if !response.status().is_success() {
            let status = response.status();
            let message = response.text().await.unwrap_or_default();
            return Err(format!("CrispASR ({status}): {message}"));
        }
        response
            .json::<Transcript>()
            .await
            .map(|transcript| transcript.text)
            .map_err(|e| format!("CrispASR-Antwort: {e}"))
    }
}
