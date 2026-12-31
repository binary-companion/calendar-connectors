//! Port of `GoogleCalendarSource+Sync.swift`: change detection by Google's sync tokens.

use async_trait::async_trait;
use calendar_core::connection::SyncStateStore;
use calendar_core::failure::Outcome;
use calendar_core::shared_connector_helpers::{PendingSyncState, detect_calendar_changes};
use calendar_core::source_types::{
    CalendarChange, CalendarSource, PollingCalendarSource, SourceError,
};
use serde::Deserialize;

use crate::api_client::{ApiResult, GoogleApiClient, GoogleApiError, GoogleError, query_item};
use crate::dtos::LenientItem;
use crate::source::GoogleCalendarSource;

impl GoogleCalendarSource {
    pub(crate) const CALENDAR_SET_SCOPE: &'static str = "_calendars";

    /// The outcome of one calendar's check: a calendar that was removed or is no longer readable counts as unchanged.
    fn skip_missing(result: ApiResult<bool>) -> Outcome<bool> {
        match result {
            Ok(changed) => Ok(changed),
            Err(GoogleError::Api(GoogleApiError::NotFound | GoogleApiError::Forbidden)) => {
                Ok(false)
            }
            Err(error) => Err(error.into_failure()),
        }
    }

    async fn check_calendar(&self, id: String, sync_state: &dyn SyncStateStore) -> ApiResult<bool> {
        let connection_id = &self.connection.connection_id;
        if let Some(token) = sync_state.token(connection_id, &id).await {
            return self.poll(&id, &token, sync_state).await;
        }
        self.bootstrap(&id, sync_state).await?;
        Ok(false)
    }

    /// Lists the whole calendar (no time window; Google forbids combining a sync token with one) only to obtain a
    /// token, which it stores and returns.
    async fn bootstrap(
        &self,
        calendar_id: &str,
        sync_state: &dyn SyncStateStore,
    ) -> ApiResult<String> {
        let mut token: Option<String> = None;
        self.api
            .pages::<SyncPageDTO, _, _>(
                &GoogleApiClient::calendar_path(calendar_id, "/events"),
                &[
                    query_item("showDeleted", "true"),
                    query_item("maxResults", "2500"),
                    query_item("fields", "nextPageToken,nextSyncToken"),
                ],
                |page| page.next_page_token.clone(),
                |page| {
                    if let Some(next) = &page.next_sync_token {
                        token = Some(next.clone());
                    }
                    Ok(())
                },
            )
            .await?;
        let Some(token) = token else {
            return Err(SourceError::InvalidResponse("no nextSyncToken".to_string()).into());
        };
        sync_state
            .set_token(Some(&token), &self.connection.connection_id, calendar_id)
            .await;
        Ok(token)
    }

    /// True when anything changed since `token`. Always walks to the final page, because only it carries the new token.
    async fn poll(
        &self,
        calendar_id: &str,
        token: &str,
        sync_state: &dyn SyncStateStore,
    ) -> ApiResult<bool> {
        let mut any_items = false;
        let mut new_token: Option<String> = None;
        let walked = self
            .api
            .pages::<SyncPageDTO, _, _>(
                &GoogleApiClient::calendar_path(calendar_id, "/events"),
                &[
                    query_item("syncToken", token),
                    query_item("showDeleted", "true"),
                    query_item("maxResults", "250"),
                    query_item("fields", "nextPageToken,nextSyncToken,items(id)"),
                ],
                |page| page.next_page_token.clone(),
                |page| {
                    if page.items.as_ref().is_some_and(|items| !items.is_empty()) {
                        any_items = true;
                    }
                    if let Some(next) = &page.next_sync_token {
                        new_token = Some(next.clone());
                    }
                    Ok(())
                },
            )
            .await;
        match walked {
            Ok(()) => {}
            Err(GoogleError::Api(GoogleApiError::Gone)) => {
                // The expired token stays until a new one replaces it: a bootstrap that is refused (and skipped) must
                // find it again next time, or the missed changes would never be reported.
                let reissued = self.bootstrap(calendar_id, sync_state).await?;
                // Some calendars (public holiday calendars) reject the token Google has just issued, so this happens
                // on every poll. The same token again stands for the same data, so only a different one (or a change
                // seen on an earlier page) is worth reporting.
                return Ok(any_items || reissued != token);
            }
            Err(error) => return Err(error),
        }
        let Some(new_token) = new_token else {
            return Err(SourceError::InvalidResponse("no nextSyncToken".to_string()).into());
        };
        sync_state
            .set_token(
                Some(&new_token),
                &self.connection.connection_id,
                calendar_id,
            )
            .await;
        Ok(any_items)
    }
}

/// Swift's private `SyncPageDTO`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncPageDTO {
    /// Items are only counted; an item that fails to parse is still a change.
    items: Option<Vec<LenientItem<SyncItem>>>,
    next_page_token: Option<String>,
    next_sync_token: Option<String>,
}

#[derive(Deserialize)]
struct SyncItem {
    #[serde(rename = "id")]
    _id: Option<String>,
}

#[async_trait]
impl PollingCalendarSource for GoogleCalendarSource {
    async fn check_for_changes(&self) -> Outcome<Option<CalendarChange>> {
        let _polling = self.polling.lock().await;
        let calendar_ids: Vec<String> = self
            .calendars()
            .await?
            .into_iter()
            .map(|calendar| calendar.id)
            .collect();
        let connection_id = self.connection.connection_id.clone();
        let pending = PendingSyncState::new(self.sync_state.as_ref());
        let sync_state: &dyn SyncStateStore = &pending;
        let change = detect_calendar_changes(
            &calendar_ids,
            Self::CALENDAR_SET_SCOPE,
            &connection_id,
            sync_state,
            |id| async move { Self::skip_missing(self.check_calendar(id, sync_state).await) },
        )
        .await?;
        // A change is delivered even when its position could not be stored: the next poll repeats it. Withholding it
        // would hide it for as long as the store cannot be written.
        match (change, pending.flush().await) {
            (None, Err(failure)) => Err(failure),
            (change, _) => Ok(change),
        }
    }
}
