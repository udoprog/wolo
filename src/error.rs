use std::io;
use std::num::ParseIntError;
use std::path::PathBuf;

use tokio::task::JoinError;

use crate::ping_loop::PingKind;

pub(crate) type Result<T, E = Error> = core::result::Result<T, E>;

#[derive(because::Error)]
pub(crate) struct Error {
    message: Message,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
pub(crate) enum Message {
    #[message("templates")]
    Templates,
    #[message("rendering template {0}")]
    RenderingTemplate(String),
    #[message("{0}")]
    Config(PathBuf),
    #[message("failed to read config file")]
    ReadingConfig,
    #[message("failed to parse config file")]
    ParsingConfig,
    #[message("Configuration had errors")]
    ConfigurationErrors,
    #[message("parsing bind address")]
    ParsingBindAddress,
    #[message("no addresses found for {0}")]
    NoAddresses(String),
    #[message("setting up listen fd")]
    ListenFd,
    #[message("parse {0}")]
    ParseEnv(&'static str),
    #[message("expected one socket, but {0} were passed")]
    TooManyListenFds(u32),
    #[message("set nonblocking")]
    SetNonblocking,
    #[message("converting to tcp listener")]
    ConvertingListener,
    #[message("binding to address")]
    BindingAddress,
    #[message("reading local address")]
    LocalAddress,
    #[message("hosts")]
    Hosts,
    #[message("server")]
    Server,
    #[message("pinger")]
    Pinger,
    #[message("creating {0} pinger")]
    CreatingPinger(PingKind),
    #[message("receiving ping response")]
    ReceivingPing,
    #[message("reading response payload")]
    ReadingPayload,
    #[message("domain task panicked")]
    DomainTask,
    #[message("domain lookup failed")]
    DomainLookup,
    #[message("binding broadcast socket")]
    BindingBroadcastSocket,
    #[message("building redirect")]
    BuildingRedirect,
    #[message("sending wake-on-lan packet")]
    SendingWakePacket,
    #[message("reading {0}")]
    Reading(PathBuf),
    #[message("Running the update")]
    RunningUpdate,
    #[message(
        "{0} is managed by the system package manager, update it with `sudo dnf upgrade wolo` instead"
    )]
    Managed(PathBuf),
    #[message("Looking up the latest release")]
    LookingUpRelease,
    #[message("Installing the latest release")]
    InstallingRelease,
}

#[derive(Debug, because::Source)]
enum Source {
    Error(Error),
    Io(io::Error),
    Join(JoinError),
    ParseInt(ParseIntError),
    Toml(toml::de::Error),
    Template(minijinja::Error),
    Http(axum::http::Error),
    Icmp(lib::Error),
    Update(reinstallme::reinstall::Error),
}
