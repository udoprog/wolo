use wasm_bindgen_futures::{JsFuture, spawn_local};
use yew::prelude::*;

use sockel::{
    Button, ButtonVariant, Card, CardGrid, Cluster, CodeSnippet, Gap, GridSize, Inset, SectionHead,
    Stack,
};

use crate::{GITHUB, class};

const INSTALL: &str = "curl -fsSL https://udoprog.github.io/wolo/install.sh | sh";
const FROM_SOURCE: &str = "cargo install --locked --git https://github.com/udoprog/wolo";
const RUN_CMD: &str = "wolo --bind 127.0.0.1:3000 --home home.md";

const FEATURES: &[(&str, &str)] = &[
    (
        "Wake-on-LAN built in",
        "Send magic Wake-on-LAN packets straight from the /network overview for any host with a configured MAC address.",
    ),
    (
        "ICMPv4 and ICMPv6 monitoring",
        "Continuously pings hosts on your local network and reports their live reachability and latency.",
    ),
    (
        "Reads /etc/hosts and /etc/ethers",
        "Picks up hostnames and MAC addresses from standard system files and reloads them automatically when they change.",
    ),
    (
        "Works without JavaScript",
        "Responsive layout that works cleanly on phones, desktops and even text-mode browsers like lynx.",
    ),
    (
        "Markdown landing page",
        "Point --home at a Markdown file to serve a custom local dashboard with links that reloads on the fly.",
    ),
    (
        "Single lightweight binary",
        "Written in Rust with embedded templates and static assets, ready to run as a systemd service or Fedora RPM.",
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
        about: "A clean home page rendered from a simple Markdown file.",
        src: "gfx/home.png",
        alt: "Default wolo landing page",
    },
    Screenshot {
        title: "Network overview",
        about: "Live host status with one-click Wake-on-LAN.",
        src: "gfx/network.png",
        alt: "wolo network overview page",
    },
    Screenshot {
        title: "Works in lynx",
        about: "Every page works in a basic browser without JavaScript.",
        src: "gfx/lynx.png",
        alt: "wolo network page rendered in lynx",
    },
];

const CONFIG_TOML: &str = r#"# Default socket address to bind to (IPv4 or IPv6).
bind = "localhost:3000"

# Simple list of hosts to monitor.
hosts = ["example.com", "another.example.com"]

# Detailed host configuration.
[hosts."example.com"]
macs = ["00:11:22:33:44:55"]
preferred_name = "example"
ignore = false"#;

const HOME_MD: &str = r#"# wolo

This is the landing page for your wolo installation.
Edit it and pass its path with `--home`.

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
                    <h1 class={class::HERO_TITLE}>{ "Lightweight network monitoring and Wake-on-LAN" }</h1>
                    <p class={class::LEAD}>
                        { "wolo is a small Rust service that monitors hosts from /etc/hosts and \
                           /etc/ethers over ICMP and lets you wake them with magic Wake-on-LAN \
                           packets from any browser." }
                    </p>
                    <Cluster>
                        <Button variant={ButtonVariant::Primary} href="#install">{ "Install" }</Button>
                        <Button href="#config">{ "Configuration" }</Button>
                        <Button variant={ButtonVariant::Ghost} href={GITHUB}>{ "GitHub" }</Button>
                    </Cluster>
                </Stack>
            </section>

            <section class={class::SECTION}>
                <Stack gap={Gap::Loose}>
                    <SectionHead title={html! { "Why wolo" }} />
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
                        { "Populate " }<code>{ "/etc/ethers" }</code>{ " and " }
                        <code>{ "/etc/hosts" }</code>{ ", then start wolo:" }
                    </p>
                    <Cluster nowrap=true class={class::COMMAND}>
                        <CodeSnippet code={RUN_CMD} class={classes!(class::TERMINAL, sockel::class::GROW)} />
                        <CopyButton text={RUN_CMD} />
                    </Cluster>
                    <div class={class::CONFIGS}>
                        <Card gap={Gap::Tight} inset={Inset::Compact}>
                            <strong>{ "wolo.toml" }</strong>
                            <p class={class::MUTED}>
                                { "Optional TOML configuration passed with " }<code>{ "--config" }</code>{ "." }
                            </p>
                            <CodeSnippet code={CONFIG_TOML} class={class::TERMINAL} />
                        </Card>
                        <Card gap={Gap::Tight} inset={Inset::Compact}>
                            <strong>{ "home.md" }</strong>
                            <p class={class::MUTED}>
                                { "Custom landing page passed with " }<code>{ "--home" }</code>{ " and reloaded live." }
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
                        { " to a release tag to pin one. Fedora RPM packages are also available on the " }
                        <a href={format!("{GITHUB}/releases")}>{ "releases" }</a>
                        { " page." }
                    </p>
                    <p>{ "Or build it from source with cargo:" }</p>
                    <Cluster nowrap=true class={class::COMMAND}>
                        <CodeSnippet code={FROM_SOURCE} class={classes!(class::TERMINAL, sockel::class::GROW)} />
                        <CopyButton text={FROM_SOURCE} />
                    </Cluster>
                </Stack>
            </section>
        </main>
    }
}
