use core::cell::RefCell;
use core::fmt::Write;
use core::str::FromStr;
use core::{fmt, iter};

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use because::Context;
use macaddr::MacAddr6;
use terrarium::Filesystem;
use toml::Value;

use crate::error::{Message, Result};

trait TakeFlexible
where
    Self: Sized,
{
    fn take_table(key: &str, value: Parser<'_>) -> Option<Self>;

    fn take_value(hosts: Parser<'_>) -> Option<Self>;
}

/// What to do when a configuration file does not exist.
#[derive(Clone, Copy)]
pub enum Missing {
    Ignore,
    Error,
}

/// Loaded configuration file.
#[derive(Default)]
pub struct Config {
    /// Address and port to bind the server to.
    pub bind: Option<String>,
    /// Paths to load landing page configuration from.
    pub home: Vec<PathBuf>,
    /// Loaded hosts.
    pub hosts: Vec<HostConfig>,
    /// Paths to load Mokuro files from.
    pub mokuro: Vec<MokuroConfig>,
}

impl Config {
    /// Push mokuro path.
    pub fn push_mokuro_path(&mut self, path: &Path) {
        self.mokuro.push(MokuroConfig {
            path: path.to_owned(),
        });
    }
}

/// Loaded host configuration.
#[derive(Debug)]
pub struct HostConfig {
    /// Loaded host configurations.
    pub macs: BTreeSet<MacAddr6>,
    /// Host names.
    pub names: BTreeSet<String>,
    /// Preferred host name.
    pub preferred_name: Option<String>,
    /// Whether to ignore this host.
    pub ignore: bool,
}

impl TakeFlexible for HostConfig {
    fn take_table(key: &str, mut parser: Parser<'_>) -> Option<Self> {
        let out = Self {
            macs: parser.take_iter("macs"),
            names: BTreeSet::from([key.to_owned()]),
            preferred_name: parser.take("preferred_name"),
            ignore: parser.take_boolean("ignore").unwrap_or(false),
        };

        parser.check();
        Some(out)
    }

    fn take_value(parser: Parser<'_>) -> Option<Self> {
        let names = BTreeSet::from([parser.parse()?]);

        Some(Self {
            macs: BTreeSet::new(),
            names,
            preferred_name: None,
            ignore: false,
        })
    }
}

/// Loaded mokuro configuration.
#[derive(Debug)]
pub struct MokuroConfig {
    /// Mokuro path.
    pub path: PathBuf,
}

impl TakeFlexible for MokuroConfig {
    fn take_table(key: &str, parser: Parser<'_>) -> Option<Self> {
        let out = Self {
            path: PathBuf::from(key),
        };

        parser.check();
        Some(out)
    }

    fn take_value(parser: Parser<'_>) -> Option<Self> {
        Some(Self {
            path: parser.parse()?,
        })
    }
}

impl Config {
    pub fn add_host(&mut self, new: HostConfig) {
        let host = 'found: {
            for host in &mut self.hosts {
                if new.names.iter().any(|n| host.names.contains(n)) {
                    break 'found host;
                }

                if new.macs.iter().any(|m| host.macs.contains(m)) {
                    break 'found host;
                }
            }

            self.hosts.push(new);
            return;
        };

        for mac in new.macs {
            host.macs.insert(mac);
        }

        for name in new.names {
            host.names.insert(name);
        }

        host.preferred_name = new.preferred_name.or(host.preferred_name.take());
        host.ignore |= new.ignore;
    }

    /// Add to configuration from the given path.
    pub fn add_from_path(
        &mut self,
        fs: &Filesystem,
        path: &Path,
        missing: Missing,
        diag: &Diagnostics,
    ) -> Result<()> {
        let bytes = match (fs.read(path), missing) {
            (Err(error), Missing::Ignore) if error.kind() == ErrorKind::NotFound => return Ok(()),
            (result, _) => result.context(Message::ReadingConfig)?,
        };

        self.add_from_slice(&bytes, diag)
    }

    fn add_from_slice(&mut self, bytes: &[u8], diag: &Diagnostics) -> Result<()> {
        let value: Value = toml::from_slice(bytes).context(Message::ParsingConfig)?;
        let mut parser = Parser::new(value, diag);

        if let Some(bind) = parser.take("bind") {
            self.bind = Some(bind);
        }

        self.home
            .extend(parser.take_iter::<PathBuf, Vec<_>>("home"));

        for host in parser.take_flexible::<HostConfig, Vec<_>>("hosts") {
            self.add_host(host);
        }

        for mokuro in parser.take_flexible::<MokuroConfig, Vec<_>>("mokuro") {
            self.mokuro.push(mokuro);
        }

        parser.check();
        Ok(())
    }

    /// Specify that a given host should be ignored.
    pub fn ignore_host(&mut self, name: &str) {
        let host = 'found: {
            for host in &mut self.hosts {
                if host.names.contains(name) {
                    break 'found host;
                }
            }

            self.hosts.push(HostConfig {
                macs: BTreeSet::new(),
                names: BTreeSet::from([name.to_owned()]),
                preferred_name: None,
                ignore: true,
            });

            return;
        };

        host.ignore = true;
    }
}

#[must_use = "Parser must be consumed to maintain diagnostics"]
struct Parser<'a> {
    value: Value,
    diag: &'a Diagnostics,
}

impl<'a> Parser<'a> {
    fn new(value: Value, diag: &'a Diagnostics) -> Self {
        Self { value, diag }
    }

    fn parse<T>(self) -> Option<T>
    where
        T: FromStr<Err: fmt::Display>,
    {
        let out = match self.value {
            Value::String(value) => match value.parse::<T>() {
                Ok(value) => Some(value),
                Err(error) => {
                    self.diag.error(format_args!("{error}"));
                    None
                }
            },
            other => {
                self.diag
                    .error(format_args!("expected string, found {}", other.type_str()));
                None
            }
        };

        self.diag.pop();
        out
    }

    fn take_any<T>(&mut self, key: &str, parser: impl FnOnce(Value) -> T) -> T
    where
        T: Default,
    {
        let Value::Table(table) = &mut self.value else {
            return T::default();
        };

        let Some(value) = table.remove(key) else {
            return T::default();
        };

        self.diag.key(key);
        let value = parser(value);
        self.diag.pop();
        value
    }

    fn take_iter<T, U>(&mut self, key: &str) -> U
    where
        T: FromStr<Err: fmt::Display>,
        U: FromIterator<T> + Default,
    {
        self.take_any(key, |value| match value {
            Value::String(value) => match value.parse::<T>() {
                Ok(value) => U::from_iter([value]),
                Err(error) => {
                    self.diag.error(format_args!("{error}"));
                    U::default()
                }
            },
            Value::Array(values) => {
                let mut iter = values.into_iter().enumerate();

                let it = iter::from_fn(|| {
                    loop {
                        let (index, value) = iter.next()?;
                        self.diag.index(index);

                        // This leaves the index when it is done.
                        let Some(value) = Parser::new(value, self.diag).parse() else {
                            continue;
                        };

                        return Some(value);
                    }
                });

                U::from_iter(it)
            }
            other => {
                self.diag
                    .error(format_args!("expected string, found {}", other.type_str()));
                U::default()
            }
        })
    }

    fn take<T>(&mut self, key: &str) -> Option<T>
    where
        T: FromStr<Err: fmt::Display>,
    {
        self.take_any(key, |value| match value {
            Value::String(value) => match value.parse::<T>() {
                Ok(value) => Some(value),
                Err(error) => {
                    self.diag.error(format_args!("{error}"));
                    None
                }
            },
            other => {
                self.diag
                    .error(format_args!("expected string, found {}", other.type_str()));
                None
            }
        })
    }

    fn take_boolean(&mut self, key: &str) -> Option<bool> {
        self.take_any(key, |value| match value {
            Value::Boolean(value) => Some(value),
            other => {
                self.diag
                    .error(format_args!("expected boolean, found {}", other.type_str()));
                None
            }
        })
    }

    fn take_flexible<T, U>(&mut self, key: &str) -> U
    where
        T: TakeFlexible,
        U: FromIterator<T> + Default,
    {
        self.take_any(key, |value| match value {
            Value::Table(table) => {
                let mut it = table.into_iter();

                let it = iter::from_fn(|| {
                    loop {
                        let (key, value) = it.next()?;
                        self.diag.key(&key);

                        let Some(value) = T::take_table(&key, Parser::new(value, self.diag)) else {
                            continue;
                        };

                        return Some(value);
                    }
                });

                U::from_iter(it)
            }
            Value::Array(values) => {
                let mut it = values.into_iter().enumerate();

                let it = iter::from_fn(|| {
                    loop {
                        let (index, value) = it.next()?;
                        self.diag.index(index);

                        let Some(value) = T::take_value(Parser::new(value, self.diag)) else {
                            continue;
                        };

                        return Some(value);
                    }
                });

                U::from_iter(it)
            }
            value => {
                self.diag.error(format_args!(
                    "expected table or array, found {}",
                    value.type_str()
                ));

                U::default()
            }
        })
    }

    fn check(self) {
        match self.value {
            Value::Table(table) => {
                for (key, value) in table {
                    self.diag.key(&key);
                    self.diag
                        .error(format_args!("unexpected key of type {}", value.type_str()));
                    self.diag.pop();
                }
            }
            value => {
                self.diag.error(format_args!(
                    "unexpected value of type {}",
                    value.type_str()
                ));
            }
        }

        self.diag.pop();
    }
}

enum Step {
    Key(String),
    Index(usize),
}

struct DiagnosticsInner {
    path: Vec<Step>,
    errors: Vec<String>,
}

/// Collected diagnostics.
pub struct Diagnostics {
    inner: RefCell<DiagnosticsInner>,
}

impl Diagnostics {
    /// Construct new empty diagnostics.
    pub fn new() -> Self {
        Self {
            inner: RefCell::new(DiagnosticsInner {
                path: Vec::new(),
                errors: Vec::new(),
            }),
        }
    }

    /// Convert into errors.
    pub(crate) fn into_errors(self) -> Vec<String> {
        self.inner.into_inner().errors
    }
}

impl Diagnostics {
    fn index(&self, index: usize) {
        self.inner.borrow_mut().path.push(Step::Index(index));
    }

    fn key(&self, key: &str) {
        self.inner.borrow_mut().path.push(Step::Key(key.to_owned()));
    }

    fn pop(&self) {
        self.inner.borrow_mut().path.pop();
    }

    fn error(&self, message: impl fmt::Display) {
        let mut error = String::new();
        let mut this = self.inner.borrow_mut();

        for step in &this.path {
            match step {
                Step::Key(key) => {
                    error.push('.');

                    if key.contains('.') {
                        error.push('"');
                        error.push_str(key);
                        error.push('"');
                    } else {
                        error.push_str(key);
                    }
                }
                Step::Index(index) => {
                    error.push('[');
                    error.push_str(&index.to_string());
                    error.push(']');
                }
            }
        }

        if !error.is_empty() {
            error.push_str(": ");
        }

        _ = write!(error, "{}", message);
        this.errors.push(error);
    }
}

#[cfg(test)]
mod tests {
    use terrarium::Memory;

    use super::*;

    fn load(files: &[&str]) -> Config {
        let mut config = Config::default();

        for file in files {
            let diag = Diagnostics::new();
            config.add_from_slice(file.as_bytes(), &diag).unwrap();
            assert_eq!(diag.into_errors(), Vec::<String>::new());
        }

        config
    }

    fn errors(file: &str) -> Vec<String> {
        let diag = Diagnostics::new();

        Config::default()
            .add_from_slice(file.as_bytes(), &diag)
            .unwrap();

        diag.into_errors()
    }

    #[test]
    fn errors_name_the_key() {
        assert_eq!(
            errors("bind = 1\nhome = true"),
            [
                ".bind: expected string, found integer",
                ".home: expected string, found boolean",
            ]
        );
    }

    #[test]
    fn unknown_keys_are_errors() {
        assert_eq!(
            errors("bin = \"x\"\n[hosts.a]\nmac = []\n[mokuro.\"/a\"]\nname = 1"),
            [
                ".hosts.a.mac: unexpected key of type array",
                ".mokuro./a.name: unexpected key of type integer",
                ".bin: unexpected key of type string",
            ]
        );
    }

    #[test]
    fn keys_with_dots_are_quoted() {
        assert_eq!(
            errors("[hosts.\"example.com\"]\nignore = 1"),
            [".hosts.\"example.com\".ignore: expected boolean, found integer"]
        );
    }

    #[test]
    fn hosts_have_to_be_a_table_or_array() {
        assert_eq!(
            errors("hosts = \"a\""),
            [".hosts: expected table or array, found string"]
        );

        assert_eq!(
            errors("[hosts]\na = 1"),
            [".hosts.a: unexpected value of type integer"]
        );
    }

    #[test]
    fn errors_name_every_bad_entry() {
        assert_eq!(
            errors("home = [1, \"a.md\", true]\nhosts = [1, \"a\", {}]"),
            [
                ".home[0]: expected string, found integer",
                ".home[2]: expected string, found boolean",
                ".hosts[0]: expected string, found integer",
                ".hosts[2]: expected string, found table",
            ]
        );
    }

    #[test]
    fn bad_mac_address_is_an_error() {
        let errors = errors(
            "[hosts.a]\nmacs = [\"00:11:22:33:44:55\", \"nope\"]\n[hosts.b]\nmacs = \"nope\"",
        );

        let [a, b] = errors.as_slice() else {
            panic!("expected two errors: {errors:?}");
        };

        assert!(a.starts_with(".hosts.a.macs[1]: "), "{a}");
        assert!(b.starts_with(".hosts.b.macs: "), "{b}");
    }

    #[test]
    fn later_config_keeps_earlier_keys() {
        let config = load(&[
            r#"
            bind = "localhost:3000"
            home = "a.md"
            hosts = ["a"]
            mokuro = ["/a"]
            "#,
            "",
        ]);

        assert_eq!(config.bind.as_deref(), Some("localhost:3000"));
        assert_eq!(config.home, [PathBuf::from("a.md")]);
        assert_eq!(config.hosts.len(), 1);
        assert_eq!(config.mokuro.len(), 1);
    }

    #[test]
    fn later_config_adds_to_earlier() {
        let config = load(&[
            r#"
            bind = "localhost:3000"
            home = "a.md"
            "#,
            r#"
            bind = "localhost:4000"
            home = ["b.md", "c.md"]
            "#,
        ]);

        assert_eq!(config.bind.as_deref(), Some("localhost:4000"));
        assert_eq!(config.home, ["a.md", "b.md", "c.md"].map(PathBuf::from));
    }

    #[test]
    fn missing_config_is_only_ignored_when_optional() {
        let fs = Filesystem::from(Memory::new());
        let path = Path::new("/etc/wolo/config.toml");
        let diag = Diagnostics::new();

        Config::default()
            .add_from_path(&fs, path, Missing::Ignore, &diag)
            .unwrap();

        let error = Config::default()
            .add_from_path(&fs, path, Missing::Error, &diag)
            .unwrap_err();

        assert_eq!(error.to_string(), "failed to read config file");
    }

    #[test]
    fn unreadable_config_is_an_error_when_optional() {
        let memory = Memory::new();
        let path = Path::new("/etc/wolo/config.toml");
        memory.put(path, b"bind = \"localhost:3000\"").unwrap();
        _ = memory.fail_reads(0, 1, ErrorKind::PermissionDenied);

        let fs = Filesystem::from(memory);
        let diag = Diagnostics::new();
        let mut config = Config::default();

        let error = config
            .add_from_path(&fs, path, Missing::Ignore, &diag)
            .unwrap_err();

        assert_eq!(error.to_string(), "failed to read config file");

        config
            .add_from_path(&fs, path, Missing::Ignore, &diag)
            .unwrap();

        assert_eq!(config.bind.as_deref(), Some("localhost:3000"));
    }
}
