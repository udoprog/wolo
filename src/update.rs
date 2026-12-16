use because::Context;
use reinstallme::reinstall::{Check, Error, Event, Reporter, Update};

use crate::error::{Message, Result};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const NAME: &str = "wolo";
const REPO: &str = "udoprog/wolo";

pub(crate) async fn run() -> Result<()> {
    tokio::task::spawn_blocking(update)
        .await
        .context(Message::RunningUpdate)?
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
        Err(Error::Managed { exe }) => return Err(Message::Managed(exe).into()),
        Err(error) => return Err(error).context(Message::LookingUpRelease),
    };

    let latest = pending.latest().to_owned();
    pending.install().context(Message::InstallingRelease)?;
    println!("wolo updated from {VERSION} to {latest}");
    Ok(())
}
