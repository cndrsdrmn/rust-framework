//! Translations of your application's text into other languages, read from JSON files in the
//! `lang` directory.
//!
//! [`trans`] translates a key into the current [`locale`], and [`trans_choice`] chooses between
//! the singular and plural forms of a line. A key with a dot reads a group's file, so
//! `messages.welcome` is `welcome` in `lang/es/messages.json` when the locale is `es`. Any other key
//! is looked up as written in `lang/es.json`:
//!
//! ```no_run
//! use laravel::lang::{set_locale, trans, trans_choice};
//!
//! # fn example() {
//! set_locale("es");
//!
//! let welcome = trans("messages.welcome", [("name", "Taylor")]);
//! let apples = trans_choice("messages.apples", 3, ());
//! let thanks = trans("Thank you for your order!", ());
//! # }
//! ```
//!
//! `APP_LOCALE` sets the locale, and `APP_FALLBACK_LOCALE` the locale whose lines stand in for
//! the ones the current locale doesn't translate. See
//! [Localization](https://github.com/laravel/rust-framework/blob/0.x/docs/localization.md).

pub(crate) use laravel_core::lang::*;
#[doc(inline)]
pub use laravel_core::lang::{
    Count, LangConfig, LangSource, Replacements, has, is_locale, locale, set_locale, trans, trans_choice, with_locale,
};
