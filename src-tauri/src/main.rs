// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    // `octoloco mcp` serves an assistant over stdin and stdout, without a window.
    if std::env::args_os().nth(1).is_some_and(|a| a == "mcp") {
        return octoloco_lib::mcp::run();
    }
    octoloco_lib::run();
    ExitCode::SUCCESS
}
