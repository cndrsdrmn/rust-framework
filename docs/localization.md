# Localization

- [Introduction](#introduction)
    - [Configuring the locale](#configuring-the-locale)
- [Defining translation strings](#defining-translation-strings)
    - [Using translation strings as keys](#using-translation-strings-as-keys)
    - [Using short keys](#using-short-keys)
- [Retrieving translation strings](#retrieving-translation-strings)
    - [Replacing parameters in translation strings](#replacing-parameters)
    - [Pluralization](#pluralization)
- [Changing the locale](#changing-the-locale)
    - [Setting the locale for each request](#setting-the-locale-for-each-request)
    - [Running code in another locale](#running-code-in-another-locale)
- [Translations in views](#translations-in-views)
- [Translating validation messages](#translating-validation-messages)
- [Translations from packages](#translations-from-packages)
- [Reloading and deploying translations](#reloading-and-deploying-translations)

<a name="introduction"></a>
## Introduction

Laravel's localization features let you show your application's text in more than one language. Translations live in JSON files in the `lang` directory at the root of your application, with a file or directory for each language:

```text
/lang
    /en
        messages.json
    /es
        messages.json
    es.json
```

`laravel::lang::trans` looks up a translation in the current locale and returns it:

```rust
use laravel::lang::trans;

pub async fn show() -> String {
    trans("messages.welcome", ())
}
```

<a name="configuring-the-locale"></a>
### Configuring the locale

Your application's default locale is set by the `APP_LOCALE` environment variable, and defaults to `en`. When the current locale doesn't translate a line, Laravel uses the line from the fallback locale instead, which `APP_FALLBACK_LOCALE` sets:

```ini
APP_LOCALE=es
APP_FALLBACK_LOCALE=en
```

Read the current locale with `laravel::lang::locale`, and check it with `is_locale`:

```rust
use laravel::lang::{is_locale, locale};

let current = locale();

if is_locale("en") {
    // ...
}
```

<a name="defining-translation-strings"></a>
## Defining translation strings

<a name="using-translation-strings-as-keys"></a>
### Using translation strings as keys

An application with many translatable strings can get hard to manage when every string needs a short key that you must remember while writing your views. Instead, you may use the default translation of a string, in your default locale, as its key. A file such as `lang/es.json` translates these keys for one locale:

```json
{
    "I love programming.": "Me encanta programar."
}
```

`trans("I love programming.", ())` returns `Me encanta programar.` when the locale is `es`. When the current locale has no `lang/{locale}.json` file, or the file doesn't translate the key, Laravel returns the key itself, so your default language needs no file at all.

<a name="using-short-keys"></a>
### Using short keys

You may instead group translations into files under a directory for each locale, such as `lang/en/messages.json`, and refer to each one with the file's name and the line's key, separated by a dot:

```json
{
    "welcome": "Welcome to our application!",
    "dashboard": {
        "title": "Your dashboard"
    }
}
```

`trans("messages.welcome", ())` reads `welcome` from `messages.json` in the current locale's directory, and `trans("messages.dashboard.title", ())` reads the nested `title`. When the current locale doesn't translate the key, Laravel looks in the fallback locale's file, and when neither does, it returns the key itself, such as `messages.welcome`, so a missing translation is easy to spot.

To check whether a key has a translation in the current locale or the fallback locale, call `has`:

```rust
if laravel::lang::has("messages.welcome") {
    // ...
}
```

<a name="retrieving-translation-strings"></a>
## Retrieving translation strings

`trans` checks for a translation in `lang/{locale}.json` first, with the key as written, and then reads a short key from its group's file. So you may call `trans` for both kinds of key:

```rust
use laravel::lang::trans;

let welcome = trans("messages.welcome", ());
let love = trans("I love programming.", ());
```

<a name="replacing-parameters"></a>
### Replacing parameters in translation strings

A translation may contain placeholders, each a name prefixed with a `:`:

```json
{
    "welcome": "Welcome, :name"
}
```

Pass the values for the placeholders as the second argument of `trans`:

```rust
let welcome = trans("messages.welcome", [("name", "Dayle")]);
```

The second argument takes a list of pairs, a `HashMap` or `BTreeMap`, or `()` for none. When the values have different types, build them with the [`data!`](views.md#passing-data-to-views) macro instead:

```rust
use laravel::view::data;

let line = trans("messages.cart", data! { name => user.name, count => 3 });
```

If a placeholder is written in capitals, or with its first letter capitalized, the value is capitalized to match:

```json
{
    "welcome": "Welcome, :NAME",
    "goodbye": "Goodbye, :Name"
}
```

`trans` inserts values as written. A translation that you display in a [view](#translations-in-views) is HTML-escaped like any other value.

<a name="pluralization"></a>
### Pluralization

Languages have different rules for pluralization, so a translation lists its forms, separated by a `|`:

```json
{
    "apples": "There is one apple|There are many apples"
}
```

`trans_choice` chooses the form for a count, by the plural rules of the locale the translation came from:

```rust
use laravel::lang::trans_choice;

let apples = trans_choice("messages.apples", 10, ());
```

A form may start with the counts it is for instead. `{0}` matches one count, `[1,19]` a range, and `[20,*]` every count from 20:

```json
{
    "apples": "{0} There are none|[1,19] There are some|[20,*] There are many"
}
```

The `:count` placeholder holds the count, unless you pass a value for it yourself:

```json
{
    "apples": "{0} There are none|{1} There is one|[2,*] There are :count"
}
```

`trans_choice` accepts a count of any integer type, so you may pass a list's length:

```rust
let apples = trans_choice("messages.apples", basket.len(), ());
```

<a name="changing-the-locale"></a>
## Changing the locale

`set_locale` changes the locale for the rest of the current request, console command, or queued job. Other requests keep their own locale:

```rust
use laravel::lang::set_locale;

set_locale("es");
```

A locale is the name of its directory in `lang`, such as `es` or `pt_BR`, so `set_locale` panics when a locale is empty, contains a slash, a backslash, or a colon, or starts with a dot. Laravel doesn't check that a locale has translations, so check a locale from the request against the locales your application supports before you set it.

<a name="setting-the-locale-for-each-request"></a>
### Setting the locale for each request

To choose a locale for each request, such as from a user's preference or the `Accept-Language` header, write a [middleware](middleware.md). This middleware, in `src/http/middleware.rs`, sets the locale from the header when the application supports it:

```rust
use laravel::http::{Middleware, Next, Request, Response};
use laravel::lang::set_locale;

const LOCALES: [&str; 2] = ["en", "es"];

pub struct SetLocale;

impl Middleware for SetLocale {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let preferred = request
            .header("accept-language")
            .and_then(|header| header.split(',').next())
            .map(|language| language.split(['-', ';']).next().unwrap_or_default().trim());

        if let Some(locale) = preferred.filter(|locale| LOCALES.contains(locale)) {
            set_locale(locale);
        }

        Ok(next.run(request).await)
    }
}
```

Then append it to the `web` middleware group in `src/main.rs`:

```rust
.with_middleware(|middleware, _| {
    middleware.web(|web| {
        web.append(SetLocale);
    });
})
```

<a name="running-code-in-another-locale"></a>
### Running code in another locale

To translate a few lines in another locale without changing the locale of the request, such as an email to a user who reads another language, call `with_locale`. It runs a closure with the locale you give, then restores the previous locale:

```rust
use laravel::lang::{trans, with_locale};

let subject = with_locale(&user.locale, || trans("mail.welcome.subject", ()));
```

<a name="translations-in-views"></a>
## Translations in views

[Views](views.md) translate with the `__` function, which takes the same keys as `trans`. Pass the values for placeholders as keyword arguments, or as a map:

```html
<h1>{{ __("messages.welcome", name=user.name) }}</h1>

<p>{{ __("I love programming.") }}</p>

<p>{{ __("messages.welcome", {"name": user.name}) }}</p>
```

`trans` is another name for `__`, `trans_choice` chooses a plural form, and `locale` returns the current locale, which you may use for the document's language:

```html
<html lang="{{ locale() }}">
    <p>{{ trans_choice("messages.apples", apples|length) }}</p>
</html>
```

The functions escape HTML in the translation, like any other value. To display a translation that contains HTML, add the `safe` filter: `{{ __("messages.terms")|safe }}`. Only do this for translations you wrote yourself, never with placeholder values from users.

<a name="translating-validation-messages"></a>
## Translating validation messages

Laravel looks up the message of each built-in [validation](validation.md) rule in the current locale's `validation.json` file, under the rule's name, before using the rule's English message. The same file may name your fields under `attributes`, and replace a rule's message for one field under `custom`. For example, `lang/es/validation.json`:

```json
{
    "required": "El campo :attribute es obligatorio.",
    "max_length": "El campo :attribute no debe tener más de :max caracteres.",
    "attributes": {
        "email": "correo electrónico",
        "tags.*": "etiqueta"
    },
    "custom": {
        "email": {
            "required": "Necesitamos tu :attribute."
        }
    }
}
```

The keys are the names of the rules you write in `#[validate(...)]`, such as `required`, `max_length`, and `email`, and the messages use the [same placeholders](validation.md#custom-messages-and-labels). `tags.*` names every item of the `tags` list.

A message you give a rule with `.message(...)`, and a field's `label` and `invalid` messages, are used as written, ahead of the translations. A rule or attribute the current locale doesn't translate uses the fallback locale's translation, and then the English default.

<a name="translations-from-packages"></a>
## Translations from packages

A [package](packages.md) ships its translations by embedding them in the binary with `laravel::embed!`, then registering them under a namespace in its service provider:

```rust
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

pub struct BillingServiceProvider;

impl ServiceProvider for BillingServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.lang().namespace("billing", laravel::embed!("lang"));
    }
}
```

The package's translations are in a directory for each locale, such as `lang/en/invoices.json`, and their keys start with the namespace and `::`, as in `trans("billing::invoices.paid", ())`.

To change a package's translations, put the lines you want to change in your application's `lang/vendor/{namespace}/{locale}` directory, such as `lang/vendor/billing/en/invoices.json`. Laravel merges them over the package's lines, so you only write the lines you change.

<a name="reloading-and-deploying-translations"></a>
## Reloading and deploying translations

Laravel reads a translation file the first time a lookup needs it. In [debug mode](configuration.md#debug-mode), each request reads the files again, so your edits show when you refresh the browser. Outside debug mode, Laravel keeps each file until the application restarts.

When a file isn't valid JSON, Laravel [reports](errors.md#reporting-errors) the error and translates nothing from the file, so its keys show instead.

Your application reads `lang` at runtime rather than building it into the binary, so deploy the `lang` directory alongside your binary under your application's [base path](configuration.md#the-base-path), as you do with `resources/views`.
