//! What the engine reads of descriptions and candidates, and how they
//! cross between the wire (§9.4) and rinch-rtc.

use postrinch_ofscp::ofscp_core::wire::IceCandidate as WireCandidate;
use rinch_rtc::IceCandidate;

/// The `sess-id` of a description: the second field of its `o=` line,
/// which tells an initial offer or a new connection's answer from a
/// renegotiation (§9.3 *Initial offers*). `None` for a description with
/// no such line.
pub(crate) fn session_id(sdp: &str) -> Option<String> {
    let origin = sdp.lines().find_map(|line| line.strip_prefix("o="))?;
    origin.split_whitespace().nth(1).map(str::to_owned)
}

/// A candidate from the wire, for rinch-rtc: `None` is the end of
/// candidates (an empty `candidate`, §9.4). The `usernameFragment` is not
/// passed on: rinch-rtc's candidates have none, and each pair's signals
/// are applied in order, after the description they follow, so a
/// candidate meets the ICE generation it belongs to.
pub(crate) fn from_wire(candidate: WireCandidate) -> Option<IceCandidate> {
    if candidate.is_end() {
        return None;
    }
    Some(IceCandidate {
        candidate: candidate.candidate,
        sdp_mid: candidate.sdp_mid,
        sdp_m_line_index: candidate
            .sdp_m_line_index
            .and_then(|i| u16::try_from(i).ok()),
    })
}

/// One of rinch-rtc's candidates for the wire; `None` (gathering is over)
/// is the empty candidate that ends them.
pub(crate) fn to_wire(candidate: Option<IceCandidate>) -> WireCandidate {
    match candidate {
        Some(c) => WireCandidate {
            candidate: c.candidate,
            sdp_mid: c.sdp_mid,
            sdp_m_line_index: c.sdp_m_line_index.map(u32::from),
            username_fragment: None,
        },
        None => WireCandidate {
            candidate: String::new(),
            sdp_mid: None,
            sdp_m_line_index: None,
            username_fragment: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_id_is_the_origin_line_s_second_field() {
        let sdp = "v=0\r\no=- 4611731400430051336 2 IN IP4 127.0.0.1\r\ns=-\r\n";
        assert_eq!(session_id(sdp).as_deref(), Some("4611731400430051336"));
        assert_eq!(session_id("v=0\r\ns=-\r\n"), None);
        assert_eq!(session_id("o=-\r\n"), None);
    }

    #[test]
    fn candidates_cross_both_ways_and_an_empty_one_ends_them() {
        let wire = WireCandidate {
            candidate: "candidate:1 1 udp 2122260223 192.0.2.7 54400 typ host".into(),
            sdp_mid: Some("0".into()),
            sdp_m_line_index: Some(0),
            username_fragment: Some("abcd".into()),
        };
        let rtc = from_wire(wire.clone()).expect("a candidate");
        assert_eq!(rtc.candidate, wire.candidate);
        assert_eq!(rtc.sdp_m_line_index, Some(0));
        let back = to_wire(Some(rtc));
        assert_eq!(back.candidate, wire.candidate);
        assert_eq!(back.sdp_mid.as_deref(), Some("0"));
        assert!(from_wire(to_wire(None)).is_none());
        assert!(to_wire(None).is_end());
    }
}
