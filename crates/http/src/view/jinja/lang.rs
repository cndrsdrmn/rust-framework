use minijinja::Value;
use minijinja::value::{Kwargs, ValueKind};

/// `__("messages.welcome", name=user.name)`, which also takes the replacements as a map, as in
/// `__("messages.welcome", {"name": user.name})`.
#[expect(
    clippy::needless_pass_by_value,
    reason = "MiniJinja passes keyword arguments by value"
)]
pub(super) fn trans(key: &str, replace: Option<Value>, options: Kwargs) -> Result<String, minijinja::Error> {
    Ok(crate::lang::trans(key, replacements(replace, &options)?))
}

/// `trans_choice("messages.apples", count, name=user.name)`.
#[expect(
    clippy::needless_pass_by_value,
    reason = "MiniJinja passes keyword arguments by value"
)]
pub(super) fn trans_choice(
    key: &str,
    count: i64,
    replace: Option<Value>,
    options: Kwargs,
) -> Result<String, minijinja::Error> {
    Ok(crate::lang::trans_choice(key, count, replacements(replace, &options)?))
}

fn replacements(replace: Option<Value>, options: &Kwargs) -> Result<Vec<(String, String)>, minijinja::Error> {
    let mut replacements = Vec::new();

    if let Some(replace) = replace.filter(|replace| !replace.is_none() && !replace.is_undefined()) {
        if replace.kind() != ValueKind::Map {
            return Err(minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                "a translation's replacements must be a map, such as `{\"name\": user.name}`",
            ));
        }
        for name in replace.try_iter()? {
            let value = replace.get_item(&name)?;
            replacements.push((text(&name), text(&value)));
        }
    }

    for name in options.args() {
        let value: Value = options.get(name)?;
        replacements.push((name.to_owned(), text(&value)));
    }

    Ok(replacements)
}

fn text(value: &Value) -> String {
    if value.is_none() || value.is_undefined() {
        String::new()
    } else {
        value.as_str().map_or_else(|| value.to_string(), str::to_owned)
    }
}
