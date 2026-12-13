//! Dependency locks are embedded so every distribution uses the same files.
use std::io::{self, Write};

pub enum Lock { Whisper, Cuda }

pub fn install_requirements(lock: Lock) -> io::Result<tempfile::NamedTempFile> {
    let contents = match lock {
        Lock::Whisper => include_str!("../whisper_server/requirements.txt"),
        Lock::Cuda => include_str!("../whisper_server/requirements-cuda.txt"),
    };
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(contents.as_bytes())?;
    file.flush()?;
    Ok(file)
}

pub fn pip_install_args(requirements: &std::path::Path) -> Vec<String> {
    vec![
        "install".into(),
        "--require-hashes".into(),
        "--only-binary=:all:".into(),
        // Retry/setup into an existing venv must not silently trust old packages.
        "--force-reinstall".into(),
        "-r".into(),
        requirements.display().to_string(),
    ]
}
