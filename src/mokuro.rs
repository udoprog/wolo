use std::io;
use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use because::Context as _;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Serialize;
use tokio::fs;

use crate::Error;
use crate::config::Config;
use crate::embed::{self, Base64};
use crate::error::Message;
use crate::utils::Templates;

/// Characters to encode in a path segment, which is all but the unreserved ones.
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

#[derive(Clone)]
struct S {
    templates: Templates,
    config: Arc<Config>,
}

pub(super) fn router(templates: Templates, config: Arc<Config>) -> Router {
    Router::new()
        .route("/", get(list_all))
        .route("/{id}/{name}", get(list_one))
        .route("/{id}/{group}/{name}", get(load))
        .route("/{id}/{group}/{name}/{*key}", get(static_file))
        .with_state(S { templates, config })
}

#[derive(Serialize)]
struct Link {
    title: String,
    href: String,
}

fn render(templates: &Templates, title: &str, mut links: Vec<Link>) -> Result<Html<String>, Error> {
    #[derive(Serialize)]
    struct Context<'a> {
        hash: Base64,
        title: &'a str,
        links: Vec<Link>,
    }

    links.sort_by_cached_key(|link| (sort_key(&link.title), link.title.clone()));

    let context = Context {
        hash: embed::hash(),
        title,
        links,
    };

    let o = templates.render("mokuro.html", &context)?;
    Ok(Html(o))
}

async fn list_all(State(S { templates, config }): State<S>) -> Result<Html<String>, Error> {
    let mut links = Vec::new();

    for (n, m) in config.mokuro.iter().enumerate() {
        let reading = || Message::Reading(m.path.clone());
        let mut d = fs::read_dir(&m.path).await.with_context(reading)?;

        while let Some(d) = d.next_entry().await.with_context(reading)? {
            let d = d.path();

            // Unlike the type of the entry, this follows symlinks.
            if !fs::metadata(&d).await.is_ok_and(|m| m.is_dir()) {
                continue;
            }

            let Some(file_name) = d.file_name().and_then(|s| s.to_str()) else {
                continue;
            };

            links.push(Link {
                title: file_name.to_owned(),
                href: href(n, &[file_name]),
            });
        }
    }

    render(&templates, "Mokuro", links)
}

async fn list_one(
    State(S { templates, config }): State<S>,
    Path((n, group)): Path<(usize, String)>,
) -> Result<Html<String>, Error> {
    let Some(config) = config.mokuro.get(n) else {
        return Err(Error::not_found());
    };

    let path = resolve(&config.path, &[&group]).ok_or_else(Error::not_found)?;
    let mut d = found(fs::read_dir(&path).await, &path)?;

    let mut links = Vec::new();

    while let Some(d) = d
        .next_entry()
        .await
        .with_context(|| Message::Reading(path.clone()))?
    {
        let d = d.path();

        if !matches!(d.extension().and_then(|s| s.to_str()), Some("html")) {
            continue;
        }

        let Some(name) = d.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };

        links.push(Link {
            title: name.to_owned(),
            href: href(n, &[&group, name]),
        });
    }

    render(&templates, &group, links)
}

async fn load(
    State(S { config, .. }): State<S>,
    Path((n, group, name)): Path<(usize, String, String)>,
) -> Result<Html<Vec<u8>>, Error> {
    let Some(config) = config.mokuro.get(n) else {
        return Err(Error::not_found());
    };

    let p = volume_path(&config.path, &group, &name).ok_or_else(Error::not_found)?;
    let bytes = found(fs::read(&p).await, &p)?;
    Ok(Html(bytes))
}

async fn static_file(
    State(S { config, .. }): State<S>,
    Path((n, group, name, rest)): Path<(usize, String, String, String)>,
) -> Result<Response, Error> {
    let Some(config) = config.mokuro.get(n) else {
        return Err(Error::not_found());
    };

    let p = resolve(&config.path, &[&group, &name, &rest]).ok_or_else(Error::not_found)?;
    let mime = mime_guess::from_path(&p).first_or_octet_stream();
    let bytes = found(fs::read(&p).await, &p)?;
    Ok(([(header::CONTENT_TYPE, mime.as_ref())], bytes).into_response())
}

/// Respond with not found if a requested path does not name something of the
/// expected type.
fn found<T>(result: io::Result<T>, path: &FsPath) -> Result<T, Error> {
    match result {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound
                    | io::ErrorKind::NotADirectory
                    | io::ErrorKind::IsADirectory
                    | io::ErrorKind::InvalidFilename
            ) =>
        {
            Err(Error::not_found())
        }
        result => Ok(result.with_context(|| Message::Reading(path.to_owned()))?),
    }
}

fn href(n: usize, names: &[&str]) -> String {
    let mut href = format!("/mokuro/{n}");

    for name in names {
        href.push('/');
        href.extend(utf8_percent_encode(name, SEGMENT));
    }

    href
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SortPart {
    /// The number of digits followed by the digits, without leading zeros. This
    /// orders numbers of any size.
    Number(usize, String),
    Char(char),
}

/// Key which orders names without regard to case, and numbers in them by value.
fn sort_key(name: &str) -> Vec<SortPart> {
    let mut parts = Vec::new();
    let mut chars = name.chars().peekable();

    while let Some(c) = chars.next() {
        if !c.is_ascii_digit() {
            parts.extend(c.to_lowercase().map(SortPart::Char));
            continue;
        }

        let mut digits = String::from(c);

        while let Some(c) = chars.next_if(char::is_ascii_digit) {
            digits.push(c);
        }

        let digits = digits.trim_start_matches('0');
        parts.push(SortPart::Number(digits.len(), digits.to_owned()));
    }

    parts
}

/// The page of a volume. The extension is appended, since the name of a volume
/// can contain dots.
fn volume_path(root: &FsPath, group: &str, name: &str) -> Option<PathBuf> {
    resolve(root, &[group, &format!("{name}.html")])
}

/// Join decoded request parameters onto `root`, or `None` if any part of them
/// is something other than a plain name, since that could leave `root`.
///
/// Symlinks are followed, so that a library can be linked together from several
/// disks. Only somebody who can write to the library can place one.
fn resolve(root: &FsPath, params: &[&str]) -> Option<PathBuf> {
    let mut path = root.to_path_buf();

    for part in params.iter().flat_map(|param| param.split('/')) {
        if part.contains('\0') {
            return None;
        }

        let mut components = FsPath::new(part).components();

        match (components.next(), components.next()) {
            (Some(Component::Normal(name)), None) if name == part => path.push(name),
            _ => return None,
        }
    }

    Some(path)
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt as _;

    use super::*;

    const ROOT: &str = "library";

    fn check(params: &[&str]) -> Option<PathBuf> {
        resolve(FsPath::new(ROOT), params)
    }

    #[test]
    fn ordinary_paths() {
        let root = FsPath::new(ROOT);

        assert_eq!(check(&["group"]), Some(root.join("group")));
        assert_eq!(check(&["group", "page"]), Some(root.join("group/page")));
        assert_eq!(
            check(&["group", "page", "images/001.jpg"]),
            Some(root.join("group/page/images/001.jpg"))
        );
        assert_eq!(check(&["Vol. 1", "..."]), Some(root.join("Vol. 1/...")));
    }

    #[test]
    fn absolute_paths() {
        assert_eq!(check(&["/"]), None);
        assert_eq!(check(&["/etc"]), None);
        assert_eq!(check(&["/", "etc", "os-release"]), None);
        assert_eq!(check(&["group", "/etc/os-release"]), None);
        assert_eq!(check(&["group", "page", "/etc/os-release"]), None);
    }

    #[test]
    fn parent_directories() {
        assert_eq!(check(&[".."]), None);
        assert_eq!(check(&["../sibling"]), None);
        assert_eq!(check(&["group", ".."]), None);
        assert_eq!(check(&["group", "page", "../../../outside.txt"]), None);
        assert_eq!(check(&["group", "page", "images/../001.jpg"]), None);
    }

    #[test]
    fn parts_which_are_not_names() {
        assert_eq!(check(&[""]), None);
        assert_eq!(check(&["."]), None);
        assert_eq!(check(&["group", "page", "images//001.jpg"]), None);
        assert_eq!(check(&["group", "page", "images/"]), None);
        assert_eq!(check(&["group\0"]), None);
    }

    #[test]
    fn volume_names_with_dots() {
        let root = FsPath::new(ROOT);
        let volume = |name| volume_path(root, "group", name);

        assert_eq!(volume("Vol"), Some(root.join("group/Vol.html")));
        assert_eq!(volume("Vol.1"), Some(root.join("group/Vol.1.html")));
        assert_eq!(volume("Vol. 1"), Some(root.join("group/Vol. 1.html")));
        assert_eq!(volume("../private"), None);
    }

    #[test]
    fn links_are_encoded() {
        assert_eq!(href(0, &["group", "Vol.1"]), "/mokuro/0/group/Vol.1");
        assert_eq!(href(1, &["A#B", "50% ?"]), "/mokuro/1/A%23B/50%25%20%3F");
        assert_eq!(href(0, &["\u{6f2b}"]), "/mokuro/0/%E6%BC%AB");
    }

    #[test]
    fn names_are_sorted() {
        let mut names = [
            "vol 10",
            "Vol 2",
            "b",
            "vol 1",
            "A",
            "Vol 003",
            "vol 99999999999999999999999",
        ];

        names.sort_by_key(|name| sort_key(name));

        assert_eq!(
            names,
            [
                "A",
                "b",
                "vol 1",
                "Vol 2",
                "Vol 003",
                "vol 10",
                "vol 99999999999999999999999",
            ]
        );
    }

    #[test]
    fn page_has_title_and_stylesheet() {
        let templates = crate::utils::load_templates().unwrap();
        let Ok(Html(page)) = render(&templates, "A & B", Vec::new()) else {
            panic!("page should render");
        };

        assert!(page.contains("<title>A &amp; B</title>"), "{page}");
        assert!(page.contains("<h1>A &amp; B</h1>"), "{page}");
        assert!(!page.contains("/style.css?\""), "{page}");
    }

    #[tokio::test]
    async fn missing_paths_are_not_found() {
        let mut config = Config::default();
        config.push_mokuro_path(FsPath::new("missing-library"));

        let templates = crate::utils::load_templates().unwrap();
        let router = router(templates, Arc::new(config));

        for uri in [
            "/9/group",
            "/9/group/page",
            "/9/group/page/001.jpg",
            "/0/group",
            "/0/group/page",
            "/0/group/page/001.jpg",
        ] {
            let request = Request::get(uri).body(Body::empty()).unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }

    #[tokio::test]
    async fn encoded_requests_are_not_found() {
        let mut config = Config::default();
        config.push_mokuro_path(FsPath::new(ROOT));

        let templates = crate::utils::load_templates().unwrap();
        let router = router(templates, Arc::new(config));

        for uri in [
            "/0/%2F",
            "/0/%2F/etc",
            "/0/%2F/etc/os-release",
            "/0/..%2Fsibling",
            "/0/..%2Fsibling/private",
            "/0/group/page/..%2F..%2F..%2Foutside.txt",
            "/0/group/page/../../../outside.txt",
            "/0/group%00",
        ] {
            let request = Request::get(uri).body(Body::empty()).unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }
}
