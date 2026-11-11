// SPDX-License-Identifier: GPL-3.0-or-later
//! Unit conversions: "10 km to mi", "72 f in c", "3 gb as mb".

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Length,
    Mass,
    Temperature,
    Volume,
    Area,
    Speed,
    Time,
    Data,
    Angle,
}

/// `base = amount * factor + offset`, in the kind's base unit.
struct Unit {
    kind: Kind,
    factor: f64,
    offset: f64,
    names: &'static [&'static str],
}

const fn unit(kind: Kind, factor: f64, names: &'static [&'static str]) -> Unit {
    Unit {
        kind,
        factor,
        offset: 0.0,
        names,
    }
}

const DAY: f64 = 86_400.0;

const UNITS: &[Unit] = &[
    unit(
        Kind::Length,
        1e-6,
        &["um", "micrometer", "micrometers", "micron", "microns"],
    ),
    unit(
        Kind::Length,
        1e-3,
        &[
            "mm",
            "millimeter",
            "millimeters",
            "millimetre",
            "millimetres",
        ],
    ),
    unit(
        Kind::Length,
        1e-2,
        &[
            "cm",
            "centimeter",
            "centimeters",
            "centimetre",
            "centimetres",
        ],
    ),
    unit(
        Kind::Length,
        1.0,
        &["m", "meter", "meters", "metre", "metres"],
    ),
    unit(
        Kind::Length,
        1e3,
        &["km", "kilometer", "kilometers", "kilometre", "kilometres"],
    ),
    unit(Kind::Length, 0.0254, &["in", "inch", "inches"]),
    unit(Kind::Length, 0.3048, &["ft", "foot", "feet"]),
    unit(Kind::Length, 0.9144, &["yd", "yard", "yards"]),
    unit(Kind::Length, 1609.344, &["mi", "mile", "miles"]),
    unit(Kind::Length, 1852.0, &["nmi"]),
    unit(Kind::Mass, 1e-6, &["mg", "milligram", "milligrams"]),
    unit(Kind::Mass, 1e-3, &["g", "gram", "grams"]),
    unit(
        Kind::Mass,
        1.0,
        &["kg", "kilo", "kilos", "kilogram", "kilograms"],
    ),
    unit(Kind::Mass, 1e3, &["t", "tonne", "tonnes"]),
    unit(Kind::Mass, 0.028_349_523_125, &["oz", "ounce", "ounces"]),
    unit(Kind::Mass, 0.453_592_37, &["lb", "lbs", "pound", "pounds"]),
    unit(Kind::Mass, 6.350_293_18, &["st", "stone", "stones"]),
    Unit {
        kind: Kind::Temperature,
        factor: 1.0,
        offset: 273.15,
        names: &["c", "\u{b0}c", "celsius"],
    },
    Unit {
        kind: Kind::Temperature,
        factor: 5.0 / 9.0,
        offset: 459.67 * 5.0 / 9.0,
        names: &["f", "\u{b0}f", "fahrenheit"],
    },
    unit(Kind::Temperature, 1.0, &["k", "kelvin"]),
    unit(
        Kind::Volume,
        1e-3,
        &[
            "ml",
            "milliliter",
            "milliliters",
            "millilitre",
            "millilitres",
        ],
    ),
    unit(
        Kind::Volume,
        1.0,
        &["l", "liter", "liters", "litre", "litres"],
    ),
    unit(Kind::Volume, 1e3, &["m3"]),
    unit(
        Kind::Volume,
        0.004_928_921_593_75,
        &["tsp", "teaspoon", "teaspoons"],
    ),
    unit(
        Kind::Volume,
        0.014_786_764_781_25,
        &["tbsp", "tablespoon", "tablespoons"],
    ),
    unit(Kind::Volume, 0.029_573_529_562_5, &["floz"]),
    unit(Kind::Volume, 0.236_588_236_5, &["cup", "cups"]),
    unit(Kind::Volume, 0.473_176_473, &["pt", "pint", "pints"]),
    unit(Kind::Volume, 0.946_352_946, &["qt", "quart", "quarts"]),
    unit(Kind::Volume, 3.785_411_784, &["gal", "gallon", "gallons"]),
    unit(Kind::Area, 1e-4, &["cm2"]),
    unit(Kind::Area, 1.0, &["m2", "sqm"]),
    unit(Kind::Area, 1e6, &["km2"]),
    unit(Kind::Area, 0.000_645_16, &["in2"]),
    unit(Kind::Area, 0.092_903_04, &["ft2", "sqft"]),
    unit(Kind::Area, 4_046.856_422_4, &["acre", "acres"]),
    unit(Kind::Area, 1e4, &["ha", "hectare", "hectares"]),
    unit(Kind::Area, 2_589_988.110_336, &["mi2"]),
    unit(Kind::Speed, 1.0, &["m/s", "mps"]),
    unit(Kind::Speed, 1.0 / 3.6, &["km/h", "kmh", "kph"]),
    unit(Kind::Speed, 0.447_04, &["mph"]),
    unit(Kind::Speed, 0.3048, &["ft/s"]),
    unit(Kind::Speed, 1852.0 / 3600.0, &["kn", "knot", "knots"]),
    unit(Kind::Time, 1e-3, &["ms", "millisecond", "milliseconds"]),
    unit(Kind::Time, 1.0, &["s", "sec", "secs", "second", "seconds"]),
    unit(Kind::Time, 60.0, &["min", "mins", "minute", "minutes"]),
    unit(Kind::Time, 3600.0, &["h", "hr", "hrs", "hour", "hours"]),
    unit(Kind::Time, DAY, &["d", "day", "days"]),
    unit(Kind::Time, 7.0 * DAY, &["wk", "week", "weeks"]),
    unit(Kind::Time, 30.436_875 * DAY, &["mo", "month", "months"]),
    unit(
        Kind::Time,
        365.2425 * DAY,
        &["y", "yr", "yrs", "year", "years"],
    ),
    unit(Kind::Data, 0.125, &["bit", "bits"]),
    unit(Kind::Data, 1.0, &["b", "byte", "bytes"]),
    unit(Kind::Data, 1e3, &["kb", "kilobyte", "kilobytes"]),
    unit(Kind::Data, 1e6, &["mb", "megabyte", "megabytes"]),
    unit(Kind::Data, 1e9, &["gb", "gigabyte", "gigabytes"]),
    unit(Kind::Data, 1e12, &["tb", "terabyte", "terabytes"]),
    unit(Kind::Data, 1024.0, &["kib"]),
    unit(Kind::Data, 1_048_576.0, &["mib"]),
    unit(Kind::Data, 1_073_741_824.0, &["gib"]),
    unit(Kind::Data, 1_099_511_627_776.0, &["tib"]),
    unit(
        Kind::Angle,
        std::f64::consts::PI / 180.0,
        &["deg", "degree", "degrees", "\u{b0}"],
    ),
    unit(Kind::Angle, 1.0, &["rad", "radian", "radians"]),
    unit(Kind::Angle, std::f64::consts::TAU, &["turn", "turns"]),
];

fn find(name: &str) -> Option<&'static Unit> {
    let name = name.trim();
    UNITS.iter().find(|u| u.names.contains(&name))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Converted {
    pub value: f64,
    /// The target unit as typed.
    pub unit: String,
}

/// "10 km to mi" and the like; `None` for anything else.
pub fn convert(query: &str) -> Option<Converted> {
    let query = query.trim().to_lowercase();
    for separator in [" to ", " -> ", "->", "\u{2192}", " = ", " as ", " in "] {
        if let Some(at) = query.rfind(separator) {
            let (left, right) = (&query[..at], &query[at + separator.len()..]);
            if let Some(found) = convert_parts(left, right) {
                return Some(found);
            }
        }
    }
    None
}

fn convert_parts(left: &str, right: &str) -> Option<Converted> {
    let to = find(right)?;
    let (amount, from) = amount(left)?;
    if from.kind != to.kind {
        return None;
    }
    let base = amount * from.factor + from.offset;
    let value = (base - to.offset) / to.factor;
    value.is_finite().then(|| Converted {
        value,
        unit: right.trim().to_string(),
    })
}

/// "2.5 kg" or "3*4km": the amount (any sum) and its unit, the longest unit
/// name that ends the text after a digit, a space or a bracket.
fn amount(left: &str) -> Option<(f64, &'static Unit)> {
    let left = left.trim();
    let mut best: Option<(&str, &'static Unit)> = None;
    for unit in UNITS {
        for name in unit.names {
            let Some(rest) = left.strip_suffix(name) else {
                continue;
            };
            let bounded = rest
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_digit() || c.is_whitespace() || c == ')' || c == '.');
            if bounded && best.is_none_or(|(b, _)| name.len() > b.len()) {
                best = Some((name, unit));
            }
        }
    }
    let (name, unit) = best?;
    let amount = crate::calc::eval(left[..left.len() - name.len()].trim())?;
    Some((amount, unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to(query: &str) -> f64 {
        convert(query)
            .unwrap_or_else(|| panic!("{query} did not convert"))
            .value
    }

    fn near(got: f64, want: f64) {
        assert!(
            (got - want).abs() < 1e-6 * want.abs().max(1.0),
            "{got} vs {want}"
        );
    }

    #[test]
    fn converts_common_units() {
        near(to("10 km to mi"), 6.213_711_922);
        near(to("1 mi in km"), 1.609_344);
        near(to("5ft in cm"), 152.4);
        near(to("10 in in cm"), 25.4);
        near(to("100 f to c"), 37.777_777_8);
        near(to("0 C to F"), 32.0);
        near(to("300 k to c"), 26.85);
        near(to("2 lb to kg"), 0.907_184_74);
        near(to("1 gal -> l"), 3.785_411_784);
        near(to("90 min as h"), 1.5);
        near(to("1 gib to mb"), 1_073.741_824);
        near(to("180 deg to rad"), std::f64::consts::PI);
        near(to("60 mph = km/h"), 96.560_64);
        near(to("2*3 kg to g"), 6000.0);
    }

    #[test]
    fn refuses_what_is_not_a_conversion() {
        assert_eq!(convert("10 km to kg"), None);
        assert_eq!(convert("notes in onenote"), None);
        assert_eq!(convert("10 km"), None);
        assert_eq!(convert("5 min to"), None);
        // "min" is not "in" with an "m" in front.
        near(to("5 min to s"), 300.0);
    }

    #[test]
    fn every_unit_name_is_unique() {
        let mut names: Vec<&str> = UNITS.iter().flat_map(|u| u.names.iter().copied()).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }
}
