# wolo

[<img alt="github" src="https://img.shields.io/badge/github-udoprog/wolo-8da0cb?style=for-the-badge&logo=github" height="20">](https://github.com/udoprog/wolo)
[<img alt="site" src="https://img.shields.io/badge/site-wolo-e78ac3?style=for-the-badge" height="20">](https://udoprog.github.io/wolo/)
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

Pinging without root needs the group of the user running wolo to be within the
`net.ipv4.ping_group_range` sysctl, which systemd-based distributions set to
include everyone. If it is not, wolo exits with an error.

The systemd service in the RPM runs as an unprivileged user of its own, not
as root, so the files it serves and its configuration must be readable by
everyone. For files under `/home`, every directory on the way must be
accessible to everyone as well.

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

* By default it reads `/etc/hosts` for hostnames to monitor. Both the listed
  addresses and those the names resolve to are pinged. Pass `--hosts <path>`
  (repeatable) to use other hosts files instead.
* By default it reads `/etc/ethers` to pair hostnames with MAC addresses.
  Pass `--ethers <path>` (repeatable) to use other ethers files instead.
* By default it reads `/etc/wolo/config.toml` if present. Pass
  `--config <path>` (repeatable) to load other TOML configuration files
  instead, which must exist.

Configuration files use TOML in this format:

```toml
# Address and port to listen on (IPv4 or IPv6).
bind = "localhost:3000"

# Directories with Mokuro volumes to serve, see below.
mokuro = ["/srv/manga"]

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

<br>

#### Mokuro

wolo can serve manga processed with
[Mokuro](https://github.com/kha-white/mokuro), which makes the text in it
selectable. Pass the directory holding your series with the `mokuro` config
key or `--mokuro <path>` (repeatable), and open `/mokuro` to browse it.

Each series is a directory, with an HTML file and a directory of images for
every volume:

```text
/srv/manga/My Series/Vol. 1.html
/srv/manga/My Series/Vol. 1/001.jpg
```
