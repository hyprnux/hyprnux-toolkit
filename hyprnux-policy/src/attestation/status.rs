//! `gpgv`'s status lines (GnuPG `doc/DETAILS`): one good
//! signature, or why not.

use std::fmt;

use hyprnux_settings_attest::ids::Fingerprint;

/// The prefix of every status line.
const PREFIX: &str = "[GNUPG:] ";

/// The lines a good signature has, each exactly once.
pub const REQUIRED: [&str; 3] = ["NEWSIG", "GOODSIG", "VALIDSIG"];

/// The lines any one of which refuses the signature.
pub const REFUSED: [&str; 15] = [
    "BADSIG",
    "ERRSIG",
    "EXPSIG",
    "EXPKEYSIG",
    "REVKEYSIG",
    "NO_PUBKEY",
    "NODATA",
    "UNEXPECTED",
    "FAILURE",
    "ERROR",
    "BADMDC",
    "KEYEXPIRED",
    "KEYREVOKED",
    "PLAINTEXT",
    "PLAINTEXT_LENGTH",
];

/// `VALIDSIG` field 7: EdDSA and Ed25519.
const KEY_ALGORITHMS: [&str; 2] = ["22", "27"];
/// `VALIDSIG` field 8: SHA-256, SHA-384, SHA-512.
const HASH_ALGORITHMS: [&str; 3] = ["8", "9", "10"];

/// The facts of a good signature, as `VALIDSIG` states them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidSig {
    /// Field 1: the signing key.
    pub fingerprint: Fingerprint,
    /// Field 10: its primary key.
    pub primary: Fingerprint,
}

/// Why the status lines do not show one good signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusRefusal {
    /// A refused line ([`REFUSED`]).
    Refused(String),
    /// A required line ([`REQUIRED`]) is missing.
    Missing(&'static str),
    /// A required line appears more than once (two signatures).
    Repeated(&'static str),
    /// A `VALIDSIG` field breaks its rule (its number, 1 to 10).
    Field(usize),
    /// Signed by a primary key, not a subkey.
    PrimaryKey,
    /// Not text, or a last line without its newline (cut short).
    Malformed,
}

impl StatusRefusal {
    /// A short code for logs and vectors (`refused:BADSIG`, `field:4`…).
    pub fn code(&self) -> String {
        match self {
            StatusRefusal::Refused(keyword) => format!("refused:{keyword}"),
            StatusRefusal::Missing(keyword) => format!("missing:{keyword}"),
            StatusRefusal::Repeated(keyword) => format!("repeated:{keyword}"),
            StatusRefusal::Field(field) => format!("field:{field}"),
            StatusRefusal::PrimaryKey => "primary-key".to_owned(),
            StatusRefusal::Malformed => "malformed".to_owned(),
        }
    }
}

impl fmt::Display for StatusRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StatusRefusal::Refused(keyword) => write!(f, "gpgv reported {keyword}"),
            StatusRefusal::Missing(keyword) => write!(f, "gpgv did not report {keyword}"),
            StatusRefusal::Repeated(keyword) => {
                write!(f, "gpgv reported {keyword} more than once")
            }
            StatusRefusal::Field(field) => write!(f, "VALIDSIG field {field} is not allowed"),
            StatusRefusal::PrimaryKey => f.write_str("signed by a primary key, not a subkey"),
            StatusRefusal::Malformed => f.write_str("gpgv's status output is malformed"),
        }
    }
}

impl std::error::Error for StatusRefusal {}

/// Reads `gpgv`'s status output: no refused line, each required line
/// exactly once, `VALIDSIG`'s fields within their rules. Lines without the
/// status prefix and other keywords are ignored.
pub fn parse_status(output: &[u8]) -> Result<ValidSig, StatusRefusal> {
    let text = std::str::from_utf8(output).map_err(|_| StatusRefusal::Malformed)?;
    if !text.is_empty() && !text.ends_with('\n') {
        return Err(StatusRefusal::Malformed);
    }
    let mut counts = [0usize; REQUIRED.len()];
    let mut validsig = None;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix(PREFIX) else {
            continue;
        };
        let keyword = rest.split(' ').next().unwrap_or_default();
        if let Some(refused) = REFUSED.iter().find(|refused| **refused == keyword) {
            return Err(StatusRefusal::Refused((*refused).to_owned()));
        }
        if let Some(index) = REQUIRED.iter().position(|required| *required == keyword) {
            counts[index] += 1;
            if keyword == "VALIDSIG" {
                validsig = Some(rest);
            }
        }
    }
    for (keyword, count) in REQUIRED.iter().zip(counts) {
        match count {
            0 => return Err(StatusRefusal::Missing(keyword)),
            1 => {}
            _ => return Err(StatusRefusal::Repeated(keyword)),
        }
    }
    let line = validsig.ok_or(StatusRefusal::Missing("VALIDSIG"))?;
    validsig_facts(line)
}

/// `VALIDSIG <fpr> <date> <timestamp> <expire> <version> <reserved>
/// <pubkey-algo> <hash-algo> <class> <primary-fpr>`.
fn validsig_facts(line: &str) -> Result<ValidSig, StatusRefusal> {
    let fields: Vec<&str> = line.split(' ').collect();
    let field = |n: usize| fields.get(n).copied().ok_or(StatusRefusal::Field(n));
    let fingerprint = Fingerprint::parse(field(1)?).map_err(|_| StatusRefusal::Field(1))?;
    let rule = |n: usize, ok: bool| {
        if ok {
            Ok(())
        } else {
            Err(StatusRefusal::Field(n))
        }
    };
    rule(4, field(4)? == "0")?;
    rule(7, KEY_ALGORITHMS.contains(&field(7)?))?;
    rule(8, HASH_ALGORITHMS.contains(&field(8)?))?;
    rule(9, field(9)? == "00")?;
    let primary = Fingerprint::parse(field(10)?).map_err(|_| StatusRefusal::Field(10))?;
    if fingerprint == primary {
        return Err(StatusRefusal::PrimaryKey);
    }
    Ok(ValidSig {
        fingerprint,
        primary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `name|expect|status lines`: lines joined by a literal `\n`, each
    /// ended by one; `expect` is `valid <fingerprint> <primary>` or a
    /// [`StatusRefusal::code`]. `#` starts a comment line.
    const VECTORS: &str = include_str!("../../tests/attestation/gpgv-status.psv");

    #[test]
    fn every_status_vector() {
        let mut count = 0;
        for line in VECTORS.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut columns = line.splitn(3, '|');
            let (Some(name), Some(expect), Some(lines)) =
                (columns.next(), columns.next(), columns.next())
            else {
                panic!("malformed vector line: {line}");
            };
            let output = match lines {
                "<empty>" => String::new(),
                _ => lines.replace("\\n", "\n"),
            };
            let found = match parse_status(output.as_bytes()) {
                Ok(valid) => format!("valid {} {}", valid.fingerprint, valid.primary),
                Err(refusal) => refusal.code(),
            };
            assert_eq!(found, expect, "{name}");
            count += 1;
        }
        assert!(count >= 20, "only {count} vectors");
    }

    #[test]
    fn non_utf8_output_is_malformed() {
        assert_eq!(parse_status(b"\xff\n"), Err(StatusRefusal::Malformed));
    }
}
