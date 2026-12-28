//! Dates as Excel keeps them: a number of days, and a format that says it's a date.

/// The days from Excel's day 0 to January 1, 1970, in its two calendars.
const FROM_1900: i64 = 25_569;
const FROM_1904: i64 = 24_107;
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The year, the month and the day so many days after January 1, 1970. The days count from March,
/// so that a leap day comes last (howardhinnant.github.io/date_algorithms.html, civil_from_days).
pub fn civil(days: i64) -> (i64, u8, u8) {
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (year, month) = if month < 10 {
        (year + era * 400, month + 3)
    } else {
        (year + era * 400 + 1, month - 9)
    };
    let small = |number: i64| u8::try_from(number).unwrap_or_default();
    (year, small(month), small(day))
}

/// What a number format shows of a date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    /// The number itself, in the format that every cell has at first.
    General,
    /// The number in some other way, such as a share in percent.
    Number,
    /// `2-Sep`, which Excel makes of `SEPT2`.
    DayAndMonth,
    /// `Sep-26`.
    MonthAndYear,
    /// A whole date, with the time if it has one.
    Date,
}

impl Shown {
    /// The formats that every file knows without saying what they are (ECMA-376, part 1, 18.8.30).
    /// 27 to 36 and 50 to 58 are dates in East Asian files.
    pub(super) fn built_in(id: u32) -> Self {
        match id {
            0 => Self::General,
            16 => Self::DayAndMonth,
            17 => Self::MonthAndYear,
            14 | 15 | 18..=22 | 27..=36 | 45..=47 | 50..=58 => Self::Date,
            _ => Self::Number,
        }
    }

    /// A format that the file writes out, such as `[$-409]d\-mmm;@`.
    pub(super) fn of(code: &str) -> Self {
        let code = code.split(';').next().unwrap_or_default();
        if code.trim().eq_ignore_ascii_case("general") {
            return Self::General;
        }
        let (mut day, mut month, mut year, mut time) = (false, false, false, false);
        let mut signs = code.chars();
        while let Some(sign) = signs.next() {
            match sign.to_ascii_lowercase() {
                '"' => {
                    signs.by_ref().find(|sign| *sign == '"');
                }
                '\\' | '_' | '*' => {
                    signs.next();
                }
                '[' => {
                    let inside: String = signs.by_ref().take_while(|sign| *sign != ']').collect();
                    // Hours that count on, such as `[h]`, and not a color or a language.
                    let word = inside.to_ascii_lowercase();
                    time |= !word.is_empty() && word.chars().all(|sign| "hms".contains(sign));
                }
                'd' => day = true,
                'm' => month = true,
                'y' => year = true,
                'h' | 's' => time = true,
                _ => {}
            }
        }
        match (day, month, year, time) {
            (true, true, false, false) => Self::DayAndMonth,
            (false, true, true, false) => Self::MonthAndYear,
            (false, false, false, false) => Self::Number,
            _ => Self::Date,
        }
    }

    /// A number as the format shows it. One that is no date stays as it is.
    pub(super) fn text(self, number: &str, from_1904: bool) -> String {
        let as_is = || number.to_owned();
        let Ok(value) = number.trim().parse::<f64>() else {
            return as_is();
        };
        if matches!(self, Self::General | Self::Number) {
            // 0.29 can stand there as 0.28999999999999998, and a small number as 1E-3.
            let short = value.to_string();
            let is_long = number.len() > 15 || number.contains(['e', 'E']);
            return if is_long && short.len() <= 40 {
                short
            } else {
                as_is()
            };
        }
        let written = format!("{value:.9}");
        let Some((whole, part)) = written.split_once('.') else {
            return as_is();
        };
        let (Ok(whole), Ok(part)) = (whole.parse::<i64>(), part.parse::<i64>()) else {
            return as_is();
        };
        if !(0..=2_958_465).contains(&whole) {
            return as_is();
        }
        let seconds = (part * 86_400 + 500_000_000) / 1_000_000_000;
        let seconds = seconds.min(86_399);
        let time = format!(
            "{:02}:{:02}:{:02}",
            seconds / 3_600,
            seconds / 60 % 60,
            seconds % 60
        );
        if whole == 0 && self == Self::Date && !from_1904 {
            return time;
        }
        // Excel's 1900 has a February 29, so the days before it are one off.
        let since = match (from_1904, whole) {
            (true, _) => whole - FROM_1904,
            (false, 0..60) => whole - FROM_1900 + 1,
            (false, _) => whole - FROM_1900,
        };
        let (year, month, day) = civil(since);
        let name = MONTHS
            .get(usize::from(month) - 1)
            .copied()
            .unwrap_or_default();
        match self {
            Self::DayAndMonth => format!("{day}-{name}"),
            Self::MonthAndYear => format!("{name}-{:02}", year % 100),
            _ if seconds == 0 => format!("{year}-{month:02}-{day:02}"),
            _ => format!("{year}-{month:02}-{day:02} {time}"),
        }
    }
}
