//! The full-power shortfall's EIA-923 side (DESIGN.md Decisions 54 and 55, PRD-0010 T-004): each
//! catalog unit's monthly net generation and its cooling systems' monthly temperatures, read from
//! the newest stored copy of each year's zip.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::Context as _;
use chrono::NaiveDate;

use crate::cooling::Cooling;
use crate::eia923::{self, Year};
use crate::raw::{Hash, RawStore};
use crate::units::{EiaGenerator, Units};
use crate::{Res, Void};

/// Each stored year's parse, by its zip's hash, for the life of the process. Re-parsing all 24
/// years' workbooks took an update on Fly from about 25 s to 343 s (PRD-0010.log.md, T-006), and a
/// parse depends on nothing but the bytes and this binary: a re-issued year has a new hash, and a
/// deploy that changes the parser starts a new process with this empty.
static PARSED: LazyLock<Mutex<HashMap<Hash, Arc<Year>>>> = LazyLock::new(Mutex::default);

/// One unit's month of EIA-923.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Month {
    /// Page 1's net generation, in kWh.
    pub net_kwh: Option<i64>,
    /// Schedule 8D's average intake and discharge temperatures, in °F, averaged over the unit's
    /// systems that report one and rounded to a tenth.
    pub intake_f: Option<f64>,
    pub discharge_f: Option<f64>,
}

/// Each catalog unit's EIA-923 months.
#[derive(Debug, Default)]
pub struct Eia923 {
    /// By docket, then the month's first day.
    months: HashMap<String, BTreeMap<NaiveDate, Month>>,
}

impl Eia923 {
    /// Takes the newest stored copy of each year ([`eia923::stored`]). A zip this process hasn't
    /// parsed yet is parsed one at a time, so only one workbook is in memory; one it has comes
    /// from [`PARSED`].
    ///
    /// # Errors
    ///
    /// When the store can't be read, or a year's zip doesn't parse.
    pub fn read(raw: &RawStore, units: &Units, cooling: &Cooling) -> Res<Self> {
        let stored = eia923::stored(raw)?;
        let mut parsed = PARSED.lock().map_err(|_| anyhow::anyhow!("a parse of EIA-923 panicked"))?;
        parsed.retain(|hash, _| stored.values().any(|current| current == hash));
        let mut eia923 = Self::default();
        for (year, hash) in stored {
            let held = if let Some(held) = parsed.get(&hash) {
                Arc::clone(held)
            } else {
                let zip = raw.get(&hash).with_context(|| format!("reading EIA-923 {year}"))?;
                let fresh = Arc::new(eia923::parse(&zip).with_context(|| format!("parsing EIA-923 {year}"))?);
                parsed.insert(hash, Arc::clone(&fresh));
                fresh
            };
            eia923.add(year, &held, units, cooling)?;
        }
        Ok(eia923)
    }

    /// Takes one year: each catalog unit's net generation, and the temperatures of the Schedule
    /// 8D systems its cooling joins. Rows for units outside the catalog are passed by, since the
    /// fetch's check already names them (PRD-0010 T-002).
    ///
    /// # Errors
    ///
    /// When a unit has no cooling row.
    pub fn add(&mut self, year: i32, parsed: &Year, units: &Units, cooling: &Cooling) -> Void {
        for row in &parsed.generation {
            let generator = EiaGenerator {
                plant: row.plant,
                generator: row.unit.clone(),
            };
            let Some(unit) = units.by_eia(&generator) else { continue };
            for (month, mwh) in (1..).zip(row.net_mwh) {
                if let Some(mwh) = mwh {
                    self.month_mut(unit.docket.as_str(), year, month)?.net_kwh = Some(kwh(mwh));
                }
            }
        }
        if parsed.cooling.is_empty() {
            return Ok(());
        }
        for unit in units.all() {
            let docket = unit.docket.as_str();
            let (_, systems) = cooling
                .unit(docket)
                .with_context(|| format!("{} has no cooling row", unit.name))?
                .schedule_8d(unit.eia.plant, &parsed.cooling);
            for month in 1..=12 {
                let rows: Vec<&eia923::Cooling> = systems.iter().copied().filter(|row| row.month == month).collect();
                let intake_f = mean(rows.iter().filter_map(|row| row.intake_avg_f));
                let discharge_f = mean(rows.iter().filter_map(|row| row.discharge_avg_f));
                if intake_f.is_some() || discharge_f.is_some() {
                    let held = self.month_mut(docket, year, month)?;
                    held.intake_f = intake_f;
                    held.discharge_f = discharge_f;
                }
            }
        }
        Ok(())
    }

    /// The unit's month beginning on `month`, if EIA-923 says anything about it.
    #[must_use]
    pub fn month(&self, docket: &str, month: NaiveDate) -> Option<Month> {
        self.months.get(docket)?.get(&month).copied()
    }

    fn month_mut(&mut self, docket: &str, year: i32, month: u32) -> Res<&mut Month> {
        let first = NaiveDate::from_ymd_opt(year, month, 1).with_context(|| format!("{year}-{month} is not a month"))?;
        Ok(self.months.entry(docket.to_owned()).or_default().entry(first).or_default())
    }
}

/// `mwh` in whole kWh. EIA reports to the megawatt-hour, with the odd fraction.
#[allow(clippy::cast_possible_truncation, reason = "a unit's month is far inside i64 kWh")]
fn kwh(mwh: f64) -> i64 {
    (mwh * 1_000.0).round() as i64
}

/// The mean of `values`, to a tenth, or none of none.
fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0_u32), |(sum, count), value| (sum + value, count + 1));
    (count > 0).then(|| (sum / f64::from(count) * 10.0).round() / 10.0)
}
