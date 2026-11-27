#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use clap::Parser;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    config: Option<PathBuf>,
}

fn main() -> eframe::Result {
    let args = Args::parse();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let executable = std::env::current_exe().ok();
    let exe_dir = executable.as_deref().and_then(Path::parent).unwrap_or(&cwd);
    let config = client::config::ClientConfig::load(args.config.as_deref(), &cwd, exe_dir);
    client::app::run(config)
}
