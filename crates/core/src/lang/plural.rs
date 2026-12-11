/// Chooses the form of a pluralized line for `count`, as Laravel's `MessageSelector` does.
///
/// A line lists its forms separated by `|`. A form may start with a condition: `{0}` matches one
/// number, `[1,19]` a range, and `[20,*]` or `[*,0]` an open range. When no condition matches,
/// the locale's plural rules pick a form among the forms without their conditions, as in
/// `apple|apples` for English, and the first form stands in for a missing one.
pub(crate) fn choose(line: &str, count: i64, locale: &str) -> String {
    let segments: Vec<&str> = line.split('|').collect();

    if let Some(value) = segments.iter().find_map(|segment| extract(segment, count)) {
        return value.trim().to_owned();
    }

    let index = plural_index(locale, count);
    let segment = segments
        .get(index)
        .filter(|_| segments.len() > 1)
        .unwrap_or(&segments[0]);

    strip_condition(segment).trim().to_owned()
}

/// The condition at the start of a segment, such as `0` in `{0} none`, and the text after it.
fn condition(segment: &str) -> Option<(&str, &str)> {
    let segment = segment.trim_start();
    let close = match segment.chars().next()? {
        '{' | '[' => segment[1..].find(['}', ']'])? + 1,
        _ => return None,
    };
    let inside = &segment[1..close];
    if inside.contains(['{', '[']) {
        return None;
    }

    Some((inside, &segment[close + 1..]))
}

fn extract(segment: &str, count: i64) -> Option<&str> {
    let (condition, value) = condition(segment)?;
    let number = count as f64;

    if let Some((from, to)) = condition.split_once(',') {
        let (from, to) = (from.trim(), to.trim());
        let matched = match (from, to) {
            (from, "*") => parse(from).is_some_and(|from| number >= from),
            ("*", to) => parse(to).is_some_and(|to| number <= to),
            (from, to) => parse(from)
                .zip(parse(to))
                .is_some_and(|(from, to)| number >= from && number <= to),
        };
        if matched {
            return Some(value);
        }
    }

    (parse(condition.trim()) == Some(number)).then_some(value)
}

fn parse(number: &str) -> Option<f64> {
    number.parse().ok()
}

fn strip_condition(segment: &str) -> &str {
    condition(segment).map_or(segment, |(_, value)| value)
}

/// The index of the plural form for `count` in `locale`, from the rules Laravel ports from
/// Symfony's translator.
fn plural_index(locale: &str, count: i64) -> usize {
    let locale = locale.replace('-', "_");
    let language = if locale == "pt_BR" {
        "pt_BR"
    } else {
        locale.split('_').next().unwrap_or_default()
    };
    let n = count.unsigned_abs();

    usize::from(match language {
        "az" | "bo" | "dz" | "id" | "ja" | "jv" | "ka" | "km" | "kn" | "ko" | "ms" | "th" | "tr" | "vi" | "zh" => 0,
        "af" | "bn" | "bg" | "ca" | "da" | "de" | "el" | "en" | "eo" | "es" | "et" | "eu" | "fa" | "fi" | "fo"
        | "fur" | "fy" | "gl" | "gu" | "ha" | "he" | "hu" | "is" | "it" | "ku" | "lb" | "ml" | "mn" | "mr" | "nah"
        | "nb" | "ne" | "nl" | "nn" | "no" | "oc" | "om" | "or" | "pa" | "pap" | "ps" | "pt" | "so" | "sq" | "sv"
        | "sw" | "ta" | "te" | "tk" | "ur" | "zu" => u8::from(n != 1),
        "am" | "bh" | "fil" | "fr" | "gun" | "hi" | "hy" | "ln" | "mg" | "nso" | "pt_BR" | "ti" | "wa" | "xbr" => {
            u8::from(n > 1)
        }
        "be" | "bs" | "hr" | "ru" | "sh" | "sr" | "uk" => {
            if n % 10 == 1 && n % 100 != 11 {
                0
            } else if (2..=4).contains(&(n % 10)) && !(10..20).contains(&(n % 100)) {
                1
            } else {
                2
            }
        }
        "cs" | "sk" => match n {
            1 => 0,
            2..=4 => 1,
            _ => 2,
        },
        "ga" => match n {
            1 => 0,
            2 => 1,
            _ => 2,
        },
        "lt" => {
            if n % 10 == 1 && n % 100 != 11 {
                0
            } else if n % 10 >= 2 && !(10..20).contains(&(n % 100)) {
                1
            } else {
                2
            }
        }
        "sl" => match n % 100 {
            1 => 0,
            2 => 1,
            3 | 4 => 2,
            _ => 3,
        },
        "mk" => u8::from(n % 10 != 1),
        "mt" => {
            if n == 1 {
                0
            } else if n == 0 || (2..=10).contains(&(n % 100)) {
                1
            } else if (11..=19).contains(&(n % 100)) {
                2
            } else {
                3
            }
        }
        "lv" => {
            if n == 0 {
                0
            } else if n % 10 == 1 && n % 100 != 11 {
                1
            } else {
                2
            }
        }
        "pl" => {
            if n == 1 {
                0
            } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
                1
            } else {
                2
            }
        }
        "cy" => match n {
            1 => 0,
            2 => 1,
            8 | 11 => 2,
            _ => 3,
        },
        "ro" => {
            if n == 1 {
                0
            } else if n == 0 || (1..20).contains(&(n % 100)) {
                1
            } else {
                2
            }
        }
        "ar" => match n {
            0 => 0,
            1 => 1,
            2 => 2,
            _ if (3..=10).contains(&(n % 100)) => 3,
            _ if (11..=99).contains(&(n % 100)) => 4,
            _ => 5,
        },
        _ => 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_picks_singular_or_plural() {
        assert_eq!(choose("apple|apples", 1, "en"), "apple");
        assert_eq!(choose("apple|apples", 0, "en"), "apples");
        assert_eq!(choose("apple|apples", 2, "en_US"), "apples");
    }

    #[test]
    fn conditions_win_over_plural_rules() {
        let line = "{0} There are none|[1,19] There are some|[20,*] There are many";

        assert_eq!(choose(line, 0, "en"), "There are none");
        assert_eq!(choose(line, 1, "en"), "There are some");
        assert_eq!(choose(line, 19, "en"), "There are some");
        assert_eq!(choose(line, 20, "en"), "There are many");
        assert_eq!(choose("[*,0] Nothing|[1,*] Something", -5, "en"), "Nothing");
    }

    #[test]
    fn unmatched_conditions_fall_back_to_plural_rules() {
        // As in Laravel, the plural index counts the forms with conditions too...
        assert_eq!(choose("{0} none|apple|apples", 1, "en"), "none");
        assert_eq!(choose("{0} none|apple|apples", 5, "en"), "apple");
        assert_eq!(choose("{1} one|{2} two", 5, "en"), "two");
    }

    #[test]
    fn a_single_form_is_used_for_every_count() {
        assert_eq!(choose("sheep", 1, "en"), "sheep");
        assert_eq!(choose("sheep", 9, "en"), "sheep");
    }

    #[test]
    fn a_missing_form_falls_back_to_the_first() {
        assert_eq!(choose("один|два", 5, "ru"), "один");
    }

    #[test]
    fn languages_follow_their_own_rules() {
        let russian = "яблоко|яблока|яблок";
        assert_eq!(choose(russian, 1, "ru"), "яблоко");
        assert_eq!(choose(russian, 3, "ru"), "яблока");
        assert_eq!(choose(russian, 11, "ru"), "яблок");
        assert_eq!(choose(russian, 21, "ru"), "яблоко");

        assert_eq!(choose("pomme|pommes", 0, "fr"), "pomme");
        assert_eq!(choose("maçã|maçãs", 0, "pt_BR"), "maçã");
        assert_eq!(choose("maçã|maçãs", 0, "pt"), "maçãs");
        assert_eq!(choose("apel|apel", 3, "id"), "apel");
        assert_eq!(choose("jabłko|jabłka|jabłek", 22, "pl"), "jabłka");
        assert_eq!(choose("jabłko|jabłka|jabłek", 12, "pl"), "jabłek");
    }

    #[test]
    fn hyphenated_locales_read_like_underscored_ones() {
        assert_eq!(choose("maçã|maçãs", 0, "pt-BR"), "maçã");
    }
}
