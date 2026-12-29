//! CalDAV resource editing: applying a patch to a resource and moving a series' timing.

use calendar_core::Timestamp;
use calendar_core::all_day::{AllDay, CalendarDate};
use calendar_core::failure::Outcome;
use calendar_core::time::{Zone, add_seconds};
use calendar_core::write::event_draft::EventTiming;
use calendar_core::write::event_patch::{EventPatch, FieldUpdate};
use calendar_core::write::types::{EventField, EventRef, RecurrenceScope, WriteError};
use calendar_ical::{
    EventReader, EventResource, EventTimingInfo, EventWriter, ICalComponent, SeriesEditor,
};

use crate::source::CalDavCalendarSource;
use crate::source_write::unsupported;

/// Whole days from `a` to `b` (Foundation's `CalendarDate.days(to:)`).
fn days_between(a: &CalendarDate, b: &CalendarDate) -> i64 {
    fn days_from_civil(date: &CalendarDate) -> i64 {
        let (mut y, m, d) = (date.year, date.month, date.day);
        if m <= 2 {
            y -= 1;
        }
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }
    days_from_civil(b) - days_from_civil(a)
}

impl CalDavCalendarSource {
    /// Applies the patch in place and returns the occurrence to read back (`None`: the master or single event).
    pub(crate) fn edit(
        &self,
        resource: &mut EventResource,
        reference: &EventRef,
        patch: &EventPatch,
        scope: RecurrenceScope,
        is_occurrence: bool,
        calendar_zone: &Zone,
    ) -> Outcome<Option<Timestamp>> {
        let result = self.edit_inner(
            resource,
            reference,
            patch,
            scope,
            is_occurrence,
            calendar_zone,
        );
        // Swift's `defer`: the time zone of a new timing gets its `VTIMEZONE`.
        if let Some(timing) = &patch.timing
            && let Some(zone) = &timing.time_zone
        {
            resource.ensure_time_zones(
                std::slice::from_ref(zone),
                timing.start,
                add_seconds(timing.start, 20.0 * 366.0 * 86_400.0),
            );
        }
        result
    }

    fn edit_inner(
        &self,
        resource: &mut EventResource,
        reference: &EventRef,
        patch: &EventPatch,
        scope: RecurrenceScope,
        is_occurrence: bool,
        calendar_zone: &Zone,
    ) -> Outcome<Option<Timestamp>> {
        let stamp = (self.now)();
        let organizer = self.organizer_address();
        if !Self::is_recurring(resource) {
            // The id names an occurrence of a series that has since become a single event (as in `delete`).
            if is_occurrence && scope != RecurrenceScope::AllInSeries {
                return Err(WriteError::NotFound.into());
            }
            let mut master = resource.master().cloned().ok_or(WriteError::NotFound)?;
            EventWriter::apply(
                patch,
                &mut master,
                stamp,
                organizer.as_deref(),
                Some(calendar_zone),
            )?;
            resource.set_events(vec![master]);
            return Ok(None);
        }
        if scope != RecurrenceScope::AllInSeries && !is_occurrence {
            return Err(WriteError::Invalid(Self::SERIES_MESSAGE.to_string()).into());
        }
        let slot_of_ref = reference.original_start;
        if scope != RecurrenceScope::AllInSeries && slot_of_ref.is_none() {
            return Err(WriteError::Invalid(Self::SLOT_MESSAGE.to_string()).into());
        }
        if scope == RecurrenceScope::ThisInstance {
            let slot =
                slot_of_ref.ok_or_else(|| WriteError::Invalid(Self::SLOT_MESSAGE.to_string()))?;
            if patch.recurrence != FieldUpdate::Keep {
                return Err(unsupported(EventField::Recurrence));
            }
            let mut over = SeriesEditor::override_in(resource, slot, calendar_zone)
                .ok_or(WriteError::NotFound)?;
            EventWriter::apply(
                patch,
                &mut over,
                stamp,
                organizer.as_deref(),
                Some(calendar_zone),
            )?;
            SeriesEditor::set_override(over, slot, resource, calendar_zone);
            return Ok(Some(slot));
        }
        if resource.master().is_none() {
            // A resource of overrides only (an invite to single occurrences): there is no series to edit, so a
            // whole-series edit applies to each occurrence. One timing cannot describe several occurrences.
            if scope != RecurrenceScope::AllInSeries || patch.recurrence != FieldUpdate::Keep {
                return Err(unsupported(EventField::Recurrence));
            }
            if patch.timing.is_some() && resource.overrides().len() > 1 {
                return Err(unsupported(EventField::Timing));
            }
            let mut events: Vec<ICalComponent> =
                resource.overrides().into_iter().cloned().collect();
            for event in &mut events {
                EventWriter::apply(
                    patch,
                    event,
                    stamp,
                    organizer.as_deref(),
                    Some(calendar_zone),
                )?;
            }
            resource.set_events(events);
            return Ok(None);
        }
        // .allInSeries, or .thisAndFollowing at the first occurrence.
        let mut master = resource.master().cloned().ok_or(WriteError::NotFound)?;
        let timing = EventReader::timing_of(&master, &resource.resolver(), calendar_zone)
            .ok_or(WriteError::NotFound)?;
        let mut master_patch = patch.clone();
        let mut delta = 0.0;
        if let Some(wanted) = &patch.timing {
            // The caller moved one occurrence; the series moves by the same amount, which needs that occurrence's slot.
            let slot = slot_of_ref.ok_or_else(|| unsupported(EventField::Timing))?;
            let has_exceptions =
                !resource.overrides().is_empty() || master.property("EXDATE").is_some();
            if wanted.is_all_day != timing.is_all_day && has_exceptions {
                return Err(unsupported(EventField::Timing));
            }
            let (moved, shift) = Self::series_timing(&timing, slot, wanted, calendar_zone);
            master_patch.timing = Some(moved);
            delta = shift;
        }
        EventWriter::apply(
            &master_patch,
            &mut master,
            stamp,
            organizer.as_deref(),
            Some(calendar_zone),
        )?;
        let mut events = vec![master];
        events.extend(resource.overrides().into_iter().cloned());
        resource.set_events(events);
        if delta != 0.0 {
            SeriesEditor::shift(resource, delta, calendar_zone);
        }
        if patch.recurrence != FieldUpdate::Keep {
            SeriesEditor::prune_unmatched(resource, calendar_zone);
        }
        Ok(None)
    }

    /// The master's new timing when the occurrence at `slot` moves to `wanted`: the same shift (whole days for all-day)
    /// and `wanted`'s length and zone.
    pub(crate) fn series_timing(
        master: &EventTimingInfo,
        slot: Timestamp,
        wanted: &EventTiming,
        calendar_zone: &Zone,
    ) -> (EventTiming, f64) {
        if !wanted.is_all_day {
            let delta = calendar_core::time::seconds_between(slot, wanted.start);
            let start = add_seconds(master.start, delta);
            let length = calendar_core::time::seconds_between(wanted.start, wanted.end);
            return (
                EventTiming::new(
                    start,
                    add_seconds(start, length),
                    wanted.time_zone.clone(),
                    false,
                ),
                delta,
            );
        }
        let zone = wanted
            .time_zone
            .clone()
            .unwrap_or_else(|| calendar_zone.clone());
        let days = days_between(
            &AllDay::date_of(slot, &zone),
            &AllDay::date_of(wanted.start, &zone),
        );
        let length = days_between(
            &AllDay::date_of(wanted.start, &zone),
            &AllDay::date_of(wanted.end, &zone),
        );
        let first = AllDay::date_of(master.start, &zone).adding_days(days);
        let start = AllDay::start_of_day(&first, &zone).unwrap_or(master.start);
        let end = AllDay::start_of_day(&first.adding_days(length), &zone).unwrap_or(start);
        (
            EventTiming::new(start, end, Some(zone), true),
            days as f64 * 86_400.0,
        )
    }

}
