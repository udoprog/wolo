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
use terrarium::Filesystem;
use tokio::task;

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
    fs: Filesystem,
    templates: Templates,
    config: Arc<Config>,
}

pub(super) fn router(fs: Filesystem, templates: Templates, config: Arc<Config>) -> Router {
    Router::new()
        .route("/", get(list_all))
        .route("/{id}/{name}", get(list_one))
        .route("/{id}/{group}/{name}", get(load))
        .route("/{id}/{group}/{name}/{*key}", get(static_file))
        .with_state(S {
            fs,
            templates,
            config,
        })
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

/// Run the file access of a request where blocking is fine.
async fn blocking<T>(f: impl FnOnce() -> Result<T, Error> + Send + 'static) -> Result<T, Error>
where
    T: Send + 'static,
{
    task::spawn_blocking(f)
        .await
        .context(Message::ReadingLibrary)?
}

async fn list_all(
    State(S {
        fs,
        templates,
        config,
    }): State<S>,
) -> Result<Html<String>, Error> {
    let links = blocking(move || {
        let mut links = Vec::new();

        for (n, m) in config.mokuro.iter().enumerate() {
            let reading = || Message::Reading(m.path.clone());

            for d in fs.read_dir(&m.path).with_context(reading)? {
                let d = d.with_context(reading)?.path();

                // Unlike the type of the entry, this follows symlinks.
                if !fs.is_dir(&d) {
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

        Ok(links)
    })
    .await?;

    render(&templates, "Mokuro", links)
}

async fn list_one(
    State(S {
        fs,
        templates,
        config,
    }): State<S>,
    Path((n, group)): Path<(usize, String)>,
) -> Result<Html<String>, Error> {
    let Some(config) = config.mokuro.get(n) else {
        return Err(Error::not_found());
    };

    let path = resolve(&config.path, &[&group]).ok_or_else(Error::not_found)?;
    let title = group.clone();

    let links = blocking(move || {
        let mut links = Vec::new();

        for d in found(fs.read_dir(&path), &path)? {
            let d = d.with_context(|| Message::Reading(path.clone()))?.path();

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

        Ok(links)
    })
    .await?;

    render(&templates, &title, links)
}

async fn load(
    State(S { fs, config, .. }): State<S>,
    Path((n, group, name)): Path<(usize, String, String)>,
) -> Result<Html<Vec<u8>>, Error> {
    let Some(config) = config.mokuro.get(n) else {
        return Err(Error::not_found());
    };

    let p = volume_path(&config.path, &group, &name).ok_or_else(Error::not_found)?;
    let bytes = blocking(move || found(fs.read(&p), &p)).await?;
    Ok(Html(bytes))
}

async fn static_file(
    State(S { fs, config, .. }): State<S>,
    Path((n, group, name, rest)): Path<(usize, String, String, String)>,
) -> Result<Response, Error> {
    let Some(config) = config.mokuro.get(n) else {
        return Err(Error::not_found());
    };

    let p = resolve(&config.path, &[&group, &name, &rest]).ok_or_else(Error::not_found)?;
    let mime = mime_guess::from_path(&p).first_or_octet_stream();
    let bytes = blocking(move || found(fs.read(&p), &p)).await?;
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
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use terrarium::Memory;
    use tower::ServiceExt as _;

    use crate::ErrorKind;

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

    fn serve(memory: &Memory, root: &str) -> Router {
        let mut config = Config::default();
        config.push_mokuro_path(FsPath::new(root));

        let templates = crate::utils::load_templates().unwrap();
        router(memory.clone().into(), templates, Arc::new(config))
    }

    async fn request(router: &Router, uri: &str) -> Response {
        let request = Request::get(uri).body(Body::empty()).unwrap();
        router.clone().oneshot(request).await.unwrap()
    }

    /// Get the content type and body of a page which exists.
    async fn fetch(router: &Router, uri: &str) -> (String, Vec<u8>) {
        let response = request(router, uri).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");

        let mime = response.headers().get(header::CONTENT_TYPE).unwrap();
        let mime = mime.to_str().unwrap().to_owned();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (mime, body.to_vec())
    }

    /// Get the links of a listing, as they are written in the page.
    async fn links(router: &Router, uri: &str) -> Vec<String> {
        let (_, body) = fetch(router, uri).await;
        let body = String::from_utf8(body).unwrap().replace("&#x2f;", "/");

        body.lines()
            .filter_map(|line| line.strip_prefix("<li>")?.strip_suffix("</li>"))
            .map(str::to_owned)
            .collect()
    }

    #[tokio::test]
    async fn library_lists_its_groups() {
        let memory = Memory::new();
        memory.put("/library/B 10/Vol. 1.html", b"").unwrap();
        memory.put("/library/B 2/Vol. 1.html", b"").unwrap();
        memory.put("/library/file.html", b"").unwrap();

        let name = OsStr::from_bytes(b"bad \xff");
        let path = FsPath::new("/library").join(name);
        memory.create_dir_all(path).unwrap();

        assert_eq!(
            links(&serve(&memory, "/library"), "/").await,
            [
                "<a href=\"/mokuro/0/B%202\">B 2</a>",
                "<a href=\"/mokuro/0/B%2010\">B 10</a>",
            ]
        );
    }

    #[tokio::test]
    async fn group_lists_its_volumes() {
        let memory = Memory::new();
        memory.put("/library/group/Vol. 10.html", b"").unwrap();
        memory.put("/library/group/Vol. 2.html", b"").unwrap();
        memory.put("/library/group/Vol. 2/001.jpg", b"").unwrap();
        memory.put("/library/group/notes.txt", b"").unwrap();

        let name = OsStr::from_bytes(b"bad \xff.html");
        let path = FsPath::new("/library/group").join(name);
        memory.put(path, b"").unwrap();

        assert_eq!(
            links(&serve(&memory, "/library"), "/0/group").await,
            [
                "<a href=\"/mokuro/0/group/Vol.%202\">Vol. 2</a>",
                "<a href=\"/mokuro/0/group/Vol.%2010\">Vol. 10</a>",
            ]
        );
    }

    #[tokio::test]
    async fn volumes_and_their_files_are_served() {
        let memory = Memory::new();
        memory.put("/library/group/Vol. 1.html", b"page").unwrap();
        memory.put("/library/group/Vol. 1/001.jpg", b"jpg").unwrap();
        memory.put("/library/group/Vol. 1/a/b.css", b"css").unwrap();
        let router = serve(&memory, "/library");

        let (mime, body) = fetch(&router, "/0/group/Vol.%201").await;
        assert_eq!(mime, "text/html; charset=utf-8");
        assert_eq!(body, b"page");

        let (mime, body) = fetch(&router, "/0/group/Vol.%201/001.jpg").await;
        assert_eq!(mime, "image/jpeg");
        assert_eq!(body, b"jpg");

        let (mime, body) = fetch(&router, "/0/group/Vol.%201/a/b.css").await;
        assert_eq!(mime, "text/css");
        assert_eq!(body, b"css");
    }

    #[tokio::test]
    async fn paths_of_another_type_are_not_found() {
        let memory = Memory::new();
        memory.put("/library/file", b"").unwrap();
        memory.create_dir_all("/library/group/dir.html").unwrap();
        memory.create_dir_all("/library/group/page/images").unwrap();
        let router = serve(&memory, "/library");

        for uri in [
            "/0/missing",
            "/0/file",
            "/0/group/missing",
            "/0/group/dir",
            "/0/group/page/missing.jpg",
            "/0/group/page/images",
            "/0/file/page/001.jpg",
        ] {
            let response = request(&router, uri).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }

    #[tokio::test]
    async fn symlinks_are_followed_and_broken_ones_skipped() {
        let memory = Memory::new();
        memory.put("/disk/series/Vol.html", b"page").unwrap();
        memory.create_dir_all("/library").unwrap();
        memory.symlink("/disk/series", "/library/linked").unwrap();
        memory.symlink("/disk/gone", "/library/broken").unwrap();
        let router = serve(&memory, "/library");

        assert_eq!(
            links(&router, "/").await,
            ["<a href=\"/mokuro/0/linked\">linked</a>"]
        );

        assert_eq!(
            links(&router, "/0/linked").await,
            ["<a href=\"/mokuro/0/linked/Vol\">Vol</a>"]
        );

        let (_, body) = fetch(&router, "/0/linked/Vol").await;
        assert_eq!(body, b"page");

        let response = request(&router, "/0/broken").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn other_errors_are_not_hidden() {
        let memory = Memory::new();
        memory.put("/library/group/page.html", b"page").unwrap();
        let router = serve(&memory, "/library");

        for uri in ["/", "/0/group", "/0/group/page"] {
            _ = memory.fail_reads(0, 1, io::ErrorKind::PermissionDenied);
            let response = request(&router, uri).await;
            let status = response.status();
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{uri}");
        }

        let path = FsPath::new("/library/group");
        let error = io::Error::from(io::ErrorKind::PermissionDenied);

        let Err(Error {
            kind: ErrorKind::Other(error),
        }) = found::<()>(Err(error), path)
        else {
            panic!("expected an error which is reported");
        };

        assert_eq!(error.to_string(), "reading /library/group");
    }

    #[tokio::test]
    async fn missing_paths_are_not_found() {
        let router = serve(&Memory::new(), "/missing-library");

        for uri in [
            "/9/group",
            "/9/group/page",
            "/9/group/page/001.jpg",
            "/0/group",
            "/0/group/page",
            "/0/group/page/001.jpg",
        ] {
            let response = request(&router, uri).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }

    #[tokio::test]
    async fn encoded_requests_are_not_found() {
        let memory = Memory::new();
        memory.put("/library/group/page/001.jpg", b"").unwrap();
        memory.put("/sibling/private.html", b"").unwrap();
        memory.put("/outside.txt", b"").unwrap();
        memory.put("/etc/os-release", b"").unwrap();
        memory.put("/etc/os-release.html", b"").unwrap();
        let router = serve(&memory, "/library");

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
            let response = request(&router, uri).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }
}
