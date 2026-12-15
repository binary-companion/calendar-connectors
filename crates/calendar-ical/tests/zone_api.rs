//! Pin the release-base iCalendar API shape with the new domain instant.

use calendar_core::model::CalendarEvent;
use calendar_core::recurrence::set::{CalendarSeries, RecurrenceSet};
use calendar_core::time::{DateInterval, Timestamp, Zone};
use calendar_core::write::types::WriteError;
use calendar_ical::{
    EventReadContext, EventReader, EventResource, EventTimingInfo, ICalComponent, ICalDateValue,
    ICalError, ICalParser, SeriesEditor, TimeZoneResolver, VTimeZoneWriter,
};

#[test]
fn zone_queries_and_resource_updates_do_not_return_bridge_errors() {
    let _: fn(&TimeZoneResolver, &str) -> Option<Zone> = TimeZoneResolver::zone_for;
    let _: fn(&TimeZoneResolver, &ICalDateValue, &Zone) -> Option<Timestamp> =
        TimeZoneResolver::date;
    let _: fn(&TimeZoneResolver, &ICalDateValue, &Zone) -> Zone = TimeZoneResolver::display_zone;
    let _: fn(&Zone, Timestamp, Timestamp) -> Option<ICalComponent> = VTimeZoneWriter::component;
    let _: fn(&mut EventResource, &[Zone], Timestamp, Timestamp) = EventResource::ensure_time_zones;
}

#[test]
fn event_reads_return_values_or_absence() {
    let _: fn(&EventResource, &DateInterval, &EventReadContext) -> Vec<CalendarEvent> =
        EventReader::events_in;
    let _: fn(&EventResource, &EventReadContext) -> Option<CalendarEvent> =
        EventReader::master_event_of;
    let _: fn(&EventResource, Timestamp, &EventReadContext) -> Option<CalendarEvent> =
        EventReader::occurrence_in;
    let _: fn(&EventResource, &EventReadContext) -> Option<CalendarSeries> = EventReader::series_of;
    let _: fn(&ICalComponent, &TimeZoneResolver, &Zone) -> Option<EventTimingInfo> =
        EventReader::timing_of;
    let _: fn(&ICalComponent, &TimeZoneResolver, &Zone) -> Option<Timestamp> =
        EventReader::recurrence_id_of;
    let _: fn(&ICalComponent, &Zone, bool, &TimeZoneResolver) -> Option<RecurrenceSet> =
        EventReader::recurrence_set_of;
}

#[test]
fn series_edits_keep_only_real_write_errors() {
    let _: fn(&EventResource, Timestamp, &Zone) -> Option<ICalComponent> =
        SeriesEditor::override_in;
    let _: fn(ICalComponent, Timestamp, &mut EventResource, &Zone) = SeriesEditor::set_override;
    let _: fn(&mut EventResource, f64, &Zone) = SeriesEditor::shift;
    let _: fn(&mut EventResource, &Zone) = SeriesEditor::prune_unmatched;
    let _: fn(Timestamp, &mut EventResource, &Zone) -> Result<(), WriteError> =
        SeriesEditor::exclude;
    let _split: Split = SeriesEditor::split;
}

type Split = fn(
    &EventResource,
    Timestamp,
    &str,
    &Zone,
    Timestamp,
) -> Result<(EventResource, EventResource), WriteError>;

#[test]
fn ical_error_only_reports_malformed_input() {
    let message = match ICalParser::parse_text("not a calendar") {
        Err(ICalError::Malformed(message)) => Some(message),
        Ok(_) => None,
    };
    assert!(message.is_some_and(|message| !message.is_empty()));
}
