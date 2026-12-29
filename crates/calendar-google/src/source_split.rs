//! Port of `GoogleCalendarSource+Split.swift`: the `.thisAndFollowing` split of a series.
//!
//! Swift runs the lookups and the restores of the split in unstructured tasks so they happen even for a cancelled
//! caller. A Rust caller cancels by dropping the future, after which nothing can run; the cancellation that can be
//! observed is the transport's `Failure::Cancelled`, which is handled like any other unclear failure.

use std::collections::{BTreeMap, BTreeSet};

use calendar_core::Timestamp;
use calendar_core::failure::Failure;
use calendar_core::model::{CalendarDescriptor, CalendarEvent};
use calendar_core::source_types::SourceError;
use calendar_core::time::{Zone, seconds_between};
use calendar_core::write::event_patch::{EventPatch, FieldUpdate};
use calendar_core::write::patch_merge::PatchMerge;
use calendar_core::write::types::{
    EventField, EventRef, NotifyPolicy, RecurrenceScope, WriteError,
};
use calendar_core::write::writable_source::WritableCalendarSource;
use serde::Deserialize;
use serde_json::Value;

use crate::api_client::{
    ApiResult, GoogleApiClient, GoogleApiError, GoogleError, GoogleRequestMode, query_item,
};
use crate::dtos::GoogleTimeDTO;
use crate::event_mapper::GoogleEventMapper;
use crate::source::GoogleCalendarSource;
use crate::source_write::{RawEvent, invalid};
use crate::write_mapper::{Body, GoogleWriteMapper, Json};

/// Why the master's original rule must be restored, and the `Partial` message if the restore also fails.
#[derive(Clone, Copy)]
enum RestoreReason {
    FailedInsert,
    UncertainTruncation,
}

impl RestoreReason {
    fn partial(self, cause: &GoogleError, restore_error: &GoogleError) -> Failure {
        let message = match self {
            RestoreReason::FailedInsert => format!(
                "the series was cut off before this occurrence but the new series could not be created ({cause}), and restoring the original rule failed ({restore_error})"
            ),
            RestoreReason::UncertainTruncation => format!(
                "cutting the series off before this occurrence failed with an unknown outcome ({cause}), and restoring the original rule failed ({restore_error}); check the calendar"
            ),
        };
        WriteError::Partial(message).into()
    }
}

/// Swift's `Lookup`.
enum Lookup {
    Found(Vec<u8>),
    /// Definitely not there (404, or already deleted).
    Absent,
    Failed(GoogleError),
}

/// Swift's private `InstancePage`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstancePage {
    items: Option<Vec<InstanceItem>>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstanceItem {
    original_start_time: Option<GoogleTimeDTO>,
}

impl GoogleCalendarSource {
    // MARK: Splitting a series

    /// Occurrences of the series that start before `split`, including individually deleted ones (they still count
    /// toward a `COUNT` rule).
    async fn prior_instances(
        &self,
        calendar_id: &str,
        master_id: &str,
        split: Timestamp,
        zone: &Zone,
    ) -> ApiResult<i64> {
        let mut count: i64 = 0;
        self.api
            .pages::<InstancePage, _, _>(
                &format!(
                    "{}/instances",
                    GoogleApiClient::event_path(calendar_id, master_id)
                ),
                &[
                    query_item("showDeleted", "true"),
                    query_item("maxResults", "250"),
                    query_item("fields", "nextPageToken,items(originalStartTime)"),
                ],
                |page| page.next_page_token.clone(),
                |page| {
                    for item in page.items.iter().flatten() {
                        if let Some(resolved) =
                            GoogleEventMapper::resolve(item.original_start_time.as_ref(), zone)
                            && resolved.date < split
                        {
                            count += 1;
                        }
                    }
                    Ok(())
                },
            )
            .await?;
        Ok(count)
    }

    async fn patch_recurrence(
        &self,
        calendar_id: &str,
        event_id: &str,
        lines: &[String],
        etag: Option<&str>,
        notify: NotifyPolicy,
    ) -> ApiResult<()> {
        let mut headers = BTreeMap::new();
        if let Some(etag) = etag {
            headers.insert("If-Match".to_string(), etag.to_string());
        }
        let body: Json = [(
            "recurrence".to_string(),
            Value::Array(lines.iter().cloned().map(Value::String).collect()),
        )]
        .into_iter()
        .collect();
        match self
            .api
            .send(
                "PATCH",
                &GoogleApiClient::event_path(calendar_id, event_id),
                &Self::query(notify, false, false),
                Some(GoogleWriteMapper::data(&body)?),
                &headers,
                GoogleRequestMode::Write,
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(GoogleError::Api(GoogleApiError::PreconditionFailed)) => {
                Err(WriteError::Conflict {
                    fields: BTreeSet::from([EventField::Recurrence]),
                }
                .into())
            }
            Err(error) => Err(error),
        }
    }

    /// Puts the master's original rule back after a failed insert or a truncation whose reply was lost. It is
    /// unconditional so it cannot lose to a concurrent edit of another field, and notifies with the caller's policy,
    /// like the truncation it reverses. If it fails too the result is `WriteError::Partial` with the message for the
    /// case that needed the restore.
    async fn restore_recurrence(
        &self,
        calendar_id: &str,
        master_id: &str,
        original: &[String],
        notify: NotifyPolicy,
        cause: &GoogleError,
        reason: RestoreReason,
    ) -> ApiResult<()> {
        match self
            .patch_recurrence(calendar_id, master_id, original, None, notify)
            .await
        {
            Ok(()) => Ok(()),
            Err(error) => Err(reason.partial(cause, &error).into()),
        }
    }

    /// Whether a failed insert may nevertheless have been applied: the reply was lost (a 5xx, a broken connection, a
    /// cancellation) rather than the request refused. A 409 (`GoogleApiError::Conflict`) counts too: the id is ours
    /// alone, so it can only mean an earlier attempt of this same POST went through.
    fn might_have_applied(error: &GoogleError) -> bool {
        match error {
            GoogleError::Api(api) => *api == GoogleApiError::Conflict,
            GoogleError::Other(Failure::Write(_)) => false,
            GoogleError::Other(Failure::Source(source)) => {
                matches!(source, SourceError::Server { .. } | SourceError::Network(_))
            }
            GoogleError::Other(Failure::Cancelled | Failure::Host(_)) => true,
        }
    }

    /// Looks an event up by id. The answer decides whether the master is restored. Only a definite "not there" is
    /// `Absent`; a lookup that itself fails says nothing.
    async fn look_up(&self, calendar_id: &str, event_id: &str) -> Lookup {
        match self.fetch_raw(calendar_id, event_id).await {
            Ok(raw) => Lookup::Found(raw.data),
            Err(GoogleError::Api(GoogleApiError::NotFound))
            | Err(GoogleError::Other(Failure::Write(WriteError::NotFound))) => Lookup::Absent,
            Err(error) => Lookup::Failed(error),
        }
    }

    /// The insert body for the new series. Everything that can fail without changing anything (the occurrence, the
    /// count of earlier occurrences, validating the patch) is done here, before the master is touched.
    #[allow(clippy::too_many_arguments)]
    async fn new_series_body(
        &self,
        reference: &EventRef,
        master_id: &str,
        master: &RawEvent,
        original: &[String],
        split: Timestamp,
        master_zone: &Zone,
        patch: &EventPatch,
        calendar: &CalendarDescriptor,
    ) -> ApiResult<Body> {
        let instance = self
            .fetch_raw(&reference.calendar_id, &reference.event_id)
            .await?;
        // The new series is built from the master and starts at the occurrence's original slot, so the occurrence's own
        // copy is read only to judge staleness like any other update.
        if let (Some(version), Some(etag)) = (&reference.version, instance.etag())
            && etag != version
        {
            let overlapping = PatchMerge::conflicts(patch, &self.mapped(&instance.data, calendar)?);
            if !overlapping.is_empty() {
                return Err(WriteError::Conflict {
                    fields: overlapping,
                }
                .into());
            }
        }
        let mut lines = GoogleWriteMapper::rrule_lines(original);
        if patch.recurrence == FieldUpdate::Keep {
            if let Some(total) = GoogleWriteMapper::count_in(original) {
                let prior = self
                    .prior_instances(
                        &reference.calendar_id,
                        master_id,
                        split,
                        &calendar.time_zone.clone().unwrap_or_else(Zone::utc),
                    )
                    .await?;
                if total - prior < 1 {
                    return Err(invalid("the series has no occurrences left to split off"));
                }
                lines = GoogleWriteMapper::replacing_count(&lines, total - prior);
            }
            lines.extend(GoogleWriteMapper::carried_over(
                original,
                split,
                master_zone,
            ));
        }
        let zone_name = master
            .json
            .get("start")
            .and_then(|start| start.get("timeZone"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let fallback = zone_name
            .or_else(|| {
                calendar
                    .time_zone
                    .as_ref()
                    .map(|z| z.identifier().to_string())
            })
            .unwrap_or_else(|| "UTC".to_string());
        Ok(GoogleWriteMapper::new_series_body(
            &master.json,
            split,
            patch,
            lines,
            Some(&fallback),
        )?)
    }

    /// `ThisAndFollowing`: cut the master's rule just before the occurrence. Delete (`patch == None`) stops there and
    /// returns `None`. Update also inserts a new series from the occurrence with the patch applied. Splitting at the
    /// first occurrence is the same as `AllInSeries`. The truncation and the insert both carry the caller's policy (so
    /// on update guests may get two messages; external guests would otherwise keep the old series running), and so
    /// does a restore of the master's rule, so guests told about the cut hear about its reversal. Pass `None` for
    /// silence.
    ///
    /// Failure handling for update: everything that can fail without changing anything happens before the
    /// truncation. The insert carries an id we chose, so if its reply is lost we can look the event up instead of
    /// guessing. If the insert fails, the master's original rule is restored, and if restoring fails too the result is
    /// `WriteError::Partial`. Once the insert has succeeded it is never undone, even if its reply cannot be read.
    pub(crate) async fn split_series(
        &self,
        reference: &EventRef,
        calendar: &CalendarDescriptor,
        patch: Option<&EventPatch>,
        notify: NotifyPolicy,
    ) -> ApiResult<Option<CalendarEvent>> {
        let (Some(master_id), Some(split)) = (reference.series_id(), reference.original_start)
        else {
            return Err(invalid(
                "this and following needs the occurrence's original start",
            ));
        };
        let master = self.fetch_raw(&reference.calendar_id, master_id).await?;
        let first = Self::start_of(&master, calendar)?;
        if seconds_between(split, first.date).abs() < 1.0 {
            if let Some(patch) = patch {
                return Ok(Some(
                    self.update(reference, patch, RecurrenceScope::AllInSeries, notify)
                        .await?,
                ));
            }
            self.delete(reference, RecurrenceScope::AllInSeries, notify)
                .await?;
            return Ok(None);
        }
        let original = master.recurrence();
        if GoogleWriteMapper::rrule_lines(&original).is_empty() {
            return Err(invalid("the series has no recurrence rule"));
        }
        let master_zone = first
            .zone
            .clone()
            .or_else(|| calendar.time_zone.clone())
            .unwrap_or_else(Zone::utc);
        let truncated =
            GoogleWriteMapper::truncated(&original, split, first.is_all_day, Some(&master_zone));

        let mut new_series: Option<Body> = None;
        if let Some(patch) = patch {
            new_series = Some(
                self.new_series_body(
                    reference,
                    master_id,
                    &master,
                    &original,
                    split,
                    &master_zone,
                    patch,
                    calendar,
                )
                .await?,
            );
        }
        if let Err(error) = self
            .patch_recurrence(
                &reference.calendar_id,
                master_id,
                &truncated,
                master.etag(),
                notify,
            )
            .await
        {
            // A delete stops here and repeating the truncation is harmless. An update goes on to insert, so a
            // truncation whose reply was lost (it may have been applied) must not stay half done: it also moved the
            // master's EXDATE and RDATE values, which a retry would then lose. Put the original rule back, so the
            // caller may retry, and report the original error. Definite failures (a 412, a 400, a 403, ...) changed
            // nothing and are not restored.
            if new_series.is_some() && Self::might_have_applied(&error) {
                self.restore_recurrence(
                    &reference.calendar_id,
                    master_id,
                    &original,
                    notify,
                    &error,
                    RestoreReason::UncertainTruncation,
                )
                .await?;
            }
            return Err(error);
        }
        let Some(new_series) = new_series else {
            return Ok(None);
        };

        let mut json = new_series.json.clone();
        // base32hex: 0-9 a-v
        let new_id = uuid::Uuid::new_v4().simple().to_string().to_lowercase();
        json.insert("id".to_string(), Value::String(new_id.clone()));
        // Without this Google drops the attachments the master carries (the live smoke test must confirm both this and
        // the Meet re-request's `conferenceDataVersion`).
        let insert_query = Self::query(
            notify,
            new_series.needs_conference_version,
            json.contains_key("attachments"),
        );
        let created = match self
            .api
            .send(
                "POST",
                &GoogleApiClient::calendar_path(&reference.calendar_id, "/events"),
                &insert_query,
                Some(GoogleWriteMapper::data(&json)?),
                &BTreeMap::new(),
                GoogleRequestMode::Write,
            )
            .await
        {
            Ok(data) => data,
            Err(error) => {
                if Self::might_have_applied(&error) {
                    match self.look_up(&reference.calendar_id, &new_id).await {
                        Lookup::Found(data) => return Ok(Some(self.mapped(&data, calendar)?)),
                        Lookup::Failed(lookup_error) => {
                            // Neither restoring (would duplicate the series if the insert applied) nor leaving it is
                            // safe to do blindly.
                            return Err(WriteError::Partial(format!(
                                "the series was cut off before this occurrence and the outcome of creating the new series is unknown (insert: {error}; lookup: {lookup_error}); check the calendar"
                            ))
                            .into());
                        }
                        Lookup::Absent => {}
                    }
                }
                self.restore_recurrence(
                    &reference.calendar_id,
                    master_id,
                    &original,
                    notify,
                    &error,
                    RestoreReason::FailedInsert,
                )
                .await?;
                return Err(error);
            }
        };
        match self.mapped(&created, calendar) {
            Ok(event) => Ok(Some(event)),
            Err(error) => {
                // The insert applied; never undo it. If the reply cannot be read, try the copy stored under our id.
                if let Lookup::Found(data) = self.look_up(&reference.calendar_id, &new_id).await
                    && let Ok(event) = self.mapped(&data, calendar)
                {
                    return Ok(Some(event));
                }
                Err(error.into())
            }
        }
    }

}
