//! The editor without a window: an MCP server first, and every other command as well.

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    vv_cli::run(&args, "vouy-video-mcp").unwrap_or_else(|| vv_cli::run(&[vec!["mcp".to_string()], args].concat(), "vouy-video-mcp").unwrap_or(std::process::ExitCode::from(2)))
}
