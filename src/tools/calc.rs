//! `calculate`: exact arithmetic on fractions of any size.
//!
//! Every number is a fraction of two big integers, so 0.1 + 0.2 is exactly
//! 0.3 and 2^200 has all its digits. Only functions with no exact answer
//! (sqrt(2), sin, ln) fall back to floating point, and the result says so.

use super::{args, Tool};
use num_bigint::BigInt;
use num_integer::Integer;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};
use serde_json::{json, Value};
use std::cmp::Ordering;

pub const TOOL: Tool = Tool {
    name: "calculate",
    title: "Exact calculator",
    description: "Evaluate a math expression exactly. Use it for any calculation whose answer \
matters instead of doing arithmetic in your head. Integers and fractions of any size are exact: \
2^200, 1/3 + 1/6, 0.1 + 0.2 = 0.3, 50!, round(2.675, 2) = 2.68. \
Operators: + - * / ^ (or **) ! and % or mod (remainder), parentheses, implicit multiplication (2pi). \
Functions: sqrt cbrt abs floor ceil trunc round(x, digits) min max gcd lcm choose(n, k) perm(n, k) \
ln log10 log2 log(x, base) exp pow(x, y) hypot sin cos tan asin acos atan sinh cosh tanh deg rad. \
Constants: pi e tau phi. Trigonometry uses radians. Results that cannot be exact (sqrt(2), sin(1)) \
are marked exact: false. Pass `expressions` to evaluate several at once.",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "expression": {"type": "string", "description": "The expression, e.g. \"(1.15 * 240) - 3/8\""},
            "expressions": {"type": "array", "items": {"type": "string"}, "description": "Several expressions to evaluate in one call (instead of `expression`)"},
            "places": {"type": "integer", "minimum": 0, "maximum": 1000, "description": "Decimal places shown for non-integer results (default 30)"}
        }
    })
}

fn example() -> Value {
    json!({"expression": "(0.1 + 0.2) * 3 - 2^-2"})
}

fn run(a: &Value) -> Result<Value, String> {
    let places = args::opt_i64(a, "places")?.unwrap_or(30).clamp(0, 1000) as usize;
    if let Some(list) = a.get("expressions").and_then(Value::as_array) {
        if list.len() > 200 {
            return Err("at most 200 expressions per call".into());
        }
        let results: Vec<Value> = list
            .iter()
            .map(|e| match e.as_str() {
                Some(s) => match evaluate(s) {
                    Ok(n) => describe(s, &n, places),
                    Err(err) => json!({"expression": s, "error": err}),
                },
                None => json!({"error": "each expression must be text"}),
            })
            .collect();
        return Ok(json!({ "results": results }));
    }
    let expr = args::req_str(a, "expression")?;
    let n = evaluate(expr)?;
    Ok(describe(expr, &n, places))
}

/// Largest exact result kept, in bits (about 15,000 decimal digits).
const MAX_BITS: u64 = 50_000;
const MAX_FACTORIAL: i64 = 3_000;
const MAX_DEPTH: usize = 100;

#[derive(Clone, Debug)]
pub enum Num {
    Exact(BigRational),
    Approx(f64),
}

impl Num {
    pub fn to_f64(&self) -> f64 {
        match self {
            Num::Exact(r) => rational_to_f64(r),
            Num::Approx(f) => *f,
        }
    }

    fn is_zero(&self) -> bool {
        match self {
            Num::Exact(r) => r.is_zero(),
            Num::Approx(f) => *f == 0.0,
        }
    }
}

pub fn evaluate(s: &str) -> Result<Num, String> {
    if s.len() > 10_000 {
        return Err("expression is too long".into());
    }
    let toks = tokenize(s)?;
    if toks.is_empty() {
        return Err("empty expression".into());
    }
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
    };
    let v = p.expr()?;
    if p.pos < p.toks.len() {
        return Err(format!(
            "unexpected {} after the end of the expression",
            describe_tok(&p.toks[p.pos])
        ));
    }
    Ok(v)
}

// ---------------------------------------------------------------- numbers

fn pow10(n: usize) -> BigInt {
    num_traits::pow(BigInt::from(10u32), n)
}

/// Parse a decimal literal such as "12", "-0.125", "6.02e23" exactly.
pub fn parse_decimal(s: &str) -> Result<BigRational, String> {
    let bad = || format!("'{s}' is not a number");
    let t = s.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let (mant, exp) = match t.find(['e', 'E']) {
        Some(p) => (&t[..p], t[p + 1..].parse::<i64>().map_err(|_| bad())?),
        None => (t, 0),
    };
    if exp.unsigned_abs() > 10_000 {
        return Err(format!("the exponent in '{s}' is too large"));
    }
    let (int_part, frac_part) = match mant.find('.') {
        Some(p) => (&mant[..p], &mant[p + 1..]),
        None => (mant, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return Err(bad());
    }
    if !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
    {
        return Err(bad());
    }
    let digits = format!("{int_part}{frac_part}");
    let mut numer: BigInt = digits.parse().map_err(|_| bad())?;
    let mut denom = pow10(frac_part.len());
    if exp >= 0 {
        numer *= pow10(exp as usize);
    } else {
        denom *= pow10(exp.unsigned_abs() as usize);
    }
    if neg {
        numer = -numer;
    }
    Ok(BigRational::new(numer, denom))
}

/// Write r in decimal, rounded half up to `places` digits, trailing zeros removed.
pub fn to_decimal(r: &BigRational, places: usize) -> String {
    let neg = r.is_negative();
    let n = r.numer().abs();
    let d = r.denom().clone();
    let two = BigInt::from(2u32);
    let scaled: BigInt = (n * pow10(places) * &two + &d) / (d * &two);
    let mut s = scaled.to_string();
    if places > 0 {
        if s.len() <= places {
            s = format!("{}{}", "0".repeat(places - s.len() + 1), s);
        }
        let p = s.len() - places;
        s.insert(p, '.');
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if neg && s.chars().any(|c| c != '0' && c != '.') {
        s.insert(0, '-');
    }
    s
}

/// Decimal places needed to write r exactly, or None when its decimal repeats forever.
pub fn exact_places(r: &BigRational) -> Option<usize> {
    let mut d = r.denom().clone();
    let (two, five) = (BigInt::from(2u32), BigInt::from(5u32));
    let (mut a, mut b) = (0usize, 0usize);
    while (&d % &two).is_zero() {
        d /= &two;
        a += 1;
    }
    while (&d % &five).is_zero() {
        d /= &five;
        b += 1;
    }
    if d.is_one() {
        Some(a.max(b))
    } else {
        None
    }
}

pub fn rational_to_f64(r: &BigRational) -> f64 {
    if let (Some(n), Some(d)) = (r.numer().to_f64(), r.denom().to_f64()) {
        if n.is_finite() && d.is_finite() && d != 0.0 {
            return n / d;
        }
    }
    to_decimal(r, 30).parse::<f64>().unwrap_or(f64::NAN)
}

pub fn format_f64(f: f64) -> String {
    let a = f.abs();
    if a != 0.0 && !(1e-6..1e16).contains(&a) {
        format!("{f:e}")
    } else {
        format!("{f}")
    }
}

pub fn describe(expr: &str, n: &Num, places: usize) -> Value {
    match n {
        Num::Exact(r) if r.is_integer() => {
            let s = r.to_integer().to_string();
            let digits = s.trim_start_matches('-').len();
            let mut v = json!({"expression": expr, "result": s, "exact": true});
            if digits > 15 {
                v["digits"] = json!(digits);
            }
            v
        }
        Num::Exact(r) => {
            let needed = exact_places(r);
            let mut v = json!({
                "expression": expr,
                "result": to_decimal(r, places),
                "exact": true,
                "fraction": format!("{}/{}", r.numer(), r.denom()),
            });
            match needed {
                None => {
                    v["repeating_decimal"] = json!(true);
                    v["rounded_to_places"] = json!(places);
                }
                Some(k) if k > places => v["rounded_to_places"] = json!(places),
                Some(_) => {}
            }
            v
        }
        Num::Approx(f) => json!({
            "expression": expr,
            "result": format_f64(*f),
            "exact": false,
            "note": "floating-point approximation, about 15 significant digits"
        }),
    }
}

// ---------------------------------------------------------------- tokens

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(String),
    Ident(String),
    Op(char),
    LParen,
    RParen,
    Comma,
}

fn describe_tok(t: &Tok) -> String {
    match t {
        Tok::Num(s) => format!("number {s}"),
        Tok::Ident(s) => format!("name '{s}'"),
        Tok::Op(c) => format!("'{c}'"),
        Tok::LParen => "'('".into(),
        Tok::RParen => "')'".into(),
        Tok::Comma => "','".into(),
    }
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let len = c.len();
    let mut i = 0;
    let mut out = Vec::new();
    while i < len {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || (ch == '.' && i + 1 < len && c[i + 1].is_ascii_digit()) {
            let start = i;
            while i < len && (c[i].is_ascii_digit() || c[i] == '_') {
                i += 1;
            }
            if i < len && c[i] == '.' {
                i += 1;
                while i < len && (c[i].is_ascii_digit() || c[i] == '_') {
                    i += 1;
                }
            }
            if i < len && (c[i] == 'e' || c[i] == 'E') {
                let mut j = i + 1;
                if j < len && (c[j] == '+' || c[j] == '-') {
                    j += 1;
                }
                if j < len && c[j].is_ascii_digit() {
                    i = j;
                    while i < len && c[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            out.push(Tok::Num(
                c[start..i].iter().filter(|x| **x != '_').collect(),
            ));
            continue;
        }
        if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < len && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            let name: String = c[start..i].iter().collect();
            out.push(Tok::Ident(name.to_lowercase()));
            continue;
        }
        let tok = match ch {
            '*' if i + 1 < len && c[i + 1] == '*' => {
                i += 1;
                Tok::Op('^')
            }
            '+' | '-' | '*' | '/' | '^' | '%' | '!' => Tok::Op(ch),
            '×' | '·' => Tok::Op('*'),
            '÷' => Tok::Op('/'),
            '−' => Tok::Op('-'),
            '(' | '[' => Tok::LParen,
            ')' | ']' => Tok::RParen,
            ',' => Tok::Comma,
            _ => return Err(format!("unexpected character '{ch}' at position {}", i + 1)),
        };
        out.push(tok);
        i += 1;
    }
    Ok(out)
}

// ---------------------------------------------------------------- parser

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<Tok> {
        self.toks.get(self.pos).cloned()
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    fn expr(&mut self) -> Result<Num, String> {
        let mut v = self.term()?;
        loop {
            match self.peek() {
                Some(Tok::Op('+')) => {
                    self.pos += 1;
                    let r = self.term()?;
                    v = add(v, r);
                }
                Some(Tok::Op('-')) => {
                    self.pos += 1;
                    let r = self.term()?;
                    v = add(v, neg(r));
                }
                _ => return Ok(v),
            }
        }
    }

    fn term(&mut self) -> Result<Num, String> {
        let mut v = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op('*')) => {
                    self.pos += 1;
                    let r = self.unary()?;
                    v = mul(v, r);
                }
                Some(Tok::Op('/')) => {
                    self.pos += 1;
                    let r = self.unary()?;
                    v = div(v, r)?;
                }
                Some(Tok::Op('%')) => {
                    self.pos += 1;
                    let r = self.unary()?;
                    v = modulo(v, r)?;
                }
                Some(Tok::Ident(ref k)) if k == "mod" => {
                    self.pos += 1;
                    let r = self.unary()?;
                    v = modulo(v, r)?;
                }
                // implicit multiplication: 2pi, 3(4 + 1)
                Some(Tok::Ident(_)) | Some(Tok::LParen) => {
                    let r = self.unary()?;
                    v = mul(v, r);
                }
                _ => return Ok(v),
            }
        }
    }

    fn unary(&mut self) -> Result<Num, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("expression is nested too deeply".into());
        }
        let r = match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                self.unary().map(neg)
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        };
        self.depth -= 1;
        r
    }

    fn power(&mut self) -> Result<Num, String> {
        let base = self.postfix()?;
        if self.peek() == Some(Tok::Op('^')) {
            self.pos += 1;
            let e = self.unary()?;
            return pow(base, e);
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<Num, String> {
        let mut v = self.primary()?;
        while self.peek() == Some(Tok::Op('!')) {
            self.pos += 1;
            v = factorial(&v)?;
        }
        Ok(v)
    }

    fn primary(&mut self) -> Result<Num, String> {
        match self.next() {
            Some(Tok::Num(s)) => Ok(Num::Exact(parse_decimal(&s)?)),
            Some(Tok::LParen) => {
                let v = self.expr()?;
                match self.next() {
                    Some(Tok::RParen) => Ok(v),
                    _ => Err("missing ')'".into()),
                }
            }
            Some(Tok::Ident(name)) => {
                if self.peek() == Some(Tok::LParen) {
                    self.pos += 1;
                    let mut fargs = Vec::new();
                    if self.peek() == Some(Tok::RParen) {
                        self.pos += 1;
                    } else {
                        loop {
                            fargs.push(self.expr()?);
                            match self.next() {
                                Some(Tok::Comma) => continue,
                                Some(Tok::RParen) => break,
                                _ => {
                                    return Err(format!(
                                        "missing ')' after the arguments of {name}()"
                                    ))
                                }
                            }
                        }
                    }
                    call(&name, fargs)
                } else {
                    constant(&name)
                }
            }
            Some(t) => Err(format!("unexpected {}", describe_tok(&t))),
            None => Err("the expression ends too early".into()),
        }
    }
}

// ---------------------------------------------------------------- arithmetic

fn approx(f: f64) -> Result<Num, String> {
    if f.is_finite() {
        Ok(Num::Approx(f))
    } else if f.is_nan() {
        Err("the result is not a real number".into())
    } else {
        Err("the result is too large".into())
    }
}

fn add(a: Num, b: Num) -> Num {
    match (a, b) {
        (Num::Exact(x), Num::Exact(y)) => Num::Exact(x + y),
        (a, b) => Num::Approx(a.to_f64() + b.to_f64()),
    }
}

fn neg(a: Num) -> Num {
    match a {
        Num::Exact(x) => Num::Exact(-x),
        Num::Approx(f) => Num::Approx(-f),
    }
}

fn mul(a: Num, b: Num) -> Num {
    match (a, b) {
        (Num::Exact(x), Num::Exact(y)) => Num::Exact(x * y),
        (a, b) => Num::Approx(a.to_f64() * b.to_f64()),
    }
}

fn div(a: Num, b: Num) -> Result<Num, String> {
    if b.is_zero() {
        return Err("division by zero".into());
    }
    Ok(match (a, b) {
        (Num::Exact(x), Num::Exact(y)) => Num::Exact(x / y),
        (a, b) => Num::Approx(a.to_f64() / b.to_f64()),
    })
}

/// Remainder with the sign of the divisor (floored), like Python: -7 % 3 = 2.
fn modulo(a: Num, b: Num) -> Result<Num, String> {
    if b.is_zero() {
        return Err("modulo by zero".into());
    }
    Ok(match (a, b) {
        (Num::Exact(x), Num::Exact(y)) => {
            let q = (&x / &y).floor();
            Num::Exact(x - y * q)
        }
        (a, b) => {
            let (x, y) = (a.to_f64(), b.to_f64());
            Num::Approx(x - y * (x / y).floor())
        }
    })
}

fn pow(base: Num, exp: Num) -> Result<Num, String> {
    if let (Num::Exact(b), Num::Exact(e)) = (&base, &exp) {
        if e.is_integer() {
            if let Some(n) = e.to_integer().to_i64() {
                if b.is_zero() && n < 0 {
                    return Err("0 cannot be raised to a negative power".into());
                }
                let bits = b.numer().bits().max(b.denom().bits());
                if bits.saturating_mul(n.unsigned_abs()) <= MAX_BITS {
                    let k = n.unsigned_abs() as usize;
                    let num = num_traits::pow(b.numer().clone(), k);
                    let den = num_traits::pow(b.denom().clone(), k);
                    let r = if n >= 0 {
                        BigRational::new(num, den)
                    } else {
                        BigRational::new(den, num)
                    };
                    return Ok(Num::Exact(r));
                }
            }
        }
    }
    let (x, y) = (base.to_f64(), exp.to_f64());
    if x < 0.0 && y.fract() != 0.0 {
        return Err("a negative number to a fractional power is not a real number".into());
    }
    approx(x.powf(y))
}

fn int_arg(x: &Num, fname: &str) -> Result<BigInt, String> {
    match x {
        Num::Exact(r) if r.is_integer() => Ok(r.to_integer()),
        Num::Approx(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Ok(BigInt::from(*f as i64)),
        _ => Err(format!("{fname} needs whole numbers")),
    }
}

fn small_int(x: &Num, fname: &str, max: i64) -> Result<i64, String> {
    let n = int_arg(x, fname)?;
    match n.to_i64() {
        Some(v) if (0..=max).contains(&v) => Ok(v),
        _ => Err(format!("{fname} needs a whole number from 0 to {max}")),
    }
}

fn factorial(x: &Num) -> Result<Num, String> {
    let n = small_int(x, "factorial (!)", MAX_FACTORIAL)?;
    let mut acc = BigInt::one();
    for k in 2..=n {
        acc *= BigInt::from(k);
    }
    Ok(Num::Exact(BigRational::from_integer(acc)))
}

fn choose(n: i64, k: i64) -> BigInt {
    if k > n {
        return BigInt::zero();
    }
    let k = k.min(n - k);
    let mut acc = BigInt::one();
    for i in 1..=k {
        acc = acc * BigInt::from(n - k + i) / BigInt::from(i);
    }
    acc
}

fn perm(n: i64, k: i64) -> BigInt {
    if k > n {
        return BigInt::zero();
    }
    let mut acc = BigInt::one();
    for i in (n - k + 1)..=n {
        acc *= BigInt::from(i);
    }
    acc
}

fn exact_root(x: &Num, cube: bool) -> Option<Num> {
    let Num::Exact(r) = x else { return None };
    if r.is_negative() {
        if !cube {
            return None;
        }
        let pos = Num::Exact(-r.clone());
        return exact_root(&pos, true).map(neg);
    }
    let (n, d) = (r.numer(), r.denom());
    let (rn, rd) = if cube {
        (n.cbrt(), d.cbrt())
    } else {
        (n.sqrt(), d.sqrt())
    };
    let p = if cube { 3 } else { 2 };
    if &num_traits::pow(rn.clone(), p) == n && &num_traits::pow(rd.clone(), p) == d {
        Some(Num::Exact(BigRational::new(rn, rd)))
    } else {
        None
    }
}

fn round_to(x: &Num, digits: i64) -> Result<Num, String> {
    if digits.unsigned_abs() > 1000 {
        return Err("round() takes at most 1000 digits".into());
    }
    Ok(match x {
        Num::Exact(r) => {
            let s = BigRational::from_integer(pow10(digits.unsigned_abs() as usize));
            if digits >= 0 {
                Num::Exact((r * &s).round() / s)
            } else {
                Num::Exact((r / &s).round() * s)
            }
        }
        Num::Approx(f) => {
            let s = 10f64.powi(digits as i32);
            Num::Approx((f * s).round() / s)
        }
    })
}

fn cmp_num(a: &Num, b: &Num) -> Ordering {
    match (a, b) {
        (Num::Exact(x), Num::Exact(y)) => x.cmp(y),
        _ => a
            .to_f64()
            .partial_cmp(&b.to_f64())
            .unwrap_or(Ordering::Equal),
    }
}

fn constant(name: &str) -> Result<Num, String> {
    match name {
        "pi" | "π" => Ok(Num::Approx(std::f64::consts::PI)),
        "e" => Ok(Num::Approx(std::f64::consts::E)),
        "tau" | "τ" => Ok(Num::Approx(std::f64::consts::TAU)),
        "phi" | "φ" => Ok(Num::Approx((1.0 + 5f64.sqrt()) / 2.0)),
        _ => Err(format!("unknown name '{name}'")),
    }
}

fn call(name: &str, a: Vec<Num>) -> Result<Num, String> {
    let n = a.len();
    let want = |k: usize| -> Result<(), String> {
        if n == k {
            Ok(())
        } else {
            Err(format!(
                "{name}() takes {k} argument{}, got {n}",
                if k == 1 { "" } else { "s" }
            ))
        }
    };
    match name {
        "sqrt" => {
            want(1)?;
            if let Some(r) = exact_root(&a[0], false) {
                return Ok(r);
            }
            let f = a[0].to_f64();
            if f < 0.0 {
                return Err("sqrt() of a negative number is not a real number".into());
            }
            approx(f.sqrt())
        }
        "cbrt" => {
            want(1)?;
            match exact_root(&a[0], true) {
                Some(r) => Ok(r),
                None => approx(a[0].to_f64().cbrt()),
            }
        }
        "abs" => {
            want(1)?;
            Ok(match &a[0] {
                Num::Exact(r) => Num::Exact(r.abs()),
                Num::Approx(f) => Num::Approx(f.abs()),
            })
        }
        "floor" | "ceil" | "trunc" => {
            want(1)?;
            Ok(match &a[0] {
                Num::Exact(r) => Num::Exact(match name {
                    "floor" => r.floor(),
                    "ceil" => r.ceil(),
                    _ => r.trunc(),
                }),
                Num::Approx(f) => Num::Approx(match name {
                    "floor" => f.floor(),
                    "ceil" => f.ceil(),
                    _ => f.trunc(),
                }),
            })
        }
        "round" => match n {
            1 => round_to(&a[0], 0),
            2 => {
                let d = int_arg(&a[1], "round()")?
                    .to_i64()
                    .ok_or("round() digits must be small")?;
                round_to(&a[0], d)
            }
            _ => Err("round() takes 1 or 2 arguments: round(x) or round(x, digits)".into()),
        },
        "min" | "max" => {
            if n == 0 {
                return Err(format!("{name}() needs at least one argument"));
            }
            let mut best = a[0].clone();
            for x in &a[1..] {
                let o = cmp_num(x, &best);
                if (name == "min" && o == Ordering::Less)
                    || (name == "max" && o == Ordering::Greater)
                {
                    best = x.clone();
                }
            }
            Ok(best)
        }
        "gcd" | "lcm" => {
            if n < 2 {
                return Err(format!("{name}() needs at least two whole numbers"));
            }
            let mut acc = int_arg(&a[0], name)?;
            for x in &a[1..] {
                let v = int_arg(x, name)?;
                acc = if name == "gcd" {
                    acc.gcd(&v)
                } else {
                    acc.lcm(&v)
                };
            }
            Ok(Num::Exact(BigRational::from_integer(acc)))
        }
        "choose" | "ncr" | "binomial" | "perm" | "npr" => {
            want(2)?;
            let total = small_int(&a[0], name, 1_000_000)?;
            let k = small_int(&a[1], name, 20_000)?;
            let v = if name.starts_with('p') || name == "npr" {
                perm(total, k)
            } else {
                choose(total, k)
            };
            Ok(Num::Exact(BigRational::from_integer(v)))
        }
        "pow" => {
            want(2)?;
            pow(a[0].clone(), a[1].clone())
        }
        "hypot" => {
            want(2)?;
            approx(a[0].to_f64().hypot(a[1].to_f64()))
        }
        "log" => match n {
            1 => Err("log(x) is ambiguous: use ln(x), log10(x), log2(x) or log(x, base)".into()),
            2 => {
                let (x, b) = (a[0].to_f64(), a[1].to_f64());
                if x <= 0.0 || b <= 0.0 || b == 1.0 {
                    return Err("log(x, base) needs x > 0 and a positive base other than 1".into());
                }
                approx(x.ln() / b.ln())
            }
            _ => Err("log() takes 2 arguments: log(x, base)".into()),
        },
        _ => {
            let f: fn(f64) -> f64 = match name {
                "ln" => f64::ln,
                "log10" => f64::log10,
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
                "deg" | "degrees" => f64::to_degrees,
                "rad" | "radians" => f64::to_radians,
                _ => return Err(format!("unknown function '{name}'")),
            };
            want(1)?;
            let x = a[0].to_f64();
            if matches!(name, "ln" | "log10" | "log2") && x <= 0.0 {
                return Err(format!("{name}() needs a number greater than 0"));
            }
            if matches!(name, "asin" | "acos") && x.abs() > 1.0 {
                return Err(format!("{name}() needs a number between -1 and 1"));
            }
            approx(f(x))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(e: &str) -> String {
        let n = evaluate(e).unwrap_or_else(|err| panic!("{e}: {err}"));
        describe(e, &n, 30)["result"].as_str().unwrap().to_string()
    }

    fn exact(e: &str) -> bool {
        matches!(evaluate(e).unwrap(), Num::Exact(_))
    }

    #[test]
    fn decimals_are_exact() {
        assert_eq!(result("0.1 + 0.2"), "0.3");
        assert_eq!(result("17.9 - 17.11"), "0.79");
        assert_eq!(result("1.15 * 240 - 3/8"), "275.625");
        assert_eq!(result("1e3 + 1"), "1001");
        assert_eq!(result("6.02e23 / 2"), "301000000000000000000000");
        assert_eq!(result("round(2.675, 2)"), "2.68");
        assert_eq!(result("(0.1 + 0.2) * 3 - 2^-2"), "0.65");
    }

    #[test]
    fn big_integers() {
        assert_eq!(result("2^100"), "1267650600228229401496703205376");
        assert_eq!(result("20!"), "2432902008176640000");
        assert_eq!(result("choose(52, 5)"), "2598960");
        assert_eq!(result("perm(10, 3)"), "720");
        assert_eq!(result("gcd(84, 36, 60)"), "12");
        assert_eq!(result("lcm(4, 6)"), "12");
        assert_eq!(result("2**10"), "1024");
    }

    #[test]
    fn precedence_and_signs() {
        assert_eq!(result("-2^2"), "-4");
        assert_eq!(result("2^3^2"), "512");
        assert_eq!(result("2 + 3 * 4"), "14");
        assert_eq!(result("(2 + 3) * 4"), "20");
        assert_eq!(result("-7 % 3"), "2");
        assert_eq!(result("10 mod 4"), "2");
        assert_eq!(result("3(4 + 1)"), "15");
        assert_eq!(result("1 - -1"), "2");
    }

    #[test]
    fn fractions_and_repeating_decimals() {
        let n = evaluate("1/3").unwrap();
        let d = describe("1/3", &n, 10);
        assert_eq!(d["result"], "0.3333333333");
        assert_eq!(d["fraction"], "1/3");
        assert_eq!(d["repeating_decimal"], true);
        let n = evaluate("1/8").unwrap();
        let d = describe("1/8", &n, 30);
        assert_eq!(d["result"], "0.125");
        assert!(d.get("rounded_to_places").is_none());
        assert_eq!(result("2/3"), "0.666666666666666666666666666667");
    }

    #[test]
    fn exact_roots_and_approximations() {
        assert_eq!(result("sqrt(16/9) * 3"), "4");
        assert!(exact("sqrt(144)"));
        assert_eq!(result("cbrt(-27)"), "-3");
        assert!(!exact("sqrt(2)"));
        assert!(result("sqrt(2)").starts_with("1.41421356237"));
        assert!(result("2pi").starts_with("6.28318530717"));
        let close = |e: &str, want: f64| (evaluate(e).unwrap().to_f64() - want).abs() < 1e-9;
        assert!(close("sin(pi / 2)", 1.0));
        assert!(close("log(8, 2)", 3.0));
        assert!(close("ln(e^2)", 2.0));
    }

    #[test]
    fn helpful_errors() {
        assert!(evaluate("1/0").unwrap_err().contains("division by zero"));
        assert!(evaluate("log(8)").unwrap_err().contains("ambiguous"));
        assert!(evaluate("sqrt(-1)").is_err());
        assert!(evaluate("2 +").is_err());
        assert!(evaluate("(1 + 2").is_err());
        assert!(evaluate("foo(1)").unwrap_err().contains("unknown function"));
        assert!(evaluate("3001!").is_err());
        assert!(evaluate("").is_err());
        assert!(evaluate(&"(".repeat(500)).is_err());
    }

    #[test]
    fn huge_powers_fall_back_or_fail_cleanly() {
        assert!(evaluate("2^1000000.5").is_err());
        assert!(exact("10^10000"));
        assert!(evaluate("10^1000000").is_err());
    }

    #[test]
    fn many_at_once() {
        let v = run(&json!({"expressions": ["1+1", "1/0"]})).unwrap();
        assert_eq!(v["results"][0]["result"], "2");
        assert!(v["results"][1]["error"].is_string());
    }
}
