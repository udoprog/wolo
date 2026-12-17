//! wolo's site: what wolo is for, how to configure it and how to install it.

mod home;
mod route;

/// The site's own classes (`style/`), written by trug.
#[path = "style.rs"]
mod class;

pub const GITHUB: &str = "https://github.com/udoprog/wolo";

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use yew::prelude::*;

use sockel::{BrandLogo, Cluster, Gap, Justify};

use route::Route;

/// GitHub's logo, beside a label which names it.
pub fn github_logo() -> Html {
    html! {
        <BrandLogo src={class::Icon::GithubInvertocatBlack.url()}
            dark={class::Icon::GithubInvertocatWhite.url()}
            alt="" />
    }
}

fn current_route() -> Route {
    let hash = web_sys::window()
        .and_then(|w| w.location().hash().ok())
        .unwrap_or_default();
    Route::parse(&hash)
}

/// Names the page in the window's title and shows its anchor, else its top.
fn show(route: &Route) {
    let Some(window) = web_sys::window() else {
        return;
    };

    let document = window.document();

    if let Some(document) = &document {
        document.set_title(&route.title());
    }

    let target = route
        .anchor()
        .and_then(|id| document?.get_element_by_id(id));

    match target {
        Some(target) => target.scroll_into_view(),
        None => window.scroll_to_with_x_and_y(0.0, 0.0),
    }
}

#[function_component]
fn App() -> Html {
    let route = use_state(current_route);

    {
        let route = route.clone();

        use_effect_with((), move |()| {
            let listener = Closure::<dyn Fn()>::new(move || route.set(current_route()));
            let window = web_sys::window();

            if let Some(window) = &window {
                let _ = window.add_event_listener_with_callback(
                    "hashchange",
                    listener.as_ref().unchecked_ref(),
                );
            }

            move || {
                if let Some(window) = window {
                    let _ = window.remove_event_listener_with_callback(
                        "hashchange",
                        listener.as_ref().unchecked_ref(),
                    );
                }
            }
        });
    }

    use_effect_with((*route).clone(), show);

    html! {
        <>
            <header class={class::BAR}>
                <Cluster justify={Justify::Between} class={class::BAR_INNER}>
                    <a href="#/" class={class::BRAND}>{ "wolo" }</a>
                    <Cluster tag="nav" gap={Gap::Loose}>
                        <a href="#screenshots" class={class::BAR_LINK}>{ "Screenshots" }</a>
                        <a href="#config" class={class::BAR_LINK}>{ "Configuration" }</a>
                        <a href="#install" class={class::BAR_LINK}>{ "Install" }</a>
                        <a href={GITHUB} class={class::BAR_LINK}>{ github_logo() }{ " GitHub" }</a>
                    </Cluster>
                </Cluster>
            </header>
            <home::Home />
            <footer class={class::FOOTER}>
                <Cluster gap={Gap::Loose} justify={Justify::Center}>
                    <a href={GITHUB}>{ github_logo() }{ " GitHub" }</a>
                    <a href={format!("{GITHUB}/releases")}>{ "Releases" }</a>
                    <span>{ "MIT or Apache-2.0" }</span>
                </Cluster>
            </footer>
        </>
    }
}

fn main() {
    yew::Renderer::<App>::new().render();
}
