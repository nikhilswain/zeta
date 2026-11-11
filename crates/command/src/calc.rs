// SPDX-License-Identifier: GPL-3.0-or-later
//! A small calculator: + - * / ^ and mod, parentheses, percent ("200 + 10%",
//! "20% of 150"), factorial, implicit multiplication ("2pi"), a few
//! functions (radians) and constants.

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Op(char),
    Open,
    Close,
    Name(String),
}

fn tokens(text: &str) -> Option<Vec<Tok>> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(|c| c.is_ascii_digit());
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && digit(i + 1)) {
            let mut number = String::new();
            while let Some(&d) = chars.get(i) {
                if d.is_ascii_digit() || d == '.' {
                    number.push(d);
                } else if d == '_' {
                } else if d == ',' && (1..=3).all(|k| digit(i + k)) && !digit(i + 4) {
                    // A thousands separator: "1,000".
                } else if (d == 'e' || d == 'E')
                    && (digit(i + 1)
                        || (matches!(chars.get(i + 1), Some('+' | '-')) && digit(i + 2)))
                {
                    number.push('e');
                    if !digit(i + 1) {
                        i += 1;
                        number.push(chars[i]);
                    }
                } else {
                    break;
                }
                i += 1;
            }
            out.push(Tok::Num(number.parse().ok()?));
            continue;
        }
        if c.is_alphabetic() {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_')
            {
                i += 1;
            }
            let name: String = chars[start..i].iter().collect::<String>().to_lowercase();
            out.push(match name.as_str() {
                "of" => Tok::Op('*'),
                "mod" => Tok::Op('m'),
                _ => Tok::Name(name),
            });
            continue;
        }
        out.push(match c {
            '+' | '-' | '/' | '^' | '%' | '!' => Tok::Op(c),
            '\u{2212}' => Tok::Op('-'),
            '*' if chars.get(i + 1) == Some(&'*') => {
                i += 1;
                Tok::Op('^')
            }
            '*' | '\u{d7}' | '\u{b7}' => Tok::Op('*'),
            '\u{f7}' => Tok::Op('/'),
            '(' | '[' => Tok::Open,
            ')' | ']' => Tok::Close,
            '\u{221a}' => Tok::Name("sqrt".into()),
            '\u{b0}' => Tok::Name("deg".into()),
            _ => return None,
        });
        i += 1;
    }
    Some(out)
}

fn constant(name: &str) -> Option<f64> {
    use std::f64::consts::{E, PI, TAU};
    Some(match name {
        "pi" | "\u{3c0}" => PI,
        "tau" | "\u{3c4}" => TAU,
        "e" => E,
        "deg" => PI / 180.0,
        _ => return None,
    })
}

fn function(name: &str) -> Option<fn(f64) -> f64> {
    Some(match name {
        "sqrt" => f64::sqrt,
        "cbrt" => f64::cbrt,
        "abs" => f64::abs,
        "round" => f64::round,
        "floor" => f64::floor,
        "ceil" => f64::ceil,
        "ln" => f64::ln,
        "log" => f64::log10,
        "log2" => f64::log2,
        "exp" => f64::exp,
        "sin" => f64::sin,
        "cos" => f64::cos,
        "tan" => f64::tan,
        "asin" => f64::asin,
        "acos" => f64::acos,
        "atan" => f64::atan,
        "sinh" => f64::sinh,
        "cosh" => f64::cosh,
        "tanh" => f64::tanh,
        _ => return None,
    })
}

fn factorial(n: f64) -> Option<f64> {
    (n >= 0.0 && n.fract() == 0.0 && n <= 170.0).then(|| (1..=n as u32).map(f64::from).product())
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    /// It did some arithmetic: a lone number is not a sum.
    worked: bool,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn take(&mut self) -> Option<Tok> {
        let tok = self.toks.get(self.at).cloned();
        self.at += 1;
        tok
    }

    fn expr(&mut self) -> Option<f64> {
        let mut left = self.term()?.0;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek() {
            let op = *op;
            self.at += 1;
            self.worked = true;
            let (right, percent) = self.term()?;
            // "200 + 10%" adds ten percent of 200.
            let right = if percent { left * right } else { right };
            left = if op == '+' {
                left + right
            } else {
                left - right
            };
        }
        Some(left)
    }

    /// The value, and whether it was a bare percentage.
    fn term(&mut self) -> Option<(f64, bool)> {
        let (mut left, mut percent) = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(op @ ('*' | '/' | 'm'))) => {
                    let op = *op;
                    self.at += 1;
                    op
                }
                Some(Tok::Open | Tok::Name(_)) => '*',
                _ => return Some((left, percent)),
            };
            self.worked = true;
            let right = self.unary()?.0;
            left = match op {
                '*' => left * right,
                '/' => left / right,
                _ => left.rem_euclid(right),
            };
            percent = false;
        }
    }

    fn unary(&mut self) -> Option<(f64, bool)> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.at += 1;
                self.unary().map(|(v, p)| (-v, p))
            }
            Some(Tok::Op('+')) => {
                self.at += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<(f64, bool)> {
        let (base, percent) = self.postfix()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.at += 1;
            self.worked = true;
            let exponent = self.unary()?.0;
            return Some((base.powf(exponent), false));
        }
        Some((base, percent))
    }

    fn postfix(&mut self) -> Option<(f64, bool)> {
        let mut value = self.primary()?;
        let mut percent = false;
        loop {
            match self.peek() {
                Some(Tok::Op('!')) => {
                    value = factorial(value)?;
                    percent = false;
                }
                Some(Tok::Op('%')) => {
                    value /= 100.0;
                    percent = true;
                }
                _ => return Some((value, percent)),
            }
            self.at += 1;
            self.worked = true;
        }
    }

    fn primary(&mut self) -> Option<f64> {
        match self.take()? {
            Tok::Num(n) => Some(n),
            Tok::Open => {
                let value = self.expr()?;
                // A bracket left open at the end counts as closed.
                match self.take() {
                    Some(Tok::Close) | None => Some(value),
                    Some(_) => None,
                }
            }
            Tok::Name(name) => {
                self.worked = true;
                if let Some(value) = constant(&name) {
                    return Some(value);
                }
                let f = function(&name)?;
                let (arg, _) = self.postfix()?;
                Some(f(arg))
            }
            _ => None,
        }
    }
}

fn run(text: &str) -> Option<(f64, bool)> {
    let mut parser = Parser {
        toks: tokens(text)?,
        at: 0,
        worked: false,
    };
    let value = parser.expr()?;
    (parser.at >= parser.toks.len() && value.is_finite()).then_some((value, parser.worked))
}

/// The value of `text`, or `None` when it is not arithmetic.
pub fn eval(text: &str) -> Option<f64> {
    run(text).map(|(v, _)| v)
}

/// A sum worth answering: it has a digit and does something with it, so a
/// search like "7zip" or "e" never turns into a number.
pub fn answer(text: &str) -> Option<f64> {
    if !text.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    run(text).filter(|&(_, worked)| worked).map(|(v, _)| v)
}

/// `value` to `sig` significant digits, trailing zeros dropped; grouped with
/// commas when `group`. Very large and very small numbers use an exponent.
pub fn number(value: f64, sig: i32, group: bool) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let abs = value.abs();
    if !(1e-6..1e15).contains(&abs) {
        let text = format!("{:.*e}", (sig - 1) as usize, value);
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        return format!("{}e{exponent}", trim(mantissa));
    }
    let whole = abs.log10().floor() as i32 + 1;
    let decimals = (sig - whole).clamp(0, 12) as usize;
    let text = trim(&format!("{value:.decimals$}"));
    let text = if text == "-0" { "0".to_string() } else { text };
    if group { grouped(&text) } else { text }
}

fn trim(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text.to_string()
    }
}

fn grouped(text: &str) -> String {
    let (sign, rest) = text.strip_prefix('-').map_or(("", text), |r| ("-", r));
    let (whole, fraction) = rest
        .split_once('.')
        .map_or((rest, None), |(w, f)| (w, Some(f)));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    match fraction {
        Some(f) => format!("{sign}{out}.{f}"),
        None => format!("{sign}{out}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(text: &str, want: f64) {
        let got = eval(text).unwrap_or_else(|| panic!("{text} did not evaluate"));
        assert!((got - want).abs() < 1e-9, "{text} = {got}, wanted {want}");
    }

    #[test]
    fn arithmetic_follows_the_usual_rules() {
        close("2 + 3 * 4", 14.0);
        close("(2 + 3) * 4", 20.0);
        close("2 ^ 3 ^ 2", 512.0);
        close("-2^2", -4.0);
        close("2^-1", 0.5);
        close("10 / 4", 2.5);
        close("7 mod 3", 1.0);
        close("5!", 120.0);
        close("2pi", std::f64::consts::TAU);
        close("3(4 + 1)", 15.0);
        close("sqrt 16 + 1", 5.0);
        close("sin(30deg)", 0.5);
        close("1,000 + 1", 1001.0);
        close("1.5e3", 1500.0);
        close("6 \u{d7} 7 \u{f7} 2", 21.0);
        close("2 ** 10", 1024.0);
        close("(1 + 2", 3.0);
    }

    #[test]
    fn percentages_read_naturally() {
        close("20%", 0.2);
        close("200 + 10%", 220.0);
        close("200 - 25%", 150.0);
        close("20% of 150", 30.0);
        close("50 * 10%", 5.0);
    }

    #[test]
    fn searches_are_not_sums() {
        for text in [
            "42",
            "7zip",
            "e",
            "pi",
            "Office 365",
            "word 2016",
            "1password",
            "3d builder",
            "",
        ] {
            assert_eq!(answer(text), None, "{text}");
        }
        assert_eq!(answer("2pi").map(|v| (v * 100.0).round()), Some(628.0));
        assert_eq!(eval("1 / 0"), None);
        assert_eq!(eval("2 3"), None);
        assert_eq!(eval("171!"), None);
    }

    #[test]
    fn numbers_are_written_plainly() {
        assert_eq!(number(0.1 + 0.2, 10, false), "0.3");
        assert_eq!(number(1234567.5, 10, true), "1,234,567.5");
        assert_eq!(number(-1234.0, 10, true), "-1,234");
        assert_eq!(number(1.0 / 3.0, 10, false), "0.3333333333");
        assert_eq!(number(2e20, 10, false), "2e20");
        assert_eq!(number(-0.0, 10, false), "0");
        assert_eq!(number(100.0, 10, true), "100");
    }
}
