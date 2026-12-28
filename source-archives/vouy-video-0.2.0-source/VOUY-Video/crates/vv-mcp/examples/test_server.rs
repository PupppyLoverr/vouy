//! A server with the tools, resources and prompts that the official conformance suite expects.
//!
//! `test_server stdio` or `test_server http [address] [token]`

#[path = "../tests/common/host.rs"]
mod host;

use std::sync::Arc;
use vv_mcp::{HttpOptions, serve_http, serve_stdio};

fn main() -> std::io::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let host = Arc::new(host::TestHost::default());
    match arguments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["http", rest @ ..] => {
            let options = HttpOptions {
                address: rest.first().unwrap_or(&"127.0.0.1:0").to_string(),
                token: rest.get(1).map(|t| t.to_string()),
                ..HttpOptions::default()
            };
            let server = serve_http(host, options)?;
            eprintln!("http://localhost:{}/mcp", server.address.port());
            loop {
                std::thread::park();
            }
        }
        _ => serve_stdio(host),
    }
}
