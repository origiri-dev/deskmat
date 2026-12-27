//! Locks the session, when asked and before the machine sleeps.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use deskmat_services::power::Sleep;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::time::timeout;
use tracing::{info, warn};

use crate::programs;

const PROGRAM: &str = "deskmat-lock";
/// Less than what the machine waits for before it sleeps, which is 5 seconds.
const PATIENCE: Duration = Duration::from_secs(4);

/// Lock the session with the look of the configuration at `config`. It is
/// locked when this returns.
pub async fn lock(config: PathBuf) -> Result<()> {
    let program = programs::find(PROGRAM);
    let mut child = Command::new(&program)
        .arg("--config")
        .arg(config)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // What ends the shell must not end the lock.
        .process_group(0)
        .spawn()
        .with_context(|| format!("Failed to start {}", program.display()))?;
    let said = child
        .stdout
        .take()
        .context("It cannot tell when it is done")?;
    // Someone has to wait for it, or it stays a zombie after it ends.
    tokio::spawn(async move { child.wait().await });

    let mut said = BufReader::new(said).lines();
    match timeout(PATIENCE, said.next_line()).await {
        Ok(Ok(Some(_))) => {
            info!("The session is locked");
            Ok(())
        }
        Ok(_) => bail!("The session is not locked: {PROGRAM} ended"),
        Err(_) => bail!("The session is not locked yet"),
    }
}

/// Lock the session each time before the machine sleeps.
pub async fn run(config: PathBuf) {
    if let Err(error) = lock_before_sleep(config).await {
        warn!("The session is no longer locked before sleep: {error:#}");
    }
}

async fn lock_before_sleep(config: PathBuf) -> Result<()> {
    let mut sleep = Sleep::watch().await?;
    while sleep.is_coming().await? {
        if let Err(error) = lock(config.clone()).await {
            warn!("Before sleep: {error:#}");
        }
        sleep.allow();
    }
    Ok(())
}
