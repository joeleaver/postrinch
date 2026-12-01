//! Hearing that a provider refuses another by its federation policy
//! (§8 *Authorization*).

use std::fmt;
use std::pin::Pin;

use ofscp_core::Authority;

/// Told of every `federation_denied` a signed client receives
/// ([`Client::heard_by`](super::Client::heard_by)). A provider that has
/// sent the code is *known to send* it (§5.7 *My groups*), which changes
/// what its `403 forbidden` means.
pub trait DenialObserver: fmt::Debug + Send + Sync {
    /// `provider` answered a signed request, or an `authenticate` (§7.1),
    /// with `federation_denied`. The request's own answer waits for this.
    fn denied<'a>(
        &'a self,
        provider: &'a Authority,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}
