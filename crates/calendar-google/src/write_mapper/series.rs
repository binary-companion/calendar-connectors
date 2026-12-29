//! The series-splitting half of `GoogleWriteMapper`: raw recurrence editing, carried-over dates and the new series
//! body.

use calendar_core::Timestamp;
use calendar_core::all_day::{AllDay, CalendarDate};
use calendar_core::failure::{Failure, Outcome};
use calendar_core::recurrence::rule::RecurrenceRule;
use calendar_core::source_types::SourceError;
use calendar_core::time::{Zone, add_seconds, seconds_between};
use calendar_core::write::event_draft::EventTiming;
use calendar_core::write::event_patch::{EventPatch, FieldUpdate};
use serde_json::Value;

use super::{Body, GoogleWriteMapper, Json, object};
use crate::event_mapper::GoogleEventMapper;

// MARK: Series splitting

impl GoogleWriteMapper {
    /// Fields a new series must not copy from the master: identity, bookkeeping, and the old conference (a new one is
    /// requested instead).
    pub(crate) const OUTPUT_ONLY_KEYS: [&'static str; 16] = [
        "id",
        "etag",
        "iCalUID",
        "htmlLink",
        "created",
        "updated",
        "sequence",
        "creator",
        "organizer",
        "recurringEventId",
        "originalStartTime",
        "conferenceData",
        "hangoutLink",
        "kind",
        "status",
        "recurrence",
    ];

    pub(crate) fn is_rrule(line: &str) -> bool {
        line.to_uppercase().starts_with("RRULE:")
    }

    fn parts_of(line: &str) -> Vec<String> {
        line.chars()
            .skip("RRULE:".chars().count())
            .collect::<String>()
            .split(';')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// The `recurrence` lines with every RRULE cut off just before `split` (`COUNT` and `UNTIL` replaced by an `UNTIL`
    /// that is a date for all-day series and a UTC date-time, one second earlier, for timed ones). Other lines
    /// (EXDATE, RDATE) keep only the dates before `split`: later ones now belong to the new series (see
    /// `carried_over`), so the master must not keep them too (a later RDATE would show up twice, and survive a
    /// delete). A value that cannot be read stays with the master. Works on the raw text, so rules outside the
    /// authorable subset are fine.
    pub(crate) fn truncated(
        lines: &[String],
        split: Timestamp,
        all_day: bool,
        zone: Option<&Zone>,
    ) -> Vec<String> {
        let utc = Zone::utc();
        let until = if all_day {
            RecurrenceRule::date_text(&AllDay::date_of(split, zone.unwrap_or(&utc)).adding_days(-1))
        } else {
            RecurrenceRule::until_text(add_seconds(split, -1.0), false, None)
        };
        lines
            .iter()
            .filter_map(|line| {
                if !Self::is_rrule(line) {
                    if !Self::is_date_line(line) {
                        return Some(line.clone());
                    }
                    return Self::date_line(line, zone.unwrap_or(&utc), |date| {
                        date.is_none_or(|d| d < split)
                    });
                }
                let mut kept: Vec<String> = Self::parts_of(line)
                    .into_iter()
                    .filter(|part| {
                        let upper = part.to_uppercase();
                        !upper.starts_with("COUNT=") && !upper.starts_with("UNTIL=")
                    })
                    .collect();
                kept.push(format!("UNTIL={until}"));
                Some(format!("RRULE:{}", kept.join(";")))
            })
            .collect()
    }

    /// The `COUNT` of the first RRULE, if any.
    pub(crate) fn count_in(lines: &[String]) -> Option<i64> {
        for line in lines.iter().filter(|line| Self::is_rrule(line)) {
            for part in Self::parts_of(line) {
                if part.to_uppercase().starts_with("COUNT=") {
                    return swift_int(&part.chars().skip("COUNT=".len()).collect::<String>());
                }
            }
        }
        None
    }

    /// Google allows a single RRULE per event, so every RRULE line is the one rule.
    pub(crate) fn replacing_count(lines: &[String], count: i64) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                if !Self::is_rrule(line) {
                    return line.clone();
                }
                let parts: Vec<String> = Self::parts_of(line)
                    .into_iter()
                    .map(|part| {
                        if part.to_uppercase().starts_with("COUNT=") {
                            format!("COUNT={count}")
                        } else {
                            part
                        }
                    })
                    .collect();
                format!("RRULE:{}", parts.join(";"))
            })
            .collect()
    }

    pub(crate) fn rrule_lines(lines: &[String]) -> Vec<String> {
        lines
            .iter()
            .filter(|line| Self::is_rrule(line))
            .cloned()
            .collect()
    }

    /// The EXDATE and RDATE lines cut down to the dates at or after `split`, so deleted or added occurrences that
    /// belong to the new series follow it (`truncated` removes the same dates from the master). A line left with no
    /// values is dropped, and a value that cannot be read stays with the master. `zone` reads floating times.
    pub(crate) fn carried_over(lines: &[String], split: Timestamp, zone: &Zone) -> Vec<String> {
        lines
            .iter()
            .filter(|line| Self::is_date_line(line))
            .filter_map(|line| Self::date_line(line, zone, |date| date.is_some_and(|d| d >= split)))
            .collect()
    }

    fn is_date_line(line: &str) -> bool {
        let name: String = line
            .chars()
            .take_while(|c| *c != ';' && *c != ':')
            .collect::<String>()
            .to_uppercase();
        (name == "EXDATE" || name == "RDATE") && line.contains(':')
    }

    /// An EXDATE or RDATE `line` reduced to the values for which `keep` (given the value's instant, `None` if
    /// unreadable) is true; `None` when none remain.
    fn date_line(
        line: &str,
        zone: &Zone,
        keep: impl Fn(Option<Timestamp>) -> bool,
    ) -> Option<String> {
        let colon = line.find(':')?;
        let head = &line[..colon];
        let tzid = head
            .split(';')
            .filter(|part| !part.is_empty())
            .skip(1)
            .find_map(|param| {
                param
                    .to_uppercase()
                    .starts_with("TZID=")
                    .then(|| param.chars().skip("TZID=".len()).collect::<String>())
            });
        let line_zone = tzid.as_deref().and_then(Zone::named);
        let line_zone = line_zone.as_ref().unwrap_or(zone);
        let kept: Vec<&str> = line[colon + 1..]
            .split(',')
            .filter(|value| !value.is_empty())
            .filter(|value| keep(Self::ical_instant(value, line_zone)))
            .collect();
        if kept.is_empty() {
            None
        } else {
            Some(format!("{head}:{}", kept.join(",")))
        }
    }

    /// `yyyyMMdd` (start of that day in `zone`), `yyyyMMdd'T'HHmmss` (in `zone`) or the same with a trailing `Z`
    /// (UTC). A PERIOD value (`start/end`) reads as its start.
    fn ical_instant(text: &str, zone: &Zone) -> Option<Timestamp> {
        let first = text
            .split('/')
            .find(|piece| !piece.is_empty())
            .unwrap_or(text);
        let mut value = first.trim_matches(is_foundation_whitespace).to_uppercase();
        let is_utc = value.ends_with('Z');
        if is_utc {
            value.pop();
        }
        let pieces: Vec<&str> = value.split('T').collect();
        let day = *pieces.first()?;
        let digits = |text: &str| -> Vec<char> { text.chars().collect() };
        let day_chars = digits(day);
        if day_chars.len() != 8 {
            return None;
        }
        let slice = |chars: &[char], from: usize, to: usize| -> Option<i64> {
            swift_int(&chars[from..to].iter().collect::<String>())
        };
        let year = slice(&day_chars, 0, 4)?;
        let month = slice(&day_chars, 4, 6)?;
        let day_of_month = slice(&day_chars, 6, 8)?;
        let utc = Zone::utc();
        let effective = if is_utc { &utc } else { zone };
        if pieces.len() == 1 {
            return AllDay::start_of_day(&CalendarDate::new(year, month, day_of_month), effective);
        }
        let time = digits(pieces[1]);
        if pieces.len() != 2 || time.len() != 6 {
            return None;
        }
        calendar_core::civil::date_from(
            year,
            month,
            day_of_month,
            slice(&time, 0, 2)?,
            slice(&time, 2, 4)?,
            slice(&time, 4, 6)?,
            effective,
        )
    }

    fn has_meet_link(json: &Json) -> bool {
        let key = json
            .get("conferenceData")
            .and_then(|c| c.get("conferenceSolution"))
            .and_then(|s| s.get("key"));
        key.and_then(|k| k.get("type")).and_then(Value::as_str) == Some("hangoutsMeet")
            || json.contains_key("hangoutLink")
    }

    /// The zone name for a fallback identifier, spelled as Google's wire format wants it. An identifier this platform
    /// does not know is passed through unchanged (it came from Google in the first place).
    fn wire_name(identifier: &str) -> Option<String> {
        match Zone::named(identifier) {
            None => Some(identifier.to_string()),
            Some(zone) => Self::zone_name(Some(&zone)),
        }
    }

    /// The days between two `date` values of an all-day master.
    fn day_count(first: &str, last: &str) -> Option<i64> {
        let day = |text: &str| -> Option<Timestamp> {
            let parts: Vec<i64> = text
                .split('-')
                .filter(|piece| !piece.is_empty())
                .filter_map(swift_int)
                .collect();
            if parts.len() != 3 {
                return None;
            }
            AllDay::start_of_day(
                &CalendarDate::new(parts[0], parts[1], parts[2]),
                &Zone::utc(),
            )
        };
        let (a, b) = (day(first)?, day(last)?);
        Some((seconds_between(a, b) / 86_400.0).round() as i64)
    }

    /// The start and end of the new series: the occurrence's original `slot` with the master's length, in the master's
    /// own form (`dateTime` with its zone name, or all-day `date`s), so following occurrences keep the series' time even
    /// when this one was moved. `fallback_zone` reads an all-day slot's day and names the zone when the master has
    /// none.
    fn series_times(
        master: &Json,
        slot: Timestamp,
        fallback_zone: Option<&str>,
    ) -> Outcome<(Json, Json)> {
        let unreadable = || {
            Failure::Source(SourceError::InvalidResponse(
                "google: unreadable event".to_string(),
            ))
        };
        let (Some(start), Some(end)) = (
            master.get("start").and_then(Value::as_object),
            master.get("end").and_then(Value::as_object),
        ) else {
            return Err(unreadable());
        };
        let fallback = fallback_zone.and_then(Zone::named);
        if let (Some(first), Some(last)) = (
            start.get("date").and_then(Value::as_str),
            end.get("date").and_then(Value::as_str),
        ) {
            let days = match Self::day_count(first, last) {
                Some(days) if days >= 1 => days,
                _ => return Err(unreadable()),
            };
            let day = AllDay::date_of(slot, fallback.as_ref().unwrap_or(&Zone::utc()));
            return Ok((
                object(&[("date", Value::String(Self::day_text(&day)))]),
                object(&[(
                    "date",
                    Value::String(Self::day_text(&day.adding_days(days))),
                )]),
            ));
        }
        let (Some(master_start), Some(master_end)) = (
            start
                .get("dateTime")
                .and_then(Value::as_str)
                .and_then(GoogleEventMapper::parse_instant),
            end.get("dateTime")
                .and_then(Value::as_str)
                .and_then(GoogleEventMapper::parse_instant),
        ) else {
            return Err(unreadable());
        };
        if master_end <= master_start {
            return Err(unreadable());
        }
        let zone = start
            .get("timeZone")
            .and_then(Value::as_str)
            .and_then(Zone::named)
            .or(fallback);
        Ok(Self::time_json(&EventTiming::new(
            slot,
            add_seconds(slot, seconds_between(master_start, master_end)),
            zone,
            false,
        )))
    }

    /// The insert body for the new series: the whole master resource (so unmodeled fields such as color, attachments
    /// and extended properties carry over) minus output-only fields, starting at the occurrence's original `slot` with
    /// the master's length (unless the patch sets the time), guests' responses reset, the patch applied, and a new
    /// Meet link requested when the master had one (unless the patch removes the conference).
    pub(crate) fn new_series_body(
        master: &Json,
        slot: Timestamp,
        patch: &EventPatch,
        recurrence: Vec<String>,
        fallback_zone: Option<&str>,
    ) -> Outcome<Body> {
        let mut json: Json = master
            .iter()
            .filter(|(key, _)| !Self::OUTPUT_ONLY_KEYS.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        // `as? [JSON]`: only an array whose every element is an object.
        let attendees: Option<Vec<Json>> = json.get("attendees").and_then(|value| {
            value
                .as_array()?
                .iter()
                .map(|a| a.as_object().cloned())
                .collect()
        });
        if let Some(attendees) = &attendees {
            json.insert(
                "attendees".to_string(),
                Value::Array(
                    attendees
                        .iter()
                        .map(|attendee| {
                            let mut copy = attendee.clone();
                            copy.remove("responseStatus");
                            copy.remove("self");
                            copy.remove("organizer");
                            Value::Object(copy)
                        })
                        .collect(),
                ),
            );
        }
        let (start, end) = Self::series_times(master, slot, fallback_zone)?;
        json.insert("start".to_string(), Value::Object(start));
        json.insert("end".to_string(), Value::Object(end));
        let current: Vec<Json> = json
            .get("attendees")
            .and_then(|value| {
                value
                    .as_array()?
                    .iter()
                    .map(|a| a.as_object().cloned())
                    .collect()
            })
            .unwrap_or_default();
        let changes = Self::patch_body(patch, Some(&current))?;
        for (key, value) in changes.json {
            match value {
                Value::Null => {
                    json.remove(&key);
                }
                // A PATCH clears the other form of a date with a null; an insert has nothing to clear.
                Value::Object(nested) => {
                    json.insert(
                        key,
                        Value::Object(nested.into_iter().filter(|(_, v)| !v.is_null()).collect()),
                    );
                }
                other => {
                    json.insert(key, other);
                }
            }
        }
        // A recurring event's times need a zone name for its rule to be read in.
        for key in ["start", "end"] {
            if let Some(Value::Object(time)) = json.get(key)
                && time.contains_key("dateTime")
                && !time.contains_key("timeZone")
                && let Some(zone) = fallback_zone.and_then(Self::wire_name)
            {
                let mut time = time.clone();
                time.insert("timeZone".to_string(), Value::String(zone));
                json.insert(key.to_string(), Value::Object(time));
            }
        }
        if patch.recurrence == FieldUpdate::Keep {
            json.insert("recurrence".to_string(), Self::lines_value(recurrence));
        }
        let mut needs_conference_version = changes.needs_conference_version;
        if patch.conference.is_none() && Self::has_meet_link(master) {
            json.insert(
                "conferenceData".to_string(),
                Value::Object(Self::conference_request_json()),
            );
            needs_conference_version = true;
        }
        Ok(Body {
            json,
            needs_conference_version,
        })
    }
}

/// Swift's `Int(String)`: an optional sign and decimal digits.
fn swift_int(text: &str) -> Option<i64> {
    text.parse::<i64>().ok()
}

/// `CharacterSet.whitespaces` (probed on macOS over every scalar): tab, space, no-break space, Ogham space mark, the
/// spaces U+2000 to U+200B, narrow no-break space, medium mathematical space and ideographic space. It does not
/// contain the line and paragraph separators, NEL, vertical tab or form feed, which `char::is_whitespace` does.
fn is_foundation_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{20}' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200B}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}
