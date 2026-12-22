//! The one TLS crypto backend phorj hands to `rustls`, for the HTTP client and for `phg serve`.
//!
//! Every `rustls` config is built with it named explicitly, never through the per-process default
//! (which rustls picks from crate features, and which its 0.23.49 release deprecates).
//!
//! The backend is `ring`. rustls deprecates its `ring` provider since 0.23.48 for one stated reason: it
//! has no post-quantum key exchange. It is still maintained, and nothing it negotiates today is broken.
//! The replacements (`aws-lc-rs`, `rustls-graviola`) bring another C and assembly library into the
//! shipped binary and all its cross builds, which the dependency policy (`docs/specs/UNIFIED-SPEC.md`)
//! leaves to the developer. Until that is ruled, this module is the only place that may name it.

use std::sync::Arc;

/// The crypto backend of every TLS connection phorj opens or accepts.
pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[expect(
        deprecated,
        reason = "ring has no post-quantum key exchange; replacing it is an open dependency ruling"
    )]
    let ring = rustls::crypto::ring::default_provider();
    Arc::new(ring)
}
