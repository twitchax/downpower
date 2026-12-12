//! The environment series a rebuild collects (PRD-0009 uat-003), through the ledger builder, over
//! four status pages from 2009-08-30, across a month's end.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use chrono::NaiveDate;
use pretty_assertions::assert_eq;

use downpower_core::cooling::{Group, WaterType};
use downpower_core::environment::{Cause, Cooling, Loss, Series};
use downpower_ingest::cooling::Cooling as Catalog;
use downpower_ingest::environment::Collector;
use downpower_ingest::events::EventSet;
use downpower_ingest::ledger::{Builder, Catalog as Ledger, UnitDay, Unknowns};
use downpower_ingest::shortfall::Eia923;
use downpower_ingest::status::{Detail, Row, StatusPage};

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

/// A unit's power and reason on one page.
type Line = (u8, Option<&'static str>);

/// Each unit's lines per day from 2009-08-30.
fn lines() -> Vec<(&'static str, [Line; 4])> {
    vec![
        // Heat, named; a day at power; refueling, which isn't counted; condenser inefficiency.
        (
            "Browns Ferry 3",
            [
                (80, Some("River water temperature limits")),
                (100, None),
                (0, Some("Refueling Outage")),
                (85, Some("Main condenser inefficiencies")),
            ],
        ),
        // Marine life, named; then a transition that inherits it, which only the attributed layer keeps.
        ("Crystal River 3", [(100, None), (90, Some("Jellyfish")), (95, Some("Increasing power")), (100, None)]),
    ]
}

fn page(date: usize) -> StatusPage {
    StatusPage::Report(
        lines()
            .into_iter()
            .map(|(unit, days)| {
                let (power, reason) = days[date];
                Row {
                    region: 2,
                    unit: unit.to_owned(),
                    power,
                    detail: Some(Detail {
                        down: None,
                        reason: reason.map(str::to_owned),
                        changed: false,
                        scrams: 0,
                    }),
                }
            })
            .collect(),
    )
}

/// Each page's rows, every one given a capacity of 1 MW and the energy it lost.
fn rows() -> Vec<Vec<UnitDay>> {
    let ledger = Ledger::embedded().unwrap();
    let events = EventSet::default();
    let mut builder = Builder::new(&ledger, None, &events, Unknowns::Fail);
    day("2009-08-30")
        .iter_days()
        .take(4)
        .enumerate()
        .map(|(index, date)| {
            let mut days = builder.day(date, Some(&page(index))).unwrap();
            for row in &mut days {
                row.capacity_kw = Some(1_000);
                row.lost_kwh = Some(u64::from(100 - row.power) * 240);
            }
            days
        })
        .collect()
}

fn collect(rows: &[Vec<UnitDay>]) -> Series {
    let ledger = Ledger::embedded().unwrap();
    let mut collector = Collector::new(&ledger.units, &ledger.tags, &Catalog::catalog(&ledger.units).unwrap()).unwrap();
    for days in rows {
        collector.push(days).unwrap();
    }
    collector.finish(&[], &Eia923::default())
}

const fn loss(month: u16, cause: Cause, attributed: u64, observed: u64) -> Loss {
    Loss { month, cause, attributed, observed }
}

#[test]
fn uat_environment_series_collect_books_each_units_months_and_counted_losses() {
    let series = collect(&rows());

    assert_eq!((series.first, series.last), (Some(day("2009-08-01")), Some(day("2009-09-02"))));
    // Only the units with rows, by docket: the catalog's other 105 have none.
    let units: Vec<(&str, &str)> = series.units.iter().map(|unit| (unit.docket.as_str(), unit.name.as_str())).collect();
    assert_eq!(units, [("05000296", "Browns Ferry 3"), ("05000302", "Crystal River 3")]);

    let browns_ferry = &series.units[0];
    assert_eq!(browns_ferry.cooling.group, Group::HelperTowers);
    assert_eq!(browns_ferry.cooling.types, "ON+OT");
    assert_eq!((browns_ferry.days.as_slice(), browns_ferry.capacity_kwh.as_slice()), ([2, 2].as_slice(), [48_000, 48_000].as_slice()));
    assert_eq!(browns_ferry.lost, [loss(0, Cause::Heat, 4_800, 4_800), loss(1, Cause::Condenser, 3_600, 3_600)]);

    let crystal_river = &series.units[1];
    assert_eq!(
        crystal_river.cooling,
        Cooling {
            group: Group::OnceThroughSea,
            types: "ON".to_owned(),
            water_type: WaterType::Saline,
            water_body: "Gulf of Mexico".to_owned(),
        }
    );
    assert_eq!(crystal_river.lost, [loss(0, Cause::MarineLife, 2_400, 2_400), loss(1, Cause::MarineLife, 1_200, 0)]);
}

#[test]
fn uat_environment_series_collect_fails_on_a_unit_outside_the_catalog() {
    let mut rows = rows();
    rows[1][0].docket = "05099999".to_owned();
    let ledger = Ledger::embedded().unwrap();
    let mut collector = Collector::new(&ledger.units, &ledger.tags, &Catalog::catalog(&ledger.units).unwrap()).unwrap();

    collector.push(&rows[0]).unwrap();
    let error = collector.push(&rows[1]).unwrap_err();

    assert!(format!("{error:#}").contains("05099999"), "{error:#}");
}
