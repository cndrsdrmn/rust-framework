use std::path::{Path, PathBuf};

use laravel::Application;
use laravel::config::Env;
use laravel::config::session::Driver;
use laravel::container::Registrar;
use laravel::crypt::{Cipher, Encrypter};
use laravel::foundation::ServiceProvider;
use laravel::http::{Json, Middleware, Next, Request, Response};
use laravel::lang::{has, is_locale, locale, set_locale, trans, trans_choice, with_locale};
use laravel::routing::Router;
use laravel::testing::MakesHttpRequests;
use laravel::validation::{Valid, Validate};
use laravel::view::{data, view};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::support::TempDir;

const ENGLISH: &str = r#"{
    "welcome": "Welcome, :name!",
    "apples": "{0} No apples|{1} One apple|[2,*] :count apples",
    "nested": {"title": "Nested title"},
    "only_english": "Only in English"
}"#;

const SPANISH: &str = r#"{
    "welcome": "¡Bienvenido, :Name!",
    "apples": "una manzana|:count manzanas"
}"#;

fn root(name: &str) -> TempDir {
    TempDir::with_files(
        &format!("lang-{name}"),
        &[
            ("lang/en/messages.json", ENGLISH),
            ("lang/es/messages.json", SPANISH),
            (
                "lang/es.json",
                r#"{"Thank you!": "¡Gracias!", "Hi :name": "Hola :name"}"#,
            ),
            (
                "lang/en/validation.json",
                r#"{"attributes": {"email": "email address"}}"#,
            ),
            (
                "lang/es/validation.json",
                r#"{
                    "required": "El campo :attribute es obligatorio.",
                    "max_length": "El campo :attribute no debe tener más de :max caracteres.",
                    "attributes": {"name": "nombre", "tags.*": "etiqueta"},
                    "custom": {"email": {"required": "Necesitamos tu :attribute."}}
                }"#,
            ),
            (
                "resources/views/greeting.html",
                r#"{{ locale() }}: {{ __("messages.welcome", name=name) }} {{ trans("Thank you!") }} {{ trans_choice("messages.apples", count) }} {{ __("messages.welcome", {"name": "<b>"}) }}"#,
            ),
        ],
    )
}

struct BillingServiceProvider {
    lang: PathBuf,
}

impl ServiceProvider for BillingServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.lang().namespace("billing", &self.lang);
    }
}

/// Sets the locale from the `Accept-Language` header when the application supports it.
struct SetLocale;

impl Middleware for SetLocale {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if let Some(language) = request.header("accept-language")
            && ["en", "es"].contains(&language)
        {
            set_locale(language);
        }

        Ok(next.run(request).await)
    }
}

#[derive(Debug, Deserialize, Serialize, Validate)]
#[validate(anyone)]
struct Signup {
    #[validate(required, max_length(3))]
    name: String,
    #[validate(required)]
    email: String,
    #[validate(each(max_length(2)))]
    tags: Option<Vec<String>>,
}

fn app(root: &Path, env: &[(&str, &str)]) -> Application {
    let mut variables = vec![("APP_BASE_PATH", root.to_str().unwrap())];
    variables.extend_from_slice(env);
    let lang = root.join("vendor/billing/lang");

    Application::configure()
        .replace_env(Env::from_iter(variables))
        .with_config(|config, _| {
            config.app.key = Some(Encrypter::generate_key(Cipher::Aes256Cbc));
            config.session.driver = Driver::Memory;
        })
        .with_providers(|providers| {
            providers.add(BillingServiceProvider { lang });
        })
        .with_routing(|routing, _| {
            routing.web(|route: &mut Router| {
                route.get("/greeting", || async {
                    view("greeting", data! { name => "ada", count => 3 })
                });
                route.get("/welcome", || async { trans("messages.welcome", [("name", "Ada")]) });
                route.post("/signup", |Valid(input): Valid<Signup>| async { Json(input) });
            });
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(SetLocale);
            });
        })
        .create()
}

async fn scoped<R>(root: &Path, env: &[(&str, &str)], work: impl AsyncFnOnce() -> R) -> R {
    app(root, env).scope(work).await
}

#[tokio::test]
async fn keys_read_the_current_locales_group_files() {
    let root = root("groups");

    scoped(&root, &[], async || {
        assert_eq!(locale(), "en");
        assert_eq!(trans("messages.welcome", [("name", "Taylor")]), "Welcome, Taylor!");
        assert_eq!(trans("messages.nested.title", ()), "Nested title");

        set_locale("es");
        assert!(is_locale("es"));
        assert_eq!(trans("messages.welcome", [("name", "taylor")]), "¡Bienvenido, Taylor!");
    })
    .await;
}

#[tokio::test]
async fn app_locale_sets_the_default_locale() {
    let root = root("env");

    scoped(&root, &[("APP_LOCALE", "es")], async || {
        assert_eq!(locale(), "es");
        assert_eq!(trans("Thank you!", ()), "¡Gracias!");
    })
    .await;
}

#[tokio::test]
async fn json_files_translate_keys_as_written() {
    let root = root("json");

    scoped(&root, &[], async || {
        set_locale("es");
        assert_eq!(trans("Thank you!", ()), "¡Gracias!");
        assert_eq!(trans("Hi :name", [("name", "Ada")]), "Hola Ada");
    })
    .await;
}

#[tokio::test]
async fn missing_lines_fall_back_then_return_the_key() {
    let root = root("fallback");

    scoped(&root, &[], async || {
        set_locale("es");
        assert_eq!(trans("messages.only_english", ()), "Only in English");
        assert!(has("messages.only_english"));
        assert!(!has("messages.missing"));
        assert_eq!(trans("messages.missing", ()), "messages.missing");
        assert_eq!(trans("Goodbye, :name", [("name", "Ada")]), "Goodbye, Ada");
        assert_eq!(trans("messages.nested", ()), "messages.nested");
    })
    .await;

    scoped(&root, &[("APP_FALLBACK_LOCALE", "es")], async || {
        set_locale("fr");
        assert_eq!(trans("messages.welcome", [("name", "Ada")]), "¡Bienvenido, Ada!");
    })
    .await;
}

#[tokio::test]
async fn choices_follow_the_locale_of_the_line_they_found() {
    let root = root("choices");

    scoped(&root, &[], async || {
        assert_eq!(trans_choice("messages.apples", 0, ()), "No apples");
        assert_eq!(trans_choice("messages.apples", 1, ()), "One apple");
        assert_eq!(trans_choice("messages.apples", 5_usize, ()), "5 apples");
        assert_eq!(trans_choice("messages.apples", 5, [("count", "five")]), "five apples");

        set_locale("es");
        assert_eq!(trans_choice("messages.apples", 1, ()), "una manzana");
        assert_eq!(trans_choice("messages.apples", 4, ()), "4 manzanas");
        assert_eq!(trans_choice("item|items", 2, ()), "items");
    })
    .await;
}

#[tokio::test]
async fn with_locale_restores_the_previous_locale() {
    let root = root("with-locale");

    scoped(&root, &[], async || {
        let spanish = with_locale("es", || trans("Thank you!", ()));

        assert_eq!(spanish, "¡Gracias!");
        assert_eq!(locale(), "en");
    })
    .await;
}

#[tokio::test]
async fn view_data_fills_placeholders_of_different_types() {
    let root = root("view-data");

    scoped(&root, &[], async || {
        assert_eq!(
            trans("messages.welcome", data! { name => "Ada", ignored => 3 }),
            "Welcome, Ada!"
        );
    })
    .await;
}

#[tokio::test]
#[should_panic(expected = "isn't a valid locale")]
async fn locales_with_path_separators_are_refused() {
    let root = root("invalid");

    scoped(&root, &[], async || set_locale("../secrets")).await;
}

#[tokio::test]
async fn packages_translate_under_their_namespace_and_the_app_overrides_them() {
    let root = root("namespaces");
    root.write(
        "vendor/billing/lang/en/invoices.json",
        r#"{"paid": "Invoice paid", "due": "Invoice due", "status": {"late": "Late"}}"#,
    );
    root.write(
        "lang/vendor/billing/en/invoices.json",
        r#"{"due": "Payment due", "status": {"early": "Early"}}"#,
    );

    scoped(&root, &[], async || {
        assert_eq!(trans("billing::invoices.paid", ()), "Invoice paid");
        assert_eq!(trans("billing::invoices.due", ()), "Payment due");
        assert_eq!(trans("billing::invoices.status.late", ()), "Late");
        assert_eq!(trans("billing::invoices.status.early", ()), "Early");
        assert_eq!(trans("unknown::invoices.paid", ()), "unknown::invoices.paid");
    })
    .await;
}

#[tokio::test]
async fn a_middleware_sets_the_locale_for_its_request() {
    let root = root("middleware");
    let app = app(&root, &[]);

    app.get("/welcome").await.assert_ok().assert_see("Welcome, Ada!");
    app.get("/welcome")
        .header("accept-language", "es")
        .await
        .assert_ok()
        .assert_see("¡Bienvenido, Ada!");
    app.get("/welcome").await.assert_see("Welcome, Ada!");
}

#[tokio::test]
async fn views_translate_with_template_functions() {
    let root = root("views");
    let app = app(&root, &[]);

    let response = app.get("/greeting").header("accept-language", "es").await;

    response.assert_ok();
    assert_eq!(
        response.text(),
        "es: ¡Bienvenido, Ada! ¡Gracias! 3 manzanas ¡Bienvenido, &lt;b&gt;!"
    );
}

// `email` has no Spanish name, so it takes the fallback locale's...
#[tokio::test]
async fn validation_messages_and_attributes_are_translated() {
    let root = root("validation");
    let app = app(&root, &[]);

    let response = app
        .post("/signup")
        .header("accept-language", "es")
        .header("accept", "application/json")
        .json(json!({"name": "Ada Lovelace", "tags": ["abc"]}))
        .await;

    response.assert_status(422);
    assert_eq!(
        response.json()["errors"],
        json!({
            "name": ["El campo nombre no debe tener más de 3 caracteres."],
            "email": ["Necesitamos tu email address."],
            "tags.0": ["El campo etiqueta no debe tener más de 2 caracteres."]
        })
    );

    let response = app
        .post("/signup")
        .header("accept", "application/json")
        .json(json!({"name": "Ada"}))
        .await;

    assert_eq!(
        response.json()["errors"],
        json!({"email": ["The email address field is required."]})
    );
}

#[tokio::test]
async fn debug_mode_reads_edits_on_the_next_scope() {
    let root = root("debug");

    let app = app(&root, &[("APP_DEBUG", "true")]);
    let first = app.scope(async || trans("messages.welcome", [("name", "Ada")])).await;
    root.write("lang/en/messages.json", r#"{"welcome": "Hello again, :name"}"#);
    let second = app.scope(async || trans("messages.welcome", [("name", "Ada")])).await;

    assert_eq!(first, "Welcome, Ada!");
    assert_eq!(second, "Hello again, Ada");
}

#[tokio::test]
async fn outside_debug_mode_files_are_read_once() {
    let root = root("cached");

    let app = app(&root, &[]);
    let first = app.scope(async || trans("messages.welcome", [("name", "Ada")])).await;
    root.write("lang/en/messages.json", r#"{"welcome": "Hello again, :name"}"#);
    let second = app.scope(async || trans("messages.welcome", [("name", "Ada")])).await;

    assert_eq!(first, "Welcome, Ada!");
    assert_eq!(second, "Welcome, Ada!");
}

#[tokio::test]
async fn malformed_files_are_reported_and_translate_nothing() {
    let root = root("malformed");
    root.write("lang/en/broken.json", "{ not json");

    let line = scoped(&root, &[], async || trans("broken.line", ())).await;

    assert_eq!(line, "broken.line");
}
