use core::fmt;
use core::net::IpAddr;
use core::time::Duration;

use std::sync::Arc;

use axum::Router;
use axum::extract::{OriginalUri, Query, State};
use axum::http::Uri;
use axum::http::uri::Builder;
use axum::response::{Html, Redirect};
use axum::routing::{get, post};
use axum_extra::extract::Form;
use because::Context;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use uuid::Uuid;

use crate::embed::Base64;
use crate::error::{Message, Result};
use crate::hosts;
use crate::ping_loop;
use crate::showcase;
use crate::utils::Templates;
use crate::wake_on_lan::{BroadcastSocket, MagicPacket};
use crate::{Error, home};

struct S {
    prefix: &'static str,
    ping_state: ping_loop::State,
    templates: Templates,
    hosts: hosts::State,
    showcase: showcase::Helper,
    home: home::Home,
    socket: BroadcastSocket,
}

pub(super) async fn router(
    ping_state: ping_loop::State,
    prefix: &'static str,
    templates: Templates,
    hosts: hosts::State,
    showcase: showcase::Helper,
    home: home::Home,
) -> Result<Router> {
    let socket = BroadcastSocket::bind()
        .await
        .context(Message::BindingBroadcastSocket)?;

    let router = Router::new()
        .route("/", get(entry))
        .route("/wake", post(wake))
        .with_state(Arc::new(S {
            ping_state,
            prefix,
            templates,
            hosts,
            showcase,
            home,
            socket,
        }));

    Ok(router)
}

#[derive(Deserialize)]
struct Network {
    #[serde(default)]
    woke: Option<Uuid>,
    #[serde(default)]
    error: Option<String>,
}

// basic handler that responds with a static string
async fn entry(
    State(state): State<Arc<S>>,
    Query(query): Query<Network>,
) -> Result<Html<String>, Error> {
    let S {
        prefix,
        ref templates,
        ref hosts,
        ref ping_state,
        ref showcase,
        ref home,
        ..
    } = *state;

    #[derive(Serialize)]
    struct PingError {
        error: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        host: Option<String>,
        age: String,
    }

    #[derive(Serialize)]
    struct PingResult {
        class: &'static str,
        kind: String,
        outcome: String,
        code: Option<String>,
        sequence: u16,
        target: IpAddr,
        source: IpAddr,
        dest: IpAddr,
        rtt: String,
        age: String,
        checksum: u16,
        expected_checksum: u16,
    }

    #[derive(Serialize)]
    struct Pending {
        errors: Vec<PingError>,
        results: Vec<PingResult>,
    }

    #[derive(Serialize)]
    struct Host {
        id: Uuid,
        just_woke: bool,
        names: Vec<String>,
        mac: Vec<String>,
        pending: Option<Pending>,
    }

    #[derive(Serialize)]
    struct Context {
        hash: Base64,
        title: String,
        prefix: &'static str,
        hosts: Vec<Host>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<&'static str>,
    }

    let home = home.build().await;
    let mut showcase = showcase.lock().await;

    let hosts = hosts.hosts().await;
    let pinged = ping_state.pinged.lock().await;

    let mut context = Context {
        hash: crate::embed::hash(),
        title: home.title.into_owned(),
        prefix,
        hosts: Vec::new(),
        error: match query.error.as_deref() {
            Some("unknown-host") => Some("Unknown host specified"),
            _ => None,
        },
    };

    let now = Instant::now();

    for host in hosts.iter() {
        let pending = match pinged.get(&host.id) {
            Some(pending) => {
                let mut errors = Vec::with_capacity(pending.errors.len());

                for e in &pending.errors {
                    errors.push(PingError {
                        error: e.error.clone(),
                        address: e.kind.as_address().map(|a| showcase.ip(a).to_string()),
                        host: e.kind.as_host().map(|n| showcase.host_name(host.id, n)),
                        age: duration(now.duration_since(e.sampled)).to_string(),
                    });
                }

                let mut results = Vec::with_capacity(pending.results.len());

                for r in &pending.results {
                    let code = match r.outcome {
                        lib::Outcome::V4(lib::icmp::v4::Type::UNREACHABLE) => {
                            let code = lib::icmp::v4::UnreachableCode::new(r.code);
                            Some(code.to_string())
                        }
                        lib::Outcome::V6(lib::icmp::v6::Type::UNREACHABLE) => {
                            let code = lib::icmp::v6::Unreachable::new(r.code);
                            Some(code.to_string())
                        }
                        _ => {
                            if r.code != 0 {
                                Some(r.code.to_string())
                            } else {
                                None
                            }
                        }
                    };

                    results.push(PingResult {
                        class: if r.outcome.is_echo_reply() {
                            "success"
                        } else {
                            "error"
                        },
                        kind: r.kind.to_string(),
                        outcome: r.outcome.to_string(),
                        sequence: r.sequence,
                        code,
                        target: showcase.ip(r.target),
                        source: showcase.ip(r.source),
                        dest: showcase.ip(r.dest),
                        rtt: duration(r.rtt).to_string(),
                        age: duration(now.duration_since(r.sampled)).to_string(),
                        checksum: r.checksum,
                        expected_checksum: r.expected_checksum,
                    });
                }

                Some(Pending { errors, results })
            }
            None => None,
        };

        let just_woke = query.woke.map(|id| id == host.id).unwrap_or_default();

        context.hosts.push(Host {
            id: host.id,
            just_woke,
            names: host
                .names()
                .map(|n| showcase.host_name(host.id, n))
                .collect(),
            mac: host
                .macs
                .iter()
                .map(|m| showcase.mac(*m).to_string())
                .collect(),
            pending,
        });
    }

    let o = templates.render("network.html", context)?;
    Ok(Html(o))
}

fn duration(d: Duration) -> impl fmt::Display {
    struct D(Duration);

    impl fmt::Display for D {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let mut secs = self.0.as_secs();

            if secs >= 86400 {
                write!(f, "{}d", secs / 86400)?;
                secs %= 86400;
            }

            if secs >= 3600 {
                write!(f, "{}H", secs / 3600)?;
                secs %= 3600;
            }

            if secs >= 60 {
                write!(f, "{}m", secs / 60)?;
                secs %= 60;
            }

            if secs > 0 {
                write!(f, "{}s", secs)?;
            }

            if self.0.as_secs() > 0 {
                return Ok(());
            }

            let nanos = self.0.subsec_nanos();

            if nanos >= 1_000_000 {
                let millis = nanos / 1_000_000;
                return write!(f, "{millis}ms");
            }

            let micros = nanos / 1_000;
            write!(f, "{micros}µs")
        }
    }

    D(d)
}

#[derive(Deserialize)]
struct Wake {
    host: Uuid,
}

async fn wake(
    State(state): State<Arc<S>>,
    OriginalUri(uri): OriginalUri,
    Form(wake): Form<Wake>,
) -> Result<Redirect, Error> {
    let S {
        prefix,
        ref hosts,
        ref socket,
        ..
    } = *state;

    let hosts = hosts.hosts().await;

    let Some(host) = hosts.iter().find(|h| h.id == wake.host) else {
        let uri = page_uri(uri, prefix, "error=unknown-host")?;
        return Ok(Redirect::to(&uri.to_string()));
    };

    let uri = page_uri(uri, prefix, &format!("woke={}", host.id))?;

    for mac in &host.macs {
        let packet = MagicPacket::new(*mac);
        socket
            .send(&packet)
            .await
            .context(Message::SendingWakePacket)?;
    }

    let redirect = format!("{uri}#host-{}", host.id);
    let redirect = Redirect::to(&redirect);
    Ok(redirect)
}

fn page_uri(uri: Uri, prefix: &str, query: &str) -> Result<Uri> {
    Builder::from(uri)
        .path_and_query(format!("{prefix}?{query}"))
        .build()
        .context(Message::BuildingRedirect)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use axum::http::header::LOCATION;
    use axum::response::IntoResponse;

    use super::*;

    async fn wake_location(hosts: Vec<hosts::Host>, host: Uuid) -> String {
        let state = S {
            prefix: "/network",
            ping_state: ping_loop::State::new(),
            templates: crate::utils::load_templates().unwrap(),
            hosts: hosts::State::with_hosts(hosts),
            showcase: showcase::new(false),
            home: home::new(terrarium::Memory::new().into(), Vec::new()),
            socket: BroadcastSocket::bind().await.unwrap(),
        };

        let uri = OriginalUri(Uri::from_static("/network/wake"));

        let Ok(redirect) = wake(State(Arc::new(state)), uri, Form(Wake { host })).await else {
            panic!("expected a redirect");
        };

        let response = redirect.into_response();
        let location = response.headers().get(LOCATION).unwrap();
        location.to_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn waking_an_unknown_host_redirects_to_the_page() {
        let location = wake_location(Vec::new(), Uuid::from_u128(1)).await;
        assert_eq!(location, "/network?error=unknown-host");
    }

    #[tokio::test]
    async fn waking_a_known_host_redirects_to_its_entry() {
        let id = Uuid::from_u128(1);

        // Without a MAC address, no packet is sent.
        let host = hosts::Host {
            id,
            names: BTreeSet::from(["example".to_owned()]),
            macs: BTreeSet::new(),
            addresses: BTreeSet::new(),
            preferred_name: None,
            ignore: false,
        };

        let location = wake_location(vec![host], id).await;
        assert_eq!(location, format!("/network?woke={id}#host-{id}"));
    }

    #[test]
    fn durations_below_a_second_use_one_unit() {
        let micros = |n| duration(Duration::from_micros(n)).to_string();
        assert_eq!(micros(0), "0µs");
        assert_eq!(micros(999), "999µs");
        assert_eq!(micros(1_000), "1ms");
        assert_eq!(micros(999_999), "999ms");
        assert_eq!(micros(1_500_000), "1s");
    }

    #[test]
    fn durations_leave_out_units_which_are_zero() {
        let secs = |n| duration(Duration::from_secs(n)).to_string();
        assert_eq!(secs(59), "59s");
        assert_eq!(secs(60), "1m");
        assert_eq!(secs(61), "1m1s");
        assert_eq!(secs(3_600), "1H");
        assert_eq!(secs(3_601), "1H1s");
        assert_eq!(secs(86_400), "1d");
        assert_eq!(secs(2 * 86_400 + 3 * 3_600 + 4 * 60 + 5), "2d3H4m5s");
        assert_eq!(duration(Duration::from_millis(60_500)).to_string(), "1m");
    }
}
