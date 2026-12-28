//! Runs the stand-in model of the tests as a program, so that the real app can be tried without any outside service.
//! `cargo run -p vv-connect --example standin -- script.json [port] [folder]`
//! With a folder, every chat request is also written there as `request-<n>.json`, headers and body as they arrived.

#[path = "../tests/standin/mod.rs"]
mod standin;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(file) = args.next() else {
        eprintln!("Give the path of a script. The form of a script is described at the top of tests/standin/mod.rs.");
        std::process::exit(2);
    };
    let port = args.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let folder = args.next().map(std::path::PathBuf::from);
    if let Some(folder) = &folder {
        let _ = std::fs::create_dir_all(folder);
    }
    let script = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let Some(script) = script else {
        eprintln!("The script {file} could not be read as JSON.");
        std::process::exit(2);
    };
    let server = match standin::StandIn::start_on(port, script) {
        Ok(server) => server,
        Err(e) => {
            eprintln!("The stand-in could not start: {e}");
            std::process::exit(1);
        }
    };
    println!("{}", server.address());
    let mut shown = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let seen = server.seen();
        for (n, request) in seen.iter().enumerate().skip(shown) {
            println!(
                "request {} {} {}: {} characters, {} tools, {} pictures ({} new), {} results",
                n + 1,
                request.protocol,
                request.path,
                request.chars,
                request.tools.len(),
                request.pictures,
                request.new_pictures,
                request.results().len()
            );
            if let Some(folder) = &folder {
                let headers: serde_json::Map<String, serde_json::Value> = request.headers.iter().map(|(k, v)| (k.to_lowercase(), v.as_str().into())).collect();
                let whole = serde_json::json!({"path": request.path, "protocol": request.protocol, "headers": headers, "body": request.body});
                let _ = std::fs::write(folder.join(format!("request-{}.json", n + 1)), serde_json::to_vec_pretty(&whole).unwrap_or_default());
            }
        }
        shown = seen.len();
    }
}
