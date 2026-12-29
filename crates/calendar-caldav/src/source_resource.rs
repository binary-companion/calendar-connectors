//! CalDAV resource I/O: fetching, conditional PUT and reading a written resource back.

use std::collections::BTreeMap;

use calendar_core::Timestamp;
use calendar_core::failure::Outcome;
use calendar_core::model::CalendarEvent;
use calendar_core::time::DateInterval;
use calendar_core::write::types::WriteError;
use calendar_ical::{EventReader, EventResource};

use crate::source::CalDavCalendarSource;
use crate::source_write::invalid;

pub(crate) struct FetchedResource {
    pub resource: EventResource,
    pub etag: String,
    pub url: calendar_core::url_string::UrlString,
    pub name: String,
}

pub(crate) enum PutOutcome {
    Stored {
        etag: String,
        resource: EventResource,
    },
    Stale,
}

impl CalDavCalendarSource {
    pub(crate) async fn fetch(&self, calendar_id: &str, name: &str) -> Outcome<FetchedResource> {
        let url = self.resource_url(calendar_id, name);
        let reply = self.client.send("GET", &url).await?;
        match reply.response.status {
            200 => {}
            404 | 410 => return Err(WriteError::NotFound.into()),
            403 => return Err(WriteError::Forbidden(None).into()),
            other => return Err(invalid(format!("GET answered {other}"))),
        }
        let etag = reply
            .response
            .header("ETag")
            .ok_or_else(|| invalid("the server sent no ETag"))?
            .to_string();
        let resource = EventResource::from_data(&reply.response.body)
            .map_err(|_| invalid("the event could not be read"))?;
        Ok(FetchedResource {
            resource,
            etag,
            url,
            name: name.to_string(),
        })
    }

    /// PUTs the whole resource; 412 is `Stale`. The ETag comes from the response, or from one GET when the server sends
    /// none (the returned resource is then the server's copy).
    pub(crate) async fn put(
        &self,
        resource: &EventResource,
        url: &calendar_core::url_string::UrlString,
        if_match: Option<&str>,
        if_none_match: bool,
    ) -> Outcome<PutOutcome> {
        let mut headers = BTreeMap::from([(
            "Content-Type".to_string(),
            "text/calendar; charset=utf-8".to_string(),
        )]);
        if let Some(if_match) = if_match {
            headers.insert("If-Match".to_string(), if_match.to_string());
        }
        if if_none_match {
            headers.insert("If-None-Match".to_string(), "*".to_string());
        }
        let reply = self
            .client
            .send_with("PUT", url, headers, Some(resource.serialized()))
            .await?;
        match reply.response.status {
            200 | 201 | 204 => {}
            412 => return Ok(PutOutcome::Stale),
            403 => return Err(WriteError::Forbidden(None).into()),
            404 | 410 => return Err(WriteError::NotFound.into()),
            other => return Err(invalid(format!("PUT answered {other}"))),
        }
        self.state.forget(url);
        if let Some(etag) = reply.response.header("ETag") {
            return Ok(PutOutcome::Stored {
                etag: etag.to_string(),
                resource: resource.clone(),
            });
        }
        let reread = self.client.send("GET", url).await?;
        let unreadable = || invalid("the stored event could not be read back");
        if reread.response.status != 200 {
            return Err(unreadable());
        }
        let etag = reread
            .response
            .header("ETag")
            .ok_or_else(unreadable)?
            .to_string();
        let copy = EventResource::from_data(&reread.response.body).map_err(|_| unreadable())?;
        Ok(PutOutcome::Stored {
            etag,
            resource: copy,
        })
    }

    /// The occurrence at `original_start`, or the master in its series form (a single event when it does not recur).
    pub(crate) async fn read_back(
        &self,
        resource: &EventResource,
        etag: &str,
        calendar_id: &str,
        name: &str,
        original_start: Option<Timestamp>,
    ) -> Outcome<CalendarEvent> {
        let zone = self.calendar_zone(calendar_id).await?;
        let context = self.context(calendar_id, &zone, name, Some(etag.to_string()));
        if let Some(original_start) = original_start
            && let Some(occurrence) = EventReader::occurrence_in(resource, original_start, &context)
        {
            return Ok(occurrence);
        }
        // A resource with overrides but no master (an invite to single occurrences) reads as its first override.
        let everything = DateInterval::new(Timestamp::MIN, Timestamp::MAX);
        EventReader::master_event_of(resource, &context)
            .or_else(|| {
                EventReader::events_in(resource, &everything, &context)
                    .into_iter()
                    .next()
            })
            .ok_or_else(|| WriteError::NotFound.into())
    }

}
