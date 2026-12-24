use core::pin::pin;
use std::borrow::Cow;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tokio::fs::File;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};

use crate::embed;
use crate::embed::Base64;

/// Construct a new home handle.
pub fn new(paths: Vec<PathBuf>) -> Home {
    Home {
        paths: Arc::from(paths),
    }
}

#[derive(Clone)]
pub struct Home {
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
        let mut home = HomePage::new();
        let mut count = 0;

        for path in self.paths.iter() {
            if let Ok(file) = File::open(path).await {
                count += 1;
                home.populate(file).await;
            }
        }

        if count == 0
            && let Some(asset) = embed::get("home.md")
        {
            home.populate(Cursor::new(asset.data.as_ref())).await;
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

    /// Populate the home page from an asynchronous reader.
    async fn populate(&mut self, reader: impl AsyncRead) {
        let mut reader = pin!(BufReader::new(reader));
        let mut line = String::new();

        loop {
            line.clear();

            let Ok(n) = reader.read_line(&mut line).await else {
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
    use super::*;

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

    #[tokio::test]
    async fn starred_line_without_a_link_is_text() {
        let mut page = HomePage::new();
        page.populate("# Title\n\n* [A](/a)\n* plain\nmore\n".as_bytes())
            .await;

        assert_eq!(page.title, "Title");
        assert_eq!(page.links.len(), 1);
        assert_eq!(page.text, "* plain\nmore\n");
    }
}
