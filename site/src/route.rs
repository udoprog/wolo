/// What the address names. Routes live in the hash, since GitHub Pages has
/// no fallback for other paths: `#/` is the top of the page and `#install`
/// or `#config` jumps to a section on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    anchor: Option<String>,
}

impl Route {
    pub fn parse(hash: &str) -> Self {
        let hash = hash.strip_prefix('#').unwrap_or(hash);

        if hash.starts_with('/') {
            return Self { anchor: None };
        }

        let anchor = (!hash.is_empty()).then(|| hash.to_owned());
        Self { anchor }
    }

    pub fn anchor(&self) -> Option<&str> {
        self.anchor.as_deref()
    }

    pub fn title(&self) -> String {
        String::from("wolo: lightweight network monitoring and Wake-on-LAN")
    }
}
