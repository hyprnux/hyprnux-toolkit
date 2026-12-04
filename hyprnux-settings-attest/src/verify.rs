//! The verification decision: given what the caller
//! read and what `gpgv` reported (which key signed which bytes), and the
//! page body it recomputed, the outcome of a page. Reading files and running
//! `gpgv` are the caller's (`hyprnux-policy`); every rule is here, once.

use std::cmp::Reverse;

use crate::documents::{
    Anchor, AnchorName, Attestation, Delegation, DisplayName, DocumentError, Pipeline,
    RevocationReason, Revocations, Serial, Signer, MAX_LIFETIME_DAYS, MAX_ROOT_LIFETIME_DAYS,
};
use crate::ids::{
    is_reserved_app, AppId, Digest, Fingerprint, Timestamp, UnixTime, DAY_SECONDS, SKEW_SECONDS,
};
use crate::page::{BodyError, Kind, PageBody};

/// How long before an expiry a startup note names it.
pub const NOTE_DAYS: i64 = 14;

/// What `gpgv` reported about one detached signature, as the caller ran it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureCheck {
    /// Not run: no signature file, or nothing to check it against.
    Missing,
    /// Refused: a non-zero exit, a refused or missing status line, a field
    /// out of its rule, a key that was not expected.
    Refused(String),
    /// `gpgv` did not finish in time.
    TimedOut,
    /// A good signature.
    Verified(SignatureFacts),
}

/// The facts of a good signature: `fingerprint` (whose primary key is
/// `primary`) signed the bytes whose SHA-256 is `document`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureFacts {
    /// The SHA-256 of the exact bytes handed to `gpgv`.
    pub document: Digest,
    /// `VALIDSIG` field 1: the signing key.
    pub fingerprint: Fingerprint,
    /// `VALIDSIG` field 10: its primary key.
    pub primary: Fingerprint,
}

/// A delegation certificate the caller found for a delegated attestation:
/// the one whose file digest is the attestation's `signer.delegation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateEvidence {
    /// Its bytes, read once (`None`: it could not be read).
    pub bytes: Option<Vec<u8>>,
    /// Its signature, checked against the anchors.
    pub signature: SignatureCheck,
}

/// One attestation candidate, in the order the verifier tries them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateEvidence {
    /// The attestation bytes, read once (`None`: it could not be read).
    pub bytes: Option<Vec<u8>>,
    /// Its signature: against the anchors for a Hyprnux attestation,
    /// against the certificate's key for a delegated one.
    pub signature: SignatureCheck,
    /// For a delegated attestation, its certificate (`None`: not found).
    pub certificate: Option<CertificateEvidence>,
}

/// The revocation list as the caller found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevocationEvidence {
    /// No list on this computer.
    Missing,
    /// A list, with its signature checked against the anchors.
    Present {
        /// Its bytes (`None`: it could not be read).
        bytes: Option<Vec<u8>>,
        /// Its signature.
        signature: SignatureCheck,
    },
}

/// Why the revocation list does not count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaleReason {
    /// There is none.
    Missing,
    /// It could not be read.
    Unreadable,
    /// It is not a valid list.
    Malformed,
    /// Its signature is not an anchor's.
    Signature,
    /// It is issued in the future.
    DateFuture,
    /// It is past its `expires`.
    Expired,
}

/// The revocation list, once checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevocationState {
    /// A valid list in date.
    Current(Box<Revocations>),
    /// A list signed by an anchor but out of date (expired, or issued in
    /// the future): stale like the next one, yet its revocations still
    /// hold, so a revoked page never comes back when the list lapses.
    Lapsed(StaleReason, Box<Revocations>),
    /// No list that counts: signed pages lose their `system`/`root` items.
    Stale(StaleReason),
}

impl RevocationState {
    /// The revocations that hold: a current list's or a lapsed one's.
    pub fn known(&self) -> Option<&Revocations> {
        match self {
            Self::Current(list) | Self::Lapsed(_, list) => Some(list),
            Self::Stale(_) => None,
        }
    }

    /// Why the list does not count as current, if it does not.
    pub fn stale(&self) -> Option<StaleReason> {
        match self {
            Self::Current(_) => None,
            Self::Lapsed(reason, _) | Self::Stale(reason) => Some(*reason),
        }
    }
}

/// Checks the revocation list: canonical, signed by an
/// anchor, in date.
pub fn revocation_state(
    evidence: &RevocationEvidence,
    anchors: &[Anchor],
    now: UnixTime,
) -> RevocationState {
    let RevocationEvidence::Present { bytes, signature } = evidence else {
        return RevocationState::Stale(StaleReason::Missing);
    };
    let Some(bytes) = bytes else {
        return RevocationState::Stale(StaleReason::Unreadable);
    };
    let Ok(list) = Revocations::parse(bytes) else {
        return RevocationState::Stale(StaleReason::Malformed);
    };
    if signed_by_anchor(signature, bytes, anchors).is_err() {
        return RevocationState::Stale(StaleReason::Signature);
    }
    if list.issued.seconds() > now.0 + SKEW_SECONDS {
        return RevocationState::Lapsed(StaleReason::DateFuture, Box::new(list));
    }
    if now.0 >= list.expires.seconds() {
        return RevocationState::Lapsed(StaleReason::Expired, Box::new(list));
    }
    RevocationState::Current(Box::new(list))
}

/// Why an attestation does not verify (outcome `invalid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InvalidReason {
    /// Not a valid attestation (canonical form, schema, a claim's rule).
    Malformed,
    /// `type` is not the attestation's.
    Type,
    /// Its signature is not good, or not by the key it must be by.
    Signature,
    /// The manifest changed.
    MismatchManifest,
    /// A bound file, a catalog or the derived capabilities changed.
    MismatchFiles,
    /// A file could not be read (a link, a wrong owner, over its cap…).
    FileUnreadable,
    /// Issued in the future.
    DateFuture,
    /// Its dates break a lifetime rule.
    Lifetime,
    /// A delegated page outside the certificate's namespace.
    ScopeNamespace,
    /// A delegated page holding a class the certificate does not grant.
    ScopeClass,
    /// A delegated page writing outside the certificate's `writesWithin`.
    ScopeWrites,
    /// The certificate is missing or not valid.
    DelegationMalformed,
    /// The certificate's signature is not an anchor's.
    DelegationSignature,
    /// The certificate is past its `expires`.
    DelegationExpired,
    /// The certificate was refused as revoked by the helper's own records
    /// (a revocation list hit gives the outcome `revoked`).
    DelegationRevoked,
    /// `gpgv` did not finish in time.
    GpgvTimeout,
}

impl InvalidReason {
    /// The reason code, a stable word.
    pub fn code(self) -> &'static str {
        match self {
            InvalidReason::Malformed => "malformed",
            InvalidReason::Type => "type",
            InvalidReason::Signature => "signature",
            InvalidReason::MismatchManifest => "mismatch-manifest",
            InvalidReason::MismatchFiles => "mismatch-files",
            InvalidReason::FileUnreadable => "file-unreadable",
            InvalidReason::DateFuture => "date-future",
            InvalidReason::Lifetime => "lifetime",
            InvalidReason::ScopeNamespace => "scope-namespace",
            InvalidReason::ScopeClass => "scope-class",
            InvalidReason::ScopeWrites => "scope-writes",
            InvalidReason::DelegationMalformed => "delegation-malformed",
            InvalidReason::DelegationSignature => "delegation-signature",
            InvalidReason::DelegationExpired => "delegation-expired",
            InvalidReason::DelegationRevoked => "delegation-revoked",
            InvalidReason::GpgvTimeout => "gpgv-timeout",
        }
    }
}

impl From<&BodyError> for InvalidReason {
    fn from(error: &BodyError) -> Self {
        match error {
            BodyError::Malformed(_) | BodyError::BadPath(_) => InvalidReason::Malformed,
            BodyError::Missing(_) | BodyError::TooLarge { .. } => InvalidReason::FileUnreadable,
            BodyError::UnexpectedCatalog(_) | BodyError::HashMismatch { .. } => {
                InvalidReason::MismatchFiles
            }
        }
    }
}

/// Why a page is not verified (outcome `unverified`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnverifiedReason {
    /// A version 0 page, never attested.
    V0,
    /// No attestation.
    None,
    /// Its only valid attestation is past its `expires`.
    Expired,
    /// It claims a Hyprnux app id without a Hyprnux signature.
    ReservedApp,
}

impl UnverifiedReason {
    /// The reason code, a stable word.
    pub fn code(self) -> &'static str {
        match self {
            UnverifiedReason::V0 => "v0",
            UnverifiedReason::None => "none",
            UnverifiedReason::Expired => "expired",
            UnverifiedReason::ReservedApp => "reserved-app",
        }
    }
}

/// Why a verified page's `system` and `root` items are suspended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RootPause {
    /// Its `rootExpires` passed.
    RootExpired,
    /// The revocation list does not count.
    RevocationStale,
}

impl RootPause {
    /// The reason code, a stable word.
    pub fn code(self) -> &'static str {
        match self {
            RootPause::RootExpired => "root-expired",
            RootPause::RevocationStale => "revocation-stale",
        }
    }
}

/// Who signed the attestation that counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignedBy {
    /// A Hyprnux anchor (packaged or local).
    Hyprnux(AnchorName),
    /// A delegated publisher.
    Delegated {
        /// The certificate's namespace.
        namespace: AppId,
        /// The publisher's display name (the badge's `{{publisher}}`).
        name: DisplayName,
    },
}

/// The outcome of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// `verified-hyprnux` or `verified-delegated`.
    Verified(SignedBy),
    /// `expired-root-only`: verified, its `system`/`root` items suspended.
    ExpiredRootOnly {
        /// Who signed it.
        by: SignedBy,
        /// Why.
        reason: RootPause,
    },
    /// `unverified`.
    Unverified(UnverifiedReason),
    /// `invalid`.
    Invalid(InvalidReason),
    /// `revoked`.
    Revoked(RevocationReason),
}

impl Outcome {
    /// The outcome's name, a stable word.
    pub fn code(&self) -> &'static str {
        match self {
            Outcome::Verified(SignedBy::Hyprnux(_)) => "verified-hyprnux",
            Outcome::Verified(SignedBy::Delegated { .. }) => "verified-delegated",
            Outcome::ExpiredRootOnly { .. } => "expired-root-only",
            Outcome::Unverified(_) => "unverified",
            Outcome::Invalid(_) => "invalid",
            Outcome::Revoked(_) => "revoked",
        }
    }

    /// Its reason code, when it has one.
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Outcome::Verified(_) => None,
            Outcome::ExpiredRootOnly { reason, .. } => Some(reason.code()),
            Outcome::Unverified(reason) => Some(reason.code()),
            Outcome::Invalid(reason) => Some(reason.code()),
            Outcome::Revoked(reason) => Some(revocation_code(*reason)),
        }
    }

    /// Signed by a Hyprnux anchor, whether in full or with its root items
    /// suspended.
    fn is_hyprnux(&self) -> bool {
        matches!(
            self,
            Outcome::Verified(SignedBy::Hyprnux(_))
                | Outcome::ExpiredRootOnly {
                    by: SignedBy::Hyprnux(_),
                    ..
                }
        )
    }
}

/// The code of a revocation reason.
pub fn revocation_code(reason: RevocationReason) -> &'static str {
    match reason {
        RevocationReason::KeyCompromise => "key-compromise",
        RevocationReason::Malicious => "malicious",
        RevocationReason::Vulnerable => "vulnerable",
        RevocationReason::Superseded => "superseded",
        RevocationReason::PipelineDefect => "pipeline-defect",
        RevocationReason::PublisherRemoved => "publisher-removed",
        RevocationReason::Other => "other",
    }
}

/// What became of one candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CandidateState {
    /// Valid and in date.
    Valid,
    /// Valid, but past its `expires`.
    Expired,
    /// Withdrawn by the revocation list.
    Revoked(RevocationReason),
    /// Not valid.
    Invalid(InvalidReason),
}

/// A startup note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyNote {
    /// The attestation that counts expires on this date, within 14 days.
    ExpiresSoon(Timestamp),
    /// Its `rootExpires` is within 14 days.
    RootExpiresSoon(Timestamp),
    /// The revocation list does not count; this page's class keeps it
    /// verified.
    RevocationStale(StaleReason),
}

/// The attestation that counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    /// The attestation.
    pub attestation: Attestation,
    /// The SHA-256 of its file.
    pub file_digest: Digest,
    /// Who signed it.
    pub by: SignedBy,
    /// Its index among the candidates.
    pub index: usize,
    /// The serial of the delegation certificate that vouched for it, for a
    /// delegated attestation (`None` for a Hyprnux one): the root helper's
    /// anti-replay records it per namespace.
    pub certificate_serial: Option<Serial>,
}

/// The verification result of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// The outcome.
    pub outcome: Outcome,
    /// The attestation that counts, when one does.
    pub counted: Option<Counted>,
    /// What became of each candidate, in order.
    pub candidates: Vec<CandidateState>,
    /// Startup notes.
    pub notes: Vec<VerifyNote>,
}

/// Everything the decision takes.
#[derive(Debug, Clone, Copy)]
pub struct VerifyInput<'a> {
    /// The manifest's `schemaVersion` (the header check's).
    pub schema_version: u64,
    /// The page body the caller recomputed, or why it could not.
    pub body: Result<&'a PageBody, &'a BodyError>,
    /// The candidates, in the order the verifier tries them.
    pub candidates: &'a [CandidateEvidence],
    /// The trust anchors.
    pub anchors: &'a [Anchor],
    /// The revocation list ([`revocation_state`]).
    pub revocations: &'a RevocationState,
    /// The time to judge dates at.
    pub now: UnixTime,
}

/// The anchor whose key made a good signature over `bytes`.
fn signed_by_anchor(
    check: &SignatureCheck,
    bytes: &[u8],
    anchors: &[Anchor],
) -> Result<(AnchorName, Fingerprint), InvalidReason> {
    let facts = match check {
        SignatureCheck::Verified(facts) => facts,
        SignatureCheck::TimedOut => return Err(InvalidReason::GpgvTimeout),
        SignatureCheck::Missing | SignatureCheck::Refused(_) => {
            return Err(InvalidReason::Signature)
        }
    };
    if facts.document != Digest::of(bytes) {
        return Err(InvalidReason::Signature);
    }
    anchors
        .iter()
        .find(|anchor| {
            anchor.keys.iter().any(|key| {
                key.signing == facts.fingerprint
                    && key.primary == facts.primary
                    && key.signing != key.primary
            })
        })
        .map(|anchor| (anchor.name.clone(), facts.fingerprint.clone()))
        .ok_or(InvalidReason::Signature)
}

/// Whether an attestation is in date or only expired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// `now` < `expires`.
    Current,
    /// Valid, but past its `expires`.
    Expired,
}

/// The claims and dates of an attestation (with its
/// certificate's dates). The rules of its shape come first, so an expired
/// attestation that breaks one is invalid, not merely expired.
pub fn check_attestation(
    attestation: &Attestation,
    certificate: Option<&Delegation>,
    now: UnixTime,
) -> Result<Freshness, InvalidReason> {
    let issued = attestation.issued.seconds();
    let expires = attestation.expires.seconds();
    let hyprnux = attestation.signer == Signer::Hyprnux;
    if attestation.pipeline.is_some() != hyprnux {
        return Err(InvalidReason::Malformed);
    }
    // A build pipeline names the page it was made for.
    if let Some(Pipeline::Build(build)) = &attestation.pipeline {
        if build.page != attestation.page_digest {
            return Err(InvalidReason::Malformed);
        }
    }
    if expires <= issued || expires - issued > MAX_LIFETIME_DAYS * DAY_SECONDS {
        return Err(InvalidReason::Lifetime);
    }
    match &attestation.root_expires {
        None if attestation.class.is_admin() => return Err(InvalidReason::Lifetime),
        Some(_) if !attestation.class.is_admin() => return Err(InvalidReason::Lifetime),
        Some(root) => {
            let root = root.seconds();
            if root <= issued
                || root > expires
                || root - issued > MAX_ROOT_LIFETIME_DAYS * DAY_SECONDS
            {
                return Err(InvalidReason::Lifetime);
            }
        }
        None => {}
    }
    if let Some(certificate) = certificate {
        let max = i64::try_from(certificate.max_attestation_lifetime_days)
            .unwrap_or(i64::MAX)
            .saturating_mul(DAY_SECONDS);
        if issued < certificate.issued.seconds()
            || expires > certificate.expires.seconds()
            || expires - issued > max
        {
            return Err(InvalidReason::Lifetime);
        }
    }
    if issued > now.0 + SKEW_SECONDS {
        return Err(InvalidReason::DateFuture);
    }
    Ok(if now.0 >= expires {
        Freshness::Expired
    } else {
        Freshness::Current
    })
}

/// The dates of a certificate.
pub fn check_delegation_dates(
    certificate: &Delegation,
    now: UnixTime,
) -> Result<(), InvalidReason> {
    if certificate.issued.seconds() > now.0 + SKEW_SECONDS {
        return Err(InvalidReason::DateFuture);
    }
    if now.0 >= certificate.expires.seconds() {
        return Err(InvalidReason::DelegationExpired);
    }
    Ok(())
}

/// The scope of a certificate over a recomputed page body.
pub fn check_scope(body: &PageBody, certificate: &Delegation) -> Result<(), InvalidReason> {
    if !certificate.namespace.covers(&body.app) {
        return Err(InvalidReason::ScopeNamespace);
    }
    if body
        .capabilities
        .items
        .iter()
        .any(|item| !certificate.classes.contains(&item.class))
    {
        return Err(InvalidReason::ScopeClass);
    }
    let within = certificate.writes_within();
    if !within.is_empty() {
        let inside = |path: &str| {
            within.iter().any(|entry| {
                let entry = entry.as_str();
                path == entry
                    || path
                        .strip_prefix(entry)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
        };
        if !body.capabilities.writes.iter().all(|path| inside(path)) {
            return Err(InvalidReason::ScopeWrites);
        }
    }
    Ok(())
}

/// The revocation list's verdict on one valid candidate :
/// the first entry that names it, in the list's field order.
pub fn revocation_hit(
    list: &Revocations,
    attestation: &Attestation,
    file_digest: &Digest,
    certificate: Option<(&Delegation, &Digest)>,
    signing_keys: &[Fingerprint],
) -> Option<RevocationReason> {
    let by_digest = |entries: &[crate::documents::DigestEntry], digest: &Digest| {
        entries
            .iter()
            .find(|entry| entry.digest == *digest)
            .map(|entry| entry.reason)
    };
    let floor = list
        .serial_floors
        .iter()
        .find(|floor| {
            floor.app == attestation.app
                && floor.page_id == attestation.page_id
                && attestation.serial < floor.below
        })
        .map(|floor| floor.reason);
    let pipeline = attestation
        .pipeline
        .as_ref()
        .and_then(Pipeline::generation)
        .and_then(|generation| {
            list.pipelines
                .iter()
                .find(|entry| entry.generation == generation)
                .map(|entry| entry.reason)
        });
    let delegation = certificate.and_then(|(_, digest)| by_digest(&list.delegations, digest));
    let mut keys: Vec<&Fingerprint> = signing_keys.iter().collect();
    if let Some((certificate, _)) = certificate {
        keys.push(&certificate.key.fingerprint);
    }
    let key = list
        .keys
        .iter()
        .find(|entry| keys.contains(&&entry.fingerprint))
        .map(|entry| entry.reason);
    by_digest(&list.attestations, file_digest)
        .or_else(|| by_digest(&list.pages, &attestation.page_digest))
        .or(floor)
        .or(delegation)
        .or(key)
        .or(pipeline)
}

/// A candidate that passed every check up to the revocation list.
struct Valid {
    attestation: Attestation,
    file_digest: Digest,
    by: SignedBy,
    freshness: Freshness,
    certificate_serial: Option<Serial>,
}

/// Evaluates one candidate: its attestation file, its signature, its claims
/// and dates, and the revocation list.
fn evaluate(
    candidate: &CandidateEvidence,
    input: &VerifyInput<'_>,
) -> Result<Valid, CandidateState> {
    let invalid = CandidateState::Invalid;
    // 4. Read.
    let bytes = candidate
        .bytes
        .as_deref()
        .ok_or(invalid(InvalidReason::FileUnreadable))?;
    let attestation = Attestation::parse(bytes).map_err(|error| {
        invalid(match error {
            DocumentError::Type { .. } => InvalidReason::Type,
            DocumentError::TooLarge(_) => InvalidReason::FileUnreadable,
            _ => InvalidReason::Malformed,
        })
    })?;
    let file_digest = Digest::of(bytes);

    // 5. Signature (and, for a delegated one, its chain).
    let (by, signing_keys, certificate) = match &attestation.signer {
        Signer::Hyprnux => {
            let (anchor, key) =
                signed_by_anchor(&candidate.signature, bytes, input.anchors).map_err(invalid)?;
            (SignedBy::Hyprnux(anchor), vec![key], None)
        }
        Signer::Delegated {
            delegation,
            publisher,
        } => {
            let evidence = candidate
                .certificate
                .as_ref()
                .ok_or(invalid(InvalidReason::DelegationMalformed))?;
            let cert_bytes = evidence
                .bytes
                .as_deref()
                .filter(|cert| Digest::of(cert) == *delegation)
                .ok_or(invalid(InvalidReason::DelegationMalformed))?;
            let certificate = Delegation::parse(cert_bytes)
                .map_err(|_| invalid(InvalidReason::DelegationMalformed))?;
            let (_, anchor_key) = signed_by_anchor(&evidence.signature, cert_bytes, input.anchors)
                .map_err(|reason| {
                    invalid(match reason {
                        InvalidReason::GpgvTimeout => InvalidReason::GpgvTimeout,
                        _ => InvalidReason::DelegationSignature,
                    })
                })?;
            check_delegation_dates(&certificate, input.now).map_err(invalid)?;
            if *publisher != certificate.namespace {
                return Err(invalid(InvalidReason::ScopeNamespace));
            }
            match &candidate.signature {
                SignatureCheck::Verified(facts)
                    if facts.document == file_digest
                        && facts.fingerprint == certificate.key.fingerprint
                        && facts.primary == certificate.key.primary => {}
                SignatureCheck::TimedOut => return Err(invalid(InvalidReason::GpgvTimeout)),
                _ => return Err(invalid(InvalidReason::Signature)),
            }
            let by = SignedBy::Delegated {
                namespace: certificate.namespace.clone(),
                name: certificate.publisher.name.clone(),
            };
            let digest = delegation.clone();
            (by, vec![anchor_key], Some((certificate, digest)))
        }
    };

    // 6. Recompute and compare.
    let body = input.body.map_err(|error| invalid(error.into()))?;
    let body = if body.kind == Kind::Shortcuts {
        body.with_app(attestation.app.as_str())
    } else {
        body.clone()
    };
    let page_digest = body
        .digest()
        .map_err(|_| invalid(InvalidReason::Malformed))?;
    if body.manifest_sha256 != attestation.manifest_sha256 {
        return Err(invalid(InvalidReason::MismatchManifest));
    }
    if body.app != attestation.app.as_str()
        || body.page_id != attestation.page_id.as_str()
        || page_digest != attestation.page_digest
        || body.capabilities.class != attestation.class
    {
        return Err(invalid(InvalidReason::MismatchFiles));
    }

    // 7. Claims, dates and scope.
    let freshness = check_attestation(
        &attestation,
        certificate.as_ref().map(|(cert, _)| cert),
        input.now,
    )
    .map_err(invalid)?;
    if let Some((certificate, _)) = &certificate {
        check_scope(&body, certificate).map_err(invalid)?;
    }

    // 8. Revocation, by a current list or a lapsed one.
    if let Some(list) = input.revocations.known() {
        let hit = revocation_hit(
            list,
            &attestation,
            &file_digest,
            certificate.as_ref().map(|(cert, digest)| (cert, digest)),
            &signing_keys,
        );
        if let Some(reason) = hit {
            return Err(CandidateState::Revoked(reason));
        }
    }
    let certificate_serial = certificate.as_ref().map(|(cert, _)| cert.serial);
    Ok(Valid {
        attestation,
        file_digest,
        by,
        freshness,
        certificate_serial,
    })
}

/// The outcome of a page (without the duplicate page id
/// rule, which needs every loaded page).
pub fn decide(input: &VerifyInput<'_>) -> Verdict {
    let unverified = |reason| Verdict {
        outcome: Outcome::Unverified(reason),
        counted: None,
        candidates: Vec::new(),
        notes: Vec::new(),
    };
    if input.schema_version == 0 {
        return unverified(UnverifiedReason::V0);
    }
    if input.candidates.is_empty() {
        return reserved(unverified(UnverifiedReason::None), input);
    }

    let results: Vec<Result<Valid, CandidateState>> = input
        .candidates
        .iter()
        .map(|candidate| evaluate(candidate, input))
        .collect();
    let candidates: Vec<CandidateState> = results
        .iter()
        .map(|result| match result {
            Ok(valid) if valid.freshness == Freshness::Expired => CandidateState::Expired,
            Ok(_) => CandidateState::Valid,
            Err(state) => state.clone(),
        })
        .collect();

    // 9. Outcome: the highest serial, then the latest issued, then the
    // lowest attestation file digest.
    let chosen = results
        .iter()
        .enumerate()
        .filter_map(|(index, result)| match result {
            Ok(valid) if valid.freshness == Freshness::Current => Some((index, valid)),
            _ => None,
        })
        .max_by_key(|(_, valid)| {
            (
                valid.attestation.serial,
                valid.attestation.issued.seconds(),
                Reverse(valid.file_digest.clone()),
            )
        });

    let mut notes = Vec::new();
    let (outcome, counted) = match chosen {
        Some((index, valid)) => {
            let attestation = &valid.attestation;
            let root_passed = attestation
                .root_expires
                .as_ref()
                .is_some_and(|root| input.now.0 >= root.seconds());
            let stale = input.revocations.stale();
            let outcome = if root_passed {
                Outcome::ExpiredRootOnly {
                    by: valid.by.clone(),
                    reason: RootPause::RootExpired,
                }
            } else if stale.is_some() && attestation.class.is_admin() {
                Outcome::ExpiredRootOnly {
                    by: valid.by.clone(),
                    reason: RootPause::RevocationStale,
                }
            } else {
                if let Some(reason) = stale {
                    notes.push(VerifyNote::RevocationStale(reason));
                }
                Outcome::Verified(valid.by.clone())
            };
            let soon = |date: &Timestamp| {
                input.now.0 < date.seconds()
                    && date.seconds() - input.now.0 <= NOTE_DAYS * DAY_SECONDS
            };
            if soon(&attestation.expires) {
                notes.push(VerifyNote::ExpiresSoon(attestation.expires.clone()));
            }
            if let Some(root) = attestation.root_expires.as_ref().filter(|root| soon(root)) {
                notes.push(VerifyNote::RootExpiresSoon(root.clone()));
            }
            let counted = Counted {
                attestation: attestation.clone(),
                file_digest: valid.file_digest.clone(),
                by: valid.by.clone(),
                index,
                certificate_serial: valid.certificate_serial,
            };
            (outcome, Some(counted))
        }
        None => {
            let revoked = candidates.iter().find_map(|state| match state {
                CandidateState::Revoked(reason) => Some(*reason),
                _ => None,
            });
            let outcome = if let Some(reason) = revoked {
                Outcome::Revoked(reason)
            } else if candidates.contains(&CandidateState::Expired) {
                Outcome::Unverified(UnverifiedReason::Expired)
            } else {
                let first = candidates.iter().find_map(|state| match state {
                    CandidateState::Invalid(reason) => Some(*reason),
                    _ => None,
                });
                Outcome::Invalid(first.unwrap_or(InvalidReason::Malformed))
            };
            (outcome, None)
        }
    };
    reserved(
        Verdict {
            outcome,
            counted,
            candidates,
            notes,
        },
        input,
    )
}

/// A Hyprnux app id without a Hyprnux
/// signature is `unverified` (`reserved-app`); a revoked page stays
/// revoked.
fn reserved(mut verdict: Verdict, input: &VerifyInput<'_>) -> Verdict {
    let app = match (&verdict.counted, input.body) {
        (Some(counted), _) => counted.attestation.app.to_string(),
        (None, Ok(body)) => body.app.clone(),
        (None, Err(_)) => return verdict,
    };
    let keep = verdict.outcome.is_hyprnux() || matches!(verdict.outcome, Outcome::Revoked(_));
    if is_reserved_app(&app) && !keep {
        verdict.outcome = Outcome::Unverified(UnverifiedReason::ReservedApp);
    }
    verdict
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::canonical::to_canonical;
    use crate::documents::AnchorKey;
    use crate::page::{compute, PageFiles, PageSource};

    const SUB: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const PRIMARY: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
    const PUB_SUB: &str = "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC";
    const PUB_PRIMARY: &str = "DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD";
    const NOW: &str = "2026-11-01T00:00:00Z";

    fn fpr(text: &str) -> Fingerprint {
        Fingerprint::parse(text).unwrap()
    }

    fn at(text: &str) -> UnixTime {
        Timestamp::parse(text).unwrap().time()
    }

    fn anchors() -> Vec<Anchor> {
        vec![Anchor {
            name: AnchorName::Packaged,
            keys: vec![AnchorKey {
                signing: fpr(SUB),
                primary: fpr(PRIMARY),
            }],
        }]
    }

    /// A v1 page of `app`: its own file, plus a root script when `root`.
    fn body(app: &str, root: bool) -> PageBody {
        let actions = if root {
            r#","actions":{"apply":{"label":"A","as":"root","confirm":{},
               "run":{"kind":"script","inline":"true","writes":["/etc/netbox/hostname.conf"]}}}"#
        } else {
            ""
        };
        let manifest = format!(
            r#"{{"schemaVersion":1,"app":"{app}","id":"netbox","configFile":"~/.config/hyprnux/netbox/settings.json"{actions},
               "sections":[{{"controls":[{{"type":"toggle","key":"on"}}]}}]}}"#
        );
        compute(
            &PageSource {
                manifest: manifest.as_bytes(),
                package_folder: "netbox",
                page_path: "netbox.json",
            },
            &PageFiles::default(),
        )
        .unwrap()
    }

    fn attestation(body: &PageBody) -> Value {
        let mut value = json!({
            "type": "org.hyprnux.settings.attestation/1",
            "app": body.app,
            "pageId": body.page_id,
            "pageDigest": body.digest().unwrap(),
            "manifestSha256": body.manifest_sha256,
            "class": body.capabilities.class.name(),
            "appVersion": "1.4.0-1",
            "serial": 1,
            "issued": "2026-10-15T00:00:00Z",
            "expires": "2027-10-15T00:00:00Z",
            "signer": {"kind": "hyprnux"},
            "pipeline": {"generation": 1, "checks": "1.0.0", "models": ["a", "b"],
                         "prompts": Digest::of(b"prompts")}
        });
        if body.capabilities.class.is_admin() {
            value["rootExpires"] = json!("2027-01-01T00:00:00Z");
        }
        value
    }

    fn certificate(classes: &[&str], writes: &[&str]) -> Value {
        json!({
            "type": "org.hyprnux.settings.delegation/1",
            "serial": 1,
            "publisher": {"id": "com.example", "name": "Example Networks"},
            "namespace": "com.example",
            "key": {"fingerprint": PUB_SUB, "primary": PUB_PRIMARY, "openpgp": "AAAA"},
            "classes": classes,
            "writesWithin": writes,
            "maxAttestationLifetimeDays": 90,
            "issued": "2026-10-01T00:00:00Z",
            "expires": "2026-12-30T00:00:00Z"
        })
    }

    fn delegated(body: &PageBody, cert: &[u8]) -> Value {
        let mut value = attestation(body);
        let map = value.as_object_mut().unwrap();
        map.remove("pipeline");
        map.insert("serial".into(), json!(2));
        map.insert("expires".into(), json!("2026-12-30T00:00:00Z"));
        if map.contains_key("rootExpires") {
            map.insert("rootExpires".into(), json!("2026-12-30T00:00:00Z"));
        }
        map.insert(
            "signer".into(),
            json!({"kind": "delegated", "delegation": Digest::of(cert), "publisher": "com.example"}),
        );
        value
    }

    fn bytes(value: &Value) -> Vec<u8> {
        to_canonical(value).unwrap()
    }

    fn signed(document: &[u8], by: &str, primary: &str) -> SignatureCheck {
        SignatureCheck::Verified(SignatureFacts {
            document: Digest::of(document),
            fingerprint: fpr(by),
            primary: fpr(primary),
        })
    }

    fn hyprnux(value: &Value) -> CandidateEvidence {
        let bytes = bytes(value);
        CandidateEvidence {
            signature: signed(&bytes, SUB, PRIMARY),
            bytes: Some(bytes),
            certificate: None,
        }
    }

    fn by_publisher(value: &Value, cert: &[u8]) -> CandidateEvidence {
        let bytes = bytes(value);
        CandidateEvidence {
            signature: signed(&bytes, PUB_SUB, PUB_PRIMARY),
            bytes: Some(bytes),
            certificate: Some(CertificateEvidence {
                signature: signed(cert, SUB, PRIMARY),
                bytes: Some(cert.to_vec()),
            }),
        }
    }

    fn list(entries: Value) -> RevocationState {
        let mut value = json!({
            "type": "org.hyprnux.settings.revocations/1",
            "serial": 1,
            "issued": "2026-10-20T00:00:00Z",
            "expires": "2026-12-01T00:00:00Z",
            "attestations": [], "pages": [], "serialFloors": [],
            "delegations": [], "keys": [], "pipelines": []
        });
        for (key, entry) in entries.as_object().unwrap() {
            value[key] = entry.clone();
        }
        let bytes = bytes(&value);
        let evidence = RevocationEvidence::Present {
            signature: signed(&bytes, SUB, PRIMARY),
            bytes: Some(bytes),
        };
        let state = revocation_state(&evidence, &anchors(), at(NOW));
        assert!(matches!(state, RevocationState::Current(_)), "{state:?}");
        state
    }

    fn empty_list() -> RevocationState {
        list(json!({}))
    }

    fn run_at(
        body: &PageBody,
        candidates: &[CandidateEvidence],
        revocations: &RevocationState,
        now: &str,
    ) -> Verdict {
        decide(&VerifyInput {
            schema_version: body.schema_version,
            body: Ok(body),
            candidates,
            anchors: &anchors(),
            revocations,
            now: at(now),
        })
    }

    fn run(body: &PageBody, candidates: &[CandidateEvidence]) -> Verdict {
        run_at(body, candidates, &empty_list(), NOW)
    }

    fn code(verdict: &Verdict) -> String {
        match verdict.outcome.reason() {
            Some(reason) => format!("{} {reason}", verdict.outcome.code()),
            None => verdict.outcome.code().to_owned(),
        }
    }

    #[test]
    fn a_good_hyprnux_attestation_verifies() {
        let body = body("com.example.netbox", true);
        let verdict = run(&body, &[hyprnux(&attestation(&body))]);
        assert_eq!(
            verdict.outcome,
            Outcome::Verified(SignedBy::Hyprnux(AnchorName::Packaged))
        );
        assert_eq!(verdict.candidates, [CandidateState::Valid]);
        assert!(verdict.notes.is_empty());
    }

    #[test]
    fn v0_and_no_candidate_are_unverified() {
        let mut v0 = body("com.example.netbox", false);
        v0.schema_version = 0;
        assert_eq!(code(&run(&v0, &[])), "unverified v0");
        let page = body("com.example.netbox", false);
        assert_eq!(code(&run(&page, &[])), "unverified none");
        assert_eq!(
            code(&run(&body("org.hyprnux.settings", false), &[])),
            "unverified reserved-app"
        );
    }

    #[test]
    fn the_highest_serial_counts() {
        let body = body("com.example.netbox", false);
        let mut second = attestation(&body);
        second["serial"] = json!(5);
        let candidates = [hyprnux(&attestation(&body)), hyprnux(&second)];
        let verdict = run(&body, &candidates);
        let counted = verdict.counted.unwrap();
        assert_eq!(counted.index, 1);
        assert_eq!(counted.certificate_serial, None, "a Hyprnux one has none");
    }

    #[test]
    fn signatures_must_be_the_anchors_over_these_bytes() {
        let body = body("com.example.netbox", false);
        let value = attestation(&body);
        let mut wrong_key = hyprnux(&value);
        wrong_key.signature = signed(&bytes(&value), PUB_SUB, PUB_PRIMARY);
        let mut by_primary = hyprnux(&value);
        by_primary.signature = signed(&bytes(&value), PRIMARY, PRIMARY);
        let mut other_bytes = hyprnux(&value);
        other_bytes.signature = signed(b"something else", SUB, PRIMARY);
        let mut refused = hyprnux(&value);
        refused.signature = SignatureCheck::Refused("BADSIG".into());
        let mut missing = hyprnux(&value);
        missing.signature = SignatureCheck::Missing;
        for candidate in [wrong_key, by_primary, other_bytes, refused, missing] {
            assert_eq!(code(&run(&body, &[candidate])), "invalid signature");
        }
        let mut late = hyprnux(&value);
        late.signature = SignatureCheck::TimedOut;
        assert_eq!(code(&run(&body, &[late])), "invalid gpgv-timeout");
    }

    #[test]
    fn a_changed_page_is_a_mismatch() {
        let body = body("com.example.netbox", true);
        let value = attestation(&body);
        let mut manifest = value.clone();
        manifest["manifestSha256"] = json!(Digest::of(b"other"));
        assert_eq!(
            code(&run(&body, &[hyprnux(&manifest)])),
            "invalid mismatch-manifest"
        );
        let mut files = value.clone();
        files["pageDigest"] = json!(Digest::of(b"other"));
        assert_eq!(
            code(&run(&body, &[hyprnux(&files)])),
            "invalid mismatch-files"
        );
        let mut class = value.clone();
        class["class"] = json!("user");
        class.as_object_mut().unwrap().remove("rootExpires");
        assert_eq!(
            code(&run(&body, &[hyprnux(&class)])),
            "invalid mismatch-files"
        );
        let error = BodyError::Missing("x".into());
        let verdict = decide(&VerifyInput {
            schema_version: 1,
            body: Err(&error),
            candidates: &[hyprnux(&value)],
            anchors: &anchors(),
            revocations: &empty_list(),
            now: at(NOW),
        });
        assert_eq!(code(&verdict), "invalid file-unreadable");
    }

    #[test]
    fn unreadable_and_malformed_attestations() {
        let body = body("com.example.netbox", false);
        let unreadable = CandidateEvidence {
            bytes: None,
            signature: SignatureCheck::Missing,
            certificate: None,
        };
        assert_eq!(code(&run(&body, &[unreadable])), "invalid file-unreadable");
        let mut extra = attestation(&body);
        extra["notBefore"] = json!("2026-10-15T00:00:00Z");
        assert_eq!(code(&run(&body, &[hyprnux(&extra)])), "invalid malformed");
        let mut indented = hyprnux(&attestation(&body));
        let pretty = serde_json::to_vec_pretty(&attestation(&body)).unwrap();
        indented.signature = signed(&pretty, SUB, PRIMARY);
        indented.bytes = Some(pretty);
        assert_eq!(code(&run(&body, &[indented])), "invalid malformed");
    }

    #[test]
    fn expiry_and_root_expiry() {
        let body = body("com.example.netbox", true);
        let value = attestation(&body);
        let later = "2027-01-02T00:00:00Z";
        let list_then = {
            let b = bytes(&json!({
                "type": "org.hyprnux.settings.revocations/1", "serial": 2,
                "issued": "2026-12-20T00:00:00Z", "expires": "2027-01-30T00:00:00Z",
                "attestations": [], "pages": [], "serialFloors": [],
                "delegations": [], "keys": [], "pipelines": []
            }));
            revocation_state(
                &RevocationEvidence::Present {
                    signature: signed(&b, SUB, PRIMARY),
                    bytes: Some(b),
                },
                &anchors(),
                at(later),
            )
        };
        let paused = run_at(&body, &[hyprnux(&value)], &list_then, later);
        assert_eq!(code(&paused), "expired-root-only root-expired");
        assert!(paused.counted.is_some());

        let user = body_user();
        let stale = RevocationState::Stale(StaleReason::Missing);
        let at_expiry = "2027-10-15T00:00:00Z";
        let expired = run_at(&user, &[hyprnux(&attestation(&user))], &stale, at_expiry);
        assert_eq!(code(&expired), "unverified expired");
        assert_eq!(expired.candidates, [CandidateState::Expired]);

        let mut future = attestation(&user);
        future["issued"] = json!("2026-11-01T00:05:01Z");
        assert_eq!(
            code(&run(&user, &[hyprnux(&future)])),
            "invalid date-future"
        );
        future["issued"] = json!("2026-11-01T00:05:00Z");
        assert_eq!(code(&run(&user, &[hyprnux(&future)])), "verified-hyprnux");

        let mut too_long = attestation(&body);
        too_long["rootExpires"] = json!("2027-01-13T00:00:01Z");
        assert_eq!(code(&run(&body, &[hyprnux(&too_long)])), "invalid lifetime");
        let mut no_root = attestation(&body);
        no_root.as_object_mut().unwrap().remove("rootExpires");
        assert_eq!(code(&run(&body, &[hyprnux(&no_root)])), "invalid lifetime");
        let mut no_pipeline = attestation(&user);
        no_pipeline.as_object_mut().unwrap().remove("pipeline");
        assert_eq!(
            code(&run(&user, &[hyprnux(&no_pipeline)])),
            "invalid malformed"
        );
    }

    fn body_user() -> PageBody {
        body("com.example.netbox", false)
    }

    #[test]
    fn notes_name_an_expiry_within_fourteen_days() {
        let body = body("com.example.netbox", true);
        let value = attestation(&body);
        let verdict = run_at(
            &body,
            &[hyprnux(&value)],
            &empty_list(),
            "2026-11-20T00:00:00Z",
        );
        assert!(verdict.notes.is_empty(), "{:?}", verdict.notes);
        let mut close = value.clone();
        close["rootExpires"] = json!("2026-11-30T00:00:00Z");
        let verdict = run_at(
            &body,
            &[hyprnux(&close)],
            &empty_list(),
            "2026-11-20T00:00:00Z",
        );
        assert_eq!(
            verdict.notes,
            [VerifyNote::RootExpiresSoon(
                Timestamp::parse("2026-11-30T00:00:00Z").unwrap()
            )]
        );
    }

    #[test]
    fn a_stale_list_pauses_admin_pages_only() {
        let stale = RevocationState::Stale(StaleReason::Missing);
        let root = body("com.example.netbox", true);
        let verdict = run_at(&root, &[hyprnux(&attestation(&root))], &stale, NOW);
        assert_eq!(code(&verdict), "expired-root-only revocation-stale");
        let user = body_user();
        let verdict = run_at(&user, &[hyprnux(&attestation(&user))], &stale, NOW);
        assert_eq!(code(&verdict), "verified-hyprnux");
        assert_eq!(
            verdict.notes,
            [VerifyNote::RevocationStale(StaleReason::Missing)]
        );
    }

    #[test]
    fn the_revocation_list_must_itself_verify() {
        let value = json!({
            "type": "org.hyprnux.settings.revocations/1", "serial": 1,
            "issued": "2026-10-20T00:00:00Z", "expires": "2026-12-01T00:00:00Z",
            "attestations": [], "pages": [], "serialFloors": [],
            "delegations": [], "keys": [], "pipelines": []
        });
        let good = bytes(&value);
        let state = |bytes: &[u8], signature, now| {
            revocation_state(
                &RevocationEvidence::Present {
                    bytes: Some(bytes.to_vec()),
                    signature,
                },
                &anchors(),
                at(now),
            )
        };
        assert_eq!(
            state(&good, signed(&good, PUB_SUB, PUB_PRIMARY), NOW),
            RevocationState::Stale(StaleReason::Signature)
        );
        // Out of date but signed: stale, its revocations kept.
        let expired = state(&good, signed(&good, SUB, PRIMARY), "2026-12-01T00:00:00Z");
        assert!(
            matches!(expired, RevocationState::Lapsed(StaleReason::Expired, _)),
            "{expired:?}"
        );
        let future = state(&good, signed(&good, SUB, PRIMARY), "2026-10-19T23:00:00Z");
        assert!(
            matches!(future, RevocationState::Lapsed(StaleReason::DateFuture, _)),
            "{future:?}"
        );
        let mut long = value.clone();
        long["expires"] = json!("2026-12-05T00:00:01Z");
        let long = bytes(&long);
        assert_eq!(
            state(&long, signed(&long, SUB, PRIMARY), NOW),
            RevocationState::Stale(StaleReason::Malformed)
        );
        let mut unsorted = value.clone();
        unsorted["pipelines"] =
            json!([{"generation": 2, "reason": "other"}, {"generation": 1, "reason": "other"}]);
        let unsorted = bytes(&unsorted);
        assert_eq!(
            state(&unsorted, signed(&unsorted, SUB, PRIMARY), NOW),
            RevocationState::Stale(StaleReason::Malformed)
        );
        assert_eq!(
            revocation_state(&RevocationEvidence::Missing, &anchors(), at(NOW)),
            RevocationState::Stale(StaleReason::Missing)
        );
    }

    /// A revocation outlives its list: a signed list that expired (the
    /// computer offline, updates frozen) still revokes, while its pages
    /// pause as with no list at all (security, J1 2026-10-19).
    #[test]
    fn a_lapsed_list_still_revokes() {
        let lapse = |entries: Value, now: &str| {
            let RevocationState::Current(list) = list(entries) else {
                unreachable!()
            };
            assert!(at(now).0 >= list.expires.seconds());
            RevocationState::Lapsed(StaleReason::Expired, list)
        };
        let later = "2026-12-02T00:00:00Z";
        let user = body_user();
        let pages = json!({"pages": [{"digest": user.digest().unwrap(), "reason": "vulnerable"}]});
        let verdict = run_at(
            &user,
            &[hyprnux(&attestation(&user))],
            &lapse(pages, later),
            later,
        );
        assert_eq!(code(&verdict), "revoked vulnerable");

        let root = body("com.example.netbox", true);
        let pages = json!({"pages": [{"digest": root.digest().unwrap(), "reason": "malicious"}]});
        let verdict = run_at(
            &root,
            &[hyprnux(&attestation(&root))],
            &lapse(pages, later),
            later,
        );
        assert_eq!(code(&verdict), "revoked malicious");
        let verdict = run_at(
            &root,
            &[hyprnux(&attestation(&root))],
            &lapse(json!({}), later),
            later,
        );
        assert_eq!(code(&verdict), "expired-root-only revocation-stale");
    }

    #[test]
    fn every_kind_of_revocation_entry_revokes() {
        let body = body("com.example.netbox", false);
        let value = attestation(&body);
        let file = Digest::of(&bytes(&value));
        for entries in [
            json!({"attestations": [{"digest": file, "reason": "superseded"}]}),
            json!({"pages": [{"digest": body.digest().unwrap(), "reason": "vulnerable"}]}),
            json!({"serialFloors": [{"app": "com.example.netbox", "pageId": "netbox", "below": 2, "reason": "superseded"}]}),
            json!({"keys": [{"fingerprint": SUB, "reason": "key-compromise"}]}),
            json!({"pipelines": [{"generation": 1, "reason": "pipeline-defect"}]}),
        ] {
            let verdict = run_at(&body, &[hyprnux(&value)], &list(entries.clone()), NOW);
            assert_eq!(verdict.outcome.code(), "revoked", "{entries}");
        }
        let floor_passed = list(
            json!({"serialFloors": [{"app": "com.example.netbox", "pageId": "netbox", "below": 1, "reason": "other"}]}),
        );
        assert_eq!(
            code(&run_at(&body, &[hyprnux(&value)], &floor_passed, NOW)),
            "verified-hyprnux"
        );
        // A revoked candidate wins over an expired one, and is reported.
        let revoked = list(json!({"attestations": [{"digest": file, "reason": "malicious"}]}));
        let verdict = run_at(&body, &[hyprnux(&value)], &revoked, NOW);
        assert_eq!(code(&verdict), "revoked malicious");
    }

    /// `attestation(body)` with the build pipeline of `hyprnux-settings
    /// --attest` in place of the review's.
    fn built(body: &PageBody) -> Value {
        let mut value = attestation(body);
        value["pipeline"] = json!({
            "tool": "hyprnux-settings --attest 0.1.0",
            "package": {"name": "hyprnux-camera-tuning", "version": "1.4.0-1"},
            "page": body.digest().unwrap(),
            "helpers": {"/usr/lib/hyprnux-camera/video": Digest::of(b"helper")},
            "timestamp": "2026-10-15T00:00:00Z"
        });
        value
    }

    #[test]
    fn a_build_pipeline_verifies_and_names_its_own_page() {
        let user = body_user();
        let value = built(&user);
        assert!(matches!(
            Attestation::parse(&bytes(&value)).unwrap().pipeline,
            Some(Pipeline::Build(_))
        ));
        assert_eq!(code(&run(&user, &[hyprnux(&value)])), "verified-hyprnux");
        let mut other_page = value.clone();
        other_page["pipeline"]["page"] = json!(Digest::of(b"another page"));
        assert_eq!(
            code(&run(&user, &[hyprnux(&other_page)])),
            "invalid malformed"
        );
        // Neither shape takes the other's fields: no model, no prompts.
        for (key, extra) in [
            ("models", json!(["a", "b"])),
            ("prompts", json!(Digest::of(b"p"))),
            ("generation", json!(1)),
        ] {
            let mut mixed = value.clone();
            mixed["pipeline"][key] = extra;
            assert_eq!(
                code(&run(&user, &[hyprnux(&mixed)])),
                "invalid malformed",
                "{key}"
            );
        }
        let mut no_helpers = value.clone();
        no_helpers["pipeline"]
            .as_object_mut()
            .unwrap()
            .remove("helpers");
        assert_eq!(
            code(&run(&user, &[hyprnux(&no_helpers)])),
            "invalid malformed"
        );
        // A delegated publisher has no pipeline, a build's no more than a
        // review's.
        let cert = bytes(&certificate(&["user"], &[]));
        let mut delegated = delegated(&user, &cert);
        delegated["pipeline"] = value["pipeline"].clone();
        assert_eq!(
            code(&run(&user, &[by_publisher(&delegated, &cert)])),
            "invalid malformed"
        );
    }

    #[test]
    fn a_pipeline_generation_never_revokes_a_build_attestation() {
        let user = body_user();
        let generation =
            list(json!({"pipelines": [{"generation": 1, "reason": "pipeline-defect"}]}));
        assert_eq!(
            code(&run_at(&user, &[hyprnux(&built(&user))], &generation, NOW)),
            "verified-hyprnux"
        );
        let page =
            list(json!({"pages": [{"digest": user.digest().unwrap(), "reason": "vulnerable"}]}));
        assert_eq!(
            code(&run_at(&user, &[hyprnux(&built(&user))], &page, NOW)),
            "revoked vulnerable"
        );
    }

    #[test]
    fn a_good_delegated_attestation_verifies() {
        let body = body("com.example.netbox", true);
        let cert = bytes(&certificate(
            &["root", "user"],
            &["/etc/netbox", "~/.config/hyprnux/netbox"],
        ));
        let verdict = run(&body, &[by_publisher(&delegated(&body, &cert), &cert)]);
        assert_eq!(code(&verdict), "verified-delegated");
        let Outcome::Verified(SignedBy::Delegated { namespace, name }) = &verdict.outcome else {
            unreachable!()
        };
        assert_eq!(
            (namespace.as_str(), name.as_str()),
            ("com.example", "Example Networks")
        );
        // The certificate's serial is reported next to the attestation's
        // (the helper's anti-replay records both).
        let counted = verdict.counted.as_ref().unwrap();
        assert_eq!(counted.attestation.serial.get(), 2);
        assert_eq!(counted.certificate_serial.map(Serial::get), Some(1));
    }

    #[test]
    fn the_delegation_chain_is_checked() {
        let body = body("com.example.netbox", true);
        let cert_value = certificate(
            &["root", "user"],
            &["/etc/netbox", "~/.config/hyprnux/netbox"],
        );
        let cert = bytes(&cert_value);
        let value = delegated(&body, &cert);

        let mut not_found = by_publisher(&value, &cert);
        not_found.certificate = None;
        assert_eq!(
            code(&run(&body, &[not_found])),
            "invalid delegation-malformed"
        );

        let other = bytes(&certificate(
            &["readOnly", "root", "user"],
            &["/etc/netbox", "~/.config/hyprnux/netbox"],
        ));
        let mut wrong_cert = by_publisher(&value, &cert);
        wrong_cert.certificate = Some(CertificateEvidence {
            signature: signed(&other, SUB, PRIMARY),
            bytes: Some(other),
        });
        assert_eq!(
            code(&run(&body, &[wrong_cert])),
            "invalid delegation-malformed"
        );

        let mut cert_by_publisher = by_publisher(&value, &cert);
        cert_by_publisher.certificate.as_mut().unwrap().signature =
            signed(&cert, PUB_SUB, PUB_PRIMARY);
        assert_eq!(
            code(&run(&body, &[cert_by_publisher])),
            "invalid delegation-signature"
        );

        let mut att_by_anchor = by_publisher(&value, &cert);
        att_by_anchor.signature = signed(&bytes(&value), SUB, PRIMARY);
        assert_eq!(code(&run(&body, &[att_by_anchor])), "invalid signature");

        let late = run_at(
            &body,
            &[by_publisher(&value, &cert)],
            &RevocationState::Stale(StaleReason::Missing),
            "2026-12-30T00:00:00Z",
        );
        assert_eq!(code(&late), "invalid delegation-expired");

        let mut other_publisher = value.clone();
        other_publisher["signer"]["publisher"] = json!("com.other");
        assert_eq!(
            code(&run(&body, &[by_publisher(&other_publisher, &cert)])),
            "invalid scope-namespace"
        );

        let revoked = list(
            json!({"delegations": [{"digest": Digest::of(&cert), "reason": "publisher-removed"}]}),
        );
        assert_eq!(
            code(&run_at(
                &body,
                &[by_publisher(&value, &cert)],
                &revoked,
                NOW
            )),
            "revoked publisher-removed"
        );
        let key = list(json!({"keys": [{"fingerprint": PUB_SUB, "reason": "key-compromise"}]}));
        assert_eq!(
            code(&run_at(&body, &[by_publisher(&value, &cert)], &key, NOW)),
            "revoked key-compromise"
        );
    }

    #[test]
    fn a_delegated_page_stays_within_its_scope() {
        let body = body("com.example.netbox", true);
        for (classes, writes, expected) in [
            (
                &["root", "user"][..],
                &["/etc/netbox", "~/.config/hyprnux/netbox"][..],
                "verified-delegated",
            ),
            (
                &["root", "user"],
                &["/etc", "~/.config/hyprnux"],
                "verified-delegated",
            ),
            (&["readOnly", "user"], &[][..], "invalid scope-class"),
            (&["root", "user"], &["/etc/netbox"], "invalid scope-writes"),
            (
                &["root", "user"],
                &["/etc/net", "~/.config/hyprnux/netbox"],
                "invalid scope-writes",
            ),
        ] {
            let cert = bytes(&certificate(classes, writes));
            let verdict = run(&body, &[by_publisher(&delegated(&body, &cert), &cert)]);
            assert_eq!(code(&verdict), expected, "{classes:?} {writes:?}");
        }
        let outside = body_user().with_app("org.example.netbox");
        let cert = bytes(&certificate(&["user"], &[]));
        let mut value = delegated(&outside, &cert);
        value["pageDigest"] = json!(outside.digest().unwrap());
        assert_eq!(
            code(&run(&outside, &[by_publisher(&value, &cert)])),
            "invalid scope-namespace"
        );
    }

    #[test]
    fn a_delegated_attestation_lives_within_its_certificate() {
        let body = body("com.example.netbox", true);
        let cert = bytes(&certificate(
            &["root", "user"],
            &["/etc/netbox", "~/.config/hyprnux/netbox"],
        ));
        for (field, value, expected) in [
            ("issued", "2026-09-30T00:00:00Z", "invalid lifetime"),
            ("expires", "2026-12-31T00:00:00Z", "invalid lifetime"),
        ] {
            let mut att = delegated(&body, &cert);
            att[field] = json!(value);
            assert_eq!(
                code(&run(&body, &[by_publisher(&att, &cert)])),
                expected,
                "{field}"
            );
        }
        let mut with_pipeline = delegated(&body, &cert);
        with_pipeline["pipeline"] = attestation(&body)["pipeline"].clone();
        assert_eq!(
            code(&run(&body, &[by_publisher(&with_pipeline, &cert)])),
            "invalid malformed"
        );
    }

    #[test]
    fn a_reserved_app_needs_a_hyprnux_signature() {
        let body = body("org.hyprnux.netbox", false);
        let mut cert = certificate(&["user"], &[]);
        cert["publisher"]["id"] = json!("org.hyprnux");
        cert["namespace"] = json!("org.hyprnux");
        let cert = bytes(&cert);
        let mut value = delegated(&body, &cert);
        value["signer"]["publisher"] = json!("org.hyprnux");
        assert_eq!(
            code(&run(&body, &[by_publisher(&value, &cert)])),
            "unverified reserved-app"
        );
        assert_eq!(
            code(&run(&body, &[hyprnux(&attestation(&body))])),
            "verified-hyprnux"
        );
    }

    #[test]
    fn an_attestation_and_a_certificate_are_never_confused() {
        let body = body("com.example.netbox", true);
        let cert = bytes(&certificate(
            &["root", "user"],
            &["/etc/netbox", "~/.config/hyprnux/netbox"],
        ));
        // A certificate handed over as an attestation.
        let as_attestation = CandidateEvidence {
            signature: signed(&cert, SUB, PRIMARY),
            bytes: Some(cert.clone()),
            certificate: None,
        };
        assert_eq!(code(&run(&body, &[as_attestation])), "invalid type");
        // A Hyprnux attestation handed over as a certificate.
        let att = bytes(&attestation(&body));
        let mut value = delegated(&body, &att);
        value["signer"]["delegation"] = json!(Digest::of(&att));
        let mut candidate = by_publisher(&value, &att);
        candidate.certificate = Some(CertificateEvidence {
            signature: signed(&att, SUB, PRIMARY),
            bytes: Some(att),
        });
        assert_eq!(
            code(&run(&body, &[candidate])),
            "invalid delegation-malformed"
        );
    }

    #[test]
    fn the_first_failing_candidate_names_the_reason() {
        let body = body("com.example.netbox", false);
        let value = attestation(&body);
        let mut bad_sig = hyprnux(&value);
        bad_sig.signature = SignatureCheck::Refused("ERRSIG".into());
        let mut bad_type = value.clone();
        bad_type["type"] = json!("org.hyprnux.settings.delegation/1");
        let verdict = run(&body, &[bad_sig, hyprnux(&bad_type)]);
        assert_eq!(code(&verdict), "invalid signature");
        assert_eq!(
            verdict.candidates,
            [
                CandidateState::Invalid(InvalidReason::Signature),
                CandidateState::Invalid(InvalidReason::Type)
            ]
        );
    }
}
