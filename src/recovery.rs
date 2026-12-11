//! Durable, private audio checkpoints for interrupted dictations.
use serde::{Deserialize, Serialize};
use std::{fs::{self, File, OpenOptions}, io::{self, Read, Write}, os::unix::fs::{DirBuilderExt, OpenOptionsExt}, path::{Path, PathBuf}, sync::{Arc, Mutex}, thread::{self, JoinHandle}, time::Duration};

#[derive(Clone, Serialize, Deserialize)]
pub struct Metadata { pub sample_rate: u32, pub channels: u16, pub language: String, pub model: String }

pub struct Checkpoint { pub path: PathBuf, stop: crossbeam_channel::Sender<()>, thread: Option<JoinHandle<io::Result<()>>> }

fn private_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
}
fn sync_dir(path: &Path) -> io::Result<()> { File::open(path)?.sync_all() }
fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(bytes)?; f.sync_all()?; drop(f);
    fs::rename(&tmp, path)?; sync_dir(path.parent().unwrap())
}
impl Checkpoint {
    pub fn start(samples: Arc<Mutex<Vec<f32>>>, metadata: Metadata) -> io::Result<Self> {
        let root = crate::paths::data_dir().join("recovery");
        private_dir(&root)?;
        let temporary = tempfile::Builder::new().prefix("dictation-").tempdir_in(&root)?;
        atomic_write(&temporary.path().join("metadata.json"), &serde_json::to_vec(&metadata)?)?;
        sync_dir(&root)?;
        let dir = temporary.keep();
        let path = dir.clone();
        let (stop, rx) = crossbeam_channel::bounded(1);
        let thread = thread::Builder::new().name("vooox-checkpoint".into()).spawn(move || {
            let mut offset = 0;
            let mut index = 0u64;
            loop {
                let done = match rx.recv_timeout(Duration::from_secs(5)) { Ok(()) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => true, Err(crossbeam_channel::RecvTimeoutError::Timeout) => false };
                let chunk = { let data = samples.lock().map_err(|_| io::Error::other("audio buffer locked"))?; data[offset..].to_vec() };
                if !chunk.is_empty() {
                    let mut bytes = Vec::with_capacity(chunk.len() * 4);
                    for sample in &chunk { bytes.extend_from_slice(&sample.to_le_bytes()); }
                    atomic_write(&dir.join(format!("{index:08}.pcm")), &bytes)?;
                    offset += chunk.len(); index += 1;
                }
                if done { return Ok(()); }
            }
        })?;
        Ok(Self { path, stop, thread: Some(thread) })
    }
    pub fn failed(&self) -> bool { self.thread.as_ref().is_some_and(|thread| thread.is_finished()) }
    pub fn finish(mut self) -> io::Result<PathBuf> {
        let _ = self.stop.send(());
        self.thread.take().unwrap().join().map_err(|_| io::Error::other("checkpoint thread failed"))??;
        Ok(self.path.clone())
    }
}
impl Drop for Checkpoint { fn drop(&mut self) { let _ = self.stop.try_send(()); if let Some(t) = self.thread.take() { let _ = t.join(); } } }
pub fn pending() -> io::Result<Vec<PathBuf>> {
    let root = crate::paths::data_dir().join("recovery");
    let mut paths = match fs::read_dir(root) { Ok(d) => d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect::<Vec<_>>(), Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(), Err(e) => return Err(e) };
    paths.sort(); Ok(paths)
}
pub fn read(path: &Path) -> io::Result<(Metadata, Vec<f32>)> {
    let meta: Metadata = serde_json::from_slice(&fs::read(path.join("metadata.json"))?)?;
    if meta.channels == 0 || meta.sample_rate == 0 { return Err(io::Error::other("invalid audio format")); }
    let mut chunks = fs::read_dir(path)?.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pcm")).collect::<Vec<_>>(); chunks.sort();
    let mut samples = Vec::new();
    for chunk in chunks { let mut bytes = Vec::new(); File::open(chunk)?.read_to_end(&mut bytes)?; if bytes.len() % 4 != 0 { return Err(io::Error::other("incomplete audio chunk")); } samples.extend(bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))); }
    if samples.is_empty() { return Err(io::Error::other("Keine gesicherten Audiodaten vorhanden")); }
    Ok((meta, samples))
}
pub fn discard(path: &Path) -> io::Result<()> { fs::remove_dir_all(path)?; if let Some(parent) = path.parent() { sync_dir(parent)?; } Ok(()) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ENV_LOCK;
    #[test]
    fn checkpoint_flushes_and_recovers_audio_privately() {
        let _guard = ENV_LOCK.lock().unwrap();
        let temp = tempfile::tempdir().unwrap();
        std::env::set_var("XDG_DATA_HOME", temp.path());
        let samples = Arc::new(Mutex::new(vec![0.1, -0.5, 0.9]));
        let metadata = Metadata { sample_rate: 16000, channels: 1, language: "de".into(), model: "test".into() };
        let checkpoint = Checkpoint::start(samples.clone(), metadata).unwrap();
        samples.lock().unwrap().push(0.25);
        let path = checkpoint.finish().unwrap();
        let (meta, data) = read(&path).unwrap();
        assert_eq!(meta.sample_rate, 16000);
        assert_eq!(data, vec![0.1, -0.5, 0.9, 0.25]);
        assert_eq!(pending().unwrap(), vec![path.clone()]);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(path.join("00000000.pcm")).unwrap().permissions().mode() & 0o777, 0o600);
        discard(&path).unwrap();
        assert!(pending().unwrap().is_empty());
        std::env::remove_var("XDG_DATA_HOME");
    }
    #[test]
    fn recovery_ignores_interrupted_write_and_orders_chunks() {
        let temp = tempfile::tempdir().unwrap();
        let metadata = Metadata { sample_rate: 16000, channels: 1, language: "de".into(), model: "test".into() };
        fs::write(temp.path().join("metadata.json"), serde_json::to_vec(&metadata).unwrap()).unwrap();
        fs::write(temp.path().join("00000001.pcm"), 0.5f32.to_le_bytes()).unwrap();
        fs::write(temp.path().join("00000000.pcm"), 0.25f32.to_le_bytes()).unwrap();
        fs::write(temp.path().join("00000002.tmp"), [1, 2]).unwrap();
        assert_eq!(read(temp.path()).unwrap().1, vec![0.25, 0.5]);
    }
    #[test]
    fn incomplete_chunk_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let metadata = Metadata { sample_rate: 16000, channels: 1, language: "de".into(), model: "test".into() };
        fs::write(temp.path().join("metadata.json"), serde_json::to_vec(&metadata).unwrap()).unwrap();
        fs::write(temp.path().join("00000000.pcm"), [1, 2, 3]).unwrap();
        assert!(read(temp.path()).is_err());
    }
}
