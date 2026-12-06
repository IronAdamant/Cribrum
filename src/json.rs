//! A small JSON reader and writer for receipt files. Not a general library.

use std::fmt;
use std::iter::Peekable;
use std::str::Chars;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    pub fn as_object(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Object(pairs) => Some(pairs),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_object()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
}

pub fn stringify(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, 0);
    out.push('\n');
    out
}

pub fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn write_value(out: &mut String, value: &Value, level: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => {
            if n.fract() == 0.0 && n.is_finite() && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                out.push_str(&format!("{}", *n as i64));
            } else {
                out.push_str(&format!("{n}"));
            }
        }
        Value::String(s) => {
            out.push('"');
            out.push_str(&escape(s));
            out.push('"');
        }
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                indent(out, level + 1);
                write_value(out, item, level + 1);
                if i + 1 != items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            indent(out, level);
            out.push(']');
        }
        Value::Object(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (i, (k, v)) in pairs.iter().enumerate() {
                indent(out, level + 1);
                out.push('"');
                out.push_str(&escape(k));
                out.push_str("\": ");
                write_value(out, v, level + 1);
                if i + 1 != pairs.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            indent(out, level);
            out.push('}');
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for Error {}

pub fn parse(input: &str) -> Result<Value, Error> {
    let mut p = Parser {
        chars: input.chars().peekable(),
    };
    p.skip_ws();
    let value = p.parse_value()?;
    p.skip_ws();
    if p.chars.peek().is_some() {
        return Err(Error {
            message: "trailing content after JSON value".to_string(),
        });
    }
    Ok(value)
}

struct Parser<'a> {
    chars: Peekable<Chars<'a>>,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while matches!(self.chars.peek(), Some(c) if c.is_whitespace()) {
            self.chars.next();
        }
    }

    fn parse_value(&mut self) -> Result<Value, Error> {
        self.skip_ws();
        match self.chars.peek().copied() {
            Some('n') => self.eat_word("null").map(|_| Value::Null),
            Some('t') => self.eat_word("true").map(|_| Value::Bool(true)),
            Some('f') => self.eat_word("false").map(|_| Value::Bool(false)),
            Some('"') => self.parse_string().map(Value::String),
            Some('[') => self.parse_array(),
            Some('{') => self.parse_object(),
            Some('-') | Some('0'..='9') => self.parse_number(),
            Some(c) => Err(Error {
                message: format!("unexpected character {c:?}"),
            }),
            None => Err(Error {
                message: "unexpected end of JSON".to_string(),
            }),
        }
    }

    fn eat_word(&mut self, word: &str) -> Result<(), Error> {
        for expected in word.chars() {
            match self.chars.next() {
                Some(c) if c == expected => {}
                _ => {
                    return Err(Error {
                        message: format!("expected {word}"),
                    })
                }
            }
        }
        Ok(())
    }

    fn parse_string(&mut self) -> Result<String, Error> {
        if self.chars.next() != Some('"') {
            return Err(Error {
                message: "expected string".to_string(),
            });
        }
        let mut out = String::new();
        loop {
            match self.chars.next() {
                Some('"') => return Ok(out),
                Some('\\') => match self.chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('b') => out.push('\u{0008}'),
                    Some('f') => out.push('\u{000c}'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let mut hex = String::new();
                        for _ in 0..4 {
                            match self.chars.next() {
                                Some(c) if c.is_ascii_hexdigit() => hex.push(c),
                                _ => {
                                    return Err(Error {
                                        message: "invalid unicode escape".to_string(),
                                    })
                                }
                            }
                        }
                        let code = u32::from_str_radix(&hex, 16).map_err(|_| Error {
                            message: "invalid unicode escape".to_string(),
                        })?;
                        let ch = char::from_u32(code).ok_or_else(|| Error {
                            message: "invalid unicode escape".to_string(),
                        })?;
                        out.push(ch);
                    }
                    _ => {
                        return Err(Error {
                            message: "invalid string escape".to_string(),
                        })
                    }
                },
                Some(c) if (c as u32) < 0x20 => {
                    return Err(Error {
                        message: "unescaped control character in string".to_string(),
                    })
                }
                Some(c) => out.push(c),
                None => {
                    return Err(Error {
                        message: "unterminated string".to_string(),
                    })
                }
            }
        }
    }

    fn parse_number(&mut self) -> Result<Value, Error> {
        let mut raw = String::new();
        if self.chars.peek() == Some(&'-') {
            raw.push(self.chars.next().unwrap());
        }
        let mut saw_digit = false;
        while matches!(self.chars.peek(), Some(c) if c.is_ascii_digit()) {
            raw.push(self.chars.next().unwrap());
            saw_digit = true;
        }
        if self.chars.peek() == Some(&'.') {
            raw.push(self.chars.next().unwrap());
            while matches!(self.chars.peek(), Some(c) if c.is_ascii_digit()) {
                raw.push(self.chars.next().unwrap());
                saw_digit = true;
            }
        }
        if matches!(self.chars.peek(), Some('e' | 'E')) {
            raw.push(self.chars.next().unwrap());
            if matches!(self.chars.peek(), Some('+' | '-')) {
                raw.push(self.chars.next().unwrap());
            }
            while matches!(self.chars.peek(), Some(c) if c.is_ascii_digit()) {
                raw.push(self.chars.next().unwrap());
            }
        }
        if !saw_digit {
            return Err(Error {
                message: "invalid number".to_string(),
            });
        }
        let n = raw.parse::<f64>().map_err(|_| Error {
            message: "invalid number".to_string(),
        })?;
        Ok(Value::Number(n))
    }

    fn parse_array(&mut self) -> Result<Value, Error> {
        self.chars.next();
        self.skip_ws();
        let mut items = Vec::new();
        if self.chars.peek() == Some(&']') {
            self.chars.next();
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.chars.next() {
                Some(',') => {
                    self.skip_ws();
                    continue;
                }
                Some(']') => return Ok(Value::Array(items)),
                _ => {
                    return Err(Error {
                        message: "expected comma or closing bracket".to_string(),
                    })
                }
            }
        }
    }

    fn parse_object(&mut self) -> Result<Value, Error> {
        self.chars.next();
        self.skip_ws();
        let mut pairs = Vec::new();
        if self.chars.peek() == Some(&'}') {
            self.chars.next();
            return Ok(Value::Object(pairs));
        }
        loop {
            self.skip_ws();
            if self.chars.peek() != Some(&'"') {
                return Err(Error {
                    message: "expected object key".to_string(),
                });
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.chars.next() != Some(':') {
                return Err(Error {
                    message: "expected colon after key".to_string(),
                });
            }
            let value = self.parse_value()?;
            pairs.push((key, value));
            self.skip_ws();
            match self.chars.next() {
                Some(',') => {
                    self.skip_ws();
                    continue;
                }
                Some('}') => return Ok(Value::Object(pairs)),
                _ => {
                    return Err(Error {
                        message: "expected comma or closing brace".to_string(),
                    })
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_object() {
        let raw = "{\n  \"a\": \"b\",\n  \"n\": null\n}\n";
        let value = parse(raw).unwrap();
        assert_eq!(stringify(&value), raw);
    }
}
