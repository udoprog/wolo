use wasm_bindgen_futures::{JsFuture, spawn_local};
use yew::prelude::*;

use sockel::{
    Button, ButtonVariant, Card, CardGrid, Cluster, CodeSnippet, Gap, GridSize, Inset, SectionHead,
    Stack,
};

use crate::{GITHUB, class, github_logo};

const INSTALL: &str = "curl -fsSL https://udoprog.github.io/wolo/install.sh | sh";
const FROM_SOURCE: &str = "cargo install --locked --git https://github.com/udoprog/wolo";
const RUN_CMD: &str = "wolo --bind 127.0.0.1:3000 --home home.md";

const FEATURES: &[(&str, &str)] = &[
    (
        "Uses your existing host files",
        "Reads hostnames from /etc/hosts and hardware (MAC) addresses from /etc/ethers, plus an optional TOML config file. Edits to hosts and ethers files are picked up automatically while wolo runs.",
    ),
    (
        "Continuous ping monitoring",
        "Pings each machine over IPv4 and IPv6 (ICMP) using unprivileged sockets, so wolo does not need root access. The /network page shows whether each host responds, its round-trip time, and any errors.",
    ),
    (
        "Wake-on-LAN from the browser",
        "Any host with a known MAC address gets a Wake button on /network. Clicking it broadcasts a Wake-on-LAN packet on the local network to power on or wake that machine.",
    ),
    (
        "Works without JavaScript",
        "Every page is plain HTML that works on phones, desktops, and text-only browsers like Lynx. JavaScript is optional and only adds live refresh and click-to-copy buttons.",
    ),
    (
        "Simple Markdown home page",
        "The root page is built from a Markdown file with a title, short note, and list of links to your local services. Edit the file while wolo runs and refresh to see changes.",
    ),
    (
        "Single binary for Linux",
        "Written in Rust with its HTML templates and stylesheets built into one executable. Install it with the release script or as a Fedora RPM that includes a systemd service unit.",
    ),
];

struct Screenshot {
    title: &'static str,
    about: &'static str,
    src: &'static str,
    alt: &'static str,
}

const SCREENSHOTS: &[Screenshot] = &[
    Screenshot {
        title: "Landing page",
        about: "The root page, built from a Markdown file of text and links.",
        src: "gfx/home.png",
        alt: "Default wolo landing page showing a title, short description, and links to Network and GitHub",
    },
    Screenshot {
        title: "Network overview",
        about: "IPv4 and IPv6 ping results, round-trip times, and a Wake button for each host.",
        src: "gfx/network.png",
        alt: "wolo network overview page showing hosts with Wake buttons, MAC addresses, and ICMPv4 and ICMPv6 ping results",
    },
    Screenshot {
        title: "Works in Lynx",
        about: "The same network page in a terminal browser, with no JavaScript required.",
        src: "gfx/lynx.png",
        alt: "wolo network page rendered in the Lynx terminal browser",
    },
];

const CONFIG_TOML: &str = r#"# Address and port to listen on (IPv4 or IPv6).
bind = "localhost:3000"

# Per-host settings (keyed by hostname).
[hosts."example.com"]
macs = ["00:11:22:33:44:55"]
preferred_name = "example"
ignore = false

# Or list hostnames directly without per-host options:
# hosts = ["example.com", "another.example.com"]"#;

const HOME_MD: &str = r#"# wolo

This is the landing page for your wolo installation.
Edit it and pass its path with --home.

* [Network](/network)
* [GitHub](https://github.com/udoprog/wolo)"#;

#[function_component]
fn CopyButton(props: &CopyProps) -> Html {
    let label = use_state(|| "Copy");

    let onclick = {
        let label = label.clone();
        let text = props.text.clone();

        Callback::from(move |_: MouseEvent| {
            let Some(window) = web_sys::window() else {
                return;
            };

            let promise = window.navigator().clipboard().write_text(&text);
            let label = label.clone();

            spawn_local(async move {
                match JsFuture::from(promise).await {
                    Ok(_) => label.set("Copied"),
                    Err(_) => label.set("Press Ctrl+C"),
                }
            });
        })
    };

    html! {
        <Button {onclick}>{ *label }</Button>
    }
}

#[derive(Properties, PartialEq)]
struct CopyProps {
    text: AttrValue,
}

#[function_component]
pub fn Home() -> Html {
    html! {
        <main class={class::HOME}>
            <section class={class::HERO}>
                <Stack gap={Gap::Loose}>
                    <h1 class={class::HERO_TITLE}>{ "Monitor your local network and wake sleeping machines" }</h1>
                    <p class={class::LEAD}>
                        { "wolo is a small web service for Linux that checks which machines on \
                           your local network are reachable and lets you wake sleeping ones from \
                           your browser. It reads the host files you already keep on the system, \
                           with no database and no agent to install on other devices." }
                    </p>
                    <Cluster>
                        <Button variant={ButtonVariant::Primary} href="#install">{ "Install" }</Button>
                        <Button href="#config">{ "Configuration" }</Button>
                        <Button variant={ButtonVariant::Ghost} href={GITHUB} icon={github_logo()}>{ "GitHub" }</Button>
                    </Cluster>
                </Stack>
            </section>

            <section class={class::SECTION}>
                <Stack gap={Gap::Loose}>
                    <SectionHead title={html! { "How it works" }} />
                    <CardGrid size={GridSize::Wide}>
                        { for FEATURES.iter().map(|(title, text)| html! {
                            <Card tag="li" gap={Gap::Snug}>
                                <strong>{ *title }</strong>
                                <p class={class::MUTED}>{ *text }</p>
                            </Card>
                        }) }
                    </CardGrid>
                </Stack>
            </section>

            <section class={class::SECTION} id="screenshots">
                <Stack gap={Gap::Loose}>
                    <SectionHead title={html! { "Screenshots" }} />
                    <div class={class::SCREENSHOTS}>
                        { for SCREENSHOTS.iter().map(|shot| html! {
                            <Card gap={Gap::Tight} inset={Inset::Compact}>
                                <strong>{ shot.title }</strong>
                                <p class={class::MUTED}>{ shot.about }</p>
                                <img src={shot.src} alt={shot.alt} class={class::SCREENSHOT} />
                            </Card>
                        }) }
                    </div>
                </Stack>
            </section>

            <section class={class::SECTION} id="config">
                <Stack gap={Gap::Loose}>
                    <SectionHead title={html! { "Configuration" }} />
                    <p class={class::MUTED}>
                        { "By default, wolo reads " }<code>{ "/etc/hosts" }</code>
                        { " for hostnames and " }<code>{ "/etc/ethers" }</code>
                        { " for MAC addresses, and listens on " }
                        <code>{ "http://127.0.0.1:3000" }</code>
                        { ". Open " }<code>{ "/network" }</code>
                        { " for the host overview, or pass custom paths when starting wolo:" }
                    </p>
                    <Cluster nowrap=true class={class::COMMAND}>
                        <CodeSnippet code={RUN_CMD} class={classes!(class::TERMINAL, sockel::class::GROW)} />
                        <CopyButton text={RUN_CMD} />
                    </Cluster>
                    <div class={class::CONFIGS}>
                        <Card gap={Gap::Tight} inset={Inset::Compact}>
                            <strong>{ "wolo.toml" }</strong>
                            <p class={class::MUTED}>
                                { "Optional TOML file (defaults to " }
                                <code>{ "/etc/wolo/config.toml" }</code>
                                { ", or pass " }<code>{ "--config" }</code>
                                { ") for the bind address, extra hosts, MAC addresses, display names, or hosts to hide." }
                            </p>
                            <CodeSnippet code={CONFIG_TOML} class={class::TERMINAL} />
                        </Card>
                        <Card gap={Gap::Tight} inset={Inset::Compact}>
                            <strong>{ "home.md" }</strong>
                            <p class={class::MUTED}>
                                { "Optional Markdown file for the root page (defaults to " }
                                <code>{ "/etc/wolo/home.md" }</code>
                                { ", or pass " }<code>{ "--home" }</code>
                                { "). Supports a " }<code>{ "#" }</code>
                                { " title, plain text, and " }
                                <code>{ "* [Label](url)" }</code>
                                { " links; edits show up on refresh." }
                            </p>
                            <CodeSnippet code={HOME_MD} class={class::TERMINAL} />
                        </Card>
                    </div>
                </Stack>
            </section>

            <section class={class::SECTION} id="install">
                <Stack gap={Gap::Loose} flush=true>
                    <SectionHead title={html! { "Install" }} />
                    <p>
                        { "On Linux (x86_64), install the latest release into " }
                        <code>{ "~/.local/bin" }</code>
                        { ":" }
                    </p>
                    <Cluster nowrap=true class={class::COMMAND}>
                        <CodeSnippet code={INSTALL} class={classes!(class::TERMINAL, sockel::class::GROW)} />
                        <CopyButton text={INSTALL} />
                    </Cluster>
                    <p class={class::MUTED}>
                        { "Set " }<code>{ "WOLO_INSTALL_DIR" }</code>{ " to install elsewhere, or " }
                        <code>{ "WOLO_VERSION" }</code>
                        { " to pin a release tag. Update a script install later with " }
                        <code>{ "wolo update" }</code>
                        { ". Fedora RPM packages (with a systemd service unit) are on the " }
                        <a href={format!("{GITHUB}/releases")}>{ "releases" }</a>
                        { " page and update with " }
                        <code>{ "sudo dnf upgrade wolo" }</code>
                        { "." }
                    </p>
                    <p>{ "Or build from source on Linux with Cargo (Rust 1.100.1+):" }</p>
                    <Cluster nowrap=true class={class::COMMAND}>
                        <CodeSnippet code={FROM_SOURCE} class={classes!(class::TERMINAL, sockel::class::GROW)} />
                        <CopyButton text={FROM_SOURCE} />
                    </Cluster>
                </Stack>
            </section>
        </main>
    }
}
