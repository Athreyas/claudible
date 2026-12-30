//! Kokoro model download manager: an opt-in download from GitHub releases.
//! Never prints.
use crate::paths::Paths;
use crate::{ClaudibleError, Result};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFiles {
    pub model: PathBuf,
    pub voices: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnedFile {
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    /// Appended to the base URL.
    pub url_path: &'static str,
}

pub const DEFAULT_BASE_URL: &str =
    "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0";

pub const PINNED: [PinnedFile; 2] = [
    PinnedFile {
        name: "kokoro-v1.0.onnx",
        bytes: 325_532_387,
        sha256: "7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5",
        url_path: "kokoro-v1.0.onnx",
    },
    PinnedFile {
        name: "voices-v1.0.bin",
        bytes: 28_214_398,
        sha256: "bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d",
        url_path: "voices-v1.0.bin",
    },
];

/// Free space we want left over after the download.
const DISK_MARGIN: u64 = 100 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            connect_timeout: Duration::from_secs(10),
            read_timeout: Duration::from_secs(30),
        }
    }
}

pub trait DiskSpace {
    fn free_bytes(&self, dir: &Path) -> Option<u64>;
}

pub struct RealDisk;

impl DiskSpace for RealDisk {
    fn free_bytes(&self, dir: &Path) -> Option<u64> {
        let c = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes()).ok()?;
        // SAFETY: zeroed statvfs is a valid out-parameter; c is NUL-terminated.
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
            return None;
        }
        Some((st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
    }
}

/// Anything that can install the Kokoro model (real or fake in setup tests).
pub trait ModelInstaller {
    fn install(&self, paths: &Paths, progress: &mut dyn FnMut(u64, u64)) -> Result<()>;

    /// Install espeak-ng (Kokoro's phonemizer) with Homebrew. `log`: append
    /// the output there instead of showing it. Fakes default to "not available".
    fn install_espeak(&self, _log: Option<&Path>) -> Result<()> {
        Err(crate::deps::no_brew())
    }
}

pub struct RealInstaller;

impl ModelInstaller for RealInstaller {
    fn install(&self, paths: &Paths, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        ensure(paths, DEFAULT_BASE_URL, progress).map(|_| ())
    }

    fn install_espeak(&self, log: Option<&Path>) -> Result<()> {
        let brew = crate::deps::find_brew().ok_or_else(crate::deps::no_brew)?;
        crate::deps::install_espeak(&brew, log)
    }
}

fn has_size(path: &Path, bytes: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes)
}

/// Both files present with the exact pinned sizes (no re-hash).
pub fn is_installed(paths: &Paths) -> bool {
    PINNED
        .iter()
        .all(|f| has_size(&paths.models_dir.join(f.name), f.bytes))
}

/// Delete model files that have the right size but the wrong content, so that
/// `ensure` fetches them again. Reads every byte, so only on request.
pub fn remove_damaged(paths: &Paths, files: &[PinnedFile]) -> Result<()> {
    for f in files {
        let path = paths.models_dir.join(f.name);
        if !has_size(&path, f.bytes) {
            continue;
        }
        let mut hasher = Sha256::new();
        hash_prefix(&path, &mut hasher)?;
        if hex(&hasher.finalize()) != f.sha256 {
            std::fs::remove_file(&path)
                .map_err(|e| io_err(format!("Can't replace the damaged {}", f.name), &e))?;
        }
    }
    Ok(())
}

/// Two downloads at once would write into the same partial file.
fn lock_downloads(paths: &Paths) -> Result<File> {
    use std::os::unix::io::AsRawFd;
    crate::fsutil::create_private_dir(&paths.state_dir)?;
    let path = paths.state_dir.join("download.lock");
    let f = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| io_err(format!("Can't write {}", path.display()), &e))?;
    // SAFETY: flock on an fd we own; released when it is closed.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(ClaudibleError::new(
            "The Kokoro voice is already being downloaded",
            "another claudible is downloading it",
            "Wait for it to finish; the menu shows its progress",
        ));
    }
    Ok(f)
}

pub fn ensure(
    paths: &Paths,
    base_url: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<ModelFiles> {
    ensure_with(
        paths,
        base_url,
        &PINNED,
        &RealDisk,
        &Options::default(),
        progress,
    )
}

fn mib(n: u64) -> u64 {
    n.div_ceil(MIB)
}

fn io_err(what: String, e: &std::io::Error) -> ClaudibleError {
    if e.raw_os_error() == Some(libc::ENOSPC) {
        return no_space(None);
    }
    ClaudibleError::new(
        what,
        e.to_string(),
        "Check the folder's permissions and free space, then re-run `claudible kokoro install`",
    )
}

fn no_space(need_have: Option<(u64, u64)>) -> ClaudibleError {
    let why = match need_have {
        Some((need, have)) => format!("need {} MiB, have {} MiB free", mib(need), mib(have)),
        None => "the disk filled up while writing (the partial download is kept for resume)".into(),
    };
    ClaudibleError::new(
        "Not enough disk space for the Kokoro voice",
        why,
        "Free some space (or empty the Trash), then re-run `claudible kokoro install`; it resumes where it stopped",
    )
}

/// A TLS failure caused by a certificate the Mac does not trust, typical of
/// networks that inspect HTTPS with their own root certificate.
pub fn is_cert_error(why: &str) -> bool {
    let w = why.to_ascii_lowercase();
    w.contains("unknownissuer")
        || w.contains("invalid peer certificate")
        || w.contains("certificate")
}

fn net_err(url: &str, why: String) -> ClaudibleError {
    let fix = if is_cert_error(&why) {
        "Your network presented a certificate this Mac does not trust (common on work networks that inspect HTTPS). claudible trusts the same certificates as Safari: ask IT to install the network's root certificate in the keychain, or download the two files with curl as shown under Troubleshooting in the README, then run `claudible kokoro status`"
    } else {
        "Check your network, proxy (HTTPS_PROXY is honoured), VPN or firewall (claudible only contacts github.com for this download), then re-run `claudible kokoro install`"
    };
    ClaudibleError::new(
        format!("Can't download the Kokoro voice from {url}"),
        why,
        fix,
    )
}

fn stall_err(url: &str, timeout: Duration) -> ClaudibleError {
    let mut e = net_err(
        url,
        format!(
            "no data received for {} s (the connection stalled and timed out)",
            timeout.as_secs_f32().max(0.1)
        ),
    );
    e.fix = format!("{} The partial download is kept and resumes.", e.fix);
    e
}

fn is_timeout(e: &(dyn std::error::Error + 'static)) -> bool {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(err) = cur {
        if let Some(io) = err.downcast_ref::<std::io::Error>() {
            if matches!(
                io.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            ) {
                return true;
            }
        }
        if err.to_string().contains("timed out") {
            return true;
        }
        cur = err.source();
    }
    false
}

fn status_err(url: &str, code: u16) -> ClaudibleError {
    ClaudibleError::new(
        format!("The Kokoro download was refused (HTTP {code})"),
        format!("the server answered {code} for {url}"),
        "Retry later, or check that the release still exists at https://github.com/thewh1teagle/kokoro-onnx/releases, then re-run `claudible kokoro install`",
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Reports never go backwards, even when a restart rewinds a file.
struct Progress<'a> {
    cb: &'a mut dyn FnMut(u64, u64),
    total: u64,
    high: u64,
    read_timeout: Duration,
}

impl Progress<'_> {
    fn report(&mut self, done: u64) {
        self.high = self.high.max(done);
        (self.cb)(self.high, self.total);
    }
}

pub fn ensure_with(
    paths: &Paths,
    base_url: &str,
    files: &[PinnedFile],
    disk: &dyn DiskSpace,
    opts: &Options,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<ModelFiles> {
    let dir = &paths.models_dir;
    let total: u64 = files.iter().map(|f| f.bytes).sum();
    let todo: Vec<&PinnedFile> = files
        .iter()
        .filter(|f| !has_size(&dir.join(f.name), f.bytes))
        .collect();
    let mut prog = Progress {
        cb: progress,
        total,
        high: 0,
        read_timeout: opts.read_timeout,
    };
    let mut done: u64 = files
        .iter()
        .filter(|f| !todo.contains(f))
        .map(|f| f.bytes)
        .sum();
    let mut _lock = None;
    if !todo.is_empty() {
        crate::fsutil::create_private_dir(dir)?;
        _lock = Some(lock_downloads(paths)?);
        let remaining: u64 = todo
            .iter()
            .map(|f| {
                let part = std::fs::metadata(part_path(dir, f)).map_or(0, |m| m.len());
                f.bytes.saturating_sub(part.min(f.bytes))
            })
            .sum();
        if let Some(free) = disk.free_bytes(dir) {
            let need = remaining + DISK_MARGIN;
            if free < need {
                return Err(no_space(Some((need, free))));
            }
        }
    }
    prog.report(done);
    if !todo.is_empty() {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(opts.connect_timeout)
            .timeout_read(opts.read_timeout)
            .build();
        for f in todo {
            let url = format!("{}/{}", base_url.trim_end_matches('/'), f.url_path);
            download(&agent, &url, dir, f, done, &mut prog)?;
            done += f.bytes;
            prog.report(done);
        }
    }
    let name = |i: usize| files.get(i).map_or(PINNED[i].name, |f| f.name);
    Ok(ModelFiles {
        model: dir.join(name(0)),
        voices: dir.join(name(1)),
    })
}

fn part_path(dir: &Path, f: &PinnedFile) -> PathBuf {
    dir.join(format!("{}.part", f.name))
}

/// Hash and count the bytes already in `part`.
fn hash_prefix(part: &Path, hasher: &mut Sha256) -> Result<u64> {
    let mut file = File::open(part).map_err(|e| {
        io_err(
            format!("Can't read the partial download {}", part.display()),
            &e,
        )
    })?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let r = file
            .read(&mut buf)
            .map_err(|e| io_err(format!("Can't read {}", part.display()), &e))?;
        if r == 0 {
            return Ok(n);
        }
        hasher.update(&buf[..r]);
        n += r as u64;
    }
}

fn download(
    agent: &ureq::Agent,
    url: &str,
    dir: &Path,
    f: &PinnedFile,
    done_before: u64,
    prog: &mut Progress,
) -> Result<()> {
    let part = part_path(dir, f);
    let final_path = dir.join(f.name);
    let mut have = std::fs::metadata(&part).map_or(0, |m| m.len());
    if have > f.bytes {
        let _ = std::fs::remove_file(&part);
        have = 0;
    }
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut retried = false;
    if have > 0 {
        written = hash_prefix(&part, &mut hasher)?;
        prog.report(done_before + written);
    }
    // A part of full size needs no request; verify it directly.
    if written < f.bytes {
        loop {
            let mut req = agent.get(url);
            if written > 0 {
                req = req.set("Range", &format!("bytes={written}-"));
            }
            let resp = match req.call() {
                Ok(r) => r,
                Err(ureq::Error::Status(416, _)) if written > 0 && !retried => {
                    // Stale part the server can't range into: start over.
                    retried = true;
                    let _ = std::fs::remove_file(&part);
                    written = 0;
                    hasher = Sha256::new();
                    continue;
                }
                Err(ureq::Error::Status(code, _)) => return Err(status_err(url, code)),
                Err(ureq::Error::Transport(t)) => {
                    return Err(if is_timeout(&t) {
                        stall_err(url, prog.read_timeout)
                    } else {
                        net_err(url, t.to_string())
                    })
                }
            };
            let mut append = resp.status() == 206 && written > 0;
            if append {
                let start = resp
                    .header("Content-Range")
                    .and_then(|v| v.strip_prefix("bytes "))
                    .and_then(|v| v.split('-').next())
                    .and_then(|v| v.trim().parse::<u64>().ok());
                if start != Some(written) {
                    // Unusable range reply: never append, restart from zero.
                    let _ = std::fs::remove_file(&part);
                    written = 0;
                    hasher = Sha256::new();
                    append = false;
                    if !retried {
                        retried = true;
                        continue;
                    }
                }
            }
            if !append {
                written = 0;
                hasher = Sha256::new();
            }
            let expect = f.bytes - written;
            if let Some(len) = resp
                .header("Content-Length")
                .and_then(|v| v.parse::<u64>().ok())
            {
                if len != expect {
                    return Err(ClaudibleError::new(
                        "The Kokoro download has an unexpected size",
                        format!("the server announced {len} bytes for {url}, expected {expect}"),
                        "Check for a proxy or VPN that rewrites downloads, then re-run `claudible kokoro install`",
                    ));
                }
            }
            let mut out = OpenOptions::new()
                .create(true)
                .write(true)
                .append(append)
                .truncate(!append)
                .open(&part)
                .map_err(|e| io_err(format!("Can't write {}", part.display()), &e))?;
            stream(
                resp.into_reader(),
                &mut out,
                &mut hasher,
                &mut written,
                f,
                url,
                done_before,
                prog,
            )?;
            break;
        }
    }
    if written < f.bytes {
        return Err(ClaudibleError::new(
            format!("The {} download stopped early", f.name),
            format!(
                "the connection ended early after {written} of {} bytes",
                f.bytes
            ),
            "Re-run `claudible kokoro install`; the partial download is kept and resumes where it stopped",
        ));
    }
    let actual = hex(&hasher.finalize());
    if written != f.bytes || actual != f.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(ClaudibleError::new(
            format!("The downloaded {} failed verification", f.name),
            format!(
                "expected {} bytes with SHA-256 {}, got {} bytes with SHA-256 {}",
                f.bytes, f.sha256, written, actual
            ),
            "Check for a network, proxy or VPN that may rewrite downloads, then re-run `claudible kokoro install`",
        ));
    }
    std::fs::rename(&part, &final_path)
        .map_err(|e| io_err(format!("Can't finish installing {}", f.name), &e))
}

#[allow(clippy::too_many_arguments)]
fn stream(
    mut src: impl Read,
    out: &mut File,
    hasher: &mut Sha256,
    written: &mut u64,
    f: &PinnedFile,
    url: &str,
    done_before: u64,
    prog: &mut Progress,
) -> Result<()> {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                return Err(if is_timeout(&e) {
                    stall_err(url, prog.read_timeout)
                } else {
                    net_err(url, e.to_string())
                });
            }
        };
        if *written + n as u64 > f.bytes {
            return Err(ClaudibleError::new(
                "The Kokoro download is larger than expected",
                format!("the server sent more than the {} bytes expected for {}", f.bytes, f.name),
                "Check for a proxy or VPN that rewrites downloads, then re-run `claudible kokoro install`",
            ));
        }
        out.write_all(&buf[..n])
            .map_err(|e| io_err(format!("Can't write {}.part", f.name), &e))?;
        hasher.update(&buf[..n]);
        *written += n as u64;
        prog.report(done_before + *written);
    }
}

/// After a standalone `kokoro install`: how to start using the voice, when the
/// configured engine is still the system voice.
pub fn switch_hint(engine: crate::config::EngineKind) -> Option<&'static str> {
    (engine == crate::config::EngineKind::Say)
        .then_some("To use it, run: claudible config set engine kokoro")
}

/// Install model files someone already downloaded (for example with curl
/// or a browser) from `dir`. Each file must have the pinned size and
/// SHA-256; it is copied, never moved, so `dir` is left as it was.
pub fn import_from(paths: &Paths, dir: &Path, files: &[PinnedFile]) -> Result<ModelFiles> {
    let models = &paths.models_dir;
    crate::fsutil::create_private_dir(models)?;
    for f in files {
        let src = dir.join(f.name);
        let bad = |why: String| {
            ClaudibleError::new(
                format!("Can't use {}", src.display()),
                why,
                format!(
                    "Download {} again from {DEFAULT_BASE_URL}/{}, or run `claudible kokoro install` without --from",
                    f.name, f.url_path
                ),
            )
        };
        let len = std::fs::metadata(&src)
            .map_err(|e| bad(e.to_string()))?
            .len();
        if len != f.bytes {
            return Err(bad(format!("it is {len} bytes, expected {}", f.bytes)));
        }
        let dest = models.join(f.name);
        let tmp = models.join(format!("{}.import", f.name));
        let io = |e: std::io::Error| {
            ClaudibleError::new(
                format!("Can't copy {} into {}", f.name, models.display()),
                e.to_string(),
                "Check free disk space and that the folder is writable",
            )
        };
        std::fs::copy(&src, &tmp).map_err(io)?;
        // Check the copy, which is what gets used: `src` may change meanwhile.
        let mut hasher = Sha256::new();
        let hashed = hash_prefix(&tmp, &mut hasher);
        if hashed.is_err() || hex(&hasher.finalize()) != f.sha256 {
            let _ = std::fs::remove_file(&tmp);
            hashed?;
            return Err(bad("its SHA-256 does not match the pinned file".to_string()));
        }
        std::fs::rename(&tmp, &dest).map_err(io)?;
    }
    let name = |i: usize| files.get(i).map_or(PINNED[i].name, |f| f.name);
    Ok(ModelFiles {
        model: models.join(name(0)),
        voices: models.join(name(1)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn certificate_failures_get_the_work_network_fix() {
        let e = net_err(
            "https://x/y",
            "Connection Failed: tls connection init failed: invalid peer certificate: UnknownIssuer".into(),
        );
        assert!(
            e.fix.contains("certificate this Mac does not trust"),
            "{}",
            e.fix
        );
        assert!(e.fix.contains("curl"));
        let e = net_err(
            "https://x/y",
            "Connection Failed: Connect error: timed out".into(),
        );
        assert!(e.fix.contains("HTTPS_PROXY"), "{}", e.fix);
    }

    fn pinned(name: &'static str, body: &[u8]) -> PinnedFile {
        let sha: String = Sha256::digest(body)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        PinnedFile {
            name,
            bytes: body.len() as u64,
            sha256: Box::leak(sha.into_boxed_str()),
            url_path: name,
        }
    }

    #[test]
    fn import_checks_size_and_hash_and_copies() {
        let d = tempfile::tempdir().unwrap();
        let paths = Paths::under(&d.path().join("home"));
        let src = d.path().join("downloads");
        std::fs::create_dir_all(&src).unwrap();
        let files = [pinned("m.onnx", b"model bytes"), pinned("v.bin", b"voices")];
        std::fs::write(src.join("m.onnx"), b"model bytes").unwrap();
        std::fs::write(src.join("v.bin"), b"voicez").unwrap();
        let e = import_from(&paths, &src, &files).unwrap_err();
        assert!(e.why.contains("SHA-256"), "{}", e.why);
        assert!(!paths.models_dir.join("v.bin").exists());

        std::fs::write(src.join("v.bin"), b"voices!").unwrap();
        let e = import_from(&paths, &src, &files).unwrap_err();
        assert!(e.why.contains("expected 6"), "{}", e.why);

        std::fs::write(src.join("v.bin"), b"voices").unwrap();
        let got = import_from(&paths, &src, &files).unwrap();
        assert_eq!(std::fs::read(&got.voices).unwrap(), b"voices");
        assert_eq!(std::fs::read(&got.model).unwrap(), b"model bytes");
        assert!(src.join("m.onnx").exists(), "source is copied, not moved");
    }
}
