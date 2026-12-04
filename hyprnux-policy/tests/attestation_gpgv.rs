//! The real `/usr/bin/gpgv` against a throwaway key (ignored: run with
//! `cargo test --test attestation_gpgv -- --ignored`). It proves the fixed
//! argv of the verifier: `--` before the special file names, the signature on
//! an inherited descriptor (`-&<n>`), the keyring as `/proc/self/fd/<n>`.
//!
//! The key lives in a private `GNUPGHOME` (`$HYPRNUX_POLICY_GPG_HOME`, else
//! a temporary directory under the target directory), removed at the end
//! with its agent: the person's own keyring is never touched.

use std::path::{Path, PathBuf};
use std::process::Command;

use hyprnux_policy::attestation::{verify_detached, SystemGpgv};
use hyprnux_settings_attest::documents::AnchorKey;
use hyprnux_settings_attest::ids::{Digest, Fingerprint};
use hyprnux_settings_attest::verify::SignatureCheck;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let dir = std::env::var_os("HYPRNUX_POLICY_GPG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_TARGET_TMPDIR"))
                    .join(format!("hyprnux-policy-gpg-{}", std::process::id()))
            });
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        Home(dir)
    }

    fn gpg(&self, args: &[&str]) -> Vec<u8> {
        let out = Command::new("/usr/bin/gpg")
            .env("GNUPGHOME", &self.0)
            .args(["--batch", "--quiet", "--passphrase", ""])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "gpg {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/gpgconf")
            .env("GNUPGHOME", &self.0)
            .args(["--kill", "all"])
            .status();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "runs the real gpg and gpgv with a throwaway key"]
fn real_gpgv_verifies_a_subkey_signature_from_descriptors() {
    if !Path::new("/usr/bin/gpg").exists() || !Path::new("/usr/bin/gpgv").exists() {
        eprintln!("gpg or gpgv is not installed: skipped");
        return;
    }
    let home = Home::new();
    home.gpg(&[
        "--quick-gen-key",
        "Hyprnux test anchor <test@invalid>",
        "ed25519",
        "cert",
        "never",
    ]);
    let listing = String::from_utf8(home.gpg(&["--with-colons", "--list-keys"])).unwrap();
    let primary = fingerprints(&listing)[0].clone();
    home.gpg(&["--quick-add-key", &primary, "ed25519", "sign", "never"]);
    let listing = String::from_utf8(home.gpg(&["--with-colons", "--list-keys"])).unwrap();
    let all = fingerprints(&listing);
    let subkey = all[1].clone();
    let ring = home.gpg(&["--export", &format!("{subkey}!")]);

    let document = br#"{"a":1}"#;
    std::fs::write(home.0.join("doc"), document).unwrap();
    let doc = home.0.join("doc").display().to_string();
    let local_user = format!("{subkey}!");
    home.gpg(&[
        "--local-user",
        &local_user,
        "--detach-sign",
        "-o",
        &format!("{doc}.sig"),
        &doc,
    ]);
    home.gpg(&[
        "--local-user",
        &local_user,
        "--armor",
        "--detach-sign",
        "-o",
        &format!("{doc}.asc"),
        &doc,
    ]);
    let signature = std::fs::read(format!("{doc}.sig")).unwrap();
    let armored = std::fs::read(format!("{doc}.asc")).unwrap();

    let expected = [AnchorKey {
        signing: Fingerprint::parse(&subkey).unwrap(),
        primary: Fingerprint::parse(&primary).unwrap(),
    }];
    match verify_detached(&SystemGpgv, document, &signature, &[&ring], &expected) {
        SignatureCheck::Verified(facts) => {
            assert_eq!(facts.document, Digest::of(document));
            assert_eq!(facts.fingerprint.as_str(), subkey);
            assert_eq!(facts.primary.as_str(), primary);
        }
        other => panic!("not verified: {other:?}"),
    }
    let refused = |check: SignatureCheck, what: &str| {
        assert!(
            matches!(check, SignatureCheck::Refused(_)),
            "{what}: {check:?}"
        );
    };
    refused(
        verify_detached(&SystemGpgv, br#"{"a":2}"#, &signature, &[&ring], &expected),
        "a changed document",
    );
    refused(
        verify_detached(&SystemGpgv, document, &armored, &[&ring], &expected),
        "an armored signature",
    );
    let stranger = [AnchorKey {
        signing: Fingerprint::parse(&"A".repeat(40)).unwrap(),
        primary: Fingerprint::parse(&primary).unwrap(),
    }];
    refused(
        verify_detached(&SystemGpgv, document, &signature, &[&ring], &stranger),
        "a key that is not expected",
    );
    refused(
        verify_detached(
            &SystemGpgv,
            document,
            &signature,
            &[b"not a keyring".as_slice()],
            &expected,
        ),
        "a keyring without the key",
    );
}

/// The `fpr` records of a `--with-colons` listing, in order.
fn fingerprints(listing: &str) -> Vec<String> {
    listing
        .lines()
        .filter_map(|line| line.strip_prefix("fpr:"))
        .filter_map(|rest| rest.split(':').nth(8))
        .map(str::to_owned)
        .collect()
}
