//! On Windows a program with a window cannot talk to a terminal, and a terminal does not wait for it. This one can:
//! it starts `vouy-video.exe` next to itself, lends it its own input and output, and ends with its exit code.

use std::env::{args_os, consts::EXE_SUFFIX, current_exe};
use std::process::{Command, exit};

fn main() {
    let program = match current_exe() {
        Ok(me) => me.with_file_name(format!("vouy-video{EXE_SUFFIX}")),
        Err(e) => fail(&format!("This program cannot find its own folder: {e}")),
    };
    let mut command = Command::new(&program);
    command.args(vv_launch::arguments(args_os().skip(1).collect()));
    let job = vv_launch::Job::new();
    let mut child = command.spawn().unwrap_or_else(|e| fail(&format!("Could not start {}: {e}", program.display())));
    job.add(&child);
    match child.wait() {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(e) => fail(&format!("Lost {}: {e}", program.display())),
    }
}

fn fail(text: &str) -> ! {
    eprintln!("{text}");
    exit(127)
}
