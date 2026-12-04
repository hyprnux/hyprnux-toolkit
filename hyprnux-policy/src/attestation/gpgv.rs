//! Running `gpgv`: a fixed argv, an empty environment, the
//! document on standard input and the signature and keyrings in sealed
//! memory files, never by path, so `gpgv` checks exactly the bytes the
//! verifier parses. [`GpgvRunner`] is the seam: tests answer with recorded
//! status lines, never the real program.

use std::fmt;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use hyprnux_settings_attest::documents::{is_single_signature_packet, AnchorKey, SIGNATURE_CAP};
use hyprnux_settings_attest::ids::Digest;
use hyprnux_settings_attest::verify::{SignatureCheck, SignatureFacts};
use rustix::fs::{MemfdFlags, SealFlags};

use super::status::parse_status;

/// The one program run, by absolute path.
pub const GPGV: &str = "/usr/bin/gpgv";
/// How long `gpgv` may run before it is killed (the signature is then
/// invalid).
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// The most status output read (more is refused).
pub const STATUS_CAP: usize = 64 << 10;
/// The most log output read (kept for nothing but the bound).
pub const LOG_CAP: usize = 64 << 10;

/// One verification: the bytes of the document and of its detached
/// signature, and the keyrings (binary OpenPGP transferable public keys)
/// that alone hold the keys allowed to have signed it.
#[derive(Debug, Clone, Copy)]
pub struct GpgvRequest<'a> {
    /// The document, as read once.
    pub document: &'a [u8],
    /// Its detached signature.
    pub signature: &'a [u8],
    /// The keyrings.
    pub keyrings: &'a [&'a [u8]],
}

/// What `gpgv` said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpgvOutput {
    /// Whether it exited with status 0.
    pub success: bool,
    /// Its status lines (`--status-fd 1`).
    pub status: Vec<u8>,
}

/// Why `gpgv` gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpgvError {
    /// It did not finish within [`TIMEOUT`]; it was killed.
    Timeout,
    /// Its status or log output passed its cap.
    Overflow,
    /// It could not be started, or its output read (the OS error).
    Launch(String),
}

impl fmt::Display for GpgvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GpgvError::Timeout => write!(f, "gpgv did not finish within {TIMEOUT:?}"),
            GpgvError::Overflow => f.write_str("gpgv wrote more output than allowed"),
            GpgvError::Launch(why) => write!(f, "gpgv could not run: {why}"),
        }
    }
}

impl std::error::Error for GpgvError {}

/// Runs `gpgv` on one request. [`SystemGpgv`] runs the real program;
/// tests implement it with recorded answers.
pub trait GpgvRunner {
    /// Verifies `request`.
    fn run(&self, request: &GpgvRequest<'_>) -> Result<GpgvOutput, GpgvError>;
}

/// The real `/usr/bin/gpgv`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemGpgv;

/// A sealed memory file holding `bytes`, at offset 0. `inherit` leaves it
/// open across `exec` (the child names it `/proc/self/fd/<n>` or `-&<n>`);
/// otherwise it closes on `exec` (standard input is duplicated anyway).
fn sealed(name: &std::ffi::CStr, bytes: &[u8], inherit: bool) -> std::io::Result<OwnedFd> {
    let mut flags = MemfdFlags::ALLOW_SEALING;
    if !inherit {
        flags |= MemfdFlags::CLOEXEC;
    }
    let fd = rustix::fs::memfd_create(name, flags)?;
    let mut file = File::from(fd);
    file.write_all(bytes)?;
    let fd = OwnedFd::from(file);
    rustix::fs::fcntl_add_seals(
        &fd,
        SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE | SealFlags::SEAL,
    )?;
    rustix::fs::seek(&fd, rustix::fs::SeekFrom::Start(0))?;
    Ok(fd)
}

/// Reads `from` to its end, keeping at most `cap` bytes; `None` when there
/// was more (the rest is still drained, so the writer can finish).
fn read_capped(mut from: impl Read, cap: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut kept = Vec::new();
    (&mut from).take(cap as u64 + 1).read_to_end(&mut kept)?;
    if kept.len() > cap {
        std::io::copy(&mut from, &mut std::io::sink())?;
        return Ok(None);
    }
    Ok(Some(kept))
}

/// What a [`drain`] thread sends: whether it read the status stream, and
/// what it read ([`read_capped`]).
type Drained = (bool, std::io::Result<Option<Vec<u8>>>);

/// Reads `stream` on a thread of its own, so neither pipe fills while the
/// other is read.
fn drain(
    stream: impl Read + Send + 'static,
    cap: usize,
    is_status: bool,
    sender: mpsc::Sender<Drained>,
) {
    std::thread::spawn(move || {
        let _ = sender.send((is_status, read_capped(stream, cap)));
    });
}

impl GpgvRunner for SystemGpgv {
    fn run(&self, request: &GpgvRequest<'_>) -> Result<GpgvOutput, GpgvError> {
        let launch = |e: std::io::Error| GpgvError::Launch(e.to_string());
        let document = sealed(c"hyprnux-document", request.document, false).map_err(launch)?;
        let signature = sealed(c"hyprnux-signature", request.signature, true).map_err(launch)?;
        let keyrings = request
            .keyrings
            .iter()
            .map(|ring| sealed(c"hyprnux-keyring", ring, true))
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(launch)?;

        let mut command = Command::new(GPGV);
        command
            .env_clear()
            .env("PATH", "/usr/bin")
            .env("LC_ALL", "C")
            .current_dir("/")
            .args([
                "--enable-special-filenames",
                "--status-fd",
                "1",
                "--logger-fd",
                "2",
            ]);
        for ring in &keyrings {
            command
                .arg("--keyring")
                .arg(format!("/proc/self/fd/{}", ring.as_raw_fd()));
        }
        command
            .arg("--")
            .arg(format!("-&{}", signature.as_raw_fd()))
            .arg("-")
            .stdin(Stdio::from(document))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(launch)?;
        // The child holds its own copies now.
        drop(signature);
        drop(keyrings);

        let (sender, receiver) = mpsc::channel();
        if let Some(out) = child.stdout.take() {
            drain(out, STATUS_CAP, true, sender.clone());
        }
        if let Some(err) = child.stderr.take() {
            drain(err, LOG_CAP, false, sender.clone());
        }
        drop(sender);

        // Both streams end when gpgv exits; past the deadline it is killed.
        let deadline = Instant::now() + TIMEOUT;
        let mut status = None;
        let mut overflow = false;
        for _ in 0..2 {
            let left = deadline.saturating_duration_since(Instant::now());
            match receiver.recv_timeout(left) {
                Ok((is_status, read)) => match read {
                    Ok(Some(bytes)) if is_status => status = Some(bytes),
                    Ok(Some(_)) => {}
                    Ok(None) => overflow = true,
                    Err(e) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(launch(e));
                    }
                },
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(GpgvError::Timeout);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let exit = child.wait().map_err(launch)?;
        if overflow {
            return Err(GpgvError::Overflow);
        }
        Ok(GpgvOutput {
            success: exit.success(),
            status: status.unwrap_or_default(),
        })
    }
}

/// Verifies `signature` over `document` with `keyrings`, and keeps it only
/// when its `VALIDSIG` names one of `expected` (signing subkey and primary
/// both): the facts the attestation core decides on.
///
/// The signature must be one binary signature packet of at most 16 KiB
/// before `gpgv` runs, so an armored or cleartext signature, or a second
/// packet, never reaches it.
pub fn verify_detached(
    runner: &dyn GpgvRunner,
    document: &[u8],
    signature: &[u8],
    keyrings: &[&[u8]],
    expected: &[AnchorKey],
) -> SignatureCheck {
    if signature.len() > SIGNATURE_CAP {
        return SignatureCheck::Refused(format!("the signature is over {SIGNATURE_CAP} bytes"));
    }
    if !is_single_signature_packet(signature) {
        return SignatureCheck::Refused("the signature is not one binary signature packet".into());
    }
    if keyrings.is_empty() || expected.is_empty() {
        return SignatureCheck::Refused("no key to check the signature against".into());
    }
    let output = match runner.run(&GpgvRequest {
        document,
        signature,
        keyrings,
    }) {
        Ok(output) => output,
        Err(GpgvError::Timeout) => return SignatureCheck::TimedOut,
        Err(error) => return SignatureCheck::Refused(error.to_string()),
    };
    let parsed = parse_status(&output.status);
    if !output.success {
        let why = parsed.err().map_or_else(String::new, |r| format!(": {r}"));
        return SignatureCheck::Refused(format!("gpgv exited with a failure{why}"));
    }
    let valid = match parsed {
        Ok(valid) => valid,
        Err(refusal) => return SignatureCheck::Refused(refusal.to_string()),
    };
    let known = expected
        .iter()
        .any(|key| key.signing == valid.fingerprint && key.primary == valid.primary);
    if !known {
        return SignatureCheck::Refused(format!(
            "signed by {} (primary {}), not an expected key",
            valid.fingerprint, valid.primary
        ));
    }
    SignatureCheck::Verified(SignatureFacts {
        document: Digest::of(document),
        fingerprint: valid.fingerprint,
        primary: valid.primary,
    })
}
