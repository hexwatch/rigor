//! `convert_units`: exact unit conversion. Every factor is an exact
//! fraction (1 inch is exactly 0.0254 m, 1 lb exactly 0.45359237 kg).

use super::calc::{evaluate, exact_places, parse_decimal, rational_to_f64, to_decimal, Num};
use super::{args, Tool};
use num_rational::BigRational;
use serde_json::{json, Value};

pub const TOOL: Tool = Tool {
    name: "convert_units",
    title: "Exact unit conversion",
    description:
        "Convert a value between units exactly: length, mass, time, temperature, data size \
(kB = 1000 bytes, KiB = 1024), speed, area, volume (US and imperial gallons), energy, power and \
pressure. Units are written as symbols or names: km, mi, ft, in, kg, lb, oz, °C, °F, K, GB, GiB, \
km/h, mph, knot, m2, acre, ha, L, gal, cup, kWh, kcal, hp, psi, bar, atm.",
    schema,
    example,
    run,
};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "value": {"description": "The amount, as a number or text such as \"5.5\" or \"1/3\""},
            "from": {"type": "string", "description": "Unit to convert from"},
            "to": {"type": "string", "description": "Unit to convert to"},
            "places": {"type": "integer", "description": "Decimal places in the result (default 12)"}
        },
        "required": ["value", "from", "to"]
    })
}

fn example() -> Value {
    json!({"value": 26.2, "from": "mi", "to": "km"})
}

struct Unit {
    category: &'static str,
    names: &'static [&'static str],
    /// Size of one unit in the category's base unit, as an exact expression.
    factor: &'static str,
}

const fn u(category: &'static str, names: &'static [&'static str], factor: &'static str) -> Unit {
    Unit {
        category,
        names,
        factor,
    }
}

const GAL: &str = "0.003785411784";

const UNITS: &[Unit] = &[
    // length, base metre
    u("length", &["m", "meter", "metre"], "1"),
    u("length", &["km", "kilometer", "kilometre"], "1000"),
    u("length", &["cm", "centimeter", "centimetre"], "1/100"),
    u("length", &["mm", "millimeter", "millimetre"], "1/1000"),
    u("length", &["um", "µm", "micrometer", "micron"], "1e-6"),
    u("length", &["nm", "nanometer", "nanometre"], "1e-9"),
    u("length", &["mi", "mile"], "1609.344"),
    u("length", &["yd", "yard"], "0.9144"),
    u("length", &["ft", "foot", "feet"], "0.3048"),
    u("length", &["in", "inch", "inches"], "0.0254"),
    u("length", &["nmi", "nautical_mile"], "1852"),
    u(
        "length",
        &["ly", "light_year", "lightyear"],
        "9460730472580800",
    ),
    u("length", &["au", "astronomical_unit"], "149597870700"),
    // mass, base kilogram
    u("mass", &["kg", "kilogram", "kilo"], "1"),
    u("mass", &["g", "gram", "gramme"], "1/1000"),
    u("mass", &["mg", "milligram"], "1e-6"),
    u("mass", &["ug", "µg", "mcg", "microgram"], "1e-9"),
    u("mass", &["t", "tonne", "metric_ton"], "1000"),
    u("mass", &["lb", "lbs", "pound"], "0.45359237"),
    u("mass", &["oz", "ounce"], "0.45359237/16"),
    u("mass", &["st", "stone"], "0.45359237*14"),
    u("mass", &["short_ton", "us_ton", "ton"], "0.45359237*2000"),
    u("mass", &["long_ton", "uk_ton"], "0.45359237*2240"),
    u("mass", &["ct", "carat"], "0.0002"),
    // time, base second
    u("time", &["s", "sec", "second"], "1"),
    u("time", &["ms", "millisecond"], "1/1000"),
    u("time", &["us", "µs", "microsecond"], "1e-6"),
    u("time", &["ns", "nanosecond"], "1e-9"),
    u("time", &["min", "minute"], "60"),
    u("time", &["h", "hr", "hour"], "3600"),
    u("time", &["d", "day"], "86400"),
    u("time", &["wk", "week"], "604800"),
    u("time", &["fortnight"], "1209600"),
    u("time", &["month", "mo"], "31556952/12"),
    u("time", &["yr", "year"], "31556952"),
    // data, base byte
    u("data", &["bit"], "1/8"),
    u("data", &["b", "byte", "octet"], "1"),
    u("data", &["kb", "kilobyte"], "1e3"),
    u("data", &["mb", "megabyte"], "1e6"),
    u("data", &["gb", "gigabyte"], "1e9"),
    u("data", &["tb", "terabyte"], "1e12"),
    u("data", &["pb", "petabyte"], "1e15"),
    u("data", &["kib", "kibibyte"], "1024"),
    u("data", &["mib", "mebibyte"], "1024^2"),
    u("data", &["gib", "gibibyte"], "1024^3"),
    u("data", &["tib", "tebibyte"], "1024^4"),
    u("data", &["pib", "pebibyte"], "1024^5"),
    u("data", &["kbit", "kilobit"], "1e3/8"),
    u("data", &["mbit", "megabit"], "1e6/8"),
    u("data", &["gbit", "gigabit"], "1e9/8"),
    // speed, base metre per second
    u("speed", &["m/s", "mps", "meters_per_second"], "1"),
    u(
        "speed",
        &[
            "km/h",
            "kmh",
            "kph",
            "kilometers_per_hour",
            "kilometres_per_hour",
        ],
        "1000/3600",
    ),
    u("speed", &["mph", "miles_per_hour"], "1609.344/3600"),
    u("speed", &["kn", "kt", "knot"], "1852/3600"),
    u("speed", &["ft/s", "fps", "feet_per_second"], "0.3048"),
    // area, base square metre
    u(
        "area",
        &["m2", "m²", "sqm", "square_meter", "square_metre"],
        "1",
    ),
    u(
        "area",
        &["km2", "km²", "square_kilometer", "square_kilometre"],
        "1e6",
    ),
    u("area", &["cm2", "cm²", "square_centimeter"], "1e-4"),
    u("area", &["mm2", "mm²"], "1e-6"),
    u(
        "area",
        &["ft2", "ft²", "sqft", "sq_ft", "square_foot", "square_feet"],
        "0.3048^2",
    ),
    u("area", &["in2", "in²", "sqin", "square_inch"], "0.0254^2"),
    u("area", &["yd2", "yd²", "square_yard"], "0.9144^2"),
    u("area", &["mi2", "mi²", "sqmi", "square_mile"], "1609.344^2"),
    u("area", &["acre"], "4046.8564224"),
    u("area", &["ha", "hectare"], "10000"),
    // volume, base cubic metre
    u("volume", &["m3", "m³", "cubic_meter", "cubic_metre"], "1"),
    u("volume", &["l", "liter", "litre"], "1/1000"),
    u("volume", &["dl", "deciliter", "decilitre"], "1e-4"),
    u("volume", &["cl", "centiliter", "centilitre"], "1e-5"),
    u(
        "volume",
        &["ml", "milliliter", "millilitre", "cm3", "cc"],
        "1e-6",
    ),
    u("volume", &["gal", "gallon", "us_gallon"], GAL),
    u("volume", &["qt", "quart"], "0.003785411784/4"),
    u("volume", &["pt", "pint"], "0.003785411784/8"),
    u("volume", &["cup"], "0.003785411784/16"),
    u(
        "volume",
        &["floz", "fl_oz", "fluid_ounce"],
        "0.003785411784/128",
    ),
    u("volume", &["tbsp", "tablespoon"], "0.003785411784/256"),
    u("volume", &["tsp", "teaspoon"], "0.003785411784/768"),
    u(
        "volume",
        &["imp_gal", "imperial_gallon", "uk_gallon"],
        "0.00454609",
    ),
    u(
        "volume",
        &["ft3", "ft³", "cuft", "cubic_foot", "cubic_feet"],
        "0.3048^3",
    ),
    u("volume", &["in3", "in³", "cubic_inch"], "0.0254^3"),
    u(
        "volume",
        &["bbl", "barrel", "oil_barrel"],
        "0.003785411784*42",
    ),
    // energy, base joule
    u("energy", &["j", "joule"], "1"),
    u("energy", &["kj", "kilojoule"], "1000"),
    u("energy", &["mj", "megajoule"], "1e6"),
    u("energy", &["cal", "calorie"], "4.184"),
    u("energy", &["kcal", "kilocalorie"], "4184"),
    u("energy", &["wh", "watt_hour"], "3600"),
    u("energy", &["kwh", "kilowatt_hour"], "3600000"),
    u("energy", &["btu"], "1055.05585262"),
    u("energy", &["ev", "electronvolt"], "1.602176634e-19"),
    // power, base watt
    u("power", &["w", "watt"], "1"),
    u("power", &["kw", "kilowatt"], "1000"),
    u("power", &["mw", "megawatt"], "1e6"),
    u(
        "power",
        &["hp", "horsepower"],
        "550*0.3048*0.45359237*9.80665",
    ),
    // pressure, base pascal
    u("pressure", &["pa", "pascal"], "1"),
    u("pressure", &["hpa", "hectopascal"], "100"),
    u("pressure", &["kpa", "kilopascal"], "1000"),
    u("pressure", &["mpa", "megapascal"], "1e6"),
    u("pressure", &["bar"], "100000"),
    u("pressure", &["mbar", "millibar"], "100"),
    u("pressure", &["atm", "atmosphere"], "101325"),
    u("pressure", &["psi"], "0.45359237*9.80665/0.0254^2"),
    u("pressure", &["mmhg", "torr"], "101325/760"),
];

#[derive(Clone, Copy)]
enum Found {
    Linear(&'static Unit),
    Temp(char),
}

fn temp(n: &str) -> Option<char> {
    match n {
        "c" | "°c" | "celsius" | "degc" | "deg_c" | "centigrade" => Some('C'),
        "f" | "°f" | "fahrenheit" | "degf" | "deg_f" => Some('F'),
        "k" | "kelvin" => Some('K'),
        _ => None,
    }
}

fn lookup(raw: &str) -> Option<Found> {
    let n = raw.trim().to_lowercase().replace(' ', "_");
    let n = n
        .trim_start_matches("degrees_")
        .trim_start_matches("degree_")
        .to_string();
    let mut candidates = vec![n.clone()];
    if let Some(s) = n.strip_suffix("es") {
        candidates.push(s.to_string());
    }
    if let Some(s) = n.strip_suffix('s') {
        candidates.push(s.to_string());
    }
    for c in candidates.iter().filter(|c| !c.is_empty()) {
        if let Some(t) = temp(c) {
            return Some(Found::Temp(t));
        }
        if let Some(unit) = UNITS.iter().find(|u| u.names.contains(&c.as_str())) {
            return Some(Found::Linear(unit));
        }
    }
    None
}

fn factor(unit: &Unit) -> BigRational {
    match evaluate(unit.factor) {
        Ok(Num::Exact(r)) => r,
        _ => panic!("unit factor for {} is not exact", unit.names[0]),
    }
}

fn kelvin_offset() -> BigRational {
    parse_decimal("273.15").expect("constant")
}

fn to_kelvin(scale: char, v: BigRational) -> BigRational {
    let nine_fifths = BigRational::new(9.into(), 5.into());
    match scale {
        'C' => v + kelvin_offset(),
        'F' => (v - BigRational::from_integer(32.into())) / nine_fifths + kelvin_offset(),
        _ => v,
    }
}

fn from_kelvin(scale: char, k: BigRational) -> BigRational {
    let nine_fifths = BigRational::new(9.into(), 5.into());
    match scale {
        'C' => k - kelvin_offset(),
        'F' => (k - kelvin_offset()) * nine_fifths + BigRational::from_integer(32.into()),
        _ => k,
    }
}

fn canonical(f: Found) -> String {
    match f {
        Found::Linear(unit) => unit.names[0].to_string(),
        Found::Temp('K') => "K".into(),
        Found::Temp(c) => format!("°{c}"),
    }
}

fn category(f: Found) -> &'static str {
    match f {
        Found::Linear(unit) => unit.category,
        Found::Temp(_) => "temperature",
    }
}

fn unknown(s: &str) -> String {
    let mut cats: Vec<&str> = UNITS.iter().map(|u| u.category).collect();
    cats.dedup();
    let list: Vec<String> = cats
        .iter()
        .map(|c| {
            let names: Vec<&str> = UNITS
                .iter()
                .filter(|u| u.category == *c)
                .map(|u| u.names[0])
                .collect();
            format!("{c}: {}", names.join(" "))
        })
        .collect();
    format!(
        "unknown unit '{s}'. Known units: {}; temperature: C F K",
        list.join("; ")
    )
}

fn read_value(v: &Value) -> Result<BigRational, String> {
    match v {
        Value::Number(n) => parse_decimal(&n.to_string()),
        Value::String(s) => match evaluate(s)? {
            Num::Exact(r) => Ok(r),
            Num::Approx(_) => Err("'value' must be an exact number such as 2.5 or 1/3".into()),
        },
        _ => Err("'value' must be a number".into()),
    }
}

fn run(a: &Value) -> Result<Value, String> {
    let from_s = args::req_str(a, "from")?;
    let to_s = args::req_str(a, "to")?;
    let value = read_value(a.get("value").ok_or("missing 'value'")?)?;
    let places = args::opt_i64(a, "places")?.unwrap_or(12).clamp(0, 100) as usize;
    let from = lookup(from_s).ok_or_else(|| unknown(from_s))?;
    let to = lookup(to_s).ok_or_else(|| unknown(to_s))?;
    let result = match (from, to) {
        (Found::Temp(f), Found::Temp(t)) => from_kelvin(t, to_kelvin(f, value.clone())),
        (Found::Linear(f), Found::Linear(t)) if f.category == t.category => {
            value.clone() * factor(f) / factor(t)
        }
        _ => {
            return Err(format!(
                "cannot convert {} ({}) to {} ({})",
                canonical(from),
                category(from),
                canonical(to),
                category(to)
            ))
        }
    };
    let mut out = json!({
        "value": to_decimal(&value, places),
        "from": canonical(from),
        "to": canonical(to),
        "category": category(from),
        "result": to_decimal(&result, places),
        "result_number": rational_to_f64(&result),
    });
    if exact_places(&result).is_none_or(|k| k > places) {
        out["rounded_to_places"] = json!(places);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(v: Value, from: &str, to: &str) -> String {
        run(&json!({"value": v, "from": from, "to": to})).unwrap()["result"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn every_factor_is_exact() {
        for unit in UNITS {
            assert!(
                matches!(evaluate(unit.factor), Ok(Num::Exact(_))),
                "{}",
                unit.names[0]
            );
        }
    }

    #[test]
    fn conversions() {
        assert_eq!(conv(json!(5), "mi", "km"), "8.04672");
        assert_eq!(conv(json!(1), "ft", "in"), "12");
        assert_eq!(conv(json!(100), "°F", "°C"), "37.777777777778");
        assert_eq!(conv(json!(-40), "celsius", "fahrenheit"), "-40");
        assert_eq!(conv(json!(0), "C", "K"), "273.15");
        assert_eq!(conv(json!(1), "GiB", "MB"), "1073.741824");
        assert_eq!(conv(json!(100), "km/h", "mph"), "62.137119223733");
        assert_eq!(conv(json!(1), "gallon", "liters"), "3.785411784");
        assert_eq!(conv(json!("1/3"), "hours", "minutes"), "20");
        assert!(conv(json!(1), "psi", "Pa").starts_with("6894.757293168"));
        assert_eq!(conv(json!(1), "lb", "oz"), "16");
    }

    #[test]
    fn errors() {
        assert!(run(&json!({"value": 1, "from": "kg", "to": "m"}))
            .unwrap_err()
            .contains("cannot convert"));
        assert!(run(&json!({"value": 1, "from": "parsec", "to": "m"}))
            .unwrap_err()
            .contains("unknown unit"));
    }
}
