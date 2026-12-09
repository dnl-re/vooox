use crate::paths;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

/// Returns the path to the Python interpreter to use for the sidecar.
/// Prefers the project-managed venv (Production / AppImage); falls back to
/// system `python3` when the venv hasn't been set up yet (Dev mode).
pub fn python_command() -> PathBuf {
    if paths::venv_python_exists() {
        paths::venv_python()
    } else {
        PathBuf::from("python3")
    }
}

/// Locates `server.py`. Checked in order:
///   1. `$VOOOX_SERVER` — explicit override, wins over everything.
///   2. `whisper_server/server.py` under the cwd — the dev/`cargo run` case.
///   3. `<exe>/../whisper_server/server.py` — AppImage layout.
///   4. `<exe>/../share/vooox/whisper_server/server.py` — prefix installs,
///      which covers both /usr/bin and ~/.local/bin.
///   5. `/usr/share/vooox/whisper_server/server.py` — distro package,
///      spelled out so it is found even behind a symlinked binary.
fn find_server_script() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("VOOOX_SERVER") {
        let p = PathBuf::from(explicit);
        if p.exists() {
            return Some(p);
        }
    }

    let mut candidates = vec![PathBuf::from("whisper_server/server.py")];
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from))
    {
        candidates.push(exe_dir.join("../whisper_server/server.py"));
        candidates.push(exe_dir.join("../share/vooox/whisper_server/server.py"));
    }
    candidates.push(PathBuf::from("/usr/share/vooox/whisper_server/server.py"));

    candidates.into_iter().find(|p| p.exists())
}

pub fn kill_with_parent(cmd: &mut Command) {
    // Linux delivers this signal when the thread that spawned the child exits.
    let parent = std::process::id();
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
}

pub struct ManagedChild(pub Child);

impl Drop for ManagedChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn spawn_sidecar() -> Result<(ManagedChild, u16), String> {
    spawn_whisper(None)
}

pub fn spawn_whisper(force_cpu: Option<bool>) -> Result<(ManagedChild, u16), String> {
    let server_path = find_server_script()
        .ok_or("whisper_server/server.py not found — set $VOOOX_SERVER to its path")?;

    let python = python_command();
    let mut cmd = Command::new(&python);
    cmd.arg(&server_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    if let Some(force_cpu) = force_cpu {
        cmd.env("VOOOX_FORCE_CPU", if force_cpu { "1" } else { "0" });
    }
    kill_with_parent(&mut cmd);

    let mut child = ManagedChild(cmd
        .spawn()
        .map_err(|e| format!("could not start sidecar ({}): {e}", python.display()))?);

    let stdout = child.0.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("sidecar stdout: {e}"))?;
    let port: u16 = line
        .trim()
        .strip_prefix("VOOOX_PORT=")
        .and_then(|p| p.parse().ok())
        .ok_or_else(|| format!("unexpected sidecar output: {line:?}"))?;

    Ok((child, port))
}
