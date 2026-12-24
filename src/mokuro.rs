use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use because::Context as _;
use serde::Serialize;
use tokio::fs;

use crate::Error;
use crate::config::Config;
use crate::error::Message;
use crate::utils::Templates;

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

async fn list_all(State(S { templates, config }): State<S>) -> Result<Html<String>, Error> {
    #[derive(Serialize)]
    struct Context {
        links: Vec<Link>,
    }

    let mut links = Vec::new();

    for (n, m) in config.mokuro.iter().enumerate() {
        let reading = || Message::Reading(m.path.clone());
        let mut d = fs::read_dir(&m.path).await.with_context(reading)?;

        while let Some(d) = d.next_entry().await.with_context(reading)? {
            let d = d.path();

            let Some(file_name) = d.file_name().and_then(|s| s.to_str()) else {
                continue;
            };

            links.push(Link {
                title: file_name.to_owned(),
                href: format!("/mokuro/{n}/{file_name}"),
            });
        }
    }

    let context = Context { links };

    let o = templates.render("mokuro.html", &context)?;
    Ok(Html(o))
}

async fn list_one(
    State(S { templates, config }): State<S>,
    Path((n, group)): Path<(usize, String)>,
) -> Result<Html<String>, Error> {
    #[derive(Serialize)]
    struct Context {
        links: Vec<Link>,
    }

    let mut links = Vec::new();

    'done: {
        let Some(config) = config.mokuro.get(n) else {
            break 'done;
        };

        let path = resolve(&config.path, &[&group]).ok_or_else(Error::not_found)?;
        let reading = || Message::Reading(path.clone());
        let mut d = fs::read_dir(&path).await.with_context(reading)?;

        while let Some(d) = d.next_entry().await.with_context(reading)? {
            let d = d.path();

            if !matches!(d.extension().and_then(|s| s.to_str()), Some("html")) {
                continue;
            }

            let Some(file_name) = d.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };

            links.push(Link {
                title: file_name.to_owned(),
                href: format!("/mokuro/{n}/{group}/{file_name}"),
            });
        }
    };

    let context = Context { links };

    let o = templates.render("mokuro.html", &context)?;
    Ok(Html(o))
}

async fn load(
    State(S { config, .. }): State<S>,
    Path((n, group, name)): Path<(usize, String, String)>,
) -> Result<Html<Vec<u8>>, Error> {
    let Some(config) = config.mokuro.get(n) else {
        return Err(Error::not_found());
    };

    let mut p = resolve(&config.path, &[&group, &name]).ok_or_else(Error::not_found)?;
    p.set_extension("html");

    let bytes = fs::read(&p).await.with_context(|| Message::Reading(p))?;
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
    let bytes = fs::read(&p).await.with_context(|| Message::Reading(p))?;
    Ok(([(header::CONTENT_TYPE, mime.as_ref())], bytes).into_response())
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
