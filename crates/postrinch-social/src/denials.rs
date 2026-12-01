//! The providers known to send `federation_denied` (§5.7 *My groups*):
//! those this client has received it from. Until a provider is, its
//! `403 forbidden` may be its federation policy's, as one that predates
//! the code answers; from then on it means what it says. Kept with the
//! provider in the store, so it outlives the process.

use std::pin::Pin;

use postrinch_ofscp::http::DenialObserver;
use postrinch_ofscp::ofscp_core::Authority;
use postrinch_store::Store;

/// Keeps each provider that sends the code, as the clients hear it.
#[derive(Clone)]
pub(crate) struct Denials {
    store: Store,
}

impl std::fmt::Debug for Denials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Denials")
    }
}

impl Denials {
    pub(crate) fn new(store: Store) -> Self {
        Self { store }
    }
}

impl DenialObserver for Denials {
    /// One that cannot be kept is only logged: the provider counts as not
    /// known, which forgets nothing, until it sends the code again.
    fn denied<'a>(
        &'a self,
        provider: &'a Authority,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        let (store, domain) = (self.store.clone(), provider.to_string());
        Box::pin(async move {
            let kept =
                tokio::task::spawn_blocking(move || store.mark_sends_federation_denied(&domain));
            match kept.await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::warn!(%provider, %error, "federation_denied received, not kept");
                }
                Err(error) => {
                    tracing::warn!(%provider, %error, "federation_denied received, not kept");
                }
            }
        })
    }
}
