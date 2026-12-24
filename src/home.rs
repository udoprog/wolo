use std::borrow::Cow;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use terrarium::Filesystem;
use tokio::task;

use crate::embed;
use crate::embed::Base64;

/// Construct a new home handle.
pub fn new(fs: Filesystem, paths: Vec<PathBuf>) -> Home {
    Home {
        fs,
        paths: Arc::from(paths),
    }
}

#[derive(Clone)]
pub struct Home {
    fs: Filesystem,
    paths: Arc<[PathBuf]>,
}

#[derive(Serialize)]
struct Link {
    title: String,
    href: String,
}

fn parse_link(line: &str) -> Option<Link> {
    let (title, href) = line.strip_prefix('[')?.split_once("](")?;
    let href = href.strip_suffix(')')?;

    Some(Link {
        title: title.trim().to_owned(),
        href: href.trim().to_owned(),
    })
}

impl Home {
    /// Build a home page from the configured path or embedded asset.
    pub async fn build(&self) -> HomePage {
        let this = self.clone();

        match task::spawn_blocking(move || this.read()).await {
            Ok(Some(home)) => home,
            Ok(None) | Err(_) => HomePage::embedded(),
        }
    }

    /// Read the configured paths, or `None` if none of them can be opened.
    fn read(&self) -> Option<HomePage> {
        let mut home = None;

        for path in self.paths.iter() {
            if let Ok(file) = self.fs.open(path) {
                home.get_or_insert_with(HomePage::new).populate(file);
            }
        }

        home
    }
}

/// The state associated with the home page.
#[derive(Serialize)]
pub struct HomePage {
    hash: Base64,
    pub title: Cow<'static, str>,
    text: String,
    links: Vec<Link>,
}

impl HomePage {
    /// Construct a new home page builder.
    pub fn new() -> Self {
        Self {
            hash: crate::embed::hash(),
            title: Cow::Borrowed("wolo"),
            text: String::new(),
            links: Vec::new(),
        }
    }

    /// The page used when none is configured.
    fn embedded() -> Self {
        let mut home = Self::new();

        if let Some(asset) = embed::get("home.md") {
            home.populate(asset.data.as_ref());
        }

        home
    }

    /// Populate the home page from a reader.
    fn populate(&mut self, reader: impl Read) {
        let mut reader = BufReader::new(reader);
        let mut line = String::new();

        loop {
            line.clear();

            let Ok(n) = reader.read_line(&mut line) else {
                break;
            };

            if n == 0 {
                break;
            }

            let line = line.trim();

            if line.is_empty() {
                continue;
            }

            if let Some(title) = line.strip_prefix('#') {
                self.title = Cow::Owned(title.trim().to_owned());
                continue;
            }

            if let Some(link) = line.strip_prefix('*').and_then(|l| parse_link(l.trim())) {
                self.links.push(link);
                continue;
            }

            self.text.push_str(line);
            self.text.push('\n');
        }
    }
}

#[cfg(test)]
mod tests {
    use terrarium::Memory;

    use super::*;

    async fn build(files: &[(&str, &[u8])], paths: &[&str]) -> HomePage {
        let memory = Memory::new();

        for (path, bytes) in files {
            memory.put(path, bytes).unwrap();
        }

        let paths = paths.iter().map(PathBuf::from).collect();
        new(memory.into(), paths).build().await
    }

    #[track_caller]
    fn check(line: &str, expected: Option<(&str, &str)>) {
        let link = parse_link(line);
        let link = link.as_ref().map(|l| (l.title.as_str(), l.href.as_str()));
        assert_eq!(link, expected, "{line}");
    }

    #[test]
    fn links() {
        check("[Network](/network)", Some(("Network", "/network")));
        check("[ A ]( /a )", Some(("A", "/a")));
        check("[A (b)](http://x/y_(z))", Some(("A (b)", "http://x/y_(z)")));
        check("[A [b]](/a)", Some(("A [b]", "/a")));
        check("[Å](/ö)", Some(("Å", "/ö")));
    }

    #[test]
    fn not_links() {
        check("", None);
        check("text (with parentheses)", None);
        check("[A]", None);
        check("[A] (/a)", None);
        check("[A](/a", None);
        check("[A](/a) and more", None);
    }

    #[test]
    fn starred_line_without_a_link_is_text() {
        let mut page = HomePage::new();
        page.populate("# Title\n\n* [A](/a)\n* plain\nmore\n".as_bytes());

        assert_eq!(page.title, "Title");
        assert_eq!(page.links.len(), 1);
        assert_eq!(page.text, "* plain\nmore\n");
    }

    #[tokio::test]
    async fn files_are_joined_and_missing_ones_skipped() {
        let page = build(
            &[
                ("/a.md", b"# A\none\n* [A](/a)\n"),
                ("/b.md", b"# B\ntwo\n* [B](/b)\n"),
            ],
            &["/a.md", "/missing.md", "/b.md"],
        )
        .await;

        assert_eq!(page.title, "B");
        assert_eq!(page.text, "one\ntwo\n");

        let links = page.links.iter().map(|l| l.href.as_str());
        assert_eq!(links.collect::<Vec<_>>(), ["/a", "/b"]);
    }

    #[tokio::test]
    async fn embedded_page_is_only_used_when_no_file_opens() {
        let embedded = HomePage::embedded();
        assert!(!embedded.links.is_empty());

        let page = build(&[], &["/a.md", "/b.md"]).await;
        assert_eq!(page.title, embedded.title);
        assert_eq!(page.text, embedded.text);
        assert_eq!(page.links.len(), embedded.links.len());

        let page = build(&[("/a.md", b"")], &["/a.md", "/b.md"]).await;
        assert_eq!(page.text, "");
        assert!(page.links.is_empty());
    }

    #[tokio::test]
    async fn invalid_utf8_ends_only_its_own_file() {
        let page = build(
            &[("/a.md", b"one\n\xff\ntwo\n"), ("/b.md", b"three\n")],
            &["/a.md", "/b.md"],
        )
        .await;

        assert_eq!(page.text, "one\nthree\n");
    }
}
