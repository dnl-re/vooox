use crate::{crispasr, paths};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::Duration;

const RUNTIME_URL: &str = "https://github.com/CrispStrobe/CrispASR/releases/download/v0.8.57/crispasr-linux-x86_64-cuda13.tar.gz";
const RUNTIME_SHA256: &str = "5ca80bb806a99a6de372701625466b38efa67a14af3f33e778cb02e863945919";
const RUNTIME_SIZE: u64 = 233_025_235;

pub enum Progress {
    Downloading {
        name: &'static str,
        bytes: u64,
        total: u64,
    },
    Preparing(&'static str),
    Finished(Result<(), String>),
}

pub fn runtime_binary() -> PathBuf {
    paths::data_dir()
        .join("crispasr-v0.8.57-cuda13")
        .join("crispasr")
}

pub fn install(
    model: &'static crispasr::CrispModel,
    progress: &Sender<Progress>,
) -> Result<(), String> {
    let data = paths::data_dir();
    std::fs::create_dir_all(&data).map_err(|e| format!("Datenverzeichnis: {e}"))?;
    if !runtime_binary().is_file() {
        let temp = tempfile::Builder::new()
            .prefix(".crispasr-")
            .tempdir_in(&data)
            .map_err(|e| format!("Temporäres Verzeichnis: {e}"))?;
        let archive = temp.path().join("runtime.tar.gz");
        download(
            RUNTIME_URL,
            &archive,
            RUNTIME_SHA256,
            RUNTIME_SIZE,
            "CrispASR",
            progress,
        )?;
        let _ = progress.send(Progress::Preparing("CrispASR wird eingerichtet …"));
        let extract = temp.path().join("extract");
        std::fs::create_dir(&extract).map_err(|e| e.to_string())?;
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(&archive)
            .arg("-C")
            .arg(&extract)
            .arg("--strip-components=1")
            .status()
            .map_err(|e| format!("CrispASR entpacken: {e}"))?;
        if !status.success() {
            return Err("CrispASR konnte nicht entpackt werden.".into());
        }
        let binary = extract.join("crispasr");
        let output = Command::new(&binary)
            .arg("--version")
            .output()
            .map_err(|e| format!("CrispASR konnte nicht gestartet werden: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "CrispASR ist nicht ausführbar: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        std::fs::rename(&extract, data.join("crispasr-v0.8.57-cuda13"))
            .map_err(|e| format!("CrispASR installieren: {e}"))?;
    }

    let target = model.path();
    if !target.is_file() {
        let directory = target.parent().ok_or("Ungültiger Modellpfad")?;
        std::fs::create_dir_all(directory).map_err(|e| format!("Modellverzeichnis: {e}"))?;
        let temp = tempfile::Builder::new()
            .prefix(".model-")
            .tempdir_in(directory)
            .map_err(|e| format!("Temporäres Verzeichnis: {e}"))?;
        let partial = temp.path().join("download");
        download(
            model.url,
            &partial,
            model.sha256,
            model.size,
            model.label,
            progress,
        )?;
        std::fs::rename(&partial, &target).map_err(|e| format!("Modell speichern: {e}"))?;
    }
    Ok(())
}

fn download(
    url: &str,
    destination: &Path,
    expected_hash: &str,
    total: u64,
    name: &'static str,
    progress: &Sender<Progress>,
) -> Result<(), String> {
    let mut child = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--connect-timeout",
            "30",
        ])
        .arg("--output")
        .arg(destination)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Download konnte nicht gestartet werden: {e}"))?;
    loop {
        let bytes = std::fs::metadata(destination)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        let _ = progress.send(Progress::Downloading { name, bytes, total });
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => break,
            Some(_) => {
                let mut error = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = stderr.read_to_string(&mut error);
                }
                return Err(format!("Download von {name} fehlgeschlagen: {error}"));
            }
            None => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    let _ = progress.send(Progress::Preparing("Download wird überprüft …"));
    let output = Command::new("sha256sum")
        .arg(destination)
        .output()
        .map_err(|e| format!("Prüfsumme berechnen: {e}"))?;
    let actual = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || actual.split_whitespace().next() != Some(expected_hash) {
        return Err(format!(
            "Prüfsumme von {name} stimmt nicht. Bitte erneut versuchen."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn download_checks_content_before_success() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source");
        std::fs::write(&source, b"hello").unwrap();
        let url = format!("file://{}", source.display());
        let target = directory.path().join("target");
        let (progress, _) = mpsc::channel();

        download(
            &url,
            &target,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            5,
            "Test",
            &progress,
        )
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"hello");
        assert!(download(&url, &target, "wrong", 5, "Test", &progress).is_err());
    }
    #[test]
    #[ignore]
    fn real_installation_of_nano_model() {
        let _lock = crate::ENV_LOCK.lock().unwrap();
        let data = tempfile::tempdir().unwrap();
        std::env::set_var("XDG_DATA_HOME", data.path());
        let model = crate::crispasr::model("cohere-transcribe-2-nano-q8_0").unwrap();
        let (progress, _updates) = mpsc::channel();
        install(model, &progress).unwrap();
        assert_eq!(std::fs::metadata(model.path()).unwrap().len(), model.size);
        assert!(runtime_binary().is_file());
        let mut config = crate::config::Config::default();
        config.model = model.id.into();
        config.force_cpu = true;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let mut engine = crate::transcription::Engine::start(&config).await.unwrap();
            let audio = std::fs::read("tests/fixtures/hello_de.wav").unwrap();
            let text = engine.transcribe(audio, "de", |_| {}).await.unwrap();
            assert!(!text.trim().is_empty());
        });
        std::env::remove_var("XDG_DATA_HOME");
    }

}
