use core::error::Error;
use core::{iter, str};

use std::sync::Arc;

use because::Context;
use minijinja::Environment;
use minijinja::syntax::SyntaxConfig;
use minijinja::value::Serde;
use relative_path::RelativePath;
use serde::Serialize;

use crate::embed;
use crate::error::{Message, Result};

/// Handler for templates.
#[derive(Clone)]
pub(crate) struct Templates {
    env: Arc<Environment<'static>>,
}

impl Templates {
    /// Render a template by name.
    pub(crate) fn render(&self, name: &str, context: impl Serialize) -> Result<String> {
        self.env
            .get_template(name)
            .and_then(|template| template.render(Serde(context)))
            .with_context(|| Message::RenderingTemplate(name.to_owned()))
    }
}

pub(crate) fn load_templates() -> Result<Templates, minijinja::Error> {
    let mut env = Environment::new();
    env.set_syntax(
        SyntaxConfig::builder()
            .keep_trailing_newline(false)
            .trim_blocks(true)
            .lstrip_blocks(true)
            .build()?,
    );

    for name in embed::iter() {
        let path = RelativePath::new(name.as_ref());

        let Some(content) = embed::get(path.as_str()) else {
            continue;
        };

        if path.extension() != Some("html") {
            continue;
        }

        let Ok(content) = str::from_utf8(content.data.as_ref()) else {
            continue;
        };

        env.add_template_owned(path.as_str().to_owned(), content.to_owned())?;
    }

    env.add_filter("hex", |value: u16| Ok(format!("0x{:x}", value)));
    Ok(Templates { env: Arc::new(env) })
}

/// Format an error followed by its causes.
pub(crate) fn error_chain(error: &dyn Error) -> String {
    let mut out = error.to_string();

    for cause in iter::successors(error.source(), |&e| e.source()) {
        out.push_str(": ");
        out.push_str(&cause.to_string());
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_chain_includes_every_cause() {
        let error = "x".parse::<u32>().context(Message::ListenFd);
        let error = error.context(Message::Pinger).unwrap_err();

        assert_eq!(
            error_chain(&error),
            "pinger: setting up listen fd: invalid digit found in string"
        );
    }
}
