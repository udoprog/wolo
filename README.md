# wolo

[<img alt="github" src="https://img.shields.io/badge/github-udoprog/wolo-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/wolo)
[<img alt="site" src="https://img.shields.io/badge/site-wolo-e78ac3?style=for-the-badge" height="20">](https://udoprog.github.io/wolo/)
[<img alt="docs.rs" src="https://img.shields.io/badge/docs.rs-wolo-66c2a5?style=for-the-badge&logoColor=white&logo=data:image/svg+xml;base64,PHN2ZyByb2xlPSJpbWciIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyIgdmlld0JveD0iMCAwIDUxMiA1MTIiPjxwYXRoIGZpbGw9IiNmNWY1ZjUiIGQ9Ik00ODguNiAyNTAuMkwzOTIgMjE0VjEwNS41YzAtMTUtOS4zLTI4LjQtMjMuNC0zMy43bC0xMDAtMzcuNWMtOC4xLTMuMS0xNy4xLTMuMS0yNS4zIDBsLTEwMCAzNy41Yy0xNC4xIDUuMy0yMy40IDE4LjctMjMuNCAzMy43VjIxNGwtOTYuNiAzNi4yQzkuMyAyNTUuNSAwIDI2OC45IDAgMjgzLjlWMzk0YzAgMTMuNiA3LjcgMjYuMSAxOS45IDMyLjJsMTAwIDUwYzEwLjEgNS4xIDIyLjEgNS4xIDMyLjIgMGwxMDMuOS01MiAxMDMuOSA1MmMxMC4xIDUuMSAyMi4xIDUuMSAzMi4yIDBsMTAwLTUwYzEyLjItNi4xIDE5LjktMTguNiAxOS45LTMyLjJWMjgzLjljMC0xNS05LjMtMjguNC0yMy40LTMzLjd6TTM1OCAyMTQuOGwtODUgMzEuOXYtNjguMmw4NS0zN3Y3My4zek0xNTQgMTA0LjFsMTAyLTM4LjIgMTAyIDM4LjJ2LjZsLTEwMiA0MS40LTEwMi00MS40di0uNnptODQgMjkxLjFsLTg1IDQyLjV2LTc5LjFsODUtMzguOHY3NS40em0wLTExMmwtMTAyIDQxLjQtMTAyLTQxLjR2LS42bDEwMi0zOC4yIDEwMiAzOC4ydi42em0yNDAgMTEybC04NSA0Mi41di03OS4xbDg1LTM4Ljh2NzUuNHptMC0xMTJsLTEwMiA0MS40LTEwMi00MS40di0uNmwxMDItMzguMiAxMDIgMzguMnYuNnoiPjwvcGF0aD48L3N2Zz4K" height="20">](https://docs.rs/wolo)
[<img alt="build status" src="https://img.shields.io/github/actions/workflow/status/udoprog/wolo/ci.yml?branch=main&style=for-the-badge" height="20">](https://github.com/udoprog/wolo/actions?query=branch%3Amain)
[<img alt="chat on discord" src="https://img.shields.io/discord/558644981137670144.svg?logo=discord&style=flat-square" height="20">](https://discord.gg/v5AeNkT)

**wolo** is a small web service for Linux that checks which machines on your
local network are reachable and lets you wake sleeping ones from your browser
(Wake-on-LAN). It reads the `/etc/hosts` and `/etc/ethers` files you already
maintain, giving you a status page for your network with no database and no
agent to install on other devices.

See the [project site](https://udoprog.github.io/wolo/) for an overview and
screenshots.

* **No root needed.** Pings hosts over IPv4 and IPv6 using unprivileged ICMP
  sockets.
* **Uses what you have.** Reads hostnames from `/etc/hosts` and hardware
  (MAC) addresses from `/etc/ethers`, reloading them automatically when they
  change.
* **Works without JavaScript.** Plain HTML pages work on phones, desktops,
  and text-only browsers like Lynx; optional JavaScript adds live refresh
  and click-to-copy buttons.
* **Simple Markdown home page.** Build the root page from a plain Markdown
  file and edit it while wolo is running.

<table>
<tr>
<td valign="top"><img alt="Default Landing Page" src="https://github.com/udoprog/wolo/blob/main/gfx/home.png?raw=true" /></td>
<td valign="top"><img alt="Network Page" src="https://github.com/udoprog/wolo/blob/main/gfx/network.png?raw=true" /></td>
<td valign="top"><img alt="Network Page in lynx" src="https://github.com/udoprog/wolo/blob/main/gfx/lynx.png?raw=true" /></td>
</tr>
</table>

<br>

## Getting started

On Linux (`x86_64`), install the latest release:

```sh
curl -fsSL https://udoprog.github.io/wolo/install.sh | sh
```

On Fedora, install the RPM (which includes a systemd service unit) from the
[GitHub releases](https://github.com/udoprog/wolo/releases) instead.

Populate `/etc/hosts` (`man hosts`) with hostnames and `/etc/ethers`
(`man ethers`) with MAC addresses, then run:

```sh
wolo --bind 127.0.0.1:3000 --home home.md
```

The `home.md` file populates the root page; see [Landing Page](#landing-page)
below. Open `/network` to see the ping status of every host and wake those
with a configured MAC address.

<br>

## Updating

A wolo installed with `install.sh` updates itself to the latest release in
place:

```sh
wolo update
```

An RPM install refuses this; update it with `sudo dnf upgrade wolo` instead.

<br>

## Configuration

wolo reads configuration from several sources:

* By default it reads `/etc/hosts` for hostnames to monitor. Pass
  `--hosts <path>` (repeatable) to use other hosts files instead.
* By default it reads `/etc/ethers` to pair hostnames with MAC addresses.
  Pass `--ethers <path>` (repeatable) to use other ethers files instead.
* By default it reads `/etc/wolo/config.toml` if present. Pass
  `--config <path>` (repeatable) to load other optional TOML configuration
  files.

Configuration files use TOML in this format:

```toml
# Address and port to listen on (IPv4 or IPv6).
bind = "localhost:3000"

# Per-host configuration (keyed by hostname).
[hosts."example.com"]
# MAC addresses associated with this host.
macs = ["00:11:22:33:44:55"]
# If set, only this name is displayed in the network view for this host.
preferred_name = "example"
# Whether to hide and skip this host.
#
# Additional hosts to ignore can also be passed with `--ignore-host`.
ignore = false

# Or list hostnames directly without per-host options:
# hosts = ["example.com", "another.example.com"]
```

<br>

#### Landing Page

The root page is read from `/etc/wolo/home.md` by default, or from paths
given via the `home` config key or `--home` CLI option (falling back to a
built-in default page if none exist). The file is re-read on each request,
so edits appear on refresh without restarting wolo.

```md
# wolo

This is the landing page for your wolo installation. Edit it and pass its
path with --home.

* [Network](/network)
* [GitHub](https://github.com/udoprog/wolo)
```

Arbitrary Markdown is not supported: `#` lines set the page title,
`* [Label](url)` lines add links, and other lines are shown as plain text.
