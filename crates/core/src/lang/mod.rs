//! `laravel::lang`, which the `laravel-rust` package documents.

mod plural;
mod replace;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Map, Value};

pub use self::replace::Replacements;
use crate::config::Config;
use crate::context::{Context, Internals as _};
use crate::embed::{Embedded, EmbeddedInternals as _, is_plain_path};

/// Returns the current locale, such as `en`: the one [`set_locale`] set for this request,
/// command, or job, or else `APP_LOCALE`.
///
/// # Panics
///
/// Panics when called outside the application's context.
#[track_caller]
#[must_use]
pub fn locale() -> String {
    current_locale(&Context::expect("laravel::lang::locale()"))
}

/// Sets the locale for the rest of the current request, command, or job, such as `es`.
///
/// Laravel doesn't check that the locale has translations. A middleware that reads the locale
/// from the request should check it against the locales the application supports first.
///
/// # Panics
///
/// Panics when called outside the application's context, or when `locale` is empty, contains a
/// slash, a backslash, or a colon, or starts with a dot.
#[track_caller]
pub fn set_locale(locale: &str) {
    assert!(
        is_valid_locale(locale),
        "`{locale}` isn't a valid locale: a locale can't be empty, contain a slash, a backslash, or a colon, or start with a dot"
    );

    let context = Context::expect("laravel::lang::set_locale()");
    *context.local::<CurrentLocale>().lock() = Some(locale.into());
}

/// Returns whether the current locale is `locale`.
///
/// # Panics
///
/// Panics when called outside the application's context.
#[track_caller]
#[must_use]
pub fn is_locale(locale: &str) -> bool {
    self::locale() == locale
}

/// Runs `function` with `locale` as the current locale, then restores the previous locale, as
/// when sending an email in the recipient's language.
///
/// # Panics
///
/// Panics when called outside the application's context, or when `locale` isn't a valid locale,
/// as [`set_locale`] describes.
#[track_caller]
pub fn with_locale<R>(locale: &str, function: impl FnOnce() -> R) -> R {
    let context = Context::expect("laravel::lang::with_locale()");
    let current = context.local::<CurrentLocale>();
    let previous = current.lock().clone();
    set_locale(locale);

    struct Restore(Arc<CurrentLocale>, Option<Arc<str>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            *self.0.lock() = self.1.take();
        }
    }
    let _restore = Restore(current, previous);

    function()
}

/// Translates `key` into the current locale and fills its placeholders, as Laravel's `__`
/// helper does.
///
/// The key is looked up first as written in `lang/{locale}.json`, as in
/// `trans("Welcome!", ())`. Otherwise, a key such as `messages.welcome` reads `welcome` from
/// `lang/{locale}/messages.json`, and then from the fallback locale's file. A key such as
/// `billing::invoices.paid` reads a package's translations. When there's no translation, the
/// key is returned, with its placeholders filled.
///
/// ```
/// # fn example(name: &str) {
/// use laravel::lang::trans;
///
/// let greeting = trans("messages.welcome", [("name", name)]);
/// # }
/// ```
///
/// # Panics
///
/// Panics when called outside the application's context.
#[track_caller]
#[must_use]
pub fn trans(key: &str, replace: impl Replacements) -> String {
    let context = Context::expect("laravel::lang::trans()");
    let line = find(&context, key, &current_locale(&context)).map_or(Cow::Borrowed(key), |(line, _)| line.into());

    replace::make_replacements(&line, &replace.into_replacements())
}

/// Translates `key` and chooses the form of the line for `count`, as Laravel's `trans_choice`
/// helper does.
///
/// A line lists its forms separated by `|`, as in `"apple|apples"`, and the locale's plural rules
/// choose one. A form may start with the counts it is for instead, as in
/// `"{0} No apples|[1,19] Some apples|[20,*] Many apples"`. The `:count` placeholder holds the
/// count unless `replace` gives a value for it.
///
/// # Panics
///
/// Panics when called outside the application's context.
#[track_caller]
#[must_use]
pub fn trans_choice(key: &str, count: impl Count, replace: impl Replacements) -> String {
    let context = Context::expect("laravel::lang::trans_choice()");
    let count = count.count();
    let locale = current_locale(&context);
    let (line, locale) = find(&context, key, &locale).unwrap_or_else(|| (key.to_owned(), locale));

    let mut replacements = replace.into_replacements();
    if !replacements.iter().any(|(name, _)| name == "count") {
        replacements.push(("count".to_owned(), count.to_string()));
    }

    replace::make_replacements(&plural::choose(&line, count, &locale), &replacements)
}

/// Returns whether `key` has a translation in the current locale or the fallback locale.
///
/// # Panics
///
/// Panics when called outside the application's context.
#[track_caller]
#[must_use]
pub fn has(key: &str) -> bool {
    let context = Context::expect("laravel::lang::has()");

    find(&context, key, &current_locale(&context)).is_some()
}

/// Returns the translation of `key` in the current locale or the fallback locale, without filling
/// its placeholders, or `None` when it has none or there's no application context.
///
/// The framework's own crates use this to translate their messages, such as validation
/// messages.
#[must_use]
pub fn line(key: &str) -> Option<String> {
    let context = Context::current()?;

    find(&context, key, &current_locale(&context)).map(|(line, _)| line)
}

/// A count for [`trans_choice`], of any integer type.
pub trait Count: Copy {
    /// The count, saturated to `i64`.
    fn count(self) -> i64;
}

macro_rules! counts {
    ($($type:ty),*) => { $(
        impl Count for $type {
            fn count(self) -> i64 {
                i64::try_from(self).unwrap_or(i64::MAX)
            }
        }
    )* };
}

counts!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

/// Where the application and its packages keep their translations.
///
/// The application's translations are in its `lang` directory. A package registers its own
/// under a namespace with [`LangConfig::namespace`], from a service provider's `register`.
pub struct LangConfig {
    namespaces: BTreeMap<String, LangSource>,
    base_path: PathBuf,
}

impl LangConfig {
    /// Finds translations with keys such as `namespace::group.key` in a directory, or in files
    /// embedded with [`embed!`](crate::embed!), replacing any source for the namespace. A relative
    /// directory resolves against the application's base path.
    ///
    /// The source holds a directory for each locale with a JSON file for each group, so
    /// `billing::invoices.paid` reads `paid` from `en/invoices.json` in English. The application
    /// overrides a package's lines in `lang/vendor/{namespace}/{locale}/{group}.json`.
    ///
    /// ```
    /// # use laravel::lang::LangConfig;
    /// fn lang(lang: &mut LangConfig) {
    ///     // `billing::invoices.paid` reads `packages/billing/lang/en/invoices.json` in English...
    ///     lang.namespace("billing", "packages/billing/lang");
    /// }
    /// ```
    ///
    /// A package embeds its translations so that a deployed binary includes them, as in
    /// `lang.namespace("billing", laravel::embed!("lang"))`.
    pub fn namespace(&mut self, namespace: &str, source: impl Into<LangSource>) -> &mut Self {
        let source = match source.into() {
            LangSource::Directory(directory) if directory.is_relative() => {
                LangSource::Directory(self.base_path.join(directory))
            }
            source => source,
        };
        self.namespaces.insert(namespace.to_owned(), source);
        self
    }
}

impl fmt::Debug for LangConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LangConfig")
            .field("namespaces", &self.namespaces)
            .finish_non_exhaustive()
    }
}

/// What Laravel's own crates do with a [`LangConfig`].
///
/// The `laravel` crate doesn't export this trait, so applications can't call these methods.
pub trait LangConfigInternals {
    /// An empty configuration, whose relative namespace directories resolve against the
    /// application's base path.
    fn new(config: &Config) -> Self;

    /// The application's translations, as configured.
    fn build(self, config: &Config) -> Translator;
}

impl LangConfigInternals for LangConfig {
    fn new(config: &Config) -> Self {
        Self {
            namespaces: BTreeMap::new(),
            base_path: config.app.base_path.clone(),
        }
    }

    fn build(self, config: &Config) -> Translator {
        Translator {
            directory: config.app.base_path.join("lang"),
            namespaces: self.namespaces,
            debug: config.app.debug,
            cache: Cache::default(),
        }
    }
}

/// Where a namespace's translations are: a directory, or files embedded in the binary.
#[derive(Debug, Clone)]
pub enum LangSource {
    /// A directory on disk.
    Directory(PathBuf),
    /// Files embedded with [`embed!`](crate::embed!).
    Embedded(Embedded),
}

impl From<&str> for LangSource {
    fn from(directory: &str) -> Self {
        Self::Directory(directory.into())
    }
}

impl From<String> for LangSource {
    fn from(directory: String) -> Self {
        Self::Directory(directory.into())
    }
}

impl From<&Path> for LangSource {
    fn from(directory: &Path) -> Self {
        Self::Directory(directory.to_owned())
    }
}

impl From<&PathBuf> for LangSource {
    fn from(directory: &PathBuf) -> Self {
        Self::Directory(directory.clone())
    }
}

impl From<PathBuf> for LangSource {
    fn from(directory: PathBuf) -> Self {
        Self::Directory(directory)
    }
}

impl From<Embedded> for LangSource {
    fn from(files: Embedded) -> Self {
        Self::Embedded(files)
    }
}

/// The application's translations, which read each file the first time a lookup needs it.
///
/// Outside debug mode, a file is read once and kept until the application stops. In debug mode,
/// each request, command, or job reads the files again, so edits show without a restart.
pub struct Translator {
    directory: PathBuf,
    namespaces: BTreeMap<String, LangSource>,
    debug: bool,
    cache: Cache,
}

impl fmt::Debug for Translator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Translator")
            .field("directory", &self.directory)
            .field("namespaces", &self.namespaces)
            .field("debug", &self.debug)
            .finish_non_exhaustive()
    }
}

type Lines = Arc<Map<String, Value>>;

/// A file of translations: the JSON file of a locale when `group` is `None`, or else a group's
/// file in the application or in a namespace.
#[derive(Clone, PartialEq, Eq, Hash)]
struct FileKey {
    namespace: Option<String>,
    locale: String,
    group: Option<String>,
}

#[derive(Default)]
struct Cache(Mutex<HashMap<FileKey, Lines>>);

/// The files one context read, in debug mode.
#[derive(Default)]
struct ContextCache(Cache);

#[derive(Default)]
struct CurrentLocale(Mutex<Option<Arc<str>>>);

impl CurrentLocale {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Arc<str>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Translator {
    /// The line for `key` in `locale` or, with `fallback`, the fallback locale, and the locale it
    /// was found in.
    fn get(&self, context: &Context, key: &str, locale: &str, fallback: &str) -> Option<(String, String)> {
        if let Some(line) = self.lines(context, None, locale, None).get(key).and_then(Value::as_str) {
            return Some((line.to_owned(), locale.to_owned()));
        }

        let (namespace, key) = match key.split_once("::") {
            Some((namespace, key)) => (Some(namespace), key),
            None => (None, key),
        };
        let (group, item) = key.split_once('.')?;
        if item.is_empty() {
            return None;
        }

        let fallback = (fallback != locale).then_some(fallback);
        std::iter::once(locale).chain(fallback).find_map(|locale| {
            let lines = self.lines(context, namespace, locale, Some(group));

            lookup(&lines, item).map(|line| (line.to_owned(), locale.to_owned()))
        })
    }

    fn lines(&self, context: &Context, namespace: Option<&str>, locale: &str, group: Option<&str>) -> Lines {
        let key = FileKey {
            namespace: namespace.map(str::to_owned),
            locale: locale.to_owned(),
            group: group.map(str::to_owned),
        };
        let load = || self.load(&key);

        if self.debug {
            context.local::<ContextCache>().0.get_or_load(key.clone(), load)
        } else {
            self.cache.get_or_load(key.clone(), load)
        }
    }

    fn load(&self, key: &FileKey) -> Map<String, Value> {
        if !is_valid_locale(&key.locale) || key.group.as_deref().is_some_and(|group| !is_valid_locale(group)) {
            return Map::new();
        }

        let locale = &key.locale;
        match (&key.namespace, &key.group) {
            (None, None) => read_file(&self.directory.join(format!("{locale}.json"))),
            (None, Some(group)) => read_file(&self.directory.join(locale).join(format!("{group}.json"))),
            (Some(namespace), Some(group)) => {
                let Some(source) = self.namespaces.get(namespace) else {
                    return Map::new();
                };
                let path = format!("{locale}/{group}.json");
                let mut lines = match source {
                    LangSource::Directory(directory) => read_file(&directory.join(&path)),
                    LangSource::Embedded(files) => files
                        .read(&path, self.debug)
                        .map(|bytes| parse(&files.path(&path), &bytes))
                        .unwrap_or_default(),
                };
                let overrides = read_file(&self.directory.join("vendor").join(namespace).join(&path));
                merge(&mut lines, overrides);
                lines
            }
            (Some(_), None) => Map::new(),
        }
    }
}

impl Cache {
    fn get_or_load(&self, key: FileKey, load: impl FnOnce() -> Map<String, Value>) -> Lines {
        if let Some(lines) = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return Arc::clone(lines);
        }

        let lines = Arc::new(load());
        let mut files = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(files.entry(key).or_insert(lines))
    }
}

fn read_file(path: &Path) -> Map<String, Value> {
    match std::fs::read(path) {
        Ok(bytes) => parse(path, &bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(error) => {
            crate::report(crate::Error::msg(format!(
                "the translations in `{}` can't be read: {error}",
                path.display()
            )));
            Map::new()
        }
    }
}

fn parse(path: &Path, bytes: &[u8]) -> Map<String, Value> {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(lines)) => lines,
        Ok(_) => {
            crate::report(crate::Error::msg(format!(
                "the translations in `{}` aren't a JSON object",
                path.display()
            )));
            Map::new()
        }
        Err(error) => {
            crate::report(crate::Error::msg(format!(
                "the translations in `{}` aren't valid JSON: {error}",
                path.display()
            )));
            Map::new()
        }
    }
}

/// Merges `overrides` into `lines`, replacing lines and merging nested groups, as PHP's
/// `array_replace_recursive` does.
fn merge(lines: &mut Map<String, Value>, overrides: Map<String, Value>) {
    for (key, value) in overrides {
        match (lines.get_mut(&key), value) {
            (Some(Value::Object(existing)), Value::Object(value)) => merge(existing, value),
            (_, value) => {
                lines.insert(key, value);
            }
        }
    }
}

/// The line at `item`, which names a line in `lines` or, with dots, a line in nested groups, as
/// `welcome.title` does. At each level, a key that contains dots itself matches too, so
/// `attributes.address.city` finds `{"attributes": {"address.city": "city"}}`.
fn lookup<'a>(lines: &'a Map<String, Value>, item: &str) -> Option<&'a str> {
    if let Some(line) = lines.get(item) {
        return line.as_str();
    }

    item.match_indices('.')
        .find_map(|(dot, _)| lookup(lines.get(&item[..dot])?.as_object()?, &item[dot + 1..]))
}

fn is_valid_locale(locale: &str) -> bool {
    is_plain_path(locale) && !locale.contains('/')
}

fn current_locale(context: &Context) -> String {
    context
        .local::<CurrentLocale>()
        .lock()
        .as_deref()
        .map_or_else(|| context.config().app.locale.clone(), str::to_owned)
}

/// The line for `key` in `locale` or the fallback locale, and the locale it was found in.
fn find(context: &Context, key: &str, locale: &str) -> Option<(String, String)> {
    let translator = context.app().parts.get::<Translator>()?;

    translator.get(context, key, locale, &context.config().app.fallback_locale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(json: &str) -> Map<String, Value> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn items_are_found_as_written_or_through_nested_groups() {
        let lines = lines(
            r#"{"a.b": "flat", "welcome": {"title": "Hi", "nested": {"deep": "Deep"}}, "n": 3,
                "attributes": {"address.city": "city"}}"#,
        );

        assert_eq!(lookup(&lines, "a.b"), Some("flat"));
        assert_eq!(lookup(&lines, "attributes.address.city"), Some("city"));
        assert_eq!(lookup(&lines, "welcome.title"), Some("Hi"));
        assert_eq!(lookup(&lines, "welcome.nested.deep"), Some("Deep"));
        assert_eq!(lookup(&lines, "welcome"), None);
        assert_eq!(lookup(&lines, "welcome.missing"), None);
        assert_eq!(lookup(&lines, "n"), None);
    }

    #[test]
    fn overrides_merge_into_nested_groups() {
        let mut base = lines(r#"{"a": "A", "group": {"x": "X", "y": "Y"}}"#);
        merge(&mut base, lines(r#"{"group": {"y": "Why"}, "b": "B"}"#));

        assert_eq!(base, lines(r#"{"a": "A", "group": {"x": "X", "y": "Why"}, "b": "B"}"#));
    }

    #[test]
    fn locales_cant_leave_the_lang_directory() {
        assert!(is_valid_locale("en"));
        assert!(is_valid_locale("pt_BR"));
        assert!(is_valid_locale("zh-Hant"));
        assert!(!is_valid_locale(""));
        assert!(!is_valid_locale("../secrets"));
        assert!(!is_valid_locale("en/messages"));
        assert!(!is_valid_locale("en\\messages"));
        assert!(!is_valid_locale(".hidden"));
    }
}
