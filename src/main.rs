//! [<img alt="github" src="https://img.shields.io/badge/github-udoprog/wolo-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/wolo)
//! [<img alt="site" src="https://img.shields.io/badge/site-wolo-e78ac3?style=for-the-badge" height="20">](https://udoprog.github.io/wolo/)
//! [<img alt="chat on discord" src="https://img.shields.io/discord/558644981137670144.svg?logo=discord&style=flat-square" height="20">](https://discord.gg/v5AeNkT)
//!
//! **wolo** is a small web service for Linux that checks which machines on your
//! local network are reachable and lets you wake sleeping ones from your browser
//! (Wake-on-LAN). It reads the `/etc/hosts` and `/etc/ethers` files you already
//! maintain, giving you a status page for your network with no database and no
//! agent to install on other devices.
//!
//! See the [project site](https://udoprog.github.io/wolo/) for an overview and
//! screenshots.
//!
//! * **No root needed.** Pings hosts over IPv4 and IPv6 using unprivileged ICMP
//!   sockets.
//! * **Uses what you have.** Reads hostnames from `/etc/hosts` and hardware
//!   (MAC) addresses from `/etc/ethers`, reloading them automatically when they
//!   change.
//! * **Works without JavaScript.** Plain HTML pages work on phones, desktops,
//!   and text-only browsers like Lynx; optional JavaScript adds live refresh
//!   and click-to-copy buttons.
//! * **Simple Markdown home page.** Build the root page from a plain Markdown
//!   file and edit it while wolo is running.
//!
//! <table>
//! <tr>
//! <td valign="top"><img alt="Default Landing Page" src="https://github.com/udoprog/wolo/blob/main/gfx/home.png?raw=true" /></td>
//! <td valign="top"><img alt="Network Page" src="https://github.com/udoprog/wolo/blob/main/gfx/network.png?raw=true" /></td>
//! <td valign="top"><img alt="Network Page in lynx" src="https://github.com/udoprog/wolo/blob/main/gfx/lynx.png?raw=true" /></td>
//! </tr>
//! </table>
//!
//! <br>
//!
//! ## Getting started
//!
//! On Linux (`x86_64`), install the latest release:
//!
//! ```sh
//! curl -fsSL https://udoprog.github.io/wolo/install.sh | sh
//! ```
//!
//! On Fedora, install the RPM (which includes a systemd service unit) from the
//! [GitHub releases](https://github.com/udoprog/wolo/releases) instead.
//!
//! Populate `/etc/hosts` (`man hosts`) with hostnames and `/etc/ethers`
//! (`man ethers`) with MAC addresses, then run:
//!
//! ```sh
//! wolo --bind 127.0.0.1:3000 --home home.md
//! ```
//!
//! The `home.md` file populates the root page; see [Landing Page](#landing-page)
//! below. Open `/network` to see the ping status of every host and wake those
//! with a configured MAC address.
//!
//! Pinging without root needs the group of the user running wolo to be within the
//! `net.ipv4.ping_group_range` sysctl, which systemd-based distributions set to
//! include everyone. If it is not, wolo exits with an error.
//!
//! The systemd service in the RPM runs as an unprivileged user of its own, not
//! as root, so the files it serves and its configuration must be readable by
//! everyone. For files under `/home`, every directory on the way must be
//! accessible to everyone as well.
//!
//! <br>
//!
//! ## Updating
//!
//! A wolo installed with `install.sh` updates itself to the latest release in
//! place:
//!
//! ```sh
//! wolo update
//! ```
//!
//! An RPM install refuses this; update it with `sudo dnf upgrade wolo` instead.
//!
//! <br>
//!
//! ## Configuration
//!
//! wolo reads configuration from several sources:
//!
//! * By default it reads `/etc/hosts` for hostnames to monitor. Both the listed
//!   addresses and those the names resolve to are pinged. Pass `--hosts <path>`
//!   (repeatable) to use other hosts files instead.
//! * By default it reads `/etc/ethers` to pair hostnames with MAC addresses.
//!   Pass `--ethers <path>` (repeatable) to use other ethers files instead.
//! * By default it reads `/etc/wolo/config.toml` if present. Pass
//!   `--config <path>` (repeatable) to load other TOML configuration files
//!   instead, which must exist.
//!
//! Configuration files use TOML in this format:
//!
//! ```toml
//! # Address and port to listen on (IPv4 or IPv6).
//! bind = "localhost:3000"
//!
//! # Directories with Mokuro volumes to serve, see below.
//! mokuro = ["/srv/manga"]
//!
//! # Per-host configuration (keyed by hostname).
//! [hosts."example.com"]
//! # MAC addresses associated with this host.
//! macs = ["00:11:22:33:44:55"]
//! # If set, only this name is displayed in the network view for this host.
//! preferred_name = "example"
//! # Whether to hide and skip this host.
//! #
//! # Additional hosts to ignore can also be passed with `--ignore-host`.
//! ignore = false
//!
//! # Or list hostnames directly without per-host options:
//! # hosts = ["example.com", "another.example.com"]
//! ```
//!
//! <br>
//!
//! #### Landing Page
//!
//! The root page is read from `/etc/wolo/home.md` by default, or from paths
//! given via the `home` config key or `--home` CLI option (falling back to a
//! built-in default page if none exist). The file is re-read on each request,
//! so edits appear on refresh without restarting wolo.
//!
//! ```md
//! # wolo
//!
//! This is the landing page for your wolo installation. Edit it and pass its
//! path with --home.
//!
//! * [Network](/network)
//! * [GitHub](https://github.com/udoprog/wolo)
//! ```
//!
//! Arbitrary Markdown is not supported: `#` lines set the page title,
//! `* [Label](url)` lines add links, and other lines are shown as plain text.
//!
//! <br>
//!
//! #### Mokuro
//!
//! wolo can serve manga processed with
//! [Mokuro](https://github.com/kha-white/mokuro), which makes the text in it
//! selectable. Pass the directory holding your series with the `mokuro` config
//! key or `--mokuro <path>` (repeatable), and open `/mokuro` to browse it.
//!
//! Each series is a directory, with an HTML file and a directory of images for
//! every volume:
//!
//! ```text
//! /srv/manga/My Series/Vol. 1.html
//! /srv/manga/My Series/Vol. 1/001.jpg
//! ```

#![allow(clippy::drain_collect)]

use core::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::env;
use std::error::Error as _;
use std::ffi::OsStr;
use std::iter;
use std::net::ToSocketAddrs;
use std::os::fd::{FromRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use because::Context;
use clap::{Parser, Subcommand};
use terrarium::Filesystem;
use tokio::net::TcpListener;
use tokio::task;

use crate::config::{Config, Missing};
use crate::error::{Message, Result};
use crate::utils::Templates;

mod config;
mod embed;
mod error;
mod home;
mod host_name_cache;
mod hosts;
mod mokuro;
mod network;
mod ping_loop;
mod showcase;
mod update;
mod utils;
mod wake_on_lan;

const DEFAULT_CONFIG: &str = "/etc/wolo/config.toml";
const DEFAULT_BIND: SocketAddr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 3000));

/// Path to load links from.
#[derive(Clone)]
pub struct S {
    home: home::Home,
    templates: Templates,
}

pub struct StaticFile(Uri);

impl IntoResponse for StaticFile {
    fn into_response(self) -> Response {
        let path = self.0.path().trim_start_matches('/');

        match embed::get(path) {
            Some(content) => {
                let mime = mime_guess::from_path(path).first_or_octet_stream();
                ([(header::CONTENT_TYPE, mime.as_ref())], content.data).into_response()
            }
            None => (StatusCode::NOT_FOUND, "404 Not Found").into_response(),
        }
    }
}

#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Opts {
    /// Path to load configuration files from. By default this is
    /// `/etc/wolo/config.toml`, if it exists.
    #[clap(long)]
    config: Vec<PathBuf>,
    /// Address and port to bind the server to. Defaults to `127.0.0.1:3000`.
    #[clap(long)]
    bind: Option<String>,
    /// Paths to load landing page configuration from.
    #[clap(long, default_value = "/etc/wolo/home.md")]
    home: Vec<PathBuf>,
    /// Paths to load Mokuro files from.
    #[clap(long)]
    mokuro: Vec<PathBuf>,
    /// Path to load an ethers file from. By default this is `/etc/ethers`.
    ///
    /// The files specified in here will be monitored for changes and reloaded
    /// if needed.
    #[clap(long, default_value = "/etc/ethers")]
    ethers: Vec<PathBuf>,
    /// Path to load hosts files from. By default this is `/etc/hosts`.
    ///
    /// Both the addresses listed for a host and those its names resolve to are
    /// pinged.
    ///
    /// The files specified in here will be monitored for changes and reloaded
    /// if needed.
    #[clap(long, default_value = "/etc/hosts")]
    hosts: Vec<PathBuf>,
    /// Specify hosts to ignore.
    ///
    /// This will ensure that the host is ignored even if it's part of
    /// configuration.
    #[clap(long)]
    ignore_host: Vec<String>,
    /// Replaces real hostnames, macs, and ips with fake ones for demonstration.
    #[clap(long)]
    showcase: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Update wolo to the latest release on GitHub.
    Update,
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt::init();

    let opts = match Opts::try_parse() {
        Ok(opts) => opts,
        Err(error) => {
            // The output might be a closed pipe, which leaves nowhere to report it.
            _ = error.print();
            return ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(2));
        }
    };

    if let Err(err) = inner(opts).await {
        tracing::error!("Error: {err}");

        for e in iter::successors(err.source(), |&e| e.source()) {
            tracing::error!("Caused by: {e}");
        }

        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

async fn inner(opts: Opts) -> Result<()> {
    let templates = crate::utils::load_templates().context(Message::Templates)?;

    if let Some(Command::Update) = opts.command {
        return update::run().await;
    }

    #[allow(
        clippy::disallowed_types,
        reason = "the one filesystem, handed to everything else"
    )]
    let fs = Filesystem::from(terrarium::Real::new());

    let mut config = Config::default();

    let mut has_errors = false;

    let config_paths = if opts.config.is_empty() {
        vec![(Path::new(DEFAULT_CONFIG), Missing::Ignore)]
    } else {
        opts.config
            .iter()
            .map(|path| (path.as_path(), Missing::Error))
            .collect()
    };

    for (path, missing) in config_paths {
        let d = config::Diagnostics::new();

        config
            .add_from_path(&fs, path, missing, &d)
            .with_context(|| Message::Config(path.to_owned()))?;

        for error in d.into_errors() {
            tracing::error!("{}: {error}", path.display());
            has_errors = true;
        }
    }

    for host in &opts.ignore_host {
        config.ignore_host(host);
    }

    if has_errors {
        return Err(Message::ConfigurationErrors.into());
    }

    let bind = match opts.bind.as_deref().or(config.bind.as_deref()) {
        Some(s) => s
            .to_socket_addrs()
            .context(Message::ParsingBindAddress)?
            .next()
            .with_context(|| Message::NoAddresses(s.to_owned()))
            .context(Message::ParsingBindAddress)?,
        None => DEFAULT_BIND,
    };

    for path in &opts.mokuro {
        config.push_mokuro_path(path);
    }

    let config = Arc::new(config);

    let showcase = showcase::new(opts.showcase);

    let mut hosts = hosts::State::builder();

    for path in &opts.ethers {
        hosts.add_ethers_path(path);
    }

    for path in &opts.hosts {
        hosts.add_hosts_path(path);
    }

    let mut homes = Vec::new();

    for path in &opts.home {
        homes.push(path.clone());
    }

    for path in &config.home {
        homes.push(path.clone());
    }

    let home = home::new(fs.clone(), homes);
    let hosts = hosts.build();
    let hosts_handle = tokio::spawn(hosts::spawn(fs.clone(), hosts.clone(), config.clone()));

    let ping_state = ping_loop::State::new();
    let pinger_handle = task::spawn(ping_loop::new(ping_state.clone(), hosts.clone()));

    let state = S {
        home: home.clone(),
        templates: templates.clone(),
    };

    let network = network::router(
        ping_state,
        "/network",
        templates.clone(),
        hosts.clone(),
        showcase,
        home,
    )
    .await?;

    let mokuro = mokuro::router(fs, templates, config);

    // build our application with a route
    let app = Router::new()
        .route("/", get(root))
        .with_state(state)
        .nest("/network", network)
        .nest("/mokuro", mokuro)
        .fallback(get(static_handler));

    let listener = if let Some(listener) = try_listener_from_env().context(Message::ListenFd)? {
        tracing::info!("Received socket through LISTEN_FDS");
        listener
    } else {
        let listener = TcpListener::bind(&bind)
            .await
            .context(Message::BindingAddress)?;

        let addr = listener.local_addr().context(Message::LocalAddress)?;
        tracing::info!("Listening on http://{addr}");
        listener
    };

    tokio::select! {
        result = pinger_handle => {
            result.context(Message::Pinger)?.context(Message::Pinger)?;
            tracing::info!("pinger task exited");
        }
        result = hosts_handle => {
            result.context(Message::Hosts)?;
            tracing::info!("hosts task exited");
        }
        result = axum::serve(listener, app) => {
            result.context(Message::Server)?;
            tracing::warn!("server exited");
        }
    }

    Ok(())
}

/// Take over the listening socket passed by systemd, if there is one.
fn try_listener_from_env() -> Result<Option<TcpListener>> {
    let listen_pid = env::var_os("LISTEN_PID");
    let listen_fds = env::var_os("LISTEN_FDS");

    let fd = listen_fd(
        listen_pid.as_deref().map(OsStr::to_string_lossy).as_deref(),
        listen_fds.as_deref().map(OsStr::to_string_lossy).as_deref(),
        process::id(),
    )?;

    let Some(fd) = fd else {
        return Ok(None);
    };

    // SAFETY: `LISTEN_PID` names this process, so the service manager opened
    // this descriptor for it. Nothing else in the process uses it, and this is
    // only called once, so the listener is its sole owner.
    let listener = unsafe { std::net::TcpListener::from_raw_fd(fd) };
    listener
        .set_nonblocking(true)
        .context(Message::SetNonblocking)?;
    let listener = TcpListener::from_std(listener).context(Message::ConvertingListener)?;
    Ok(Some(listener))
}

/// Choose the descriptor to listen on from the values of `LISTEN_PID` and
/// `LISTEN_FDS`, as described in `sd_listen_fds(3)`.
///
/// `LISTEN_FDS` is the number of descriptors passed, the first of which is
/// always 3. They are only meant for the process named by `LISTEN_PID`, since
/// child processes inherit the variables.
fn listen_fd(
    listen_pid: Option<&str>,
    listen_fds: Option<&str>,
    pid: u32,
) -> Result<Option<RawFd>> {
    const LISTEN_FDS_START: RawFd = 3;

    let (Some(listen_pid), Some(listen_fds)) = (listen_pid, listen_fds) else {
        return Ok(None);
    };

    let listen_pid = listen_pid
        .parse::<u32>()
        .context(Message::ParseEnv("LISTEN_PID"))?;

    if listen_pid != pid {
        return Ok(None);
    }

    let count = listen_fds
        .parse::<u32>()
        .context(Message::ParseEnv("LISTEN_FDS"))?;

    match count {
        0 => Ok(None),
        1 => Ok(Some(LISTEN_FDS_START)),
        count => Err(Message::TooManyListenFds(count).into()),
    }
}

// Make our own error that wraps `error::Error`.
struct Error {
    kind: ErrorKind,
}

impl Error {
    fn not_found() -> Self {
        Self {
            kind: ErrorKind::NotFound,
        }
    }
}

enum ErrorKind {
    NotFound,
    Other(error::Error),
}

impl From<error::Error> for Error {
    fn from(err: error::Error) -> Self {
        Self {
            kind: ErrorKind::Other(err),
        }
    }
}

// Tell axum how to convert `Error` into a response.
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self.kind {
            ErrorKind::NotFound => (StatusCode::NOT_FOUND, "404 Not Found").into_response(),
            ErrorKind::Other(err) => {
                // Only respond with the cause, since messages can name local paths.
                let body = match err.source() {
                    Some(cause) => format!("Something went wrong: {cause}"),
                    None => format!("Something went wrong: {err}"),
                };

                (StatusCode::INTERNAL_SERVER_ERROR, body).into_response()
            }
        }
    }
}

// basic handler that responds with a static string
async fn root(
    State(S {
        home, templates, ..
    }): State<S>,
) -> Result<Html<String>, Error> {
    let home = home.build().await;
    let o = templates.render("home.html", &home)?;
    Ok(Html(o))
}

async fn static_handler(uri: Uri) -> impl IntoResponse {
    StaticFile(uri)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_fd_starts_at_three() {
        assert_eq!(listen_fd(Some("42"), Some("1"), 42).unwrap(), Some(3));
    }

    #[test]
    fn listen_fd_without_sockets() {
        assert_eq!(listen_fd(None, None, 42).unwrap(), None);
        assert_eq!(listen_fd(Some("42"), None, 42).unwrap(), None);
        assert_eq!(listen_fd(Some("42"), Some("0"), 42).unwrap(), None);
    }

    #[test]
    fn listen_fd_for_another_process() {
        assert_eq!(listen_fd(None, Some("1"), 42).unwrap(), None);
        assert_eq!(listen_fd(Some("41"), Some("1"), 42).unwrap(), None);
        assert_eq!(listen_fd(Some("41"), Some("2"), 42).unwrap(), None);
    }

    #[test]
    fn listen_fd_refuses_several_sockets() {
        let error = listen_fd(Some("42"), Some("2"), 42).unwrap_err();
        assert_eq!(error.to_string(), "expected one socket, but 2 were passed");
    }

    #[test]
    fn listen_fd_refuses_bad_values() {
        let error = listen_fd(Some("self"), Some("1"), 42).unwrap_err();
        assert_eq!(error.to_string(), "parse LISTEN_PID");

        let error = listen_fd(Some("42"), Some("-1"), 42).unwrap_err();
        assert_eq!(error.to_string(), "parse LISTEN_FDS");
    }

    #[test]
    fn bad_arguments_exit_with_failure() {
        let error = Opts::try_parse_from(["wolo", "--nope"]).err().unwrap();
        assert!(error.use_stderr());
        assert_eq!(error.exit_code(), 2);

        let error = Opts::try_parse_from(["wolo", "--help"]).err().unwrap();
        assert!(!error.use_stderr());
        assert_eq!(error.exit_code(), 0);
    }
}
