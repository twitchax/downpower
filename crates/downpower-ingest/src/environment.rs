//! The environment series a rebuild collects beside the monthly series (PRD-0009 T-002): each
//! unit's in-service days, capacity energy and losses to the counted causes, by month, with its
//! cooling from `catalog/cooling.csv`.

use std::collections::HashMap;

use anyhow::Context as _;

use downpower_core::environment::{self, Cause, DayLoss, Series, UnitSeries};

use crate::Res;
use crate::cooling::Cooling;
use crate::ledger::UnitDay;
use crate::units::Units;

/// The series so far, fed one date's rows at a time.
#[derive(Debug)]
pub struct Collector {
    series: Series,
    /// Each docket's place in the series' units.
    rows: HashMap<String, usize>,
}

impl Collector {
    /// A collector over every catalog unit, in docket order.
    ///
    /// # Errors
    ///
    /// When a unit has no cooling row.
    pub fn new(units: &Units, cooling: &Cooling) -> Res<Self> {
        let mut all = units
            .all()
            .iter()
            .map(|unit| {
                let row = cooling.unit(unit.docket.as_str()).with_context(|| format!("{} has no cooling row", unit.name))?;
                Ok(UnitSeries {
                    docket: unit.docket.as_str().to_owned(),
                    name: unit.name.clone(),
                    cooling: environment::Cooling {
                        group: row.group,
                        types: row.types.iter().map(|kind| kind.code()).collect::<Vec<_>>().join("+"),
                        water_type: row.water_type,
                        water_body: row.water_body.clone(),
                    },
                    days: Vec::new(),
                    capacity_kwh: Vec::new(),
                    lost: Vec::new(),
                })
            })
            .collect::<Res<Vec<_>>>()?;
        all.sort_by(|a, b| a.docket.cmp(&b.docket));
        let rows = all.iter().enumerate().map(|(row, unit)| (unit.docket.clone(), row)).collect();
        Ok(Self {
            series: Series { units: all, ..Series::default() },
            rows,
        })
    }

    /// Takes one date's rows: each counts its capacity energy, and its lost output when attributed
    /// to a counted cause.
    ///
    /// # Errors
    ///
    /// When a row's unit isn't in the catalog, or the rows go back before the first month.
    pub fn push(&mut self, days: &[UnitDay]) -> Res<()> {
        for day in days {
            let unit = *self.rows.get(&day.docket).with_context(|| format!("no environment row for {}", day.docket))?;
            let loss = day.cause.as_deref().and_then(Cause::from_ledger).map(|cause| DayLoss {
                cause,
                kwh: day.lost_kwh.unwrap_or(0),
                observed: day.observed(),
            });
            self.series.add_day(unit, day.date, day.capacity_kw, loss)?;
        }
        Ok(())
    }

    /// The series, without the units that had no rows.
    #[must_use]
    pub fn finish(mut self) -> Series {
        self.series.units.retain(|unit| !unit.days.is_empty());
        self.series
    }
}
