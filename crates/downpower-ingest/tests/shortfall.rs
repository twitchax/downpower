//! The full-power shortfall's series (PRD-0010 uat-004, Decision 54): each unit's EIA-923 months,
//! read from the raw store, and the full-power months a rebuild collects, each against its fuel
//! cycle's winter.
//!
//! The collector runs through the ledger builder over a status page a day from 2009-12-01 to
//! 2010-08-31, for two units:
//!
//! - Browns Ferry 3 runs at full power from December to March (one February day at 98% reads
//!   "100% electrical capability"), loses a day to its condenser in April, refuels in May, and
//!   misses a page in July. EIA-923 has it making 1,000 MW in January and February and 990 in
//!   March, but nothing in December and half again its capacity in August.
//! - Browns Ferry 2 runs at 100% but for a heat derate in July, and has no EIA-923 rows.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::{Datelike as _, NaiveDate, Utc};
use pretty_assertions::assert_eq;

use downpower_core::environment::{self as series, Coverage, FullPower, Series};
use downpower_ingest::cooling::Cooling;
use downpower_ingest::eia923::{self, Generation, Year};
use downpower_ingest::environment::Collector;
use downpower_ingest::events::EventSet;
use downpower_ingest::ledger::{Builder, Catalog, UnitDay, Unknowns};
use downpower_ingest::raw::{RawStore, Record, Series as Raw, Source};
use downpower_ingest::shortfall::{Eia923, Month};
use downpower_ingest::status::{Detail, Row, StatusPage};
use downpower_ingest::trends;

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

const BF3: &str = "05000296";
const BF2: &str = "05000260";
const ROBINSON: &str = "05000261";

/// A unit's power and reason on one page; `None` leaves it off.
type Line = Option<(u8, Option<&'static str>)>;

fn browns_ferry_3(date: NaiveDate) -> Line {
    match (date.month(), date.day()) {
        (2, 10) => Some((98, Some("100% electrical capability"))),
        (4, 10) => Some((95, Some("Main condenser inefficiencies"))),
        (5, 3..=20) => Some((0, Some("Refueling Outage"))),
        (7, 4) => None,
        _ => Some((100, None)),
    }
}

fn browns_ferry_2(date: NaiveDate) -> (u8, Option<&'static str>) {
    match (date.month(), date.day()) {
        (7, 20) => (80, Some("River water temperature limits")),
        _ => (100, None),
    }
}

fn page(date: NaiveDate) -> StatusPage {
    let rows = [("Browns Ferry 3", browns_ferry_3(date)), ("Browns Ferry 2", Some(browns_ferry_2(date)))]
        .into_iter()
        .filter_map(|(unit, line)| {
            let (power, reason) = line?;
            Some(Row {
                region: 2,
                unit: unit.to_owned(),
                power,
                detail: Some(Detail {
                    down: None,
                    reason: reason.map(str::to_owned),
                    changed: false,
                    scrams: 0,
                }),
            })
        })
        .collect();
    StatusPage::Report(rows)
}

/// Each day's rows, every one given a capacity of 1 GW and the energy it lost.
fn rows(catalog: &Catalog) -> Vec<Vec<UnitDay>> {
    let events = EventSet::default();
    let mut builder = Builder::new(catalog, None, &events, Unknowns::Fail);
    day("2009-12-01")
        .iter_days()
        .take_while(|date| *date <= day("2010-08-31"))
        .map(|date| {
            let mut days = builder.day(date, Some(&page(date))).unwrap();
            for row in &mut days {
                row.capacity_kw = Some(1_000_000);
                row.lost_kwh = Some(u64::from(100 - row.power.min(100)) * 240_000);
            }
            days
        })
        .collect()
}

/// A year of Page 1 for Browns Ferry 3, in megawatt-hours.
fn generation(net_mwh: [Option<f64>; 12]) -> Generation {
    Generation { plant: 46, unit: "3".to_owned(), net_mwh }
}

/// Schedule 8D's month for Browns Ferry's one system.
fn site(month: u32, intake_avg_f: Option<f64>, discharge_avg_f: Option<f64>) -> eia923::Cooling {
    eia923::Cooling {
        plant: 46,
        system: "SITE".to_owned(),
        month,
        intake_avg_f,
        intake_max_f: None,
        discharge_avg_f,
        discharge_max_f: None,
    }
}

/// Browns Ferry 3's EIA-923 for 2009 and 2010.
fn eia923(catalog: &Catalog, cooling: &Cooling) -> Eia923 {
    let mut december = [None; 12];
    december[11] = Some(0.0);
    let year_2010 = Year {
        generation: vec![generation([
            Some(744_000.0),
            Some(672_000.0),
            Some(736_560.0),
            Some(700_000.0),
            Some(-3_000.0),
            Some(700_000.0),
            Some(690_000.0),
            Some(1_200_000.0),
            None,
            None,
            None,
            None,
        ])],
        cooling: vec![site(3, Some(60.0), Some(80.0)), site(6, Some(80.0), None)],
    };
    let mut eia923 = Eia923::default();
    eia923
        .add(
            2009,
            &Year {
                generation: vec![generation(december)],
                cooling: Vec::new(),
            },
            &catalog.units,
            cooling,
        )
        .unwrap();
    eia923.add(2010, &year_2010, &catalog.units, cooling).unwrap();
    eia923
}

/// The environment series over `rows`, against `eia923`.
fn collect(catalog: &Catalog, cooling: &Cooling, rows: &[Vec<UnitDay>], eia923: &Eia923) -> Series {
    let events = EventSet::default();
    let mut outages = trends::Collector::new(&events, &catalog.units);
    let mut collector = Collector::new(&catalog.units, &catalog.tags, cooling).unwrap();
    for days in rows {
        outages.push(days).unwrap();
        collector.push(days).unwrap();
    }
    collector.finish(&outages.finish().outages, eia923)
}

fn unit<'a>(series: &'a Series, docket: &str) -> &'a series::UnitSeries {
    series.units.iter().find(|unit| unit.docket == docket).unwrap()
}

const fn full(month: u16, cycle: u16, net_kwh: i64, winter_kwh: Option<i64>, intake_f: Option<f64>, discharge_f: Option<f64>) -> FullPower {
    FullPower {
        month,
        cycle,
        net_kwh,
        winter_kwh,
        intake_f,
        discharge_f,
    }
}

#[test]
fn uat_shortfall_series_counts_only_full_power_months_each_against_its_cycles_winter() {
    let catalog = Catalog::embedded().unwrap();
    let cooling = Cooling::catalog(&catalog.units).unwrap();
    let series = collect(&catalog, &cooling, &rows(&catalog), &eia923(&catalog, &cooling));

    assert_eq!(
        unit(&series, BF3).full_power,
        [
            // The winter: each month is its own cycle's rate, 1,000 MWh an hour. December is left
            // out of it.
            full(1, 0, 744_000_000, Some(744_000_000), None, None),
            full(2, 0, 672_000_000, Some(672_000_000), None, None),
            // March falls 1% short of its winter. April lost a day to the condenser, and May
            // refueled.
            full(3, 0, 736_560_000, Some(744_000_000), Some(60.0), Some(80.0)),
            // After the outage the cycle has no winter yet, so its months are excluded; July
            // missed a page.
            full(6, 1, 700_000_000, None, Some(80.0), None),
        ]
    );
    // EIA and the NRC disagree: no full-power month makes less than half its net capacity, or
    // more than half again.
    assert_eq!(unit(&series, BF3).disagreements, [0, 8]);
    assert_eq!(unit(&series, BF3).full_power[2].shortfall_kwh(), Some(7_440_000));
    // Full power all along but July, without EIA-923 rows: nothing to count.
    assert_eq!(unit(&series, BF2).full_power, []);
    assert_eq!(
        series::coverage(&series, None, None),
        Coverage {
            months: 3,
            excluded_months: 1,
            excluded_cycles: 1,
            disagreements: 2,
        }
    );
}

#[test]
fn uat_shortfall_series_never_changes_reported_power_reduction() {
    let catalog = Catalog::embedded().unwrap();
    let cooling = Cooling::catalog(&catalog.units).unwrap();
    let rows = rows(&catalog);

    let with = collect(&catalog, &cooling, &rows, &eia923(&catalog, &cooling));
    let mut without = collect(&catalog, &cooling, &rows, &Eia923::default());

    assert!(without.units.iter().all(|unit| unit.full_power.is_empty() && unit.disagreements.is_empty()));
    assert!(unit(&with, BF2).lost.iter().any(|loss| loss.attributed > 0), "the heat derate counts");
    for unit in &mut without.units {
        unit.full_power.clone_from(&self::unit(&with, &unit.docket).full_power);
        unit.disagreements.clone_from(&self::unit(&with, &unit.docket).disagreements);
    }
    assert_eq!(with, without);
}

#[test]
fn uat_shortfall_series_eia923_takes_catalog_units_and_averages_their_systems_temperatures() {
    let catalog = Catalog::embedded().unwrap();
    let cooling = Cooling::catalog(&catalog.units).unwrap();
    let system = |system: &str, month, intake_avg_f, discharge_avg_f| eia923::Cooling {
        plant: 3251,
        system: system.to_owned(),
        month,
        intake_avg_f,
        intake_max_f: Some(99.0),
        discharge_avg_f,
        discharge_max_f: Some(120.0),
    };
    let mut net_mwh = [None; 12];
    net_mwh[0] = Some(500_000.5);
    let year = Year {
        generation: vec![
            Generation {
                plant: 3251,
                unit: "2".to_owned(),
                net_mwh,
            },
            // Not a catalog unit: the fetch's check names these, and the rebuild passes them by.
            Generation {
                plant: 3251,
                unit: "9".to_owned(),
                net_mwh: [Some(1.0); 12],
            },
        ],
        // Robinson's two systems, `1` and `2`, and one that isn't its.
        cooling: vec![system("1", 7, Some(80.0), Some(100.0)), system("2", 7, Some(84.1), None), system("3", 7, Some(50.0), Some(60.0))],
    };

    let mut eia923 = Eia923::default();
    eia923.add(2015, &year, &catalog.units, &cooling).unwrap();

    assert_eq!(
        eia923.month(ROBINSON, day("2015-01-01")),
        Some(Month {
            net_kwh: Some(500_000_500),
            intake_f: None,
            discharge_f: None,
        })
    );
    assert_eq!(
        eia923.month(ROBINSON, day("2015-07-01")),
        Some(Month {
            net_kwh: None,
            intake_f: Some(82.1),
            discharge_f: Some(100.0),
        })
    );
    assert_eq!(eia923.month(ROBINSON, day("2015-02-01")), None);
    assert_eq!(eia923.month(BF3, day("2015-01-01")), None);
}

#[test]
fn uat_shortfall_series_eia923_reads_each_stored_year() {
    let catalog = Catalog::embedded().unwrap();
    let cooling = Cooling::catalog(&catalog.units).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let raw = RawStore::open(tmp.path()).unwrap();
    let zip = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/eia923/f923_2024.zip")).unwrap();
    raw.append(&Record {
        source: Source::Eia,
        series: Raw::Eia923,
        date: eia923::date(2024).unwrap(),
        url: String::new(),
        status: 200,
        captured_at: Utc::now(),
        fetched_at: Utc::now(),
        sha256: Some(raw.put(&zip).unwrap()),
        len: Some(zip.len() as u64),
    })
    .unwrap();

    let eia923 = Eia923::read(&raw, &catalog.units, &cooling).unwrap();

    // Browns Ferry 3 by its cooling ID; Dresden 2 by its plant's `PLANT` row; Farley 1's `PLANT`
    // row is blank.
    let at = |docket, date| eia923.month(docket, day(date)).unwrap();
    assert_eq!(at(BF3, "2024-01-01").net_kwh, Some(899_000_000));
    assert_eq!(eia923.month(BF3, day("2024-12-01")), None, "a blank month");
    assert_eq!((at(BF3, "2024-07-01").intake_f, at(BF3, "2024-07-01").discharge_f), (Some(87.0), Some(89.0)));
    assert_eq!(
        at("05000237", "2024-07-01"),
        Month {
            net_kwh: Some(700_000_000),
            intake_f: Some(75.0),
            discharge_f: Some(95.0),
        }
    );
    assert_eq!(
        at("05000348", "2024-07-01"),
        Month {
            net_kwh: Some(600_000_000),
            intake_f: None,
            discharge_f: None,
        }
    );
}

/// Stores `bytes` as EIA-923's 2024 zip.
fn store_2024(raw: &RawStore, bytes: &[u8]) {
    raw.append(&Record {
        source: Source::Eia,
        series: Raw::Eia923,
        date: eia923::date(2024).unwrap(),
        url: String::new(),
        status: 200,
        captured_at: Utc::now(),
        fetched_at: Utc::now(),
        sha256: Some(raw.put(bytes).unwrap()),
        len: Some(bytes.len() as u64),
    })
    .unwrap();
}

#[test]
fn eia923_a_year_parses_once_per_zip_for_the_life_of_the_process() {
    let catalog = Catalog::embedded().unwrap();
    let cooling = Cooling::catalog(&catalog.units).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let raw = RawStore::open(tmp.path()).unwrap();
    store_2024(&raw, &std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/eia923/f923_2024.zip")).unwrap());
    let first = Eia923::read(&raw, &catalog.units, &cooling).unwrap();
    std::fs::remove_dir_all(tmp.path().join("raw/blobs")).unwrap();
    std::fs::create_dir_all(tmp.path().join("raw/blobs")).unwrap();

    let again = Eia923::read(&raw, &catalog.units, &cooling).unwrap();

    assert_eq!(
        again.month(BF3, day("2024-01-01")),
        first.month(BF3, day("2024-01-01")),
        "the zip is gone, so the year came from its parse"
    );
    assert_eq!(again.month(BF3, day("2024-01-01")).unwrap().net_kwh, Some(899_000_000));
    store_2024(&raw, b"not a zip");
    assert!(Eia923::read(&raw, &catalog.units, &cooling).is_err(), "a year EIA re-issues parses again");
}
