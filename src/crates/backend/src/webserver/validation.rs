//! Request validation against the OpenAPI spec, as the original does with
//! `express.json()` and `openapi-validator-middleware` (AJV 6, `allErrors`).
//!
//! The spec is embedded in reduced form: `res/valetudo.openapi.validation.json`
//! holds, for every PUT and POST operation, the path template, its path
//! parameters and the request body schema with every `$ref` already resolved.
//! `ref/validation/build-spec.mjs` generates it from the original's
//! `valetudo.openapi.schema.json`.
//!
//! Two middlewares make up the original's behaviour:
//!
//! - [`parse_json_body`] is `express.json()`: it runs for every request, reads
//!   a JSON body and answers 500 when that fails.
//! - [`validate`] is the `validator` the original's PUT and POST routes run
//!   first: it checks parameters and body against the spec and answers 400
//!   with AJV's error objects.
//!
//! Errors come out in AJV's order and wording. `ref/validation/fixture.json`
//! holds what the original's validator answered for a few thousand requests
//! and schemas; the tests replay it.

use super::http;
use crate::core::capabilities::CapabilityType;
use crate::core::RobotCore;
use crate::{log_error, log_warn};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use serde_json::{json, Map, Value as Json};
use std::sync::{Arc, OnceLock};

const EMBEDDED_SPEC: &str = include_str!("../../res/valetudo.openapi.validation.json");

/// body-parser's default `limit` of "100kb".
const BODY_LIMIT: usize = 100 * 1024;

/// Node's `util.inspect` defaults the original's logger runs with.
const INSPECT_BREAK_LENGTH: usize = 80;
const INSPECT_COMPACT: usize = 3;
const INSPECT_MAX_ARRAY_LENGTH: usize = 100;

// ---------------------------------------------------------------------------
// Schema
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Type {
    Object,
    Array,
    String,
    Number,
    Integer,
    Boolean,
    Null,
}

impl Type {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "object" => Type::Object,
            "array" => Type::Array,
            "string" => Type::String,
            "number" => Type::Number,
            "integer" => Type::Integer,
            "boolean" => Type::Boolean,
            "null" => Type::Null,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Type::Object => "object",
            Type::Array => "array",
            Type::String => "string",
            Type::Number => "number",
            Type::Integer => "integer",
            Type::Boolean => "boolean",
            Type::Null => "null",
        }
    }

    /// AJV's `checkDataType`. `None` is JavaScript's `undefined`.
    fn matches(self, data: Option<&Json>) -> bool {
        match (self, data) {
            (Type::Object, Some(Json::Object(_)))
            | (Type::Array, Some(Json::Array(_)))
            | (Type::String, Some(Json::String(_)))
            | (Type::Number, Some(Json::Number(_)))
            | (Type::Boolean, Some(Json::Bool(_)))
            | (Type::Null, Some(Json::Null)) => true,
            (Type::Integer, Some(Json::Number(n))) => n.as_f64().is_some_and(|f| f.fract() == 0.0),
            _ => false,
        }
    }
}

#[derive(Debug, Default)]
enum AdditionalProperties {
    /// Absent, `true` or `{}`: nothing is checked.
    #[default]
    Any,
    /// `false`.
    Forbidden,
    Schema(Box<Schema>),
}

/// A JSON schema with the keywords the spec uses.
#[derive(Debug, Default)]
struct Schema {
    type_: Option<Type>,
    enum_: Option<Vec<Json>>,
    required: Option<Vec<String>>,
    properties: Option<Vec<(String, Schema)>>,
    additional_properties: AdditionalProperties,
    /// Whether the `additionalProperties` keyword is there at all, which
    /// decides when AJV checks the type.
    has_additional_properties: bool,
    items: Option<Box<Schema>>,
    minimum: Option<Json>,
    maximum: Option<Json>,
    pattern: Option<Pattern>,
    all_of: Option<Vec<Schema>>,
    one_of: Option<Vec<Schema>>,
}

impl Schema {
    fn parse(json: &Json) -> Result<Self, String> {
        let object = json.as_object().ok_or("schema is not an object")?;
        let mut schema = Schema::default();
        for (keyword, value) in object {
            let bad = || format!("unsupported value for \"{keyword}\": {value}");
            match keyword.as_str() {
                "type" => {
                    schema.type_ = Some(value.as_str().and_then(Type::parse).ok_or_else(bad)?);
                }
                "enum" => schema.enum_ = Some(value.as_array().ok_or_else(bad)?.clone()),
                "required" => {
                    let names = value.as_array().ok_or_else(bad)?;
                    let names: Option<Vec<String>> = names
                        .iter()
                        .map(|n| n.as_str().map(str::to_string))
                        .collect();
                    schema.required = Some(names.ok_or_else(bad)?);
                }
                "properties" => {
                    let properties = value.as_object().ok_or_else(bad)?;
                    let mut parsed = Vec::with_capacity(properties.len());
                    for name in js_key_order(properties.keys().map(String::as_str)) {
                        // INFALLIBLE: `name` is one of the map's own keys.
                        let sub = properties.get(name).ok_or_else(bad)?;
                        parsed.push((name.to_string(), Schema::parse(sub)?));
                    }
                    schema.properties = Some(parsed);
                }
                "additionalProperties" => {
                    schema.has_additional_properties = true;
                    schema.additional_properties = match value {
                        Json::Bool(false) => AdditionalProperties::Forbidden,
                        Json::Bool(true) => AdditionalProperties::Any,
                        Json::Object(o) if o.is_empty() => AdditionalProperties::Any,
                        other => AdditionalProperties::Schema(Box::new(Schema::parse(other)?)),
                    };
                }
                "items" => schema.items = Some(Box::new(Schema::parse(value)?)),
                "minimum" | "maximum" => {
                    let limit = value.as_f64().map(js_number).ok_or_else(bad)?;
                    if keyword == "minimum" {
                        schema.minimum = Some(limit);
                    } else {
                        schema.maximum = Some(limit);
                    }
                }
                "pattern" => {
                    schema.pattern = Some(Pattern::parse(value.as_str().ok_or_else(bad)?)?)
                }
                "allOf" | "oneOf" => {
                    let subs = value.as_array().ok_or_else(bad)?;
                    let subs = subs
                        .iter()
                        .map(Schema::parse)
                        .collect::<Result<Vec<_>, _>>()?;
                    if keyword == "allOf" {
                        schema.all_of = Some(subs);
                    } else {
                        schema.one_of = Some(subs);
                    }
                }
                other => return Err(format!("unsupported keyword \"{other}\"")),
            }
        }
        Ok(schema)
    }

    /// A schema without keywords accepts everything; AJV generates no code for it.
    fn is_empty(&self) -> bool {
        self.type_.is_none()
            && self.enum_.is_none()
            && self.required.is_none()
            && self.properties.is_none()
            && !self.has_additional_properties
            && self.items.is_none()
            && self.minimum.is_none()
            && self.maximum.is_none()
            && self.pattern.is_none()
            && self.all_of.is_none()
            && self.one_of.is_none()
    }

    /// Whether AJV's rule group for values of type `t` has a keyword in this schema.
    fn uses_group(&self, t: Type) -> bool {
        match t {
            Type::Number => self.minimum.is_some() || self.maximum.is_some(),
            Type::String => self.pattern.is_some(),
            Type::Array => self.items.is_some(),
            Type::Object => {
                self.required.is_some()
                    || self.properties.is_some()
                    || self.has_additional_properties
            }
            Type::Integer | Type::Boolean | Type::Null => false,
        }
    }

    /// Appends AJV's errors for `data` in the order AJV 6 reports them with
    /// `allErrors`: the keywords of the number, string, array and object groups,
    /// then `enum`, `oneOf` and `allOf`. The type is checked first when no
    /// keyword of its group is there, and after that group otherwise.
    fn validate(
        &self,
        data: Option<&Json>,
        data_path: &str,
        schema_path: &str,
        errors: &mut Vec<Json>,
    ) {
        let type_error = |errors: &mut Vec<Json>, t: Type| {
            errors.push(error(
                "type",
                data_path,
                format!("{schema_path}/type"),
                json!({ "type": t.name() }),
                format!("should be {}", t.name()),
            ));
        };
        if let Some(t) = self.type_ {
            if !self.uses_group(t) && !t.matches(data) {
                type_error(errors, t);
            }
        }

        if self.uses_group(Type::Number) {
            match data.and_then(Json::as_f64) {
                Some(number) => self.validate_limits(number, data_path, schema_path, errors),
                _ if self.type_ == Some(Type::Number) => type_error(errors, Type::Number),
                _ => {}
            }
        }

        if let Some(pattern) = &self.pattern {
            match data {
                Some(Json::String(s)) => {
                    if !pattern.test(s) {
                        errors.push(error(
                            "pattern",
                            data_path,
                            format!("{schema_path}/pattern"),
                            json!({ "pattern": pattern.source }),
                            format!("should match pattern \"{}\"", pattern.source),
                        ));
                    }
                }
                _ if self.type_ == Some(Type::String) => type_error(errors, Type::String),
                _ => {}
            }
        }

        if let Some(items) = &self.items {
            match data {
                Some(Json::Array(elements)) => {
                    if !items.is_empty() {
                        let items_path = format!("{schema_path}/items");
                        for (i, element) in elements.iter().enumerate() {
                            items.validate(
                                Some(element),
                                &format!("{data_path}[{i}]"),
                                &items_path,
                                errors,
                            );
                        }
                    }
                }
                _ if self.type_ == Some(Type::Array) => type_error(errors, Type::Array),
                _ => {}
            }
        }

        if self.uses_group(Type::Object) {
            match data {
                Some(Json::Object(object)) => {
                    self.validate_object(object, data_path, schema_path, errors)
                }
                _ if self.type_ == Some(Type::Object) => type_error(errors, Type::Object),
                _ => {}
            }
        }

        if let Some(allowed) = &self.enum_ {
            if !allowed.iter().any(|a| data.is_some_and(|d| js_equal(d, a))) {
                errors.push(error(
                    "enum",
                    data_path,
                    format!("{schema_path}/enum"),
                    json!({ "allowedValues": allowed }),
                    "should be equal to one of the allowed values".into(),
                ));
            }
        }

        if let Some(subs) = &self.one_of {
            self.validate_one_of(subs, data, data_path, schema_path, errors);
        }

        if let Some(subs) = &self.all_of {
            for (i, sub) in subs.iter().enumerate() {
                if !sub.is_empty() {
                    sub.validate(data, data_path, &format!("{schema_path}/allOf/{i}"), errors);
                }
            }
        }
    }

    fn validate_limits(
        &self,
        number: f64,
        data_path: &str,
        schema_path: &str,
        errors: &mut Vec<Json>,
    ) {
        let mut check = |keyword: &str,
                         limit: &Option<Json>,
                         comparison: &str,
                         violated: fn(f64, f64) -> bool| {
            let Some(limit) = limit else { return };
            if limit.as_f64().is_some_and(|l| violated(number, l)) {
                errors.push(error(
                    keyword,
                    data_path,
                    format!("{schema_path}/{keyword}"),
                    json!({ "comparison": comparison, "limit": limit, "exclusive": false }),
                    format!("should be {comparison} {limit}"),
                ));
            }
        };
        check("maximum", &self.maximum, "<=", |n, l| n > l);
        check("minimum", &self.minimum, ">=", |n, l| n < l);
    }

    /// AJV's `required` and `properties` rules.
    fn validate_object(
        &self,
        object: &Map<String, Json>,
        data_path: &str,
        schema_path: &str,
        errors: &mut Vec<Json>,
    ) {
        let required_error = |errors: &mut Vec<Json>, name: &str| {
            errors.push(error(
                "required",
                data_path,
                format!("{schema_path}/required"),
                json!({ "missingProperty": name }),
                format!("should have required property '{name}'"),
            ));
        };
        let properties = self.properties.as_deref().unwrap_or_default();
        let property = |name: &str| properties.iter().find(|(n, _)| n == name).map(|(_, s)| s);
        let required = self.required.as_deref().unwrap_or_default();

        // `required` itself only reports the properties that `properties` will
        // not look at; the others are reported there, in schema order.
        for name in required {
            let checked_later = property(name).is_some_and(|s| !s.is_empty());
            if !checked_later && !object.contains_key(name) {
                required_error(errors, name);
            }
        }

        if self.properties.is_none() && !self.has_additional_properties {
            return;
        }
        if !matches!(self.additional_properties, AdditionalProperties::Any) {
            for key in js_key_order(object.keys().map(String::as_str)) {
                if property(key).is_some() {
                    continue;
                }
                match &self.additional_properties {
                    AdditionalProperties::Forbidden => errors.push(error(
                        "additionalProperties",
                        data_path,
                        format!("{schema_path}/additionalProperties"),
                        json!({ "additionalProperty": key }),
                        "should NOT have additional properties".into(),
                    )),
                    AdditionalProperties::Schema(schema) => schema.validate(
                        object.get(key),
                        &format!("{data_path}['{key}']"),
                        &format!("{schema_path}/additionalProperties"),
                        errors,
                    ),
                    AdditionalProperties::Any => {}
                }
            }
        }
        for (name, schema) in properties {
            if schema.is_empty() {
                continue;
            }
            match object.get(name) {
                Some(value) => schema.validate(
                    Some(value),
                    &format!("{data_path}{}", property_accessor(name)),
                    &format!("{schema_path}/properties/{}", escape_fragment(name)),
                    errors,
                ),
                None if required.contains(name) => required_error(errors, name),
                None => {}
            }
        }
    }

    /// AJV's `oneOf`: the errors of the alternatives stay unless exactly one
    /// matches, and it stops looking once two have matched.
    fn validate_one_of(
        &self,
        subs: &[Schema],
        data: Option<&Json>,
        data_path: &str,
        schema_path: &str,
        errors: &mut Vec<Json>,
    ) {
        let before = errors.len();
        let mut passing: Option<usize> = None;
        let mut both: Option<(usize, usize)> = None;
        for (i, sub) in subs.iter().enumerate() {
            let count = errors.len();
            if !sub.is_empty() {
                sub.validate(data, data_path, &format!("{schema_path}/oneOf/{i}"), errors);
            }
            if errors.len() == count {
                if let Some(first) = passing {
                    both = Some((first, i));
                    break;
                }
                passing = Some(i);
            }
        }
        match (passing, both) {
            (Some(_), None) => errors.truncate(before),
            (_, both) => errors.push(error(
                "oneOf",
                data_path,
                format!("{schema_path}/oneOf"),
                json!({ "passingSchemas": both.map(|(a, b)| [a, b]) }),
                "should match exactly one schema in oneOf".into(),
            )),
        }
    }
}

/// One AJV error object.
fn error(
    keyword: &str,
    data_path: &str,
    schema_path: String,
    params: Json,
    message: String,
) -> Json {
    json!({
        "keyword": keyword,
        "dataPath": data_path,
        "schemaPath": schema_path,
        "params": params,
        "message": message,
    })
}

/// A number the way JavaScript serialises it: no fraction for whole numbers.
fn js_number(value: f64) -> Json {
    const EXACT: f64 = 9_007_199_254_740_992.0; // 2^53
    if value.fract() == 0.0 && value.abs() < EXACT {
        return Json::from(value as i64);
    }
    Json::from(value)
}

/// `fast-deep-equal` on JSON: like `==` on `Json`, but 1 equals 1.0.
fn js_equal(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => a.as_f64() == b.as_f64(),
        (Json::Array(a), Json::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| js_equal(a, b))
        }
        (Json::Object(a), Json::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|w| js_equal(v, w)))
        }
        _ => a == b,
    }
}

/// The index a JavaScript object treats `key` as, if it is one ("0", "17", not "01").
fn array_index(key: &str) -> Option<u32> {
    let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty());
    if !canonical || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|i| *i < u32::MAX)
}

/// The order JavaScript enumerates an object's keys in: indices ascending,
/// then the other keys as inserted.
fn js_key_order<'a>(keys: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let (mut indices, names): (Vec<&str>, Vec<&str>) = keys.partition(|k| array_index(k).is_some());
    indices.sort_by_key(|k| array_index(k));
    indices.extend(names);
    indices
}

/// AJV's `getProperty`: how a property shows up in `dataPath`.
fn property_accessor(name: &str) -> String {
    let mut chars = name.chars();
    let identifier = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '$' || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '$' || c == '_');
    if identifier {
        return format!(".{name}");
    }
    let mut escaped = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        match c {
            '\'' | '\\' => {
                escaped.push('\\');
                escaped.push(c);
            }
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\u{c}' => escaped.push_str("\\f"),
            '\t' => escaped.push_str("\\t"),
            c => escaped.push(c),
        }
    }
    format!("['{escaped}']")
}

/// AJV's `escapeFragment`: a property name inside `schemaPath`.
fn escape_fragment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        match byte {
            b'~' => out.push_str("~0"),
            b'/' => out.push_str("~1"),
            // What `encodeURIComponent` leaves alone.
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'*'
            | b'\''
            | b'('
            | b')' => {
                out.push(char::from(byte));
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Patterns
// ---------------------------------------------------------------------------

/// A set of UTF-16 code units.
#[derive(Debug)]
enum Atom {
    /// `.`: anything but a line terminator.
    Any,
    Literal(u16),
    Class {
        negated: bool,
        ranges: Vec<(u16, u16)>,
    },
}

impl Atom {
    fn matches(&self, unit: u16) -> bool {
        match self {
            Atom::Any => !matches!(unit, 0x0a | 0x0d | 0x2028 | 0x2029),
            Atom::Literal(l) => unit == *l,
            Atom::Class { negated, ranges } => {
                ranges.iter().any(|(a, b)| (*a..=*b).contains(&unit)) != *negated
            }
        }
    }
}

/// The part of JavaScript's regular expressions the spec's `pattern`s need:
/// literals, `.`, character classes and greedy quantifiers, optionally
/// anchored with `^` and `$`. Like JavaScript without the `u` flag it works on
/// UTF-16 code units. No groups, alternation or escapes other than `\x` for a
/// punctuation character.
#[derive(Debug)]
struct Pattern {
    source: String,
    anchored_start: bool,
    anchored_end: bool,
    /// Each atom with how often it may repeat.
    atoms: Vec<(Atom, usize, usize)>,
}

impl Pattern {
    fn parse(source: &str) -> Result<Self, String> {
        let unsupported = |what: &str| format!("unsupported pattern \"{source}\": {what}");
        let units: Vec<u16> = source.encode_utf16().collect();
        let is = |i: usize, c: char| units.get(i).is_some_and(|u| *u == c as u16);
        let literal = |i: usize| -> Result<u16, String> {
            match units.get(i) {
                Some(u)
                    if char::from_u32(u32::from(*u)).is_some_and(|c| c.is_ascii_punctuation()) =>
                {
                    Ok(*u)
                }
                _ => Err(unsupported("escape")),
            }
        };
        let mut i = 0;
        let anchored_start = is(0, '^');
        if anchored_start {
            i += 1;
        }
        let mut end = units.len();
        let anchored_end = end > i && is(end - 1, '$') && !(end >= 2 + i && is(end - 2, '\\'));
        if anchored_end {
            end -= 1;
        }
        let mut atoms = Vec::new();
        while i < end {
            // INFALLIBLE: `i < end <= units.len()`.
            let unit = units.get(i).copied().unwrap_or_default();
            i += 1;
            let atom = match char::from_u32(u32::from(unit)) {
                Some('.') => Atom::Any,
                Some('\\') => {
                    i += 1;
                    Atom::Literal(literal(i - 1)?)
                }
                Some('[') => {
                    let negated = is(i, '^');
                    if negated {
                        i += 1;
                    }
                    let mut ranges = Vec::new();
                    loop {
                        let member = |i: &mut usize| -> Result<u16, String> {
                            let unit = *units
                                .get(*i)
                                .filter(|_| *i < end)
                                .ok_or_else(|| unsupported("class"))?;
                            *i += 1;
                            if unit == '\\' as u16 {
                                *i += 1;
                                return literal(*i - 1);
                            }
                            Ok(unit)
                        };
                        if is(i, ']') {
                            i += 1;
                            break;
                        }
                        let low = member(&mut i)?;
                        let high = if is(i, '-') && !is(i + 1, ']') {
                            i += 1;
                            member(&mut i)?
                        } else {
                            low
                        };
                        if high < low {
                            return Err(unsupported("class range"));
                        }
                        ranges.push((low, high));
                    }
                    Atom::Class { negated, ranges }
                }
                Some('^' | '$' | '(' | ')' | '|' | '*' | '+' | '?' | '{' | '}' | ']') => {
                    return Err(unsupported("syntax"));
                }
                _ => Atom::Literal(unit),
            };
            let (min, max) = match units.get(i).and_then(|u| char::from_u32(u32::from(*u))) {
                Some('*') => (0, usize::MAX),
                Some('+') => (1, usize::MAX),
                Some('?') => (0, 1),
                Some('{') => {
                    let close = (i..end)
                        .find(|j| is(*j, '}'))
                        .ok_or_else(|| unsupported("quantifier"))?;
                    let text =
                        String::from_utf16_lossy(units.get(i + 1..close).unwrap_or_default());
                    let number =
                        |s: &str| s.parse::<usize>().map_err(|_| unsupported("quantifier"));
                    let bounds = match text.split_once(',') {
                        None => (number(&text)?, number(&text)?),
                        Some((min, "")) => (number(min)?, usize::MAX),
                        Some((min, max)) => (number(min)?, number(max)?),
                    };
                    i = close;
                    bounds
                }
                _ => {
                    atoms.push((atom, 1, 1));
                    continue;
                }
            };
            i += 1;
            if min > max || is(i, '?') {
                return Err(unsupported("quantifier"));
            }
            atoms.push((atom, min, max));
        }
        Ok(Pattern {
            source: source.to_string(),
            anchored_start,
            anchored_end,
            atoms,
        })
    }

    /// `RegExp.prototype.test`.
    fn test(&self, text: &str) -> bool {
        let units: Vec<u16> = text.encode_utf16().collect();
        let last_start = if self.anchored_start { 0 } else { units.len() };
        (0..=last_start).any(|start| self.matches_from(0, &units, start))
    }

    fn matches_from(&self, atom: usize, units: &[u16], position: usize) -> bool {
        let Some((set, min, max)) = self.atoms.get(atom) else {
            return !self.anchored_end || position == units.len();
        };
        let rest = units.get(position..).unwrap_or_default();
        let available = rest
            .iter()
            .take(*max)
            .take_while(|u| set.matches(**u))
            .count();
        if available < *min {
            return false;
        }
        (*min..=available)
            .rev()
            .any(|count| self.matches_from(atom + 1, units, position + count))
    }
}

// ---------------------------------------------------------------------------
// Spec
// ---------------------------------------------------------------------------

/// One PUT or POST operation of the spec.
#[derive(Debug)]
pub struct Route {
    method: Method,
    /// The path template split at `/`; a parameter is `Err(name)`.
    segments: Vec<Result<String, String>>,
    /// The capability the path belongs to, if it is a capability route.
    capability: Option<String>,
    /// The path parameters the spec declares, and which of them are required.
    params: Vec<String>,
    required: Vec<String>,
    body: Schema,
}

impl Route {
    fn parse(json: &Json) -> Result<Self, String> {
        let text = |key: &str| {
            json.get(key)
                .and_then(Json::as_str)
                .ok_or(format!("route without {key}"))
        };
        let names = |key: &str| -> Result<Vec<String>, String> {
            let list = json
                .get(key)
                .and_then(Json::as_array)
                .ok_or(format!("route without {key}"))?;
            list.iter()
                .map(|n| {
                    n.as_str()
                        .map(str::to_string)
                        .ok_or(format!("{key} holds a non-string"))
                })
                .collect()
        };
        let path = text("path")?;
        let method = match text("method")? {
            "put" => Method::PUT,
            "post" => Method::POST,
            other => return Err(format!("{path}: unsupported method {other}")),
        };
        let segments = path
            .split('/')
            .map(
                |s| match s.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                    Some(name) => Err(name.to_string()),
                    None => Ok(s.to_string()),
                },
            )
            .collect();
        let body = json.get("body").ok_or(format!("{path}: no body schema"))?;
        Ok(Route {
            method,
            segments,
            capability: capability_of(path).map(str::to_string),
            params: names("params")?,
            required: names("required")?,
            body: Schema::parse(body).map_err(|e| format!("{path}: {e}"))?,
        })
    }

    /// The capability a robot needs for this route to exist.
    pub fn capability(&self) -> Option<&str> {
        self.capability.as_deref()
    }

    fn matches(&self, method: &Method, path: &str) -> bool {
        let mut segments = self.segments.iter();
        self.method == *method
            && path.split('/').all(|actual| match segments.next() {
                Some(Ok(literal)) => literal == actual,
                Some(Err(_parameter)) => !actual.is_empty(),
                None => false,
            })
            && segments.next().is_none()
    }

    /// The errors the original's validator reports for a request to this
    /// route: those of the path parameters, of the query string and of the
    /// body, in that order. `body` is what `express.json()` made of it.
    pub fn validate(&self, query: Option<&str>, body: Option<&Json>) -> Vec<Json> {
        let mut errors = Vec::new();
        let parameter_error =
            |keyword: &str, source: &str, param: &str, name: &str, message: String| {
                error(
                    keyword,
                    &format!(".{source}"),
                    format!("#/properties/{source}/{keyword}"),
                    json!({ param: name }),
                    message,
                )
            };
        let additional = |source: &str, name: &str| {
            parameter_error(
                "additionalProperties",
                source,
                "additionalProperty",
                name,
                "should NOT have additional properties".into(),
            )
        };

        // What Express captured: the parameters of the request's own path.
        let captured: Vec<&str> = self
            .segments
            .iter()
            .filter_map(|s| s.as_ref().err().map(String::as_str))
            .collect();
        for name in js_key_order(captured.iter().copied()) {
            if !self.params.iter().any(|p| p == name) {
                errors.push(additional("path", name));
            }
        }
        for name in &self.params {
            if self.required.contains(name) && !captured.contains(&name.as_str()) {
                errors.push(parameter_error(
                    "required",
                    "path",
                    "missingProperty",
                    name,
                    format!("should have required property '{name}'"),
                ));
            }
        }

        // The spec declares no query parameters, so each one is an error.
        let keys = query.map(query_keys).unwrap_or_default();
        for key in js_key_order(keys.iter().map(String::as_str)) {
            errors.push(additional("query", key));
        }

        self.body.validate(body, "", "#", &mut errors);
        errors
    }
}

/// The capability name in a path, as the original's
/// `/\/api\/v2\/robot\/capabilities\/(?<capabilityName>[A-Za-z]+)/` finds it.
fn capability_of(path: &str) -> Option<&str> {
    const PREFIX: &str = "/api/v2/robot/capabilities/";
    let mut from = 0;
    while let Some(at) = path.get(from..).and_then(|rest| rest.find(PREFIX)) {
        let start = from + at + PREFIX.len();
        let rest = path.get(start..).unwrap_or_default();
        let len = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        if len > 0 {
            return rest.get(..len);
        }
        from = start;
    }
    None
}

/// The distinct keys of a query string, as Node's `querystring.parse` (the
/// "simple" query parser of Express) finds them.
fn query_keys(query: &str) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for part in query.split('&').filter(|p| !p.is_empty()) {
        let raw = part.split_once('=').map_or(part, |(key, _)| key);
        let key = percent_decode(raw);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// `querystring.unescape`: `+` is a space and broken escapes stay as they are.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(byte) = bytes.get(i).copied() {
        let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
        match (byte, hex(i + 1), hex(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (b'+', _, _) => {
                out.push(b' ');
                i += 1;
            }
            _ => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The request-validation part of the OpenAPI spec.
#[derive(Debug)]
pub struct Spec {
    routes: Vec<Route>,
}

impl Spec {
    /// Parses the reduced spec `ref/validation/build-spec.mjs` writes.
    pub fn parse(text: &str) -> Result<Self, String> {
        let json: Json = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let routes = json
            .get("routes")
            .and_then(Json::as_array)
            .ok_or("no routes")?;
        Ok(Spec {
            routes: routes.iter().map(Route::parse).collect::<Result<_, _>>()?,
        })
    }

    /// The spec built into the binary, parsed when first needed. `None` if it
    /// is broken, in which case nothing is validated.
    pub fn embedded() -> Option<&'static Spec> {
        static SPEC: OnceLock<Option<Spec>> = OnceLock::new();
        SPEC.get_or_init(|| match Spec::parse(EMBEDDED_SPEC) {
            Ok(spec) => Some(spec),
            Err(e) => {
                log_warn!("Failed to load OpenApi spec. Swagger endpoint and payload validation will be unavailable. {e}");
                None
            }
        })
        .as_ref()
    }

    /// The operation a request belongs to. Templates of the spec do not
    /// overlap (the build script checks), so at most one matches.
    pub fn route(&self, method: &Method, path: &str) -> Option<&Route> {
        self.routes.iter().find(|r| r.matches(method, path))
    }
}

// ---------------------------------------------------------------------------
// Middlewares
// ---------------------------------------------------------------------------

/// What `express.json()` left in `req.body`: `None` is `undefined`.
#[derive(Clone, Debug)]
pub struct ParsedBody(pub Option<Json>);

/// The 500 of the original's error handler for anything that is not a
/// validation error.
fn unhandled(reason: &str) -> Response {
    log_error!("Unhandled WebServer Error {reason}");
    http::send_status(StatusCode::INTERNAL_SERVER_ERROR)
}

/// Whether body-parser would read the body: there is one (`type-is`'s
/// `hasBody`) and it is `application/json`. `Err` is its 415 for a charset
/// that is not UTF; the other UTF charsets are refused here as well, where
/// the original would decode them (and fail on a body that is in fact UTF-8).
fn should_parse(headers: &HeaderMap) -> Result<bool, &'static str> {
    let has_body = headers.contains_key(header::TRANSFER_ENCODING)
        || headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim().parse::<f64>().is_ok());
    let Some(content_type) = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    else {
        return Ok(false);
    };
    let mut parts = content_type.split(';');
    let media_type = parts.next().unwrap_or_default().trim();
    if !has_body || !media_type.eq_ignore_ascii_case("application/json") {
        return Ok(false);
    }
    for parameter in parts {
        if let Some((name, value)) = parameter.split_once('=') {
            let value = value.trim().trim_matches('"').to_ascii_lowercase();
            if name.trim().eq_ignore_ascii_case("charset") && value != "utf-8" {
                return Err("unsupported charset");
            }
        }
    }
    Ok(true)
}

/// `JSON.parse` behind body-parser's strict mode: an empty body is `{}`, and
/// anything that does not start as an object or array is refused. As with
/// the original's decoder, a byte order mark is skipped and bytes that are
/// not UTF-8 become U+FFFD.
fn parse_strict(bytes: &[u8]) -> Result<Json, String> {
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes));
    let first = text
        .chars()
        .find(|c| !matches!(c, ' ' | '\t' | '\n' | '\r'));
    if !matches!(first, Some('{' | '[')) {
        return Err("Unexpected token in JSON".into());
    }
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// `express.json()`: parses the JSON body of any request and leaves it as
/// [`ParsedBody`] in the request's extensions, with the body itself intact
/// for the handler. A body it cannot parse is a 500, as in the original,
/// where the parser's error ends up in the generic error handler.
pub async fn parse_json_body(req: Request, next: Next) -> Response {
    match should_parse(req.headers()) {
        Ok(true) => {}
        Ok(false) => {
            let mut req = req;
            req.extensions_mut().insert(ParsedBody(None));
            return next.run(req).await;
        }
        Err(reason) => return unhandled(reason),
    }
    let (mut parts, body) = req.into_parts();
    let bytes = match axum::body::to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(e) => return unhandled(&e.to_string()),
    };
    match parse_strict(&bytes) {
        Ok(value) => {
            parts.extensions.insert(ParsedBody(Some(value)));
            next.run(Request::from_parts(parts, Body::from(bytes)))
                .await
        }
        Err(e) => unhandled(&e),
    }
}

/// The original's `validator`: answers a PUT or POST the spec describes with
/// a 400 listing AJV's errors if its parameters or body do not fit. Routes of
/// capabilities the robot lacks are not in the original's spec and pass, as
/// do routes the spec does not know.
pub async fn validate(State(robot): State<Arc<RobotCore>>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    if method != Method::PUT && method != Method::POST {
        return next.run(req).await;
    }
    let route = Spec::embedded().and_then(|spec| spec.route(&method, req.uri().path()));
    let Some(route) = route.filter(|r| match r.capability() {
        Some(name) => CapabilityType::parse(name).is_some_and(|t| robot.has_capability(t)),
        None => true,
    }) else {
        return next.run(req).await;
    };
    let body = req
        .extensions()
        .get::<ParsedBody>()
        .and_then(|b| b.0.as_ref());
    let errors = route.validate(req.uri().query(), body);
    if errors.is_empty() {
        return next.run(req).await;
    }
    let errors = Json::Array(errors);
    log_warn!(
        "Received \"{method} \"to \"{}\" with invalid payload {}",
        req.uri()
            .path_and_query()
            .map_or(req.uri().path(), |p| p.as_str()),
        inspect(&errors)
    );
    http::invalid_payload(errors)
}

// ---------------------------------------------------------------------------
// util.inspect
// ---------------------------------------------------------------------------

/// Node's `util.inspect(value, {depth: Infinity})` for JSON, which is how the
/// original's logger prints the errors.
pub fn inspect(value: &Json) -> String {
    Inspector {
        indentation: 0,
        current_depth: 0,
    }
    .format(value, 0)
}

struct Inspector {
    indentation: usize,
    /// The depth of the object or array formatted last.
    current_depth: usize,
}

impl Inspector {
    fn format(&mut self, value: &Json, depth: usize) -> String {
        match value {
            Json::Null => "null".into(),
            Json::Bool(b) => b.to_string(),
            Json::Number(n) => n
                .as_f64()
                .map_or_else(|| n.to_string(), |f| js_number(f).to_string()),
            Json::String(s) => inspect_string(s),
            Json::Array(a) if a.is_empty() => "[]".into(),
            Json::Object(o) if o.is_empty() => "{}".into(),
            Json::Array(elements) => {
                self.current_depth = depth;
                let mut output: Vec<String> = Vec::new();
                for element in elements.iter().take(INSPECT_MAX_ARRAY_LENGTH) {
                    self.indentation += 2;
                    output.push(self.format(element, depth + 1));
                    self.indentation -= 2;
                }
                let hidden = elements.len().saturating_sub(INSPECT_MAX_ARRAY_LENGTH);
                if hidden > 0 {
                    output.push(format!(
                        "... {hidden} more item{}",
                        if hidden > 1 { "s" } else { "" }
                    ));
                }
                let entries = output.len();
                if entries > 6 {
                    let numbers = elements.iter().all(Json::is_number);
                    output = self.group_array_elements(output, hidden > 0, numbers);
                }
                self.reduce_to_single_string(output, entries, ('[', ']'), depth)
            }
            Json::Object(object) => {
                self.current_depth = depth;
                let mut output = Vec::with_capacity(object.len());
                for key in js_key_order(object.keys().map(String::as_str)) {
                    let Some(value) = object.get(key) else {
                        continue;
                    };
                    self.indentation += 2;
                    let formatted = self.format(value, depth + 1);
                    self.indentation -= 2;
                    let identifier = key
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                    let name = if identifier {
                        key.to_string()
                    } else {
                        inspect_string(key)
                    };
                    output.push(format!("{name}: {formatted}"));
                }
                let entries = output.len();
                self.reduce_to_single_string(output, entries, ('{', '}'), depth)
            }
        }
    }

    /// Puts short entries on one line if the value holds at most
    /// [`INSPECT_COMPACT`] levels and fits; one entry per line otherwise.
    fn reduce_to_single_string(
        &self,
        output: Vec<String>,
        entries: usize,
        braces: (char, char),
        depth: usize,
    ) -> String {
        if self.current_depth - depth < INSPECT_COMPACT && entries == output.len() {
            let start = output.len() + self.indentation + 1 + 10;
            let total = output.len() + start;
            let length: usize = output.iter().map(|o| o.chars().count()).sum();
            if total + output.len() <= INSPECT_BREAK_LENGTH
                && total + length <= INSPECT_BREAK_LENGTH
                && !output.iter().any(|o| o.contains('\n'))
            {
                return format!("{} {} {}", braces.0, output.join(", "), braces.1);
            }
        }
        let indentation = format!("\n{}", " ".repeat(self.indentation));
        format!(
            "{}{indentation}  {}{indentation}{}",
            braces.0,
            output.join(&format!(",{indentation}  ")),
            braces.1
        )
    }

    /// Lays the entries of a long array out in columns.
    fn group_array_elements(
        &self,
        output: Vec<String>,
        has_more_items: bool,
        numbers: bool,
    ) -> Vec<String> {
        const SEPARATOR_SPACE: usize = 2;
        let output_length = output.len() - usize::from(has_more_items);
        let lengths: Vec<usize> = output
            .iter()
            .take(output_length)
            .map(|o| o.chars().count())
            .collect();
        let total_length: usize = lengths.iter().map(|l| l + SEPARATOR_SPACE).sum();
        let max_length = lengths.iter().copied().max().unwrap_or_default();
        let actual_max = max_length + SEPARATOR_SPACE;
        let (total, actual, count) = (total_length as f64, actual_max as f64, output.len() as f64);
        if actual_max * 3 + self.indentation >= INSPECT_BREAK_LENGTH
            || !(total / actual > 5.0 || max_length <= 6)
        {
            return output;
        }
        let average_bias = (actual - total / count).sqrt();
        let biased_max = (actual - 3.0 - average_bias).max(1.0);
        let ideal = ((2.5 * biased_max * output_length as f64).sqrt() / biased_max).round();
        let columns = (ideal as usize)
            .min((INSPECT_BREAK_LENGTH - self.indentation) / actual_max)
            .min(INSPECT_COMPACT * 4)
            .min(15);
        if columns <= 1 {
            return output;
        }
        let widths: Vec<usize> = (0..columns)
            .map(|i| {
                lengths
                    .iter()
                    .skip(i)
                    .step_by(columns)
                    .copied()
                    .max()
                    .unwrap_or_default()
                    + SEPARATOR_SPACE
            })
            .collect();
        let mut grouped = Vec::new();
        for chunk in output
            .get(..output_length)
            .unwrap_or_default()
            .chunks(columns)
        {
            let mut line = String::new();
            for (column, entry) in chunk.iter().enumerate() {
                let width = widths.get(column).copied().unwrap_or_default();
                let last = column + 1 == chunk.len();
                match (numbers, last) {
                    (true, false) => line.push_str(&format!("{:>width$}", format!("{entry}, "))),
                    (true, true) => {
                        line.push_str(&format!("{entry:>w$}", w = width - SEPARATOR_SPACE))
                    }
                    (false, false) => line.push_str(&format!("{:<width$}", format!("{entry}, "))),
                    (false, true) => line.push_str(entry),
                }
            }
            grouped.push(line);
        }
        if has_more_items {
            grouped.extend(output.into_iter().skip(output_length));
        }
        grouped
    }
}

/// A string as `util.inspect` quotes it: single quotes unless it has some
/// and can do with double quotes or backticks.
fn inspect_string(text: &str) -> String {
    let quote = if !text.contains('\'') {
        '\''
    } else if !text.contains('"') {
        '"'
    } else if !text.contains('`') && !text.contains("${") {
        '`'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\u{b}' => out.push_str("\\v"),
            '\\' => out.push_str("\\\\"),
            c if c == quote && quote == '\'' => out.push_str("\\'"),
            c if u32::from(c) < 0x20 || u32::from(c) == 0x7f => {
                out.push_str(&format!("\\x{:02X}", u32::from(c)))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::{testing, RegisteredCapability};
    use axum::routing::put;
    use axum::Router;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// What the original's validator answered; see `ref/validation/build-fixture.mjs`.
    const FIXTURE: &str = include_str!("../../../../ref/validation/fixture.json");

    fn spec() -> &'static Spec {
        Spec::embedded().expect("the embedded spec parses")
    }

    fn schema(json: Json) -> Schema {
        Schema::parse(&json).unwrap()
    }

    fn errors_of(schema_json: Json, data: Json) -> Json {
        let mut errors = Vec::new();
        schema(schema_json).validate(Some(&data), "", "#", &mut errors);
        Json::Array(errors)
    }

    fn request_errors(method: Method, path: &str, query: Option<&str>, body: Option<Json>) -> Json {
        let route = spec()
            .route(&method, path)
            .unwrap_or_else(|| panic!("no route for {path}"));
        Json::Array(route.validate(query, body.as_ref()))
    }

    fn keywords(errors: &Json) -> Vec<&str> {
        let errors = errors.as_array().unwrap();
        errors
            .iter()
            .map(|e| e["keyword"].as_str().unwrap())
            .collect()
    }

    fn schema_paths(errors: &Json) -> Vec<&str> {
        let errors = errors.as_array().unwrap();
        errors
            .iter()
            .map(|e| e["schemaPath"].as_str().unwrap())
            .collect()
    }

    // --- the spec ---

    #[test]
    fn embedded_spec_parses_and_knows_the_routes() {
        let spec = Spec::parse(EMBEDDED_SPEC).unwrap();
        assert!(spec.routes.len() >= 60, "{}", spec.routes.len());
        assert!(spec.route(&Method::POST, "/api/v2/timers").is_some());
        assert!(spec.route(&Method::PUT, "/api/v2/timers").is_none());
        assert!(spec.route(&Method::GET, "/api/v2/timers").is_none());
        let basic = spec
            .route(
                &Method::PUT,
                "/api/v2/robot/capabilities/BasicControlCapability",
            )
            .unwrap();
        assert_eq!(basic.capability(), Some("BasicControlCapability"));
        let config = spec
            .route(&Method::PUT, "/api/v2/valetudo/config/interfaces/mqtt")
            .unwrap();
        assert_eq!(config.capability(), None);
    }

    #[test]
    fn broken_specs_are_refused() {
        assert!(Spec::parse("nope").is_err());
        assert!(Spec::parse("{}").is_err());
        let route = |body: Json| {
            json!({"routes": [{"path": "/a", "method": "put", "params": [], "required": [], "body": body}]}).to_string()
        };
        assert!(Spec::parse(&route(json!({"type": "object"}))).is_ok());
        for body in [
            json!({"format": "uuid"}),
            json!({"type": ["string", "null"]}),
            json!({"type": "date"}),
            json!({"items": [{"type": "string"}]}),
            json!({"pattern": "(a|b)"}),
            json!({"properties": {"a": {"minLength": 1}}}),
            json!({"required": "a"}),
            json!({"minimum": "1"}),
            json!([]),
        ] {
            assert!(Spec::parse(&route(body.clone())).is_err(), "{body}");
        }
        let method = json!({"routes": [{"path": "/a", "method": "get", "params": [], "required": [], "body": {}}]});
        assert!(Spec::parse(&method.to_string()).is_err());
    }

    #[test]
    fn path_templates_match_whole_paths() {
        let spec = spec();
        let put = Method::PUT;
        let timer = spec.route(&put, "/api/v2/timers/b4a3").unwrap();
        assert_eq!(timer.params, ["id"]);
        let action = spec.route(&put, "/api/v2/timers/b4a3/action").unwrap();
        assert!(!std::ptr::eq(timer, action));
        assert!(std::ptr::eq(
            spec.route(&put, "/api/v2/timers/action").unwrap(),
            timer
        ));
        assert!(spec.route(&put, "/api/v2/events/1/interact").is_some());
        for miss in [
            "/api/v2/timers/",
            "/api/v2/timers/a/b",
            "/api/v2/timers/a/action/",
            "/api/v2/timers//action",
            "/api/v2/events/1",
            "/api/v2/Timers/a",
            "api/v2/timers/a",
            "/api/v2/robot/capabilities/BasicControlCapability/",
            "/api/v2/robot/capabilities/BasicControlCapability/x",
            "/api/v2/robot/capabilities/NoSuchCapability",
            "/",
            "",
        ] {
            assert!(spec.route(&put, miss).is_none(), "{miss}");
        }
    }

    #[test]
    fn capability_names_are_found_like_the_original_regex() {
        let base = "/api/v2/robot/capabilities";
        assert_eq!(
            capability_of(&format!("{base}/LocateCapability")),
            Some("LocateCapability")
        );
        assert_eq!(
            capability_of(&format!("{base}/FanSpeedControlCapability/preset")),
            Some("FanSpeedControlCapability")
        );
        assert_eq!(capability_of(&format!("{base}/A1/x")), Some("A"));
        assert_eq!(capability_of(&format!("{base}/")), None);
        assert_eq!(capability_of(base), None);
        assert_eq!(capability_of(&format!("{base}/{{id}}")), None);
        assert_eq!(capability_of("/api/v2/timers/{id}"), None);
        assert_eq!(capability_of(&format!("/x{base}/1{base}/B")), Some("B"));
    }

    // --- the original's answers ---

    #[test]
    fn requests_get_the_errors_the_original_reports() {
        let fixture: Json = serde_json::from_str(FIXTURE).unwrap();
        let requests = fixture["requests"].as_array().unwrap();
        assert!(requests.len() > 2000);
        let mut invalid = 0;
        for request in requests {
            let method =
                Method::from_bytes(request["method"].as_str().unwrap().as_bytes()).unwrap();
            let errors = request_errors(
                method,
                request["path"].as_str().unwrap(),
                request.get("query").and_then(Json::as_str),
                request.get("body").cloned(),
            );
            assert_eq!(errors, request["errors"], "{request}");
            invalid += usize::from(errors != json!([]));
        }
        assert!(invalid > 1500);
    }

    #[test]
    fn schemas_get_the_errors_ajv_reports() {
        let fixture: Json = serde_json::from_str(FIXTURE).unwrap();
        let schemas = fixture["schemas"].as_array().unwrap();
        assert!(schemas.len() > 30);
        for entry in schemas {
            let schema = Schema::parse(&entry["schema"]).unwrap();
            for case in entry["cases"].as_array().unwrap() {
                let mut errors = Vec::new();
                schema.validate(case.get("data"), "", "#", &mut errors);
                assert_eq!(
                    Json::Array(errors),
                    case["errors"],
                    "{} with {case}",
                    entry["schema"]
                );
            }
        }
    }

    #[test]
    fn the_documented_examples() {
        let path = "/api/v2/robot/capabilities/BasicControlCapability";
        assert_eq!(
            request_errors(Method::PUT, path, None, Some(json!({"action": "fly"}))).to_string(),
            r##"[{"keyword":"enum","dataPath":".action","schemaPath":"#/properties/action/enum","params":{"allowedValues":["start","stop","pause","home"]},"message":"should be equal to one of the allowed values"}]"##
        );
        for body in [None, Some(json!([])), Some(json!([{"action": "start"}]))] {
            assert_eq!(
                request_errors(Method::PUT, path, None, body).to_string(),
                r##"[{"keyword":"type","dataPath":"","schemaPath":"#/type","params":{"type":"object"},"message":"should be object"}]"##
            );
        }
        assert_eq!(
            request_errors(Method::PUT, path, None, Some(json!({"action": "stop"}))),
            json!([])
        );
        assert_eq!(
            request_errors(Method::PUT, path, None, Some(json!({}))),
            json!([])
        );
    }

    #[test]
    fn nested_refs_are_resolved_in_the_embedded_spec() {
        // The timer schema is a `$ref` that holds further ones; the original
        // dereferences before compiling, so no `$ref` shows up in a path.
        let body = json!({"enabled": true, "dow": [7], "hour": 1, "minute": 1, "action": {"type": "nope", "params": {}}});
        let errors = request_errors(Method::PUT, "/api/v2/timers/some-id", None, Some(body));
        assert_eq!(
            errors,
            json!([
                {"keyword": "maximum", "dataPath": ".dow[0]", "schemaPath": "#/properties/dow/items/maximum",
                 "params": {"comparison": "<=", "limit": 6, "exclusive": false}, "message": "should be <= 6"},
                {"keyword": "enum", "dataPath": ".action.type", "schemaPath": "#/properties/action/properties/type/enum",
                 "params": {"allowedValues": ["full_cleanup", "segment_cleanup"]},
                 "message": "should be equal to one of the allowed values"}
            ])
        );
        assert!(!EMBEDDED_SPEC.contains("$ref"));
    }

    // --- parameters ---

    #[test]
    fn query_parameters_are_additional_properties() {
        let path = "/api/v2/robot/capabilities/BasicControlCapability";
        let errors = request_errors(
            Method::PUT,
            path,
            Some("foo=1&bar=2&foo=3&7"),
            Some(json!({"action": "fly"})),
        );
        let additional = |name: &str| {
            json!({"keyword": "additionalProperties", "dataPath": ".query",
                   "schemaPath": "#/properties/query/additionalProperties",
                   "params": {"additionalProperty": name}, "message": "should NOT have additional properties"})
        };
        assert_eq!(errors[0], additional("7"));
        assert_eq!(errors[1], additional("foo"));
        assert_eq!(errors[2], additional("bar"));
        assert_eq!(
            keywords(&errors),
            [
                "additionalProperties",
                "additionalProperties",
                "additionalProperties",
                "enum"
            ]
        );
        assert_eq!(
            request_errors(Method::PUT, path, Some(""), Some(json!({}))),
            json!([])
        );
    }

    #[test]
    fn query_keys_follow_querystring_parse() {
        assert_eq!(query_keys(""), Vec::<String>::new());
        assert_eq!(query_keys("&&"), Vec::<String>::new());
        assert_eq!(query_keys("a=1&b&a=2&=x&c=d=e"), ["a", "b", "", "c"]);
        assert_eq!(
            query_keys("a%20b=1&c+d&%zz&%C3%BC&%ff"),
            ["a b", "c d", "%zz", "ü", "\u{fffd}"]
        );
    }

    #[test]
    fn consumable_route_without_sub_type_misses_a_path_parameter() {
        // The original's route is `/:type{/:sub_type}`, which its validator
        // only finds as the spec's `/{type}/{sub_type}`.
        let base = "/api/v2/robot/capabilities/ConsumableMonitoringCapability";
        let reset = || Some(json!({"action": "reset"}));
        assert_eq!(
            request_errors(Method::PUT, &format!("{base}/brush"), None, reset()).to_string(),
            r##"[{"keyword":"required","dataPath":".path","schemaPath":"#/properties/path/required","params":{"missingProperty":"sub_type"},"message":"should have required property 'sub_type'"}]"##
        );
        assert_eq!(
            request_errors(Method::PUT, &format!("{base}/brush/main"), None, reset()),
            json!([])
        );
    }

    #[test]
    fn undeclared_path_parameters_are_additional_properties() {
        let spec = json!({"routes": [{"path": "/a/{7}/{x}/{y}", "method": "post", "params": ["y", "z", "w"],
                                      "required": ["w", "z"], "body": {}}]});
        let spec = Spec::parse(&spec.to_string()).unwrap();
        let errors = spec
            .route(&Method::POST, "/a/1/2/3")
            .unwrap()
            .validate(None, None);
        let list: Vec<String> = errors
            .iter()
            .map(|e| format!("{} {} {}", e["dataPath"], e["schemaPath"], e["params"]))
            .collect();
        assert_eq!(
            list,
            [
                r##"".path" "#/properties/path/additionalProperties" {"additionalProperty":"7"}"##,
                r##"".path" "#/properties/path/additionalProperties" {"additionalProperty":"x"}"##,
                r##"".path" "#/properties/path/required" {"missingProperty":"z"}"##,
                r##"".path" "#/properties/path/required" {"missingProperty":"w"}"##,
            ]
        );
    }

    // --- keywords ---

    #[test]
    fn keyword_type() {
        let cases = [
            ("object", json!({}), json!([])),
            ("array", json!([]), json!({})),
            ("string", json!(""), json!(0)),
            ("number", json!(1.5), json!("1")),
            ("integer", json!(-3), json!(1.5)),
            ("boolean", json!(false), json!(null)),
            ("null", json!(null), json!(false)),
        ];
        for (name, good, bad) in cases {
            assert_eq!(errors_of(json!({"type": name}), good), json!([]), "{name}");
            assert_eq!(
                errors_of(json!({"type": name}), bad),
                json!([{"keyword": "type", "dataPath": "", "schemaPath": "#/type", "params": {"type": name},
                        "message": format!("should be {name}")}]),
                "{name}"
            );
        }
        // JavaScript has one number type: 2.0 is an integer.
        let whole: Json = serde_json::from_str("2.0").unwrap();
        assert_eq!(errors_of(json!({"type": "integer"}), whole), json!([]));
        // `undefined` is of no type.
        let mut errors = Vec::new();
        schema(json!({"type": "null"})).validate(None, "", "#", &mut errors);
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn keyword_type_is_checked_after_the_keywords_of_its_group() {
        // A number with limits reports them, anything else its type; `enum`
        // comes last either way.
        let s = json!({"type": "number", "minimum": 2, "enum": [1, 5]});
        assert_eq!(keywords(&errors_of(s.clone(), json!(1))), ["minimum"]);
        assert_eq!(
            keywords(&errors_of(s.clone(), json!(0))),
            ["minimum", "enum"]
        );
        assert_eq!(keywords(&errors_of(s, json!("x"))), ["type", "enum"]);
        // An integer is checked first, then its limits.
        let s = json!({"type": "integer", "maximum": 2});
        assert_eq!(
            keywords(&errors_of(s.clone(), json!(2.5))),
            ["type", "maximum"]
        );
        assert_eq!(keywords(&errors_of(s, json!("x"))), ["type"]);
    }

    #[test]
    fn keyword_enum() {
        let s = json!({"enum": ["a", 1, null, [1, {"b": 2}]]});
        for good in [json!("a"), json!(1), json!(null), json!([1, {"b": 2}])] {
            assert_eq!(errors_of(s.clone(), good), json!([]));
        }
        let one: Json = serde_json::from_str("1.0").unwrap();
        assert_eq!(errors_of(s.clone(), one), json!([]));
        assert_eq!(
            errors_of(s, json!([1, {"b": 3}])),
            json!([{"keyword": "enum", "dataPath": "", "schemaPath": "#/enum",
                    "params": {"allowedValues": ["a", 1, null, [1, {"b": 2}]]},
                    "message": "should be equal to one of the allowed values"}])
        );
    }

    #[test]
    fn keywords_minimum_and_maximum() {
        let s = json!({"type": "object", "properties": {"n": {"type": "number", "minimum": 0, "maximum": 10.5}}});
        assert_eq!(errors_of(s.clone(), json!({"n": 0})), json!([]));
        assert_eq!(errors_of(s.clone(), json!({"n": 10.5})), json!([]));
        assert_eq!(
            errors_of(s.clone(), json!({"n": -0.5})),
            json!([{"keyword": "minimum", "dataPath": ".n", "schemaPath": "#/properties/n/minimum",
                    "params": {"comparison": ">=", "limit": 0, "exclusive": false}, "message": "should be >= 0"}])
        );
        assert_eq!(
            errors_of(s, json!({"n": 11})),
            json!([{"keyword": "maximum", "dataPath": ".n", "schemaPath": "#/properties/n/maximum",
                    "params": {"comparison": "<=", "limit": 10.5, "exclusive": false}, "message": "should be <= 10.5"}])
        );
        // A limit written as 6.0 is the number 6 to JavaScript.
        let s: Json = serde_json::from_str(r#"{"maximum": 6.0}"#).unwrap();
        let errors = errors_of(s, json!(7));
        assert_eq!(errors[0]["message"], "should be <= 6");
        assert_eq!(
            errors[0]["params"].to_string(),
            r#"{"comparison":"<=","limit":6,"exclusive":false}"#
        );
        // Limits only apply to numbers.
        assert_eq!(errors_of(json!({"minimum": 5}), json!("1")), json!([]));
    }

    #[test]
    fn keyword_pattern() {
        let s = json!({"type": "string", "pattern": "^[a-zA-Z0-9 -]{0,24}$"});
        assert_eq!(errors_of(s.clone(), json!("My Robot-2")), json!([]));
        assert_eq!(errors_of(s.clone(), json!("")), json!([]));
        assert_eq!(
            errors_of(s.clone(), json!("My_Robot")),
            json!([{"keyword": "pattern", "dataPath": "", "schemaPath": "#/pattern",
                    "params": {"pattern": "^[a-zA-Z0-9 -]{0,24}$"},
                    "message": "should match pattern \"^[a-zA-Z0-9 -]{0,24}$\""}])
        );
        assert_eq!(
            keywords(&errors_of(s.clone(), json!("x".repeat(25)))),
            ["pattern"]
        );
        assert_eq!(keywords(&errors_of(s, json!(5))), ["type"]);
        assert_eq!(errors_of(json!({"pattern": "^a$"}), json!(5)), json!([]));
    }

    #[test]
    fn patterns_match_like_javascript() {
        let test = |pattern: &str, text: &str| Pattern::parse(pattern).unwrap().test(text);
        assert!(test("^.{0,24}$", ""));
        assert!(test("^.{0,24}$", &"x".repeat(24)));
        assert!(!test("^.{0,24}$", &"x".repeat(25)));
        assert!(!test("^.{0,24}$", "a\nb"));
        assert!(!test("^.{0,24}$", "a\u{2028}b"));
        // Without the `u` flag an astral character counts as two.
        assert!(test("^.{0,24}$", &"\u{1F600}".repeat(12)));
        assert!(!test("^.{0,24}$", &"\u{1F600}".repeat(13)));
        assert!(test("b+c?", "abbbcd"));
        assert!(test("b+c?", "b"));
        assert!(!test("b+c?", "acd"));
        assert!(test("^ab", "abc"));
        assert!(!test("^ab", "cab"));
        assert!(test("ab$", "cab"));
        assert!(!test("ab$", "abc"));
        assert!(test("", "anything"));
        assert!(test("^a[^b-d]*\\.$", "aexyz."));
        assert!(!test("^a[^b-d]*\\.$", "aec."));
        assert!(test("^[a-c-]{2,}x?$", "a-c"));
        assert!(test("^a{2}$", "aa"));
        assert!(!test("^a{2}$", "aaa"));
        assert!(test("^a*a$", "aaa"));
        assert!(test("^\\$[\\]x]+$", "$]x"));
        assert!(test("^é+$", "éé"));
        for unsupported in [
            "(a)", "a|b", "a\\d", "[a", "a{", "a{x}", "a{2,1}", "*a", "a+?", "a$b", "[z-a]", "a\\",
        ] {
            assert!(Pattern::parse(unsupported).is_err(), "{unsupported}");
        }
    }

    #[test]
    fn keyword_items() {
        let s = json!({"type": "array", "items": {"type": "object", "properties": {"id": {"type": "string"}}}});
        assert_eq!(errors_of(s.clone(), json!([])), json!([]));
        assert_eq!(errors_of(s.clone(), json!([{"id": "a"}, {}])), json!([]));
        assert_eq!(
            errors_of(s.clone(), json!([{"id": "a"}, 5, {"id": 6}])),
            json!([
                {"keyword": "type", "dataPath": "[1]", "schemaPath": "#/items/type", "params": {"type": "object"},
                 "message": "should be object"},
                {"keyword": "type", "dataPath": "[2].id", "schemaPath": "#/items/properties/id/type",
                 "params": {"type": "string"}, "message": "should be string"}
            ])
        );
        assert_eq!(schema_paths(&errors_of(s, json!({}))), ["#/type"]);
    }

    #[test]
    fn keywords_required_and_properties() {
        let s = json!({"type": "object", "required": ["late", "plain", "early"],
                       "properties": {"early": {"type": "string"}, "late": {"type": "number"}, "plain": {}}});
        let required = |name: &str| {
            json!({"keyword": "required", "dataPath": "", "schemaPath": "#/required",
                   "params": {"missingProperty": name}, "message": format!("should have required property '{name}'")})
        };
        // Properties without a schema of their own are reported first, the
        // others in the order of `properties`, between the other errors.
        assert_eq!(
            errors_of(s.clone(), json!({})),
            json!([required("plain"), required("early"), required("late")])
        );
        let errors = errors_of(s.clone(), json!({"early": 1}));
        assert_eq!(errors[0], required("plain"));
        assert_eq!(errors[1]["schemaPath"], "#/properties/early/type");
        assert_eq!(errors[2], required("late"));
        // `null` is a value.
        assert_eq!(
            errors_of(s, json!({"early": "x", "late": 1, "plain": null})),
            json!([])
        );
        // Without `properties`, `required` reports everything itself.
        assert_eq!(
            errors_of(json!({"required": ["b", "a"]}), json!({})),
            json!([required("b"), required("a")])
        );
        assert_eq!(errors_of(json!({"required": ["a"]}), json!([])), json!([]));
    }

    #[test]
    fn keyword_additional_properties() {
        let s = json!({"type": "object", "properties": {"a": {"type": "string"}}, "additionalProperties": false});
        assert_eq!(errors_of(s.clone(), json!({"a": "x"})), json!([]));
        let additional = |name: &str| {
            json!({"keyword": "additionalProperties", "dataPath": "", "schemaPath": "#/additionalProperties",
                   "params": {"additionalProperty": name}, "message": "should NOT have additional properties"})
        };
        assert_eq!(
            errors_of(s, json!({"zeta": 1, "a": 2, "10": 3, "9": 4})),
            json!([
                additional("9"),
                additional("10"),
                additional("zeta"),
                {"keyword": "type", "dataPath": ".a", "schemaPath": "#/properties/a/type", "params": {"type": "string"},
                 "message": "should be string"}
            ])
        );
        let s = json!({"type": "object", "properties": {"a": {}}, "additionalProperties": {"type": "number"}});
        assert_eq!(errors_of(s.clone(), json!({"a": "x", "b": 1})), json!([]));
        assert_eq!(
            errors_of(s, json!({"b": "x"})),
            json!([{"keyword": "type", "dataPath": "['b']", "schemaPath": "#/additionalProperties/type",
                    "params": {"type": "number"}, "message": "should be number"}])
        );
        for anything in [json!(true), json!({})] {
            let s = json!({"type": "object", "additionalProperties": anything});
            assert_eq!(errors_of(s.clone(), json!({"b": "x"})), json!([]));
            assert_eq!(keywords(&errors_of(s, json!(1))), ["type"]);
        }
    }

    #[test]
    fn property_names_in_paths() {
        let s = json!({"properties": {"a-b": {"type": "string"}, "it's": {"type": "string"},
                                      "a/b~c d": {"type": "string"}, "$ok_1": {"type": "string"}}});
        let errors = errors_of(s, json!({"a-b": 1, "it's": 1, "a/b~c d": 1, "$ok_1": 1}));
        let paths: Vec<(&str, &str)> = errors
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["dataPath"].as_str().unwrap(),
                    e["schemaPath"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            paths,
            [
                ("['a-b']", "#/properties/a-b/type"),
                ("['it\\'s']", "#/properties/it's/type"),
                ("['a/b~c d']", "#/properties/a~1b~0c%20d/type"),
                (".$ok_1", "#/properties/%24ok_1/type"),
            ]
        );
    }

    #[test]
    fn keyword_one_of() {
        let s = json!({"oneOf": [
            {"type": "object", "properties": {"action": {"type": "string", "enum": ["join"]}}},
            {"type": "object", "properties": {"action": {"type": "string", "enum": ["split"]}, "at": {"type": "number"}}},
            {"type": "string"}
        ]});
        assert_eq!(errors_of(s.clone(), json!({"action": "join"})), json!([]));
        assert_eq!(
            errors_of(s.clone(), json!({"action": "split", "at": 1})),
            json!([])
        );
        assert_eq!(errors_of(s.clone(), json!("x")), json!([]));
        let one_of = |passing: Json| {
            json!({"keyword": "oneOf", "dataPath": "", "schemaPath": "#/oneOf", "params": {"passingSchemas": passing},
                   "message": "should match exactly one schema in oneOf"})
        };
        // No alternative: the errors of each, then the summary.
        let errors = errors_of(s.clone(), json!({"action": "nope"}));
        assert_eq!(
            schema_paths(&errors),
            [
                "#/oneOf/0/properties/action/enum",
                "#/oneOf/1/properties/action/enum",
                "#/oneOf/2/type",
                "#/oneOf"
            ]
        );
        assert_eq!(errors[3], one_of(json!(null)));
        // Two alternatives: the search stops there, earlier errors stay.
        assert_eq!(errors_of(s, json!({})), json!([one_of(json!([0, 1]))]));
        let s = json!({"oneOf": [{"type": "number"}, {"type": "string"}, {}, {"type": "boolean"}]});
        let errors = errors_of(s, json!("x"));
        assert_eq!(schema_paths(&errors), ["#/oneOf/0/type", "#/oneOf"]);
        assert_eq!(errors[1], one_of(json!([1, 2])));
    }

    #[test]
    fn keyword_all_of() {
        let s = json!({"allOf": [
            {"type": "object", "properties": {"action": {"type": "string", "enum": ["goto"]}}},
            {},
            {"type": "object", "properties": {"coordinates": {"type": "object", "properties": {"x": {"type": "number"}}}}}
        ]});
        assert_eq!(
            errors_of(
                s.clone(),
                json!({"action": "goto", "coordinates": {"x": 1}})
            ),
            json!([])
        );
        let errors = errors_of(
            s.clone(),
            json!({"action": "stay", "coordinates": {"x": "1"}}),
        );
        assert_eq!(
            schema_paths(&errors),
            [
                "#/allOf/0/properties/action/enum",
                "#/allOf/2/properties/coordinates/properties/x/type"
            ]
        );
        assert_eq!(errors[0]["dataPath"], ".action");
        assert_eq!(errors[1]["dataPath"], ".coordinates.x");
        assert_eq!(
            schema_paths(&errors_of(s, json!(5))),
            ["#/allOf/0/type", "#/allOf/2/type"]
        );
    }

    #[test]
    fn empty_schema_accepts_everything() {
        assert!(schema(json!({})).is_empty());
        assert!(!schema(json!({"additionalProperties": true})).is_empty());
        assert_eq!(errors_of(json!({}), json!([1, {"a": null}])), json!([]));
        let mut errors = Vec::new();
        schema(json!({})).validate(None, "", "#", &mut errors);
        assert!(errors.is_empty());
    }

    #[test]
    fn javascript_key_order() {
        let keys = ["b", "10", "a", "9", "01", "-1", "4294967295", "0"];
        assert_eq!(
            js_key_order(keys.into_iter()),
            ["0", "9", "10", "b", "a", "01", "-1", "4294967295"]
        );
    }

    // --- the body parser ---

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                axum::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                value.parse().unwrap(),
            );
        }
        map
    }

    #[test]
    fn only_json_bodies_are_parsed() {
        let parse = |content_type: &str, other: (&str, &str)| {
            should_parse(&headers(&[("content-type", content_type), other]))
        };
        let length = ("content-length", "2");
        assert_eq!(parse("application/json", length), Ok(true));
        assert_eq!(parse("application/json", ("content-length", "0")), Ok(true));
        assert_eq!(
            parse("application/json", ("transfer-encoding", "chunked")),
            Ok(true)
        );
        assert_eq!(parse("Application/JSON; charset=UTF-8", length), Ok(true));
        assert_eq!(parse("application/json", ("x-other", "1")), Ok(false));
        assert_eq!(parse("text/plain", length), Ok(false));
        assert_eq!(parse("application/vnd.x+json", length), Ok(false));
        assert_eq!(should_parse(&headers(&[length])), Ok(false));
        assert_eq!(
            parse("application/json;charset=\"utf-8\"", length),
            Ok(true)
        );
        assert!(parse("application/json; charset=latin1", length).is_err());
        assert!(parse("application/json; charset=utf-16", length).is_err());
        // The charset of a body that is not read does not matter.
        assert_eq!(
            parse("application/json; charset=latin1", ("x-other", "1")),
            Ok(false)
        );
    }

    #[test]
    fn strict_json_parsing() {
        assert_eq!(parse_strict(b""), Ok(json!({})));
        assert_eq!(parse_strict(b" \r\n\t{\"a\": [1]} "), Ok(json!({"a": [1]})));
        assert_eq!(parse_strict(b"[]"), Ok(json!([])));
        assert_eq!(parse_strict(b"\xef\xbb\xbf[1]"), Ok(json!([1])));
        assert_eq!(parse_strict(b"[\"a\xffb\"]"), Ok(json!(["a\u{fffd}b"])));
        // The last of two equal keys wins, where the first one was.
        assert_eq!(
            parse_strict(br#"{"a":1,"b":2,"a":3}"#).unwrap().to_string(),
            r#"{"a":3,"b":2}"#
        );
        for bad in [
            &b"   "[..],
            b"5",
            b"null",
            b"\"x\"",
            b"true",
            b"{nope",
            b"{\"a\":1}x",
            b"\x0c{}",
            b"[1,]",
        ] {
            assert!(
                parse_strict(bad).is_err(),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
    }

    // --- the middlewares ---

    /// A router with the routes of two capabilities, of which the robot has one.
    fn app() -> Router {
        let core = testing::core();
        core.register_capability(RegisteredCapability {
            type_: CapabilityType::parse("BasicControlCapability").unwrap(),
            router: Router::new(),
            handle: Arc::new(()),
        });
        let echo = |body: String| async move { format!("handled {body}") };
        Router::new()
            .route(
                "/api/v2/robot/capabilities/BasicControlCapability",
                put(echo).get(|| async { "got" }),
            )
            .route("/api/v2/robot/capabilities/LocateCapability", put(echo))
            .route("/not/in/the/spec", put(echo).post(echo))
            .layer(axum::middleware::from_fn_with_state(core, validate))
            .layer(axum::middleware::from_fn(parse_json_body))
    }

    async fn call(
        method: &str,
        uri: &str,
        content_type: Option<&str>,
        body: Option<&str>,
    ) -> (u16, String, String) {
        let mut request = axum::http::Request::builder().method(method).uri(uri);
        if let Some(content_type) = content_type {
            request = request.header("content-type", content_type);
        }
        if let Some(body) = body {
            request = request.header("content-length", body.len());
        }
        let request = request
            .body(Body::from(body.unwrap_or_default().to_owned()))
            .unwrap();
        let response = app().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .map(|v| v.to_str().unwrap().to_owned())
            .unwrap_or_default();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            content_type,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    const BASIC: &str = "/api/v2/robot/capabilities/BasicControlCapability";
    const JSON_TYPE: Option<&str> = Some("application/json");
    const NOT_AN_OBJECT: &str = r##"{"message":"Request payload is invalid.","error":[{"keyword":"type","dataPath":"","schemaPath":"#/type","params":{"type":"object"},"message":"should be object"}]}"##;

    #[tokio::test]
    async fn valid_bodies_reach_the_handler_intact() {
        let body = r#" {"action": "start"} "#;
        let (status, _, text) = call("PUT", BASIC, JSON_TYPE, Some(body)).await;
        assert_eq!((status, text), (200, format!("handled {body}")));
        // An empty body is `{}` to the original's body parser.
        let (status, _, text) = call("PUT", BASIC, JSON_TYPE, Some("")).await;
        assert_eq!((status, text.as_str()), (200, "handled "));
        let (status, _, text) = call("PUT", BASIC, JSON_TYPE, Some("{}")).await;
        assert_eq!((status, text.as_str()), (200, "handled {}"));
    }

    #[tokio::test]
    async fn invalid_bodies_are_answered_with_the_errors() {
        let (status, content_type, text) =
            call("PUT", BASIC, JSON_TYPE, Some(r#"{"action":"fly"}"#)).await;
        assert_eq!(status, 400);
        assert_eq!(content_type, "application/json; charset=utf-8");
        assert_eq!(
            text,
            r##"{"message":"Request payload is invalid.","error":[{"keyword":"enum","dataPath":".action","schemaPath":"#/properties/action/enum","params":{"allowedValues":["start","stop","pause","home"]},"message":"should be equal to one of the allowed values"}]}"##
        );
        let (status, _, text) = call("PUT", BASIC, JSON_TYPE, Some("[]")).await;
        assert_eq!((status, text.as_str()), (400, NOT_AN_OBJECT));
        let uri = format!("{BASIC}?x=1");
        let (status, _, text) = call("PUT", &uri, JSON_TYPE, Some(r#"{"action":"stop"}"#)).await;
        assert_eq!(status, 400);
        assert!(text.contains(r##""dataPath":".query""##), "{text}");
    }

    #[tokio::test]
    async fn bodies_the_parser_skips_are_undefined() {
        // No body, no content type, or another content type: `req.body` is undefined.
        let stop = Some(r#"{"action":"stop"}"#);
        for (content_type, body) in [
            (None, None),
            (JSON_TYPE, None),
            (None, stop),
            (Some("text/plain"), stop),
            (Some("application/vnd.x+json"), stop),
        ] {
            let (status, _, text) = call("PUT", BASIC, content_type, body).await;
            assert_eq!(
                (status, text.as_str()),
                (400, NOT_AN_OBJECT),
                "{content_type:?} {body:?}"
            );
        }
    }

    #[tokio::test]
    async fn bodies_the_parser_refuses_are_a_500_on_any_route() {
        for body in ["{nope", "5", "null", "   "] {
            for (method, uri) in [
                ("PUT", BASIC),
                ("GET", BASIC),
                ("PUT", "/not/in/the/spec"),
                ("POST", "/nowhere"),
            ] {
                let (status, content_type, text) = call(method, uri, JSON_TYPE, Some(body)).await;
                assert_eq!(
                    (status, text.as_str()),
                    (500, "Internal Server Error"),
                    "{method} {uri} {body}"
                );
                assert_eq!(content_type, "text/plain; charset=utf-8");
            }
        }
        let (status, _, _) = call(
            "PUT",
            BASIC,
            Some("application/json; charset=latin1"),
            Some("{}"),
        )
        .await;
        assert_eq!(status, 500);
        let big = format!(r#"{{"action":"{}"}}"#, "x".repeat(BODY_LIMIT));
        let (status, _, _) = call("PUT", BASIC, JSON_TYPE, Some(&big)).await;
        assert_eq!(status, 500);
    }

    #[tokio::test]
    async fn only_put_and_post_routes_of_the_spec_are_validated() {
        let garbage = Some(r#"{"garbage":[1]}"#);
        let (status, _, text) = call("GET", BASIC, JSON_TYPE, Some("[]")).await;
        assert_eq!((status, text.as_str()), (200, "got"));
        for method in ["PUT", "POST"] {
            let (status, _, text) = call(method, "/not/in/the/spec", JSON_TYPE, garbage).await;
            assert_eq!((status, text.as_str()), (200, r#"handled {"garbage":[1]}"#));
        }
        let (status, _, text) = call("PUT", "/not/in/the/spec", None, None).await;
        assert_eq!((status, text.as_str()), (200, "handled "));
    }

    #[tokio::test]
    async fn routes_of_missing_capabilities_are_not_validated() {
        // The original drops their paths from the spec; here the router answers.
        let uri = "/api/v2/robot/capabilities/LocateCapability";
        let (status, _, text) = call("PUT", uri, JSON_TYPE, Some("[]")).await;
        assert_eq!((status, text.as_str()), (200, "handled []"));
    }

    // --- the log line ---

    #[test]
    fn inspect_prints_errors_like_node() {
        let errors = json!([
            {"keyword": "enum", "dataPath": ".action", "schemaPath": "#/properties/action/enum",
             "params": {"allowedValues": ["start", "stop", "pause", "home"]},
             "message": "should be equal to one of the allowed values"},
            {"keyword": "maximum", "dataPath": ".hour", "schemaPath": "#/properties/hour/maximum",
             "params": {"comparison": "<=", "limit": 23, "exclusive": false}, "message": "should be <= 23"}
        ]);
        let expected = [
            "[",
            "  {",
            "    keyword: 'enum',",
            "    dataPath: '.action',",
            "    schemaPath: '#/properties/action/enum',",
            "    params: { allowedValues: [ 'start', 'stop', 'pause', 'home' ] },",
            "    message: 'should be equal to one of the allowed values'",
            "  },",
            "  {",
            "    keyword: 'maximum',",
            "    dataPath: '.hour',",
            "    schemaPath: '#/properties/hour/maximum',",
            "    params: { comparison: '<=', limit: 23, exclusive: false },",
            "    message: 'should be <= 23'",
            "  }",
            "]",
        ];
        assert_eq!(inspect(&errors), expected.join("\n"));
    }

    /// Outputs of Node 24's `util.inspect(value, {depth: Infinity})`.
    #[test]
    fn inspect_follows_nodes_layout_rules() {
        assert_eq!(inspect(&json!([])), "[]");
        assert_eq!(inspect(&json!({})), "{}");
        assert_eq!(
            inspect(&json!({"a": 1, "b-c": [true, null, 1.5], "d": {}})),
            "{ a: 1, 'b-c': [ true, null, 1.5 ], d: {} }"
        );
        assert_eq!(
            inspect(&json!({"1": 1, "b": 2, "0": "x"})),
            "{ '0': 'x', '1': 1, b: 2 }"
        );
        assert_eq!(
            inspect(&json!(["it's", "say \"it's\"", "a\nb"])),
            r#"[ "it's", `say "it's"`, 'a\nb' ]"#
        );
        // Four levels never share a line.
        assert_eq!(
            inspect(&json!({"a": {"b": {"c": {}}}})),
            "{ a: { b: { c: {} } } }"
        );
        assert_eq!(
            inspect(&json!({"a": {"b": {"c": {"d": 1}}}})),
            "{\n  a: { b: { c: { d: 1 } } }\n}"
        );
        // More than six short entries are laid out in columns.
        assert_eq!(
            inspect(&json!([1, 2, 3, 4, 5, 6, 7, 100])),
            "[\n  1, 2, 3,   4,\n  5, 6, 7, 100\n]"
        );
        assert_eq!(
            inspect(&json!(["a", "b", "c", "d", "e", "f", "long"])),
            "[\n  'a',    'b',\n  'c',    'd',\n  'e',    'f',\n  'long'\n]"
        );
        assert_eq!(
            inspect(&json!(["start", "stop", "pause", "home", "full_cleanup", "segment_cleanup", "x", "yy", "zzz"])),
            "[\n  'start',\n  'stop',\n  'pause',\n  'home',\n  'full_cleanup',\n  'segment_cleanup',\n  'x',\n  'yy',\n  'zzz'\n]"
        );
        let thirty: Vec<u32> = (1..=30).collect();
        assert_eq!(
            inspect(&json!([{"a": thirty}])),
            "[\n  {\n    a: [\n       1,  2,  3,  4,  5,  6,  7,  8,  9,\n      10, 11, 12, 13, 14, 15, 16, 17, 18,\n      19, 20, 21, 22, 23, 24, 25, 26, 27,\n      28, 29, 30\n    ]\n  }\n]"
        );
        // Only the first hundred entries of an array are printed.
        let many: Vec<u32> = (0..120).map(|k| k * 7).collect();
        let printed = inspect(&json!(many));
        assert!(printed.starts_with(
            "[\n    0,   7,  14,  21,  28,  35,  42,  49,  56,  63,  70,  77,\n   84,  91,"
        ));
        assert!(
            printed.ends_with("\n  672, 679, 686, 693,\n  ... 20 more items\n]"),
            "{printed}"
        );
    }
}
