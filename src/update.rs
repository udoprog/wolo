use anyhow::{Context, Result, bail};
use reinstallme::reinstall::{Check, Error, Event, Reporter, Update};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const NAME: &str = "wolo";
const REPO: &str = "udoprog/wolo";

pub(crate) async fn run() -> Result<()> {
    tokio::task::spawn_blocking(update)
        .await
        .context("Running the update")?
}

fn update() -> Result<()> {
    let reporter = Reporter::new(|event| {
        if let Event::Downloading { name, version, .. } = event {
            println!("Downloading {name} {version}");
        }
    });

    let update = Update::new(NAME, REPO, VERSION).reporter(reporter);

    let pending = match update.check() {
        Ok(Check::Available(pending)) => pending,
        Ok(Check::UpToDate { .. }) => {
            println!("wolo {VERSION} is up to date");
            return Ok(());
        }
        Err(Error::Managed { exe }) => bail!(
            "{} is managed by the system package manager, update it with `sudo dnf upgrade wolo` instead",
            exe.display()
        ),
        Err(error) => return Err(error).context("Looking up the latest release"),
    };

    let latest = pending.latest().to_owned();
    pending.install().context("Installing the latest release")?;
    println!("wolo updated from {VERSION} to {latest}");
    Ok(())
}
