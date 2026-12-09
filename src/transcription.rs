use crate::config::Config;
use crate::crispasr::{self, CrispClient};
use crate::sidecar::{self, ManagedChild};
use crate::whisper_client::{self, WhisperClient};

pub struct Engine {
    client: Client,
    _child: ManagedChild,
}

enum Client {
    Whisper(WhisperClient),
    Crisp(CrispClient),
}

impl Engine {
    pub async fn start(config: &Config) -> Result<Self, String> {
        if let Some(model) = crispasr::model(&config.model) {
            let (child, client) = CrispClient::start(&model.path(), config.force_cpu).await?;
            return Ok(Self {
                client: Client::Crisp(client),
                _child: child,
            });
        }

        let (child, port) = sidecar::spawn_whisper(Some(config.force_cpu))?;
        whisper_client::wait_for_ready(port, 60).await?;
        let client = WhisperClient::new(port);
        client.set_config(&config.model, &config.language).await?;
        Ok(Self {
            client: Client::Whisper(client),
            _child: child,
        })
    }

    pub async fn transcribe(
        &self,
        wav: Vec<u8>,
        language: &str,
        mut on_segment: impl FnMut(String),
    ) -> Result<String, String> {
        match &self.client {
            Client::Whisper(client) => client.transcribe(&wav, on_segment).await,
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
