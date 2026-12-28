#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod terminal;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    let terminal = terminal::attach();
    if let Some(code) = bridge::cli::run(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    #[cfg(windows)]
    terminal::leave(terminal);
    match desktop::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            if cfg!(windows) {
                let text = format!("The window could not be opened. {problem}");
                rfd::MessageDialog::new().set_title(core_model::brand::NAME).set_description(text).show();
            }
            std::process::ExitCode::FAILURE
        }
    }
}
