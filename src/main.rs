//! [<img alt="github" src="https://img.shields.io/badge/github-udoprog/wolo-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/wolo)
//! [<img alt="site" src="https://img.shields.io/badge/site-wolo-e78ac3?style=for-the-badge" height="20">](https://udoprog.github.io/wolo/)
//! [<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-wolo-66c2a5?style=for-the-badge&logoColor=white&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">](https://docs.rs/wolo)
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
//! * By default it reads `/etc/hosts` for hostnames to monitor. Pass
//!   `--hosts <path>` (repeatable) to use other hosts files instead.
//! * By default it reads `/etc/ethers` to pair hostnames with MAC addresses.
//!   Pass `--ethers <path>` (repeatable) to use other ethers files instead.
//! * By default it reads `/etc/wolo/config.toml` if present. Pass
//!   `--config <path>` (repeatable) to load other optional TOML configuration
//!   files.
//!
//! Configuration files use TOML in this format:
//!
//! ```toml
//! # Address and port to listen on (IPv4 or IPv6).
//! bind = "localhost:3000"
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

#![allow(clippy::drain_collect)]

use core::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::env;
use std::error::Error as _;
use std::iter;
use std::net::ToSocketAddrs;
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use because::Context;
use clap::{Parser, Subcommand};
use tokio::net::TcpListener;
use tokio::task;

use crate::config::Config;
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
    /// Path to load configuration files from.
    #[clap(long, default_value = "/etc/wolo/config.toml")]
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

    if let Err(err) = inner().await {
        tracing::error!("Error: {err}");

        for e in iter::successors(err.source(), |&e| e.source()) {
            tracing::error!("Caused by: {e}");
        }

        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

async fn inner() -> Result<()> {
    let templates = crate::utils::load_templates().context(Message::Templates)?;

    let opts = match Opts::try_parse() {
        Ok(opts) => opts,
        Err(error) => {
            print!("{error}");
            return Ok(());
        }
    };

    if let Some(Command::Update) = opts.command {
        return update::run().await;
    }

    let mut config = Config::default();

    let mut has_errors = false;

    for path in &opts.config {
        let d = config::Diagnostics::new();

        config
            .add_from_path(path, &d)
            .with_context(|| Message::Config(path.clone()))?;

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

    let home = home::new(homes);
    let hosts = hosts.build();
    let hosts_handle = tokio::spawn(hosts::spawn(hosts.clone(), config.clone()));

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

    let mokuro = mokuro::router(templates, config);

    // build our application with a route
    let app = Router::new()
        .route("/", get(root))
        .with_state(state)
        .nest("/network", network)
        .nest("/mokuro", mokuro)
        .fallback(get(static_handler));

    let listener =
        if let Some(listener) = try_listener_from_env("LISTEN_FDS").context(Message::ListenFd)? {
            tracing::info!("received socket through LISTEN_FDS");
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

#[cfg(not(unix))]
fn try_listen_fds() -> Result<Option<TcpListener>> {
    Ok(None)
}

#[cfg(unix)]
fn try_listener_from_env(env: &'static str) -> Result<Option<TcpListener>> {
    let Ok(listen_fds) = env::var(env) else {
        return Ok(None);
    };

    let listen_fd: i32 = listen_fds.parse().with_context(|| Message::ParseEnv(env))?;

    if listen_fd < 1 {
        return Ok(None);
    }

    // NB: This is currently broken since what's passed in is a single connected
    // peer, not a listening socket.
    let listener = unsafe { std::net::TcpListener::from_raw_fd(listen_fd) };
    listener
        .set_nonblocking(true)
        .context(Message::SetNonblocking)?;
    let listener = TcpListener::from_std(listener).context(Message::ConvertingListener)?;
    Ok(Some(listener))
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
