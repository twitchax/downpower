//! The polite fetcher (DESIGN.md Decision 10). It sends one request per interval under a User-Agent
//! that names the project, and backs off on 429s, 5xx responses, network errors and truncated
//! bodies. A 403 stops the run, since it would mean the NRC's bot block is back, and that calls for
//! a person rather than a retry. A rerun resumes by skipping the pages an earlier run settled.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{Context as _, bail};
use chrono::{NaiveDate, Utc};
use reqwest::header::RETRY_AFTER;
use reqwest::{Response, StatusCode};
use tokio::time::{Instant, sleep, sleep_until};

use crate::Res;
use crate::nrc::{self, Report};
use crate::raw::{Hash, RawStore, Record, Series, Source};

/// The User-Agent the NRC email names (Decision 13), kept as written there rather than following
/// the crate version, so a release doesn't change the client nrc.gov was told to expect.
pub const USER_AGENT: &str = "downpower/0.1 (+https://github.com/twitchax/downpower)";

/// An HTTP client that sends [`USER_AGENT`], for every source.
///
/// # Errors
///
/// When the client cannot be built (e.g., no TLS roots).
pub fn client() -> Res<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(60))
        .build()
        .context("building the HTTP client")
}

/// The fastest the fetcher may go against nrc.gov: the rate the NRC email promises.
pub const MIN_INTERVAL: Duration = Duration::from_secs(5);

/// How the fetcher paces and retries.
#[derive(Debug, Clone)]
pub struct Config {
    /// The site root, with no trailing slash.
    pub base_url: String,
    /// The least time between the starts of two requests.
    pub interval: Duration,
    /// The wait before the first retry. Each later retry doubles it, up to `max_backoff`.
    pub backoff: Duration,
    pub max_backoff: Duration,
    /// Tries per page before the run fails.
    pub attempts: u32,
}

impl Config {
    /// nrc.gov at [`MIN_INTERVAL`], with a minute's backoff doubling to half an hour, and eight tries
    /// per page (about two hours of retrying before the run gives up).
    #[must_use]
    pub fn nrc() -> Self {
        Self {
            base_url: nrc::BASE_URL.to_owned(),
            interval: MIN_INTERVAL,
            backoff: Duration::from_mins(1),
            max_backoff: Duration::from_mins(30),
            attempts: 8,
        }
    }
}

/// What a run did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Summary {
    /// Pages stored.
    pub stored: usize,
    /// Pages fetched again that matched the newest stored copy, the CDN's beacon aside: recorded
    /// against that copy's blob, so the raw digest doesn't move.
    #[serde(default)]
    pub unchanged: usize,
    /// Dates with no page (a 404).
    pub missing: usize,
    /// Dates an earlier run settled.
    pub skipped: usize,
}

impl std::ops::AddAssign for Summary {
    fn add_assign(&mut self, more: Self) {
        self.stored += more.stored;
        self.unchanged += more.unchanged;
        self.missing += more.missing;
        self.skipped += more.skipped;
    }
}

/// How one page ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Stored,
    Unchanged,
    Missing,
}

/// How one request ended: the page's outcome, or a retry after at least the given wait.
enum Attempt {
    Done(Outcome),
    Retry(Option<Duration>),
}

/// Spaces the starts of requests at least `interval` apart.
#[derive(Debug)]
struct Pacer {
    interval: Duration,
    last: Option<Instant>,
}

impl Pacer {
    async fn wait(&mut self) {
        if let Some(last) = self.last {
            sleep_until(last + self.interval).await;
        }
        self.last = Some(Instant::now());
    }
}

/// Fetches pages into a [`RawStore`].
#[derive(Debug)]
pub struct Fetcher {
    client: reqwest::Client,
    config: Config,
    store: RawStore,
    pacer: Pacer,
}

impl Fetcher {
    /// A fetcher writing into `store`.
    ///
    /// # Errors
    ///
    /// When the HTTP client cannot be built (e.g., no TLS roots).
    pub fn new(config: Config, store: RawStore) -> Res<Self> {
        let client = client()?;
        let pacer = Pacer { interval: config.interval, last: None };
        Ok(Self { client, config, store, pacer })
    }

    /// Fetches every unsettled page of `series` dated `from..=to`, oldest first.
    ///
    /// # Errors
    ///
    /// On a 403, on any status other than 200, 404, 429 and 5xx, when a page fails every attempt, and
    /// when the raw store cannot be read or written.
    pub async fn run(&mut self, report: Report, from: NaiveDate, to: NaiveDate) -> Res<Summary> {
        let series = Series::from(report);
        let records = self.store.records()?;
        let settled: HashSet<NaiveDate> = records.iter().filter(|record| record.series == series && nrc::settles(record)).map(|record| record.date).collect();
        // The newest stored body per date, which a refetch is compared against.
        let mut newest: HashMap<NaiveDate, (Hash, Option<u64>)> = HashMap::new();
        for record in records.into_iter().filter(|record| record.series == series) {
            match record.sha256 {
                Some(hash) => newest.insert(record.date, (hash, record.len)),
                None => newest.remove(&record.date),
            };
        }
        let mut summary = Summary::default();
        // Both series have a page every day. Event Notification pages are filed by the day the
        // event happened, so a weekend page holds the weekend's events (PRD-0003.log.md#t-005).
        for date in from.iter_days().take_while(|date| *date <= to) {
            if settled.contains(&date) {
                summary.skipped += 1;
                continue;
            }
            let url = format!("{}{}", self.config.base_url, report.path(date));
            match self.fetch(series, date, &url, newest.get(&date)).await? {
                Outcome::Stored => summary.stored += 1,
                Outcome::Unchanged => summary.unchanged += 1,
                Outcome::Missing => summary.missing += 1,
            }
            if (summary.stored + summary.unchanged + summary.missing).is_multiple_of(100) {
                tracing::info!(?report, %date, summary.stored, summary.missing, summary.skipped, "progress");
            }
        }
        Ok(summary)
    }

    /// Fetches `path`, one file holding all of `series` (the scram dataset), and records it under
    /// `date`, the fetch date. A body matching the newest stored one is recorded against its blob,
    /// so a weekly refetch of an unchanged file stores nothing. It shares the pacing with the pages.
    ///
    /// # Errors
    ///
    /// As for [`Fetcher::run`].
    pub async fn file(&mut self, series: Series, path: &str, date: NaiveDate) -> Res<Summary> {
        let newest = self.store.latest(series)?.into_values().rev().find_map(|record| Some((record.sha256?, record.len)));
        self.one(series, path, date, newest).await
    }

    /// Fetches `path`, one file standing for `date` (a year of EIA-923), and records it under that
    /// date. A body matching the newest one stored for the date is recorded against its blob; a 404
    /// in between, such as a try at a folder the file has moved out of, doesn't count as newer.
    ///
    /// # Errors
    ///
    /// As for [`Fetcher::run`].
    pub async fn dated_file(&mut self, series: Series, path: &str, date: NaiveDate) -> Res<Summary> {
        let newest = self
            .store
            .records()?
            .into_iter()
            .rev()
            .filter(|record| record.series == series && record.date == date)
            .find_map(|record| Some((record.sha256?, record.len)));
        self.one(series, path, date, newest).await
    }

    async fn one(&mut self, series: Series, path: &str, date: NaiveDate, newest: Option<(Hash, Option<u64>)>) -> Res<Summary> {
        let url = format!("{}{path}", self.config.base_url);
        let mut summary = Summary::default();
        match self.fetch(series, date, &url, newest.as_ref()).await? {
            Outcome::Stored => summary.stored += 1,
            Outcome::Unchanged => summary.unchanged += 1,
            Outcome::Missing => summary.missing += 1,
        }
        Ok(summary)
    }

    async fn fetch(&mut self, series: Series, date: NaiveDate, url: &str, newest: Option<&(Hash, Option<u64>)>) -> Res<Outcome> {
        let mut backoff = self.config.backoff;
        for attempt in 1..=self.config.attempts {
            self.pacer.wait().await;
            match self.attempt(series, date, url, newest).await? {
                Attempt::Done(outcome) => return Ok(outcome),
                Attempt::Retry(retry_after) if attempt < self.config.attempts => {
                    let wait = retry_after.map_or(backoff, |asked| asked.max(backoff));
                    tracing::warn!(%url, attempt, wait_secs = wait.as_secs_f64(), "retrying");
                    sleep(wait).await;
                    backoff = backoff.saturating_mul(2).min(self.config.max_backoff);
                }
                Attempt::Retry(_) => {}
            }
        }
        bail!("{url} failed {} times in a row, so the run stops here", self.config.attempts)
    }

    async fn attempt(&self, series: Series, date: NaiveDate, url: &str, newest: Option<&(Hash, Option<u64>)>) -> Res<Attempt> {
        let fetched_at = Utc::now();
        let response = match self.client.get(url).send().await {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(%url, %error, "request failed");
                return Ok(Attempt::Retry(None));
            }
        };
        let status = response.status();
        let record = |sha256, len| Record {
            source: series.source(),
            series,
            date,
            url: url.to_owned(),
            status: status.as_u16(),
            captured_at: fetched_at,
            fetched_at,
            sha256,
            len,
        };
        match status {
            StatusCode::OK => {
                let body = match response.bytes().await {
                    Ok(body) if complete(series, &body) => body,
                    Ok(body) => {
                        tracing::warn!(%url, len = body.len(), "truncated body");
                        return Ok(Attempt::Retry(None));
                    }
                    Err(error) => {
                        tracing::warn!(%url, %error, "reading the body failed");
                        return Ok(Attempt::Retry(None));
                    }
                };
                // The fetch is always recorded, so the page can settle; an unchanged report points
                // at the blob it matches rather than storing the CDN's new beacon.
                if let Some((hash, len)) = newest
                    && nrc::same_page(&self.store.get(hash)?, &body)
                {
                    self.store.append(&record(Some(hash.clone()), *len))?;
                    tracing::info!(?series, %date, "unchanged");
                    return Ok(Attempt::Done(Outcome::Unchanged));
                }
                let hash = self.store.put(&body)?;
                self.store.append(&record(Some(hash), u64::try_from(body.len()).ok()))?;
                tracing::info!(?series, %date, len = body.len(), "stored");
                Ok(Attempt::Done(Outcome::Stored))
            }
            StatusCode::NOT_FOUND => {
                self.store.append(&record(None, None))?;
                tracing::info!(?series, %date, "no page");
                Ok(Attempt::Done(Outcome::Missing))
            }
            StatusCode::FORBIDDEN => match series.source() {
                Source::Nrc => bail!("{url} returned 403. The NRC's bot block may be back, so the run stops here (docs/research/data-sources.md, \"The access problem\")"),
                Source::Eia => bail!("{url} returned 403. eia.gov may be refusing automated requests, so the run stops here"),
            },
            StatusCode::TOO_MANY_REQUESTS => Ok(Attempt::Retry(retry_after(&response))),
            status if status.is_server_error() => Ok(Attempt::Retry(retry_after(&response))),
            status => bail!("{url} returned {status}"),
        }
    }
}

/// The server's `Retry-After`, when it is given in seconds.
fn retry_after(response: &Response) -> Option<Duration> {
    let seconds = response.headers().get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()?;
    Some(Duration::from_secs(seconds))
}

/// Whether a 200 body is whole. A connection cut mid-page still arrives as a 200.
fn complete(series: Series, body: &[u8]) -> bool {
    match series {
        Series::ScramDataset | Series::Eia923 => ends_its_zip(body),
        Series::PowerStatus | Series::EventNotifications | Series::NucStatus => looks_complete(body),
    }
}

/// Whether a workbook ends in its zip's end-of-central-directory record: the signature, 18 bytes,
/// and a comment of at most 64 KiB.
fn ends_its_zip(body: &[u8]) -> bool {
    body[body.len().saturating_sub(22 + usize::from(u16::MAX))..].windows(4).any(|window| window == b"PK\x05\x06")
}

/// Whether a page ends its document.
fn looks_complete(body: &[u8]) -> bool {
    body[body.len().saturating_sub(4096)..].windows(7).any(|window| window.eq_ignore_ascii_case(b"</html>"))
}

#[cfg(test)]
mod unit {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_user_agent_is_the_one_the_nrc_email_names() {
        assert_eq!(USER_AGENT, "downpower/0.1 (+https://github.com/twitchax/downpower)");
    }

    #[test]
    fn a_workbook_is_complete_only_when_it_ends_its_central_directory() {
        let mut zip = b"PK\x03\x04 the members PK\x01\x02 the directory ".to_vec();
        assert!(!ends_its_zip(&zip));
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&[0; 18]);
        assert!(ends_its_zip(&zip));
        assert!(!ends_its_zip(b""));
    }

    #[test]
    fn a_body_is_complete_only_when_it_closes_its_document() {
        assert!(looks_complete(b"<html><body></body></HTML>\n"));
        assert!(!looks_complete(b"<html><body><table><tr><td>Limerick 1"));
        assert!(!looks_complete(b""));
    }

    #[tokio::test(start_paused = true)]
    async fn the_pacer_spaces_request_starts_by_the_interval() {
        let mut pacer = Pacer {
            interval: Duration::from_secs(5),
            last: None,
        };
        let start = Instant::now();

        pacer.wait().await;
        let first = Instant::now();
        pacer.wait().await;
        let second = Instant::now();
        tokio::time::advance(Duration::from_secs(7)).await;
        pacer.wait().await;
        let third = Instant::now();

        assert_eq!(first - start, Duration::ZERO);
        assert_eq!(second - first, Duration::from_secs(5));
        // A request that comes late after a long gap goes right away.
        assert_eq!(third - second, Duration::from_secs(7));
    }
}
