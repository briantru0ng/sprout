//! small json reader and writer. numbers stay as text so money never touches a float.

use std::iter::Peekable;
use std::str::Chars;
use std::fmt;

/// nesting deeper than this is not something plaid or our page ever sends
const MAX_DEPTH: usize = 64;

/// a json value. objects keep insertion order.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

/// returned for missing keys, so lookups can be chained
static NULL: Json = Json::Null;

impl Json {
    /// parses a whole document, rejecting trailing junk.
    pub fn parse(text: &str) -> Result<Json, String> {
        let mut chars = text.chars().peekable();
        let value = value(&mut chars, 0)?;
        skip_space(&mut chars);
        match chars.next() {
            None => Ok(value),
            Some(extra) => Err(format!("unexpected {extra:?} after the json value")),
        }
    }

    /// the value under a key, or null.
    pub fn get(&self, key: &str) -> &Json {
        match self {
            Json::Obj(pairs) => pairs
                .iter()
                .find(|(k, _)| k == key)
                .map_or(&NULL, |(_, v)| v),
            _ => &NULL,
        }
    }

    /// the text of a string value.
    pub fn str(&self) -> Option<&str> {
        match self {
            Json::Str(text) => Some(text),
            _ => None,
        }
    }

    /// true only for a literal true.
    pub fn is_true(&self) -> bool {
        matches!(self, Json::Bool(true))
    }

    /// the items of an array, or nothing.
    pub fn items(&self) -> &[Json] {
        match self {
            Json::Arr(items) => items,
            _ => &[],
        }
    }

    /// a whole number.
    pub fn int(&self) -> Option<i64> {
        match self {
            Json::Num(text) => text.parse().ok(),
            _ => None,
        }
    }

    /// a decimal amount as whole cents, rounded half away from zero.
    pub fn cents(&self) -> Option<i64> {
        let Json::Num(text) = self else { return None };
        if text.contains(['e', 'E']) {
            let value = text.parse::<f64>().ok()? * 100.0;
            return (value.abs() < 9e15).then(|| value.round() as i64);
        }
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text.as_str()),
        };
        let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
        let digit = |i: usize| part.as_bytes().get(i).map_or(0, |b| i64::from(b - b'0'));
        let rounding = i64::from(digit(2) >= 5);
        let cents = whole
            .parse::<i64>()
            .ok()?
            .checked_mul(100)?
            .checked_add(digit(0) * 10 + digit(1) + rounding)?;
        Some(if negative { -cents } else { cents })
    }
}

impl From<&str> for Json {
    fn from(text: &str) -> Json {
        Json::Str(text.to_string())
    }
}

impl From<String> for Json {
    fn from(text: String) -> Json {
        Json::Str(text)
    }
}

impl From<i64> for Json {
    fn from(number: i64) -> Json {
        Json::Num(number.to_string())
    }
}

impl From<bool> for Json {
    fn from(flag: bool) -> Json {
        Json::Bool(flag)
    }
}

impl From<Vec<Json>> for Json {
    fn from(items: Vec<Json>) -> Json {
        Json::Arr(items)
    }
}

impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(value: Option<T>) -> Json {
        value.map_or(Json::Null, Into::into)
    }
}

/// builds an object from key/value pairs.
pub fn obj<const N: usize>(pairs: [(&str, Json); N]) -> Json {
    Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(flag) => write!(f, "{flag}"),
            Json::Num(text) => f.write_str(text),
            Json::Str(text) => write_text(f, text),
            Json::Arr(items) => {
                f.write_str("[")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str("]")
            }
            Json::Obj(pairs) => {
                f.write_str("{")?;
                for (i, (key, item)) in pairs.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write_text(f, key)?;
                    write!(f, ":{item}")?;
                }
                f.write_str("}")
            }
        }
    }
}

/// writes a quoted string with the escapes json requires.
fn write_text(f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    f.write_str("\"")?;
    for c in text.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            c if (c as u32) < 0x20 => write!(f, "\\u{:04x}", c as u32)?,
            c => write!(f, "{c}")?,
        }
    }
    f.write_str("\"")
}

type Input<'a> = Peekable<Chars<'a>>;

/// drops whitespace before the next token.
fn skip_space(chars: &mut Input) {
    while chars
        .next_if(|c| matches!(c, ' ' | '\n' | '\r' | '\t'))
        .is_some()
    {}
}

/// reads one value of any type.
fn value(chars: &mut Input, depth: usize) -> Result<Json, String> {
    if depth > MAX_DEPTH {
        return Err("json is nested too deeply".into());
    }
    skip_space(chars);
    match chars.peek() {
        Some('{') => object(chars, depth),
        Some('[') => array(chars, depth),
        Some('"') => text(chars).map(Json::Str),
        Some('t') => word(chars, "true", Json::Bool(true)),
        Some('f') => word(chars, "false", Json::Bool(false)),
        Some('n') => word(chars, "null", Json::Null),
        Some('-' | '0'..='9') => number(chars),
        Some(other) => Err(format!("unexpected {other:?} in json")),
        None => Err("json ended early".into()),
    }
}

/// consumes a fixed keyword.
fn word(chars: &mut Input, expected: &str, result: Json) -> Result<Json, String> {
    for want in expected.chars() {
        if chars.next() != Some(want) {
            return Err(format!("expected {expected}"));
        }
    }
    Ok(result)
}

/// reads a number, keeping its exact text.
fn number(chars: &mut Input) -> Result<Json, String> {
    let mut raw = String::new();
    while let Some(c) = chars.next_if(|c| matches!(c, '0'..='9' | '-' | '+' | '.' | 'e' | 'E')) {
        raw.push(c);
    }
    // f64 is only the syntax check here, the text is what we keep.
    // a digit after the dot is required, which rust alone would not insist on
    let valid = raw.parse::<f64>().is_ok_and(f64::is_finite) && !raw.ends_with('.');
    if valid {
        Ok(Json::Num(raw))
    } else {
        Err(format!("bad number {raw:?}"))
    }
}

/// reads a quoted string with its escapes.
fn text(chars: &mut Input) -> Result<String, String> {
    chars.next();
    let mut out = String::new();
    loop {
        match chars.next().ok_or("string never ends")? {
            '"' => return Ok(out),
            '\\' => match chars.next().ok_or("string never ends")? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'u' => out.push(unicode(chars)?),
                c @ ('"' | '\\' | '/') => out.push(c),
                c => return Err(format!("bad escape {c:?}")),
            },
            c => out.push(c),
        }
    }
}

/// reads four hex digits.
fn hex4(chars: &mut Input) -> Result<u32, String> {
    let mut code = 0;
    for _ in 0..4 {
        let digit = chars
            .next()
            .and_then(|c| c.to_digit(16))
            .ok_or("bad \\u escape")?;
        code = code * 16 + digit;
    }
    Ok(code)
}

/// reads a \u escape, joining surrogate pairs (emoji in merchant names).
fn unicode(chars: &mut Input) -> Result<char, String> {
    let first = hex4(chars)?;
    if !(0xd800..0xdc00).contains(&first) {
        return Ok(char::from_u32(first).unwrap_or('\u{fffd}'));
    }
    if chars.next() != Some('\\') || chars.next() != Some('u') {
        return Err("half of a surrogate pair".into());
    }
    let second = hex4(chars)?;
    if !(0xdc00..0xe000).contains(&second) {
        return Err("half of a surrogate pair".into());
    }
    let joined = 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00);
    Ok(char::from_u32(joined).unwrap_or('\u{fffd}'))
}

/// reads an array.
fn array(chars: &mut Input, depth: usize) -> Result<Json, String> {
    chars.next();
    let mut items = Vec::new();
    skip_space(chars);
    if chars.next_if_eq(&']').is_some() {
        return Ok(Json::Arr(items));
    }
    loop {
        items.push(value(chars, depth + 1)?);
        skip_space(chars);
        match chars.next() {
            Some(',') => {}
            Some(']') => return Ok(Json::Arr(items)),
            _ => return Err("expected , or ] in array".into()),
        }
    }
}

/// reads an object.
fn object(chars: &mut Input, depth: usize) -> Result<Json, String> {
    chars.next();
    let mut pairs = Vec::new();
    skip_space(chars);
    if chars.next_if_eq(&'}').is_some() {
        return Ok(Json::Obj(pairs));
    }
    loop {
        skip_space(chars);
        if chars.peek() != Some(&'"') {
            return Err("expected a key in object".into());
        }
        let key = text(chars)?;
        skip_space(chars);
        if chars.next() != Some(':') {
            return Err("expected : after key".into());
        }
        pairs.push((key, value(chars, depth + 1)?));
        skip_space(chars);
        match chars.next() {
            Some(',') => {}
            Some('}') => return Ok(Json::Obj(pairs)),
            _ => return Err("expected , or } in object".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Json;

    /// parses an amount and returns its cents.
    fn cents(raw: &str) -> Option<i64> {
        Json::parse(raw).expect("valid json").cents()
    }

    #[test]
    fn amounts_become_exact_cents() {
        assert_eq!(cents("12.34"), Some(1234));
        assert_eq!(cents("-0.5"), Some(-50));
        assert_eq!(cents("1000"), Some(100_000));
        // as a float this is slightly under 1.005 and would round down to 100
        assert_eq!(cents("1.005"), Some(101));
        assert_eq!(cents("89.399999"), Some(8940));
        assert_eq!(cents("-1.2e2"), Some(-12_000));
        assert_eq!(cents("null"), None);
    }

    #[test]
    fn round_trips_text() {
        let raw = r#"{"name":"caf\u00e9 \"x\" \ud83c\udf55","list":[1,true,null]}"#;
        let parsed = Json::parse(raw).expect("valid json");
        assert_eq!(parsed.get("name").str(), Some("café \"x\" 🍕"));
        assert_eq!(Json::parse(&parsed.to_string()), Ok(parsed));
    }

    #[test]
    fn rejects_broken_input() {
        for raw in [
            "",
            "{",
            "[1,]",
            "{\"a\" 1}",
            "1 2",
            "\"\\ud83c\"",
            "nul",
            "1.",
            "{a:1}",
        ] {
            assert!(Json::parse(raw).is_err(), "should reject {raw:?}");
        }
        assert!(Json::parse(&"[".repeat(5000)).is_err());
    }
}
