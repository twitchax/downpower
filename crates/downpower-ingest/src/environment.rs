//! The environment series a rebuild collects beside the monthly series (PRD-0009 T-002): each
//! unit's in-service days, capacity energy and losses to the counted causes, by month, with its
//! cooling from `catalog/cooling.csv`; and its full-power months against EIA-923, each with its
//! fuel cycle's winter (PRD-0010 T-004, Decision 54).

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Context as _;
use chrono::{Datelike as _, NaiveDate};

use downpower_core::environment::{self, Cause, DayLoss, FullPower, Series, UnitSeries};
use downpower_core::series::month_of;
use downpower_core::trends::Outage;

use crate::Res;
use crate::cooling::Cooling;
use crate::ledger::UnitDay;
use crate::shortfall::Eia923;
use crate::tags::Tags;
use crate::units::Units;

/// The series so far, fed one date's rows at a time.
#[derive(Debug)]
pub struct Collector {
    series: Series,
    /// Each docket's place in the series' units.
    rows: HashMap<String, usize>,
    /// Each unit's days at full power, by month, in the series' unit order.
    full_days: Vec<BTreeMap<NaiveDate, u8>>,
    /// The causes that book no lost output, which a unit at full electrical output carries.
    full_output: HashSet<String>,
}

impl Collector {
    /// A collector over every catalog unit, in docket order.
    ///
    /// # Errors
    ///
    /// When a unit has no cooling row.
    pub fn new(units: &Units, tags: &Tags, cooling: &Cooling) -> Res<Self> {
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
                    full_power: Vec::new(),
                    disagreements: Vec::new(),
                })
            })
            .collect::<Res<Vec<_>>>()?;
        all.sort_by(|a, b| a.docket.cmp(&b.docket));
        let rows = all.iter().enumerate().map(|(row, unit)| (unit.docket.clone(), row)).collect();
        Ok(Self {
            full_days: vec![BTreeMap::new(); all.len()],
            series: Series { units: all, ..Series::default() },
            rows,
            full_output: tags.causes().filter(|cause| !cause.lost_output).map(|cause| cause.name.clone()).collect(),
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
            if day.power >= 100 || day.cause.as_ref().is_some_and(|cause| self.full_output.contains(cause)) {
                *self.full_days[unit].entry(month_of(day.date)).or_default() += 1;
            }
        }
        Ok(())
    }

    /// The series, without the units that had no rows. Each unit's full-power months take their
    /// generation and temperatures from `eia923`, and their fuel cycle from its refueling
    /// `outages`.
    #[must_use]
    pub fn finish(mut self, outages: &[Outage], eia923: &Eia923) -> Series {
        let full_power: Vec<(Vec<FullPower>, Vec<u16>)> = self
            .series
            .units
            .iter()
            .zip(&self.full_days)
            .map(|(unit, full_days)| full_power(&self.series, unit, full_days, outages, eia923))
            .collect();
        for (unit, (full_power, disagreements)) in self.series.units.iter_mut().zip(full_power) {
            unit.full_power = full_power;
            unit.disagreements = disagreements;
        }
        self.series.units.retain(|unit| !unit.days.is_empty());
        self.series
    }
}

/// A unit's full-power months with generation: those whose every day is at full power, each
/// with its cycle, counted in the unit's refueling outages before it, and its winter output. A
/// month whose generation disagrees with its capacity goes to the second list instead.
fn full_power(series: &Series, unit: &UnitSeries, full_days: &BTreeMap<NaiveDate, u8>, outages: &[Outage], eia923: &Eia923) -> (Vec<FullPower>, Vec<u16>) {
    let starts: Vec<NaiveDate> = outages.iter().filter(|outage| outage.docket == unit.docket).map(|outage| outage.start).collect();
    let mut disagreements = Vec::new();
    let mut months = Vec::new();
    for (month, _) in full_days.iter().filter(|(month, days)| **days == month.num_days_in_month()) {
        let Some(eia) = eia923.month(&unit.docket, *month) else { continue };
        let (Some(index), Some(net_kwh)) = (series.index(*month), eia.net_kwh) else { continue };
        let capacity_kwh = unit.capacity_kwh.get(usize::from(index)).copied().unwrap_or(0);
        if !plausible(net_kwh, capacity_kwh) {
            disagreements.push(index);
            continue;
        }
        let Ok(cycle) = u16::try_from(starts.partition_point(|start| start < month)) else { continue };
        months.push(FullPower {
            month: index,
            cycle,
            net_kwh,
            winter_kwh: None,
            intake_f: eia.intake_f,
            discharge_f: eia.discharge_f,
        });
    }
    (with_winters(series, months), disagreements)
}

/// Whether a full-power month's generation is from half its net capacity energy to half again.
/// EIA-923 sometimes books a unit's month to its twin or to nothing at all, and the summer
/// shortfall never comes near half. A month without a capacity can't be checked, so it stands.
fn plausible(net_kwh: i64, capacity_kwh: u64) -> bool {
    let Ok(capacity_kwh) = i64::try_from(capacity_kwh) else { return false };
    capacity_kwh == 0 || (capacity_kwh <= net_kwh * 2 && net_kwh * 2 <= capacity_kwh * 3)
}

/// `months` with each one's winter output: its hours at its cycle's winter rate, the mean output
/// per hour over the cycle's December, January and February months.
fn with_winters(series: &Series, mut months: Vec<FullPower>) -> Vec<FullPower> {
    let date = |month: &FullPower| series.first.and_then(|first| first.checked_add_months(chrono::Months::new(u32::from(month.month))));
    let hours = |date: NaiveDate| i64::from(date.num_days_in_month()) * 24;
    // Each cycle's winter kWh and hours.
    let mut winters: BTreeMap<u16, (i64, i64)> = BTreeMap::new();
    for month in &months {
        if let Some(date) = date(month).filter(|date| matches!(date.month(), 12 | 1 | 2)) {
            let winter = winters.entry(month.cycle).or_default();
            winter.0 += month.net_kwh;
            winter.1 += hours(date);
        }
    }
    for month in &mut months {
        let (Some(date), Some((kwh, winter_hours))) = (date(month), winters.get(&month.cycle)) else {
            continue;
        };
        month.winter_kwh = Some((kwh * hours(date) + winter_hours / 2) / winter_hours);
    }
    months
}
