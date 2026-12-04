//! The proxies in front of the providers: one on each domain's port,
//! passing the bytes on to the provider's plain HTTP port.
//!
//! A connection that opens with a TLS handshake is the client's: the proxy
//! terminates TLS with a certificate made for the run. Anything else is a
//! provider fetching another's keys over loopback in plain HTTP (§8,
//! Forumall's `FEDERATION_INSECURE_LOCALHOST`), and is passed on as it is.
//!
//! The proxies are shared by every test in the binary and run on a thread
//! of their own, so a test's runtime ending doesn't stop them for another.

use std::sync::{Arc, OnceLock};

use ofscp_core::Authority;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

/// The first byte of a TLS record carrying a handshake (RFC 8446 §5.1).
const TLS_HANDSHAKE: u8 = 0x16;

/// The certificate every proxy serves, DER, once they are listening.
pub fn root() -> &'static [u8] {
    static ROOT: OnceLock<Vec<u8>> = OnceLock::new();
    ROOT.get_or_init(start)
}

/// Each configured domain and the provider behind it.
fn routes() -> Vec<(Authority, String)> {
    let mut routes = vec![(super::domain(), super::env("OFSCP_INTEROP_UPSTREAM"))];
    if std::env::var_os("OFSCP_INTEROP_PEER_DOMAIN").is_some() {
        routes.push((
            super::peer_domain(),
            super::env("OFSCP_INTEROP_PEER_UPSTREAM"),
        ));
    }
    routes
}

fn host(domain: &Authority) -> &str {
    domain
        .as_str()
        .rsplit_once(':')
        .map_or(domain.as_str(), |(h, _)| h)
}

fn port(domain: &Authority) -> u16 {
    domain
        .as_str()
        .rsplit_once(':')
        .map_or(443, |(_, p)| p.parse().expect("a port"))
}

/// Bind every proxy, then serve them on a thread of their own.
fn start() -> Vec<u8> {
    let routes = routes();
    let mut hosts: Vec<String> = routes.iter().map(|(d, _)| host(d).to_owned()).collect();
    hosts.sort();
    hosts.dedup();
    let cert = rcgen::generate_simple_self_signed(hosts).expect("a certificate");
    let der = cert.cert.der().to_vec();
    let key = rustls::pki_types::PrivateKeyDer::try_from(cert.signing_key.serialize_der())
        .expect("a key");
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![der.clone().into()], key)
        .expect("a server config");
    let acceptor = TlsAcceptor::from(Arc::new(config));
    // Bound here, so a port in use fails the test that asked first.
    let listeners: Vec<_> = routes
        .into_iter()
        .map(|(domain, upstream)| {
            let listener = std::net::TcpListener::bind(("127.0.0.1", port(&domain)))
                .unwrap_or_else(|e| panic!("the proxy port for {domain} is free: {e}"));
            listener
                .set_nonblocking(true)
                .expect("a non-blocking socket");
            (listener, upstream)
        })
        .collect();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("the proxies' runtime");
        runtime.block_on(async move {
            let mut serving = Vec::new();
            for (listener, upstream) in listeners {
                let listener = TcpListener::from_std(listener).expect("a tokio listener");
                serving.push(tokio::spawn(serve(listener, upstream, acceptor.clone())));
            }
            for task in serving {
                let _ = task.await;
            }
        });
    });
    der
}

async fn serve(listener: TcpListener, upstream: String, acceptor: TlsAcceptor) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            return;
        };
        tokio::spawn(pass_on(tcp, upstream.clone(), acceptor.clone()));
    }
}

/// One connection, through to `upstream`.
async fn pass_on(tcp: TcpStream, upstream: String, acceptor: TlsAcceptor) {
    let mut first = [0u8; 1];
    // Waits for the first byte; a peer that closes first sent nothing.
    if !matches!(tcp.peek(&mut first).await, Ok(1)) {
        return;
    }
    let Ok(mut plain) = TcpStream::connect(upstream).await else {
        return;
    };
    if first[0] == TLS_HANDSHAKE {
        let Ok(mut tls) = acceptor.accept(tcp).await else {
            return;
        };
        let _ = tokio::io::copy_bidirectional(&mut tls, &mut plain).await;
    } else {
        let mut tcp = tcp;
        let _ = tokio::io::copy_bidirectional(&mut tcp, &mut plain).await;
    }
}
