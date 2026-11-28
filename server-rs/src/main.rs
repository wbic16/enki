//! Enki dataset service binary: binds the loopback port and serves.
//! All behaviour lives in the library (`enki_api::Service`); the
//! phext.tech SSO contract is the phext-lattice Gate's, configured
//! entirely from the environment (see enki-api.env.example).

use std::net::TcpListener;
use std::sync::Arc;

fn main() {
    let port: u16 = std::env::var("ENKI_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8951);
    let service = Arc::new(enki_api::Service::from_env());
    let listener = TcpListener::bind(("127.0.0.1", port))
        .unwrap_or_else(|e| panic!("enki-api: cannot bind 127.0.0.1:{port}: {e}"));
    eprintln!("enki-api listening on 127.0.0.1:{port}");
    enki_api::accept_loop(listener, service);
}
