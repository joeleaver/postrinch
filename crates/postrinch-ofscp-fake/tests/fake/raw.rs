//! A signed request sent with its target exactly as written. Every URL
//! parser normalizes a target (`reqwest` included: it percent-encodes a
//! `^` in a path or a `'` in a query, and resolves dot segments), so a
//! target that is not conforming (§4.4.2 *Targets*) can only reach the
//! fake through a request line written by hand.

use std::net::{IpAddr, Ipv4Addr};

use postrinch_ofscp_fake::FakeProvider;
use rustls::pki_types::ServerName;
use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::common::{Tweak, User, tls_config};

/// What came back: the status, and the body as JSON (`Null` if none).
pub struct RawReply {
    pub status: u16,
    pub json: Value,
}

/// A bodiless `method` request to `target` on `to`, signed by `user` over
/// `target` as given, and sent over HTTP/1.1 with that very target.
pub async fn send_as_written(
    to: &FakeProvider,
    user: &User,
    method: &str,
    target: &str,
) -> RawReply {
    let authority = to.authority();
    let headers = user.sign(&authority, method, target, &[], &Tweak::default());
    let mut request = format!(
        "{method} {target} HTTP/1.1\r\nhost: {authority}\r\ncontent-length: 0\r\nconnection: close\r\n"
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");

    let tcp = TcpStream::connect(authority.as_str()).await.unwrap();
    let name = ServerName::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST).into());
    let mut tls = TlsConnector::from(tls_config())
        .connect(name, tcp)
        .await
        .unwrap();
    tls.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    tls.read_to_end(&mut answer).await.unwrap();
    parse(&answer)
}

/// The status line's code and a `content-length` body (the fake's JSON
/// answers carry one).
fn parse(answer: &[u8]) -> RawReply {
    let text = String::from_utf8_lossy(answer);
    let (head, body) = text.split_once("\r\n\r\n").expect("a header block");
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("a status line");
    RawReply {
        status,
        json: serde_json::from_str(body).unwrap_or(Value::Null),
    }
}
