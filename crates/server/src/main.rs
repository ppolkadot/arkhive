use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use server::config::{Config, Secrets, load_dotenv};
use server::error::StartupError;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "arkhive-server", version, about)]
struct Cli {
    #[arg(long, value_name = "PATH", default_value = "config.json")]
    config: PathBuf,
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    match run(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<(), StartupError> {
    let config = Config::load(&cli.config)?;
    load_dotenv()?;
    let secrets = Secrets::from_env()?;
    server::serve(&config.server, secrets, shutdown_signal()).await
}

async fn shutdown_signal() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
