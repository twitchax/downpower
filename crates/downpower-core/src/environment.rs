//! Environmental losses by cooling group (DESIGN.md Decision 51, PRD-0009): the series a rebuild
//! collects for `/environment` (each unit's monthly exposure and its losses to the five counted
//! causes, in both layers, and its full-power months against EIA-923 for the shortfall, Decision
//! 54) and the pure functions the view draws from it.

use std::collections::BTreeSet;
use std::ops::{AddAssign, Range};

use anyhow::Context as _;
use chrono::{Datelike as _, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::barcode::Layer;
use crate::cooling::{Group, WaterType};
use crate::series::{month_of, month_range, months_between, partial, percent};

/// A cause the page counts: the Environmental family's four, and the Equipment family's condenser
/// inefficiency, which Decision 17 kept apart for the heat analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    Heat,
    Weather,
    MarineLife,
    /// "Environmental Conditions", which never says which (Decision 20).
    Unspecified,
    /// Main condenser inefficiencies, in the Equipment family.
    Condenser,
}

impl Cause {
    pub const ALL: [Self; 5] = [Self::Heat, Self::Weather, Self::MarineLife, Self::Unspecified, Self::Condenser];

    /// The cause's slot in a per-cause array, in [`Cause::ALL`]'s order.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Heat => "Heat",
            Self::Weather => "Weather",
            Self::MarineLife => "Marine life",
            Self::Unspecified => "Unspecified",
            Self::Condenser => "Condenser inefficiency",
        }
    }

    /// The name in URLs.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Heat => "heat",
            Self::Weather => "weather",
            Self::MarineLife => "marine_life",
            Self::Unspecified => "unspecified",
            Self::Condenser => "condenser",
        }
    }

    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|cause| cause.slug() == slug)
    }

    /// The fine cause in `catalog/tags.toml`.
    #[must_use]
    pub const fn ledger(self) -> &'static str {
        match self {
            Self::Heat => "heat",
            Self::Weather => "weather",
            Self::MarineLife => "marine_life",
            Self::Unspecified => "environmental_unspecified",
            Self::Condenser => "main_condenser_inefficiencies",
        }
    }

    /// The counted cause a ledger row's fine cause is, if any.
    #[must_use]
    pub fn from_ledger(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|cause| cause.ledger() == name)
    }
}

/// A set of counted causes, one bit each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Causes(u8);

impl Causes {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(0b1_1111);
    /// The Environmental family's four: condenser inefficiency is added by hand.
    pub const DEFAULT: Self = Self(0b0_1111);

    #[must_use]
    pub const fn contains(self, cause: Cause) -> bool {
        self.0 & (1 << cause.index()) != 0
    }

    #[must_use]
    pub const fn with(self, cause: Cause) -> Self {
        Self(self.0 | (1 << cause.index()))
    }

    /// The set with `cause` flipped.
    #[must_use]
    pub const fn toggled(self, cause: Cause) -> Self {
        Self(self.0 ^ (1 << cause.index()))
    }

    /// The members, in [`Cause::ALL`]'s order.
    pub fn iter(self) -> impl Iterator<Item = Cause> {
        Cause::ALL.into_iter().filter(move |cause| self.contains(*cause))
    }

    /// Comma-separated slugs, as a URL carries the set.
    #[must_use]
    pub fn to_param(self) -> String {
        self.iter().map(Cause::slug).collect::<Vec<_>>().join(",")
    }

    /// The set a URL parameter names. Unknown slugs are dropped, so an old link still opens.
    #[must_use]
    pub fn from_param(param: &str) -> Self {
        param.split(',').filter_map(|slug| Cause::from_slug(slug.trim())).fold(Self::NONE, Self::with)
    }
}

/// A unit's cooling, as the page shows it (`catalog/cooling.csv`, Decisions 48 to 50).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cooling {
    pub group: Group,
    /// EIA's cooling-type codes, joined by `+`.
    pub types: String,
    pub water_type: WaterType,
    pub water_body: String,
}

/// A unit's loss to one cause in one month, in each layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loss {
    /// The month, as an index from [`Series::first`].
    pub month: u16,
    pub cause: Cause,
    pub attributed: u64,
    pub observed: u64,
}

impl Loss {
    #[must_use]
    pub const fn kwh(&self, layer: Layer) -> u64 {
        match layer {
            Layer::Attributed => self.attributed,
            Layer::Observed => self.observed,
        }
    }
}

/// A unit's full-power month with EIA-923 generation (Decision 54): every day of it in the ledger
/// at 100% or at full electrical output.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FullPower {
    /// The month, as an index from [`Series::first`].
    pub month: u16,
    /// The unit's fuel cycle: how many of its refueling outages began before the month.
    pub cycle: u16,
    /// EIA-923's net generation, in kWh.
    pub net_kwh: i64,
    /// The month's hours at its cycle's winter rate, in kWh: `None` when no December, January or
    /// February of the cycle is a full-power month with generation, which excludes the month.
    pub winter_kwh: Option<i64>,
    /// Schedule 8D's average intake and discharge temperatures over the unit's cooling systems, in
    /// °F, from 2010.
    pub intake_f: Option<f64>,
    pub discharge_f: Option<f64>,
}

impl FullPower {
    /// The output below the winter rate, in kWh: negative when the month beats its winter, `None`
    /// when the month is excluded.
    #[must_use]
    pub fn shortfall_kwh(&self) -> Option<i64> {
        self.winter_kwh.map(|winter| winter - self.net_kwh)
    }

    /// The month's shortfall as one month of a sum, `None` when the month is excluded.
    #[must_use]
    pub fn shortfall(&self) -> Option<Shortfall> {
        Some(Shortfall {
            kwh: self.shortfall_kwh()?,
            winter_kwh: self.winter_kwh?,
            months: 1,
        })
    }
}

/// The full-power shortfall summed over some unit-months (Decision 54).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shortfall {
    /// Output below the winter rate, in kWh.
    pub kwh: i64,
    /// What the months would have made at their winter rate, in kWh.
    pub winter_kwh: i64,
    pub months: u32,
}

impl Shortfall {
    /// The shortfall as a percentage of winter output, none without months.
    #[must_use]
    #[allow(clippy::cast_precision_loss, reason = "kWh totals far below 2^52")]
    pub fn percent(&self) -> Option<f64> {
        (self.winter_kwh > 0).then(|| self.kwh as f64 / self.winter_kwh as f64 * 100.0)
    }
}

impl AddAssign for Shortfall {
    fn add_assign(&mut self, other: Self) {
        self.kwh += other.kwh;
        self.winter_kwh += other.winter_kwh;
        self.months += other.months;
    }
}

/// One unit's months.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitSeries {
    pub docket: String,
    pub name: String,
    pub cooling: Cooling,
    /// In-service days per month from [`Series::first`]: the ledger's rows.
    pub days: Vec<u8>,
    /// Net capacity energy per month, in kWh.
    pub capacity_kwh: Vec<u64>,
    /// Its losses to the counted causes, by month, then cause.
    pub lost: Vec<Loss>,
    /// Its full-power months with generation, by month. Kept apart from `lost`, which is reported
    /// power reduction and never includes the shortfall (Decisions 22 and 54). Absent from a build
    /// stored before PRD-0010.
    #[serde(default)]
    pub full_power: Vec<FullPower>,
    /// Full-power months whose generation EIA-923 puts below half the month's net capacity
    /// energy or above half again, which no unit the NRC reads at full power makes: left out of
    /// `full_power` and every winter, and counted.
    #[serde(default)]
    pub disagreements: Vec<u16>,
}

impl UnitSeries {
    /// The unit's full-power months in `range` that have a winter, each with its shortfall.
    fn shortfalls(&self, range: Range<usize>) -> impl Iterator<Item = (&FullPower, Shortfall)> {
        self.full_power
            .iter()
            .filter(move |month| range.contains(&usize::from(month.month)))
            .filter_map(|month| Some((month, month.shortfall()?)))
    }

    /// The unit's capacity and losses in each month of `range`, in `layer`.
    fn months(&self, range: Range<usize>, layer: Layer) -> impl Iterator<Item = (usize, Share)> + '_ {
        let start = range.start;
        let mut lost = self.lost.iter().skip_while(move |loss| usize::from(loss.month) < start).peekable();
        range.map(move |index| {
            let mut share = Share {
                capacity_kwh: self.capacity_kwh.get(index).copied().unwrap_or(0),
                lost_kwh: [0; 5],
            };
            while let Some(loss) = lost.next_if(|loss| usize::from(loss.month) == index) {
                share.lost_kwh[loss.cause.index()] += loss.kwh(layer);
            }
            (index, share)
        })
    }
}

/// A day's lost output to a counted cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayLoss {
    pub cause: Cause,
    pub kwh: u64,
    /// Whether the observed layer keeps the day's cause: the day's own reason names it.
    pub observed: bool,
}

/// A build's environment series, as `/api/environment` serves it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Series {
    /// The first day of the first month; `None` while empty.
    pub first: Option<NaiveDate>,
    /// The last day with rows.
    pub last: Option<NaiveDate>,
    /// Every catalog unit with rows, by docket.
    pub units: Vec<UnitSeries>,
}

impl Series {
    /// Counts one in-service day of `units[unit]`: its capacity energy, and its loss if it has one.
    ///
    /// # Errors
    ///
    /// When `unit` is out of range, or `date` falls before the first month added.
    pub fn add_day(&mut self, unit: usize, date: NaiveDate, capacity_kw: Option<u32>, loss: Option<DayLoss>) -> crate::Res<()> {
        let count = self.units.len();
        let row = self.units.get_mut(unit).with_context(|| format!("unit {unit} of {count}"))?;
        let first = *self.first.get_or_insert(month_of(date));
        let month = u16::try_from(months_between(first, date)).with_context(|| format!("{date} is before the environment series' first month, {first}"))?;
        let index = usize::from(month);
        if row.days.len() <= index {
            row.days.resize(index + 1, 0);
            row.capacity_kwh.resize(index + 1, 0);
        }
        row.days[index] += 1;
        row.capacity_kwh[index] += capacity_kw.map_or(0, |kw| u64::from(kw) * 24);
        if let Some(loss) = loss.filter(|loss| loss.kwh > 0) {
            let observed = if loss.observed { loss.kwh } else { 0 };
            match row.lost.binary_search_by_key(&(month, loss.cause), |held| (held.month, held.cause)) {
                Ok(at) => {
                    row.lost[at].attributed += loss.kwh;
                    row.lost[at].observed += observed;
                }
                Err(at) => row.lost.insert(
                    at,
                    Loss {
                        month,
                        cause: loss.cause,
                        attributed: loss.kwh,
                        observed,
                    },
                ),
            }
        }
        self.last = self.last.max(Some(date));
        Ok(())
    }

    /// The months the series spans.
    fn count(&self) -> usize {
        match (self.first, self.last) {
            (Some(first), Some(last)) => usize::try_from(months_between(first, last) + 1).unwrap_or(0),
            _ => 0,
        }
    }

    /// The months whose first day falls from `from`'s month to `to`'s, as indexes.
    #[must_use]
    pub fn range(&self, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Range<usize> {
        month_range(self.first, self.count(), from, to)
    }

    /// The index of `date`'s month, `None` before the first.
    #[must_use]
    pub fn index(&self, date: NaiveDate) -> Option<u16> {
        u16::try_from(months_between(self.first?, date)).ok()
    }

    /// The first day of the month at `index`.
    #[must_use]
    pub fn month(&self, index: usize) -> Option<NaiveDate> {
        self.first?.checked_add_months(Months::new(u32::try_from(index).ok()?))
    }
}

/// A group's capacity energy and its losses by cause, over some months.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Share {
    pub capacity_kwh: u64,
    /// Losses by [`Cause::index`].
    pub lost_kwh: [u64; 5],
}

impl Share {
    /// The losses to `causes`.
    #[must_use]
    pub fn lost(&self, causes: Causes) -> u64 {
        causes.iter().map(|cause| self.lost_kwh[cause.index()]).sum()
    }

    /// The losses to `causes` as a percentage of capacity energy, none without capacity.
    #[must_use]
    pub fn percent(&self, causes: Causes) -> Option<f64> {
        percent(self.lost(causes), self.capacity_kwh)
    }
}

impl AddAssign for Share {
    fn add_assign(&mut self, other: Self) {
        self.capacity_kwh += other.capacity_kwh;
        for (total, lost) in self.lost_kwh.iter_mut().zip(other.lost_kwh) {
            *total += lost;
        }
    }
}

/// One calendar month across the range's years.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Season {
    /// 1 for January through 12.
    pub month: u32,
    /// By [`Group::index`].
    pub groups: [Share; 5],
}

/// The twelve calendar months, January first, each summing the range's months that fall in it.
#[must_use]
pub fn seasons(series: &Series, layer: Layer, from: Option<NaiveDate>, to: Option<NaiveDate>) -> [Season; 12] {
    let mut seasons: [Season; 12] = std::array::from_fn(|index| Season {
        month: u32::try_from(index + 1).unwrap_or(0),
        ..Season::default()
    });
    let range = series.range(from, to);
    for unit in &series.units {
        for (index, share) in unit.months(range.clone(), layer) {
            let Some(season) = series.month(index).and_then(|date| seasons.get_mut(date.month0() as usize)) else {
                continue;
            };
            season.groups[unit.cooling.group.index()] += share;
        }
    }
    seasons
}

/// One year of the range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Year {
    pub year: i32,
    /// The days shown leave out part of the year.
    pub partial: bool,
    /// By [`Group::index`].
    pub groups: [Share; 5],
}

/// The years from `from`'s month through `to`'s.
#[must_use]
pub fn years(series: &Series, layer: Layer, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Vec<Year> {
    let range = series.range(from, to);
    let mut years: Vec<Year> = Vec::new();
    for date in range.clone().filter_map(|index| series.month(index)) {
        if years.last().is_none_or(|last| last.year != date.year()) {
            years.push(Year {
                year: date.year(),
                partial: partial(series.first, series.last, date.year(), from, to),
                groups: [Share::default(); 5],
            });
        }
    }
    let Some(first) = years.first().map(|year| year.year) else { return years };
    for unit in &series.units {
        for (index, share) in unit.months(range.clone(), layer) {
            let Some(year) = series.month(index).and_then(|date| usize::try_from(date.year() - first).ok()).and_then(|offset| years.get_mut(offset)) else {
                continue;
            };
            year.groups[unit.cooling.group.index()] += share;
        }
    }
    years
}

/// One unit's row of the unit table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitRow {
    pub docket: String,
    pub name: String,
    pub cooling: Cooling,
    pub unit_days: u32,
    pub share: Share,
    /// Its full-power shortfall over the range, whatever the layer and causes.
    pub shortfall: Shortfall,
}

/// The unit table over the range's months, by docket.
#[must_use]
pub fn units(series: &Series, layer: Layer, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Vec<UnitRow> {
    let range = series.range(from, to);
    series
        .units
        .iter()
        .map(|unit| {
            let mut share = Share::default();
            for (_, month) in unit.months(range.clone(), layer) {
                share += month;
            }
            UnitRow {
                docket: unit.docket.clone(),
                name: unit.name.clone(),
                cooling: unit.cooling.clone(),
                unit_days: range.clone().filter_map(|index| unit.days.get(index)).map(|days| u32::from(*days)).sum(),
                share,
                shortfall: unit.shortfalls(range.clone()).fold(Shortfall::default(), |mut sum, (_, month)| {
                    sum += month;
                    sum
                }),
            }
        })
        .collect()
}

/// Each calendar month's shortfall by cooling group, January first, summing the range's full-power
/// months with a winter.
#[must_use]
pub fn shortfall_seasons(series: &Series, from: Option<NaiveDate>, to: Option<NaiveDate>) -> [[Shortfall; 5]; 12] {
    let mut seasons = [[Shortfall::default(); 5]; 12];
    let range = series.range(from, to);
    for unit in &series.units {
        for (month, shortfall) in unit.shortfalls(range.clone()) {
            if let Some(season) = series.month(usize::from(month.month)).and_then(|date| seasons.get_mut(date.month0() as usize)) {
                season[unit.cooling.group.index()] += shortfall;
            }
        }
    }
    seasons
}

/// A full-power unit-month against its intake temperature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// The unit, as an index into [`Series::units`].
    pub unit: usize,
    /// The month, as an index from [`Series::first`].
    pub month: u16,
    pub intake_f: f64,
    pub shortfall: Shortfall,
}

/// The range's full-power unit-months that have a winter and an intake temperature, by unit.
#[must_use]
pub fn points(series: &Series, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Vec<Point> {
    let range = series.range(from, to);
    series
        .units
        .iter()
        .enumerate()
        .flat_map(|(unit, row)| {
            row.shortfalls(range.clone()).filter_map(move |(month, shortfall)| {
                Some(Point {
                    unit,
                    month: month.month,
                    intake_f: month.intake_f?,
                    shortfall,
                })
            })
        })
        .collect()
}

/// What the shortfall counts over a range (Decision 54).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Coverage {
    /// Full-power unit-months with generation and a winter rate.
    pub months: usize,
    /// Full-power unit-months with generation whose cycle has no winter rate.
    pub excluded_months: usize,
    /// The fuel cycles those months belong to.
    pub excluded_cycles: usize,
    /// Full-power unit-months whose generation disagrees with the NRC's reading.
    pub disagreements: usize,
}

/// The full-power unit-months over the range's months, the cycles excluded for want of a winter,
/// and the months whose generation disagrees with the NRC.
#[must_use]
pub fn coverage(series: &Series, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Coverage {
    let range = series.range(from, to);
    let mut coverage = Coverage::default();
    let mut cycles = BTreeSet::new();
    for (unit, row) in series.units.iter().enumerate() {
        coverage.disagreements += row.disagreements.iter().filter(|month| range.contains(&usize::from(**month))).count();
        for month in row.full_power.iter().filter(|month| range.contains(&usize::from(month.month))) {
            if month.winter_kwh.is_some() {
                coverage.months += 1;
            } else {
                coverage.excluded_months += 1;
                cycles.insert((unit, month.cycle));
            }
        }
    }
    coverage.excluded_cycles = cycles.len();
    coverage
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use pretty_assertions::assert_eq;

    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn cooling(group: Group) -> Cooling {
        Cooling {
            group,
            types: "ON+OT".to_owned(),
            water_type: WaterType::Fresh,
            water_body: "Wheeler Lake (Tennessee River)".to_owned(),
        }
    }

    const fn loss(month: u16, cause: Cause, attributed: u64, observed: u64) -> Loss {
        Loss { month, cause, attributed, observed }
    }

    /// Two units from 2024-12 through 2025-02: one with helper towers, one with a tower, which
    /// leaves service at the end of January.
    fn series() -> Series {
        Series {
            first: Some(day("2024-12-01")),
            last: Some(day("2025-02-28")),
            units: vec![
                UnitSeries {
                    docket: "05000259".to_owned(),
                    name: "Browns Ferry 1".to_owned(),
                    cooling: cooling(Group::HelperTowers),
                    days: vec![31, 31, 28],
                    capacity_kwh: vec![744_000, 744_000, 672_000],
                    lost: vec![loss(0, Cause::Heat, 1_000, 1_000), loss(1, Cause::Heat, 2_000, 0), loss(2, Cause::Condenser, 500, 500)],
                    full_power: Vec::new(),
                    disagreements: Vec::new(),
                },
                UnitSeries {
                    docket: "05000528".to_owned(),
                    name: "Palo Verde 1".to_owned(),
                    cooling: cooling(Group::Tower),
                    days: vec![31, 31],
                    capacity_kwh: vec![744_000, 744_000],
                    lost: vec![loss(1, Cause::Weather, 3_000, 3_000)],
                    full_power: Vec::new(),
                    disagreements: Vec::new(),
                },
            ],
        }
    }

    const HELPER: usize = Group::HelperTowers.index();
    const TOWER: usize = Group::Tower.index();

    fn share(capacity_kwh: u64, lost: &[(Cause, u64)]) -> Share {
        let mut share = Share { capacity_kwh, lost_kwh: [0; 5] };
        for (cause, kwh) in lost {
            share.lost_kwh[cause.index()] = *kwh;
        }
        share
    }

    #[test]
    fn causes_map_to_the_ledger_and_the_url() {
        for cause in Cause::ALL {
            assert_eq!(Cause::from_ledger(cause.ledger()), Some(cause));
            assert_eq!(Cause::from_slug(cause.slug()), Some(cause));
        }
        assert_eq!(Cause::from_ledger("condenser"), None);
        assert_eq!(Causes::DEFAULT.to_param(), "heat,weather,marine_life,unspecified");
        assert_eq!(Causes::from_param("condenser,bogus,heat"), Causes::NONE.with(Cause::Heat).with(Cause::Condenser));
        assert_eq!(Causes::from_param(&Causes::ALL.to_param()), Causes::ALL);
        assert!(!Causes::DEFAULT.contains(Cause::Condenser));
    }

    #[test]
    fn uat_environment_series_seasons_sum_each_group_by_calendar_month() {
        let seasons = seasons(&series(), Layer::Attributed, None, None);

        assert_eq!(seasons[11].month, 12);
        assert_eq!(seasons[11].groups[HELPER], share(744_000, &[(Cause::Heat, 1_000)]));
        assert_eq!(seasons[0].groups[HELPER], share(744_000, &[(Cause::Heat, 2_000)]));
        assert_eq!(seasons[0].groups[TOWER], share(744_000, &[(Cause::Weather, 3_000)]));
        assert_eq!(seasons[1].groups[HELPER], share(672_000, &[(Cause::Condenser, 500)]));
        assert_eq!(seasons[1].groups[TOWER], Share::default());
        assert_eq!(seasons[5].groups, [Share::default(); 5]);
    }

    #[test]
    fn uat_environment_series_the_observed_layer_drops_what_was_inherited() {
        let seasons = seasons(&series(), Layer::Observed, None, None);

        assert_eq!(seasons[0].groups[HELPER], share(744_000, &[]));
    }

    #[test]
    fn uat_environment_series_condenser_inefficiency_counts_only_when_asked() {
        let february = seasons(&series(), Layer::Attributed, None, None)[1].groups[HELPER];

        assert_eq!(february.lost(Causes::DEFAULT), 0);
        assert_eq!(february.percent(Causes::DEFAULT), Some(0.0));
        assert_eq!(february.lost(Causes::ALL), 500);
        assert_eq!(february.percent(Causes::ALL), Some(500.0 / 672_000.0 * 100.0));
        assert_eq!(Share::default().percent(Causes::ALL), None);
    }

    #[test]
    fn uat_environment_series_years_cover_the_range() {
        let years = years(&series(), Layer::Attributed, Some(day("2025-01-01")), None);

        assert_eq!(years.len(), 1);
        assert_eq!((years[0].year, years[0].partial), (2025, true));
        assert_eq!(years[0].groups[HELPER], share(1_416_000, &[(Cause::Heat, 2_000), (Cause::Condenser, 500)]));
        assert_eq!(years[0].groups[TOWER], share(744_000, &[(Cause::Weather, 3_000)]));
        let all = super::years(&series(), Layer::Attributed, None, None);
        assert_eq!(all.iter().map(|year| year.year).collect::<Vec<_>>(), [2024, 2025]);
    }

    #[test]
    fn uat_environment_series_the_unit_table_sums_each_unit_over_the_range() {
        let rows = units(&series(), Layer::Attributed, Some(day("2025-01-01")), Some(day("2025-01-31")));

        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].name.as_str(), rows[0].unit_days), ("Browns Ferry 1", 31));
        assert_eq!(rows[0].share, share(744_000, &[(Cause::Heat, 2_000)]));
        assert_eq!(rows[0].cooling.group, Group::HelperTowers);
        assert_eq!(rows[1].share, share(744_000, &[(Cause::Weather, 3_000)]));
        let all = units(&series(), Layer::Attributed, None, None);
        assert_eq!(all.iter().map(|row| row.unit_days).collect::<Vec<_>>(), [90, 62]);
    }

    fn full(month: u16, cycle: u16, net_kwh: i64, winter_kwh: Option<i64>) -> FullPower {
        FullPower {
            month,
            cycle,
            net_kwh,
            winter_kwh,
            intake_f: None,
            discharge_f: None,
        }
    }

    #[test]
    fn uat_shortfall_series_a_month_falls_short_of_its_winter_or_beats_it() {
        assert_eq!(full(0, 0, 990, Some(1_000)).shortfall_kwh(), Some(10));
        assert_eq!(full(0, 0, 1_010, Some(1_000)).shortfall_kwh(), Some(-10));
        assert_eq!(full(0, 0, 990, None).shortfall_kwh(), None);
    }

    #[test]
    fn uat_shortfall_series_coverage_counts_the_months_and_the_cycles_without_a_winter() {
        let mut series = series();
        series.units[0].full_power = vec![full(0, 0, 744, Some(744)), full(1, 0, 740, Some(744)), full(2, 1, 600, None)];
        series.units[1].full_power = vec![full(0, 3, 700, None), full(1, 3, 700, None)];
        series.units[1].disagreements = vec![2];

        assert_eq!(
            coverage(&series, None, None),
            Coverage {
                months: 2,
                excluded_months: 3,
                excluded_cycles: 2,
                disagreements: 1,
            }
        );
        assert_eq!(
            coverage(&series, Some(day("2025-01-01")), Some(day("2025-01-31"))),
            Coverage {
                months: 1,
                excluded_months: 1,
                excluded_cycles: 1,
                disagreements: 0,
            }
        );
    }

    /// `series()` with full-power months: Browns Ferry 1 is at its winter in December, 1% short in
    /// January and 5 kWh over in February; Palo Verde 1's December has no winter and its January
    /// no intake temperature.
    fn shortfall_series() -> Series {
        let mut series = series();
        let at = |month, cycle, net_kwh, winter_kwh, intake_f| FullPower {
            month,
            cycle,
            net_kwh,
            winter_kwh,
            intake_f,
            discharge_f: None,
        };
        series.units[0].full_power = vec![at(0, 0, 1_000, Some(1_000), Some(50.0)), at(1, 0, 990, Some(1_000), Some(55.0)), at(2, 0, 905, Some(900), Some(52.0))];
        series.units[1].full_power = vec![at(0, 1, 800, None, Some(60.0)), at(1, 2, 980, Some(1_000), None)];
        series
    }

    const fn shortfall(kwh: i64, winter_kwh: i64, months: u32) -> Shortfall {
        Shortfall { kwh, winter_kwh, months }
    }

    #[test]
    fn uat_shortfall_series_seasons_sum_each_group_by_calendar_month() {
        let seasons = shortfall_seasons(&shortfall_series(), None, None);

        assert_eq!(seasons[11][HELPER], shortfall(0, 1_000, 1));
        assert_eq!(seasons[11][TOWER], Shortfall::default(), "a month without a winter counts nowhere");
        assert_eq!((seasons[0][HELPER], seasons[0][TOWER]), (shortfall(10, 1_000, 1), shortfall(20, 1_000, 1)));
        assert_eq!(seasons[1][HELPER], shortfall(-5, 900, 1));
        assert_eq!(seasons[0][HELPER].percent(), Some(1.0));
        assert_eq!(seasons[1][HELPER].percent(), Some(-5.0 / 900.0 * 100.0));
        assert_eq!(Shortfall::default().percent(), None);
        let january = shortfall_seasons(&shortfall_series(), Some(day("2025-01-01")), Some(day("2025-01-31")));
        assert_eq!((january[11][HELPER], january[0][HELPER]), (Shortfall::default(), shortfall(10, 1_000, 1)));
    }

    #[test]
    fn uat_shortfall_series_the_unit_table_sums_each_units_shortfall() {
        let rows = units(&shortfall_series(), Layer::Attributed, None, None);

        assert_eq!((rows[0].shortfall, rows[1].shortfall), (shortfall(5, 2_900, 3), shortfall(20, 1_000, 1)));
        let february = units(&shortfall_series(), Layer::Attributed, Some(day("2025-02-01")), None);
        assert_eq!((february[0].shortfall, february[1].shortfall), (shortfall(-5, 900, 1), Shortfall::default()));
    }

    #[test]
    fn uat_shortfall_series_points_are_the_months_with_a_winter_and_an_intake_temperature() {
        let point = |month, intake_f, kwh, winter_kwh| Point {
            unit: 0,
            month,
            intake_f,
            shortfall: shortfall(kwh, winter_kwh, 1),
        };

        assert_eq!(points(&shortfall_series(), None, None), [point(0, 50.0, 0, 1_000), point(1, 55.0, 10, 1_000), point(2, 52.0, -5, 900)]);
        assert_eq!(points(&shortfall_series(), Some(day("2025-02-01")), None), [point(2, 52.0, -5, 900)]);
    }

    #[test]
    fn series_indexes_a_date_by_its_month() {
        assert_eq!(series().index(day("2025-02-14")), Some(2));
        assert_eq!(series().index(day("2024-12-01")), Some(0));
        assert_eq!(series().index(day("2024-11-30")), None);
        assert_eq!(Series::default().index(day("2025-02-14")), None);
        assert_eq!(series().month(2), Some(day("2025-02-01")), "and a month by its index");
    }

    #[test]
    fn uat_environment_series_add_day_books_capacity_and_losses_by_month() {
        let mut series = Series {
            units: vec![UnitSeries {
                docket: "05000259".to_owned(),
                name: "Browns Ferry 1".to_owned(),
                cooling: cooling(Group::HelperTowers),
                days: Vec::new(),
                capacity_kwh: Vec::new(),
                lost: Vec::new(),
                full_power: Vec::new(),
                disagreements: Vec::new(),
            }],
            ..Series::default()
        };
        let heat = |kwh, observed| Some(DayLoss { cause: Cause::Heat, kwh, observed });
        series.add_day(0, day("2025-01-31"), Some(1_000), heat(2_400, true)).unwrap();
        series.add_day(0, day("2025-02-01"), Some(1_000), heat(1_200, false)).unwrap();
        series
            .add_day(
                0,
                day("2025-02-02"),
                Some(1_000),
                Some(DayLoss {
                    cause: Cause::Weather,
                    kwh: 0,
                    observed: true,
                }),
            )
            .unwrap();
        series.add_day(0, day("2025-02-03"), None, heat(0, true)).unwrap();
        series
            .add_day(
                0,
                day("2025-02-04"),
                Some(1_000),
                Some(DayLoss {
                    cause: Cause::MarineLife,
                    kwh: 600,
                    observed: true,
                }),
            )
            .unwrap();
        series.add_day(0, day("2025-02-05"), Some(1_000), heat(240, true)).unwrap();

        assert_eq!((series.first, series.last), (Some(day("2025-01-01")), Some(day("2025-02-05"))));
        let unit = &series.units[0];
        assert_eq!(unit.days, [1, 5]);
        assert_eq!(unit.capacity_kwh, [24_000, 96_000]);
        // By month, then cause; a day that lost nothing books nothing.
        assert_eq!(unit.lost, [loss(0, Cause::Heat, 2_400, 2_400), loss(1, Cause::Heat, 1_440, 240), loss(1, Cause::MarineLife, 600, 600)]);
        assert!(series.add_day(0, day("2024-12-31"), Some(1_000), None).is_err());
        assert!(series.add_day(1, day("2025-02-06"), Some(1_000), None).is_err());
    }
}
