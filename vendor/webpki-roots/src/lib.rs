//! Mozilla's TLS roots without emSign, for the Discord gateway connection.
//!
//! serenity 0.12 → tokio-tungstenite 0.21 → rustls 0.22 → rustls-webpki 0.102 accepts emSign
//! intermediates whose private keys are public (RUSTSEC-2026-0382), and 0.102 gets no fix.
//! webpki-roots 0.26 is only a re-export of 1.x, so this drop-in re-exports the same list minus
//! that root; Discord does not use it. Everything else uses webpki-roots 1.x and a fixed
//! rustls-webpki. Delete this crate once serenity uses rustls 0.23 or newer.

use std::sync::LazyLock;

use pki_types::TrustAnchor;

/// All roots of webpki-roots 1.x except emSign's. The list itself still follows `cargo update`.
pub static TLS_SERVER_ROOTS: LazyLock<Vec<TrustAnchor<'static>>> = LazyLock::new(|| {
    parent::TLS_SERVER_ROOTS
        .iter()
        .filter(|root| !is_emsign(root.subject.as_ref()))
        .cloned()
        .collect()
});

fn is_emsign(subject: &[u8]) -> bool {
    contains(subject, b"emSign") || contains(subject, b"eMudhra")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_emsign_is_dropped() {
        let dropped = parent::TLS_SERVER_ROOTS.len() - TLS_SERVER_ROOTS.len();
        // 0 is fine too: then Mozilla removed the root and this crate is obsolete.
        assert!(dropped <= 1, "dropped {dropped} roots");
        assert!(TLS_SERVER_ROOTS.len() > 100);
        assert!(
            !TLS_SERVER_ROOTS
                .iter()
                .any(|r| is_emsign(r.subject.as_ref()))
        );
    }
}
