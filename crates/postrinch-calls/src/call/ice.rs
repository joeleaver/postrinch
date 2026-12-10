//! The ICE servers a call's session gives (§9.4 *ICE servers*), as
//! rinch-rtc takes them.
//!
//! Native rinch-rtc reaches STUN and TURN over UDP only: it skips `turns:`
//! URLs and TURN over TCP (`?transport=tcp`) itself (its design record
//! D11). They are left out here rather than handed to it, so what a peer
//! connection is given is what it uses. A host's TURN over TCP or TLS on
//! port 443, for networks that block UDP, is out of this client's reach
//! until rinch-rtc has it.

use postrinch_ofscp::ofscp_core::wire::{IceServer as WireServer, IceUrls};
use rinch_rtc::{IceServer, RtcConfig};

/// The configuration of a call's peer connections, from its session's
/// `iceServers`.
pub(crate) fn config(servers: &[WireServer]) -> RtcConfig {
    RtcConfig {
        ice_servers: servers.iter().filter_map(server).collect(),
        ..RtcConfig::default()
    }
}

/// One server, with only the URLs rinch-rtc reaches; `None` when none is
/// left.
fn server(server: &WireServer) -> Option<IceServer> {
    let urls: Vec<String> = match &server.urls {
        IceUrls::One(url) => vec![url.clone()],
        IceUrls::Many(urls) => urls.clone(),
    };
    let urls: Vec<String> = urls.into_iter().filter(|u| reachable(u)).collect();
    (!urls.is_empty()).then(|| IceServer {
        urls,
        username: server.username.clone(),
        credential: server.credential.clone(),
    })
}

/// A `stun:` URL, or a `turn:` one over UDP (the default transport).
fn reachable(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let (scheme, rest) = lower.split_once(':').unwrap_or((&lower, ""));
    match scheme {
        "stun" => true,
        "turn" => !rest.contains("transport=tcp"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(urls: IceUrls, user: Option<&str>) -> WireServer {
        WireServer {
            urls,
            username: user.map(str::to_owned),
            credential: user.map(|_| "secret".to_owned()),
        }
    }

    #[test]
    fn stun_and_udp_turn_are_kept_and_tcp_and_tls_turn_left_out() {
        let servers = [
            wire(IceUrls::One("stun:stun.example.test:3478".into()), None),
            wire(
                IceUrls::Many(vec![
                    "turn:turn.example.test:3478?transport=udp".into(),
                    "turn:turn.example.test:3478?transport=tcp".into(),
                    "turns:turn.example.test:443?transport=tcp".into(),
                    "TURN:turn.example.test:3479".into(),
                ]),
                Some("user"),
            ),
            wire(
                IceUrls::One("turns:only.example.test:443".into()),
                Some("u"),
            ),
        ];
        let config = config(&servers);
        assert_eq!(config.ice_servers.len(), 2);
        assert_eq!(config.ice_servers[0].urls, ["stun:stun.example.test:3478"]);
        assert_eq!(config.ice_servers[0].username, None);
        assert_eq!(
            config.ice_servers[1].urls,
            [
                "turn:turn.example.test:3478?transport=udp",
                "TURN:turn.example.test:3479"
            ]
        );
        assert_eq!(config.ice_servers[1].username.as_deref(), Some("user"));
        assert_eq!(config.ice_servers[1].credential.as_deref(), Some("secret"));
    }
}
