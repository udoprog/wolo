use std::env::consts::{ARCH, OS};
use std::fs::{self, File};
use std::io;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/udoprog/wolo/releases/latest";
const NAME: &str = "wolo";

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

pub(crate) async fn run() -> Result<()> {
    let exe = std::env::current_exe()
        .and_then(fs::canonicalize)
        .context("Locating the current executable")?;

    if is_system_install(&exe) {
        bail!(
            "{} is managed by the system package manager, update it with `sudo dnf upgrade wolo` instead",
            exe.display()
        );
    }

    let dir = exe
        .parent()
        .context("Current executable has no directory")?;

    let client = reqwest::Client::builder()
        .user_agent(format!("{NAME}/{VERSION}"))
        .build()?;

    let release: Release = client
        .get(LATEST_RELEASE_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .context("Looking up the latest release")?
        .error_for_status()
        .context("Looking up the latest release")?
        .json()
        .await
        .context("Reading the latest release")?;

    let latest = release.tag_name.trim_start_matches('v');

    if !is_newer(latest, VERSION)? {
        println!("wolo {VERSION} is up to date");
        return Ok(());
    }

    let asset = select_asset(&release.assets, ARCH, OS)?;

    let work = dir.join(format!(".wolo-update{}", std::process::id()));
    _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).with_context(|| work.display().to_string())?;

    println!("Downloading {}", asset.name);

    let result = async {
        let bytes = client
            .get(&asset.browser_download_url)
            .send()
            .await
            .and_then(|res| res.error_for_status())
            .with_context(|| asset.browser_download_url.clone())?
            .bytes()
            .await
            .with_context(|| asset.browser_download_url.clone())?;

        let archive = work.join("wolo.tar.gz");
        fs::write(&archive, &bytes).with_context(|| archive.display().to_string())?;
        let new = work.join(NAME);
        extract_binary(&archive, &new)?;
        replace(&new, &exe)
    }
    .await;

    _ = fs::remove_dir_all(&work);
    result?;
    println!("wolo updated from {VERSION} to {latest}");
    Ok(())
}

/// Whether the executable lives under `/usr`, where the RPM installs it.
/// `/usr/local` is left to local installs.
fn is_system_install(exe: &Path) -> bool {
    exe.starts_with("/usr") && !exe.starts_with("/usr/local")
}

/// Whether `latest` is newer than `current`, comparing the leading numeric
/// segments split on `.` and `-`, so both `1.2.3` and dated `2026-05-04`
/// releases order as expected.
fn is_newer(latest: &str, current: &str) -> Result<bool> {
    Ok(parse_version(latest)? > parse_version(current)?)
}

fn parse_version(version: &str) -> Result<Vec<u64>> {
    let mut parts = version
        .trim_start_matches('v')
        .split(['.', '-'])
        .map_while(|p| p.parse::<u64>().ok())
        .collect::<Vec<_>>();

    if parts.is_empty() {
        bail!("Bad version `{version}`");
    }

    while parts.len() > 1 && parts.last() == Some(&0) {
        parts.pop();
    }

    Ok(parts)
}

/// The asset ending in `-<arch>-<os>.tar.gz`, as `site/install.sh` picks it.
fn select_asset<'a>(assets: &'a [Asset], arch: &str, os: &str) -> Result<&'a Asset> {
    let suffix = format!("-{arch}-{os}.tar.gz");

    let Some(asset) = assets.iter().find(|a| a.name.ends_with(&suffix)) else {
        bail!("No prebuilt wolo for {arch}-{os} in the latest release");
    };

    Ok(asset)
}

fn extract_binary(archive: &Path, to: &Path) -> Result<()> {
    let context = || archive.display().to_string();
    let file = File::open(archive).with_context(context)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(io::BufReader::new(file)));

    for entry in tar.entries().with_context(context)? {
        let mut entry = entry.with_context(context)?;
        let path = entry.path().with_context(context)?;

        if path.components().eq(Path::new(NAME).components()) {
            let mut out = File::create(to).with_context(|| to.display().to_string())?;
            io::copy(&mut entry, &mut out).with_context(context)?;
            return Ok(());
        }
    }

    bail!("{}: No {NAME} in the archive", archive.display())
}

fn replace(new: &Path, exe: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(new, fs::Permissions::from_mode(0o755))
            .with_context(|| new.display().to_string())?;
    }

    fs::rename(new, exe).with_context(|| format!("Replacing {}", exe.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assets(names: &[&str]) -> Vec<Asset> {
        names
            .iter()
            .map(|n| Asset {
                name: n.to_string(),
                browser_download_url: format!("https://example.com/{n}"),
            })
            .collect()
    }

    #[test]
    fn compares_versions_numerically() {
        let newer = |a, b| is_newer(a, b).unwrap();
        assert!(newer("0.0.9", "0.0.8"));
        assert!(newer("0.1.0", "0.0.8"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("v0.2.0", "0.1.0"));
        assert!(!newer("0.0.8", "0.0.8"));
        assert!(!newer("0.1", "0.1.0"));
        assert!(!newer("0.0.7", "0.0.8"));
        assert!(newer("2026-05-04", "2026-05-03"));
        assert!(newer("2026-05-04-1", "2026-05-04"));
        assert!(!newer("2026-05-04-nightly", "2026-05-04"));
        assert!(newer("2026-05-04", "0.0.8"));
        assert!(is_newer("nightly", "0.0.8").is_err());
    }

    #[test]
    fn selects_the_platform_asset() {
        let list = assets(&[
            "wolo-0.0.9-x86_64-linux.tar.gz",
            "wolo-0.0.9-1.fc45.x86_64.rpm",
            "checksums.txt",
        ]);

        let name = |arch, os| select_asset(&list, arch, os).map(|a| a.name.as_str()).ok();

        assert_eq!(
            name("x86_64", "linux"),
            Some("wolo-0.0.9-x86_64-linux.tar.gz")
        );
        assert_eq!(name("aarch64", "linux"), None);
        assert_eq!(name("x86_64", "macos"), None);
    }

    #[test]
    fn detects_rpm_installs() {
        assert!(is_system_install(Path::new("/usr/bin/wolo")));
        assert!(is_system_install(Path::new("/usr/sbin/wolo")));
        assert!(!is_system_install(Path::new("/usr/local/bin/wolo")));
        assert!(!is_system_install(Path::new("/home/me/.local/bin/wolo")));
        assert!(!is_system_install(Path::new("/usrx/bin/wolo")));
        assert!(!is_system_install(Path::new("/opt/usr/bin/wolo")));
    }

    #[test]
    fn extracts_the_binary_from_the_archive_root() {
        let dir = std::env::temp_dir().join(format!("wolo-update-test{}", std::process::id()));
        _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let archive = dir.join("wolo.tar.gz");
        let gz = flate2::write::GzEncoder::new(
            File::create(&archive).unwrap(),
            flate2::Compression::fast(),
        );
        let mut builder = tar::Builder::new(gz);

        for (name, data) in [("README.md", &b"readme"[..]), ("wolo", &b"binary"[..])] {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder.append_data(&mut header, name, data).unwrap();
        }

        builder.into_inner().unwrap().finish().unwrap();

        let out = dir.join("out");
        extract_binary(&archive, &out).unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"binary");

        fs::remove_dir_all(&dir).unwrap();
    }
}
