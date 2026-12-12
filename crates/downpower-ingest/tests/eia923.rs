//! EIA-923's annual zips (PRD-0010 T-001): Page 1's per-unit monthly net generation and Schedule
//! 8D's monthly cooling-water temperatures, in each layout from 2003 on, and fetching a year into
//! the raw store. The fixtures, and the script that writes them, are in `tests/fixtures/eia923`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderMap, StatusCode, Uri, header::USER_AGENT};
use axum::response::IntoResponse;
use chrono::{NaiveDate, Utc};
use pretty_assertions::assert_eq;

use downpower_ingest::eia923::{self, Cooling, Generation, Year};
use downpower_ingest::fetch::{self, Config, Fetcher, Summary};
use downpower_ingest::raw::{Hash, RawStore, Record, Series, Source};
use downpower_ingest::units::Units;

/// Every request the fake saw: the path and the User-Agent.
type Log = Arc<Mutex<Vec<(String, String)>>>;

/// Serves `files` by path on a loopback port, answering `otherwise` for any other path.
async fn fake(files: &[(&str, Vec<u8>)], otherwise: StatusCode) -> (String, Log) {
    let log: Log = Arc::default();
    let files: Arc<HashMap<String, Vec<u8>>> = Arc::new(files.iter().map(|(path, body)| ((*path).to_owned(), body.clone())).collect());
    let app = Router::new().fallback({
        let log = Arc::clone(&log);
        move |uri: Uri, headers: HeaderMap| {
            let agent = headers.get(USER_AGENT).and_then(|value| value.to_str().ok()).unwrap_or_default().to_owned();
            log.lock().unwrap().push((uri.path().to_owned(), agent));
            let body = files.get(uri.path()).cloned();
            async move { body.map_or_else(|| otherwise.into_response(), IntoResponse::into_response) }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, log)
}

fn config(base_url: String) -> Config {
    Config {
        base_url,
        interval: Duration::from_millis(1),
        backoff: Duration::from_millis(1),
        max_backoff: Duration::from_millis(1),
        attempts: 2,
    }
}

fn paths(log: &Log) -> Vec<String> {
    log.lock().unwrap().iter().map(|(path, _)| path.clone()).collect()
}

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/eia923/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn generation(plant: u32, unit: &str, net_mwh: [Option<f64>; 12]) -> Generation {
    Generation { plant, unit: unit.to_owned(), net_mwh }
}

fn months(values: [f64; 12]) -> [Option<f64>; 12] {
    values.map(Some)
}

fn cooling(plant: u32, system: &str, month: u32, temps: [Option<f64>; 4]) -> Cooling {
    let [intake_avg_f, intake_max_f, discharge_avg_f, discharge_max_f] = temps;
    Cooling {
        plant,
        system: system.to_owned(),
        month,
        intake_avg_f,
        intake_max_f,
        discharge_avg_f,
        discharge_max_f,
    }
}

#[test]
fn uat_eia923_parse_reads_the_906_920_layout_of_2003_without_schedule_8() {
    let year = eia923::parse(&fixture("f906920_2003.zip")).unwrap();

    // The coal row and plant 99999's state-level increment are dropped, float unit IDs read as text,
    // and unit 3's second row adds its June to the first's.
    assert_eq!(
        year.generation,
        [
            generation(
                46,
                "2",
                months([
                    801_234.0, 722_000.5, 790_000.0, 512_000.0, 0.0, -3_210.0, 640_000.0, 650_500.0, 700_000.0, 790_000.0, 780_000.0, 805_000.0
                ])
            ),
            generation(
                46,
                "3",
                months([
                    790_000.0, 790_000.0, 790_000.0, 790_000.0, 790_000.0, 791_234.0, 655_000.0, 641_000.0, 770_000.0, 770_000.0, 770_000.0, 770_000.0
                ])
            ),
        ]
    );
    assert_eq!(year.cooling, []);
}

#[test]
fn uat_eia923_parse_skips_the_annual_cooling_sheet_of_2008_and_2009() {
    let year = eia923::parse(&fixture("f923_2009.zip")).unwrap();

    // The generation workbook's extension is upper-case `.XLS` this year.
    assert_eq!(year.generation, [generation(46, "1", months([900_000.0; 12]))]);
    assert_eq!(year.cooling, [], "an annual Schedule 8D has no months to read");
}

#[test]
fn uat_eia923_parse_reads_the_2010_xls_layout_with_monthly_cooling() {
    let year = eia923::parse(&fixture("f923_2010.zip")).unwrap();

    assert_eq!(
        year.generation,
        [generation(
            46,
            "1",
            months([
                900_000.0, 820_000.0, 905_000.0, 870_000.0, 880_000.0, 760_000.0, 621_000.0, 459_000.0, 767_000.0, 890_000.0, 880_000.0, 905_000.0
            ])
        )]
    );
    // Plant 3 (Barry) burns coal, so its cooling system isn't kept.
    assert_eq!(
        year.cooling,
        [
            cooling(46, "SITE", 7, [Some(88.0), Some(92.0), Some(90.0), Some(91.0)]),
            cooling(46, "SITE", 8, [Some(89.0), Some(92.0), Some(89.0), Some(91.0)]),
        ]
    );
}

#[test]
fn uat_eia923_parse_reads_the_2011_xlsx_layout() {
    let year = eia923::parse(&fixture("f923_2011.zip")).unwrap();

    assert_eq!(
        year.generation,
        [generation(
            46,
            "2",
            months([
                900_001.0, 820_002.0, 905_003.0, 870_004.0, 880_005.0, 760_006.0, 700_007.0, 690_008.0, 767_009.0, 890_010.0, 880_011.0, 905_012.0
            ])
        )]
    );
    assert_eq!(year.cooling, [cooling(46, "SITE", 6, [Some(84.0), Some(88.0), Some(90.0), Some(90.0)])]);
}

#[test]
fn uat_eia923_parse_reads_the_2024_layout_with_blanks_and_without_puerto_rico() {
    let year = eia923::parse(&fixture("f923_2024.zip")).unwrap();

    // December is `.` (not yet reported), the gas row has unit `.`, and Puerto Rico's sheet is
    // ignored. A temperature of 0 °F is EIA's blank too.
    let mut bf3 = months([
        899_000.0, 385_000.0, 162_000.0, 904_000.0, 914_000.0, 834_000.0, 877_000.0, 875_000.0, 860_000.0, 669_000.0, 905_000.0, 0.0,
    ]);
    bf3[11] = None;
    assert_eq!(
        year.generation,
        [generation(46, "3", bf3), generation(869, "2", months([700_000.0; 12])), generation(6001, "1", months([600_000.0; 12]))]
    );
    assert_eq!(
        year.cooling,
        [
            cooling(46, "SITE", 7, [Some(87.0), Some(90.0), Some(89.0), Some(90.0)]),
            cooling(6001, "PLANT", 7, [None; 4]),
            cooling(869, "PLANT", 7, [Some(75.0), Some(81.0), Some(95.0), Some(99.0)]),
            cooling(869, "PLANT", 8, [None, None, Some(96.0), Some(99.0)]),
        ]
    );
}

#[test]
fn uat_eia923_parse_fails_on_a_zip_without_a_generation_workbook() {
    let error = eia923::parse(&fixture("../eia/nuc_status.txt")).unwrap_err();
    assert!(format!("{error:#}").contains("zip"), "{error:#}");
}

#[test]
fn uat_eia923_parse_check_names_units_the_catalog_lacks() {
    let units = Units::catalog().unwrap();
    eia923::parse(&fixture("f923_2024.zip")).unwrap().check(&units).unwrap();

    let year = Year {
        generation: vec![generation(46, "9", [None; 12])],
        cooling: Vec::new(),
    };
    let error = year.check(&units).unwrap_err();
    assert!(format!("{error:#}").contains("46 9"), "{error:#}");
}

#[test]
fn eia923_stored_takes_each_years_newest_body_past_a_later_404() {
    let tmp = tempfile::tempdir().unwrap();
    let raw = RawStore::open(tmp.path()).unwrap();
    let record = |series, year, body: Option<&[u8]>| Record {
        source: Source::Eia,
        series,
        date: eia923::date(year).unwrap(),
        url: String::new(),
        status: if body.is_some() { 200 } else { 404 },
        captured_at: Utc::now(),
        fetched_at: Utc::now(),
        sha256: body.map(|body| raw.put(body).unwrap()),
        len: body.map(|body| body.len() as u64),
    };
    for (series, year, body) in [
        (Series::Eia923, 2010, Some(b"old".as_slice())),
        (Series::Eia923, 2010, Some(b"new")),
        (Series::Eia923, 2010, None),
        (Series::Eia923, 2011, None),
        (Series::NucStatus, 2012, Some(b"other")),
    ] {
        raw.append(&record(series, year, body)).unwrap();
    }

    assert_eq!(eia923::stored(&raw).unwrap(), BTreeMap::from([(2010, Hash::of(b"new"))]));
}

const ARCHIVE_2010: &str = "/electricity/data/eia923/archive/xls/f923_2010.zip";

#[tokio::test]
async fn uat_eia923_fetch_a_recent_year_tries_xls_then_the_archive_and_stores_it_under_its_year() {
    let zip = fixture("f923_2010.zip");
    let (base, log) = fake(&[(ARCHIVE_2010, zip.clone())], StatusCode::NOT_FOUND).await;
    let tmp = tempfile::tempdir().unwrap();
    let store = RawStore::open(tmp.path()).unwrap();
    let mut fetcher = Fetcher::new(config(base), store.clone()).unwrap();

    // In 2011, EIA may not have archived 2010 yet, so `xls/` comes first.
    let summary = eia923::fetch(&mut fetcher, 2010, 2011).await.unwrap();

    assert_eq!(
        summary,
        Summary {
            stored: 1,
            missing: 1,
            ..Summary::default()
        }
    );
    assert_eq!(paths(&log), ["/electricity/data/eia923/xls/f923_2010.zip", ARCHIVE_2010]);
    assert!(log.lock().unwrap().iter().all(|(_, agent)| agent == fetch::USER_AGENT));
    let latest = store.latest(Series::Eia923).unwrap();
    let record = &latest[&day("2010-01-01")];
    assert_eq!((record.source, record.url.ends_with(ARCHIVE_2010)), (Source::Eia, true));
    assert_eq!(store.get(record.sha256.as_ref().unwrap()).unwrap(), zip);
}

#[tokio::test]
async fn uat_eia923_fetch_an_old_year_goes_to_the_archive_first_under_its_906_920_name() {
    let (base, log) = fake(&[("/electricity/data/eia923/archive/xls/f906920_2003.zip", fixture("f906920_2003.zip"))], StatusCode::NOT_FOUND).await;
    let tmp = tempfile::tempdir().unwrap();
    let mut fetcher = Fetcher::new(config(base), RawStore::open(tmp.path()).unwrap()).unwrap();

    let summary = eia923::fetch(&mut fetcher, 2003, 2026).await.unwrap();

    assert_eq!(summary, Summary { stored: 1, ..Summary::default() });
    assert_eq!(paths(&log), ["/electricity/data/eia923/archive/xls/f906920_2003.zip"]);
}

#[tokio::test]
async fn uat_eia923_fetch_an_unchanged_year_is_recorded_against_its_blob() {
    let (base, _log) = fake(&[(ARCHIVE_2010, fixture("f923_2010.zip"))], StatusCode::NOT_FOUND).await;
    let tmp = tempfile::tempdir().unwrap();
    let store = RawStore::open(tmp.path()).unwrap();
    let mut fetcher = Fetcher::new(config(base), store.clone()).unwrap();

    eia923::fetch(&mut fetcher, 2010, 2026).await.unwrap();
    let again = eia923::fetch(&mut fetcher, 2010, 2026).await.unwrap();

    assert_eq!(again, Summary { unchanged: 1, ..Summary::default() });
    let records = store.records().unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].sha256, records[1].sha256);
}

#[tokio::test]
async fn uat_eia923_fetch_stops_on_a_403() {
    let (base, log) = fake(&[], StatusCode::FORBIDDEN).await;
    let tmp = tempfile::tempdir().unwrap();
    let mut fetcher = Fetcher::new(config(base), RawStore::open(tmp.path()).unwrap()).unwrap();

    let error = eia923::fetch(&mut fetcher, 2010, 2026).await.unwrap_err();

    assert!(format!("{error:#}").contains("403"), "{error:#}");
    assert_eq!(paths(&log).len(), 1, "no fallback after a 403");
}
