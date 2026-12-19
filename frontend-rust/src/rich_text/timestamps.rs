//! `<t:unix:style>` timestamp tokens (`chat-timestamps.ts`): written by the composer's timestamp
//! picker and shown to each reader in their own time zone.

use crate::i18n::{t, t_with};
use std::ops::Range;

use chrono::{DateTime, Local, TimeZone};

use super::doc::{Atom, BlockKind, Marks, RichDoc};

/// Display styles, in the picker's order, with their descriptions' translation keys.
pub const STYLES: [(char, &str); 7] = [
    ('t', "chat.timestamp.styles.shortTime"),
    ('T', "chat.timestamp.styles.longTime"),
    ('d', "chat.timestamp.styles.shortDate"),
    ('D', "chat.timestamp.styles.longDate"),
    ('f', "chat.timestamp.styles.shortDateTime"),
    ('F', "chat.timestamp.styles.longDateTime"),
    ('R', "native.richText.timestamps.relativeTime"),
];

const DEFAULT_STYLE: char = 'f';
/// ±8.64e12 seconds keeps the value a valid JavaScript date, as the web client requires.
const MAX_SECONDS: i64 = 8_640_000_000_000;

/// The token for `seconds` in `style`; the default style is left out.
pub fn token(seconds: i64, style: char) -> String {
    if style == DEFAULT_STYLE { format!("<t:{seconds}>") } else { format!("<t:{seconds}:{style}>") }
}

/// Pads a token with spaces so it never merges into the character before it (`paddedTimestamp`).
pub fn padded(token: &str, before: Option<char>) -> String {
    let space = before.is_some_and(|ch| !ch.is_whitespace());
    format!("{}{token} ", if space { " " } else { "" })
}

/// Tokens in `text`: byte range, seconds and style.
pub fn find(text: &str) -> Vec<(Range<usize>, i64, char)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(index) = text[from..].find("<t:") {
        let start = from + index;
        from = start + 3;
        let rest = &text[from..];
        let digits = rest.strip_prefix('-').unwrap_or(rest);
        let sign = rest.len() - digits.len();
        let count = digits.bytes().take_while(u8::is_ascii_digit).count();
        if count == 0 || count > 13 {
            continue;
        }
        let number_end = sign + count;
        let Ok(seconds) = rest[..number_end].parse::<i64>() else { continue };
        let tail = &rest[number_end..];
        let (style, length) = if let Some(after) = tail.strip_prefix(':') {
            match after.chars().next() {
                Some(style) if "tTdDfFR".contains(style) && after[1..].starts_with('>') => (style, 3),
                _ => continue,
            }
        } else if tail.starts_with('>') {
            (DEFAULT_STYLE, 1)
        } else {
            continue;
        };
        if seconds.abs() > MAX_SECONDS {
            continue;
        }
        let end = from + number_end + length;
        found.push((start..end, seconds, style));
        from = end;
    }
    found
}

fn local(seconds: i64) -> Option<DateTime<Local>> {
    Local.timestamp_opt(seconds, 0).single()
}

/// `seconds` in `style`, as dayjs's English localized formats write it.
pub fn format(seconds: i64, style: char, now: i64, twenty_four: bool) -> String {
    if style == 'R' {
        return relative(seconds - now);
    }
    let Some(time) = local(seconds) else { return seconds.to_string() };
    let short = if twenty_four { "%H:%M" } else { "%-I:%M %p" };
    let long = if twenty_four { "%H:%M:%S" } else { "%-I:%M:%S %p" };
    match style {
        't' => time.format(short).to_string(),
        'T' => time.format(long).to_string(),
        'd' => time.format("%m/%d/%Y").to_string(),
        'D' => time.format("%B %-d, %Y").to_string(),
        'F' => format!("{}, {}", time.format("%A"), time.format(&format!("%B %-d, %Y {short}"))),
        _ => time.format(&format!("%B %-d, %Y {short}")).to_string(),
    }
}

/// dayjs's `fromNow` thresholds and wording.
fn relative(delta: i64) -> String {
    let seconds = delta.unsigned_abs() as f64;
    let (minutes, hours, days) = (seconds / 60., seconds / 3600., seconds / 86400.);
    let amount = |value: f64, one: &str, unit: &str| {
        let value = value.round().max(1.) as u64;
        if value == 1 { one.to_owned() } else { format!("{value} {unit}") }
    };
    let phrase = if seconds < 45. {
        t("native.richText.timestamps.fewSeconds").to_owned()
    } else if seconds < 90. {
        t("native.richText.timestamps.minute").to_owned()
    } else if minutes < 45. {
        amount(minutes, t("native.richText.timestamps.minute"), "minutes")
    } else if minutes < 90. {
        t("native.richText.timestamps.hour").to_owned()
    } else if hours < 22. {
        amount(hours, t("native.richText.timestamps.hour"), "hours")
    } else if hours < 36. {
        t("native.richText.timestamps.day").to_owned()
    } else if days < 26. {
        amount(days, t("native.richText.timestamps.day"), "days")
    } else if days < 46. {
        t("native.richText.timestamps.month").to_owned()
    } else if days < 320. {
        amount(days / 30.4, t("native.richText.timestamps.month"), "months")
    } else if days < 548. {
        t("native.richText.timestamps.year").to_owned()
    } else {
        amount(days / 365., t("native.richText.timestamps.year"), "years")
    };
    if delta > 0 { t_with("native.richText.timestamps.in", &[("phrase", &phrase)]) } else { t_with("native.richText.timestamps.ago", &[("phrase", &phrase)]) }
}

/// Replaces tokens outside code with their formatted time, as [`Atom::Timestamp`]s, moving
/// `links` along with the text.
pub fn render(doc: &mut RichDoc, links: &mut [(Range<usize>, String)], now: i64, twenty_four: bool) {
    let code_lines: Vec<_> = doc.lines().filter(|line| line.kind == BlockKind::CodeBlock).map(|line| line.range).collect();
    let found: Vec<_> = find(doc.text()).into_iter().filter(|(range, _, _)| {
        !code_lines.iter().any(|line| line.start <= range.start && range.end <= line.end)
            && !doc.marks_of(range.start).contains(Marks::CODE)
            && doc.atoms().iter().all(|(atom, _)| atom.end <= range.start || range.end <= atom.start)
    }).collect();
    for (range, seconds, style) in found.into_iter().rev() {
        let shown = format(seconds, style, now, twenty_four);
        let marks = doc.marks_of(range.start);
        let delta = shown.len() as isize - range.len() as isize;
        doc.insert_atom(range.clone(), &shown, marks, Atom::Timestamp { seconds, style });
        for (link, _) in links.iter_mut() {
            if link.start >= range.end {
                *link = (link.start as isize + delta) as usize..(link.end as isize + delta) as usize;
            } else if link.end > range.start {
                link.end = (link.end as isize + delta).max(link.start as isize) as usize;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_tokens() {
        let found = find("a <t:10> b <t:-5:R> <t:1:x> <t:99999999999999> <t:7:F>");
        assert_eq!(found.iter().map(|(_, seconds, style)| (*seconds, *style)).collect::<Vec<_>>(), [(10, 'f'), (-5, 'R'), (7, 'F')]);
        assert_eq!(token(10, 'f'), "<t:10>");
        assert_eq!(token(10, 'R'), "<t:10:R>");
    }

    #[test]
    fn relative_wording() {
        assert_eq!(relative(-10), "a few seconds ago");
        assert_eq!(relative(3 * 3600), "in 3 hours");
        assert_eq!(relative(-40 * 86400), "a month ago");
    }

    #[test]
    fn pads_tokens() {
        assert_eq!(padded("<t:1>", Some('a')), " <t:1> ");
        assert_eq!(padded("<t:1>", Some(' ')), "<t:1> ");
        assert_eq!(padded("<t:1>", None), "<t:1> ");
    }
}
