//! Each unit's cooling (DESIGN.md Decisions 48 to 50): `catalog/cooling.csv`, written from EIA-860
//! by `cargo xtask cooling` and reviewed by hand. One row per unit stands for every year, since
//! EIA-860 lists no nuclear cooling before 2010 and the types barely change after it.

use std::collections::HashMap;

use anyhow::{Context as _, ensure};
use serde::{Deserialize, Serialize};

use downpower_core::cooling::{CoolingType, Group, WaterType};

use crate::units::Units;
use crate::{Res, eia923};

pub(crate) const CATALOG: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../catalog/cooling.csv"));

/// The first EIA-860 year whose cooling table lists nuclear plants.
pub const FIRST_YEAR: i32 = 2010;

/// A row of `catalog/cooling.csv` as written, before any check: the xtask reads and writes the
/// same shape, keeping the reviewed columns when it rewrites a row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CsvRow {
    pub docket: String,
    /// The unit's name in `catalog/units.csv`, for the reviewer.
    pub name: String,
    /// EIA's cooling IDs the unit's stand-in boiler links to, space-separated.
    pub cooling_ids: String,
    /// The cooling system ID the unit's plant files Schedule 8D under when it is none of
    /// `cooling_ids` and there is no `PLANT` row, as reviewed; blank otherwise.
    pub eia923_cooling_id: String,
    /// The union of those systems' EIA cooling-type codes, sorted, joined by `+`.
    pub types: String,
    /// EIA's water type code, as reviewed.
    pub water_type: String,
    /// EIA's `Cooling Water Source` text, one per system, joined by `; `.
    pub water_source: String,
    /// The water body's name, as reviewed.
    pub water_body: String,
    /// The EIA-860 file the EIA columns came from.
    pub eia860_year: i32,
    /// The reviewer's note.
    pub note: String,
}

/// Reads a cooling table's rows without checking them.
///
/// # Errors
///
/// When a row doesn't match the columns.
pub fn rows(csv: &str) -> Res<Vec<CsvRow>> {
    csv::Reader::from_reader(csv.as_bytes())
        .deserialize()
        .enumerate()
        .map(|(index, row)| row.with_context(|| format!("line {}", index + 2)))
        .collect()
}

/// Writes `rows` as a cooling table.
///
/// # Errors
///
/// When a row can't be written.
pub fn write(rows: &[CsvRow]) -> Res<String> {
    let mut writer = csv::Writer::from_writer(Vec::new());
    for row in rows {
        writer.serialize(row).with_context(|| format!("writing {}", row.docket))?;
    }
    String::from_utf8(writer.into_inner().context("flushing the table")?).context("the table as UTF-8")
}

/// One unit's cooling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitCooling {
    pub docket: String,
    pub cooling_ids: Vec<String>,
    pub eia923_cooling_id: Option<String>,
    pub types: Vec<CoolingType>,
    pub water_type: WaterType,
    pub water_source: String,
    pub water_body: String,
    pub eia860_year: i32,
    pub note: String,
    pub group: Group,
}

/// Every unit's cooling.
#[derive(Debug, Clone, Default)]
pub struct Cooling {
    all: Vec<UnitCooling>,
    by_docket: HashMap<String, usize>,
}

impl Cooling {
    /// The committed table, checked against the committed units.
    ///
    /// # Errors
    ///
    /// When `catalog/cooling.csv` breaks a rule [`Cooling::parse`] checks.
    pub fn catalog(units: &Units) -> Res<Self> {
        Self::parse(CATALOG, units).context("catalog/cooling.csv")
    }

    /// Parses a cooling table against `units`.
    ///
    /// # Errors
    ///
    /// When a row doesn't parse, names a docket `units` lacks or a name that isn't the unit's,
    /// repeats a docket, has no cooling ID, an unknown type or water code, codes no group
    /// describes, a blank or padded water body, or a year before [`FIRST_YEAR`]; or when a unit
    /// has no row.
    pub fn parse(csv: &str, units: &Units) -> Res<Self> {
        let names: HashMap<&str, &str> = units.all().iter().map(|unit| (unit.docket.as_str(), unit.name.as_str())).collect();
        let mut cooling = Self::default();
        for (index, row) in rows(csv)?.into_iter().enumerate() {
            let line = index + 2;
            let unit = check(row, &names).with_context(|| format!("line {line}"))?;
            let slot = cooling.all.len();
            ensure!(cooling.by_docket.insert(unit.docket.clone(), slot).is_none(), "line {line}: {} appears twice", unit.docket);
            cooling.all.push(unit);
        }
        let missing: Vec<&str> = units
            .all()
            .iter()
            .filter(|unit| !cooling.by_docket.contains_key(unit.docket.as_str()))
            .map(|unit| unit.name.as_str())
            .collect();
        ensure!(missing.is_empty(), "no row for {}", missing.join(", "));
        Ok(cooling)
    }

    /// Every row, in table order.
    #[must_use]
    pub fn all(&self) -> &[UnitCooling] {
        &self.all
    }

    /// The cooling of the unit with `docket`.
    #[must_use]
    pub fn unit(&self, docket: &str) -> Option<&UnitCooling> {
        self.by_docket.get(docket).map(|&index| &self.all[index])
    }
}

/// How a unit's cooling found its Schedule 8D rows (DESIGN.md Decision 55).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Join {
    /// Rows under one of the unit's EIA-860 cooling IDs.
    CoolingId,
    /// The plant's `PLANT` rows, which stand for every unit there.
    Plant,
    /// Rows under the reviewed `eia923_cooling_id`.
    Reviewed,
    /// None of the plant's rows, if it filed any.
    None,
}

impl UnitCooling {
    /// The unit's rows among `rows`, one year of Schedule 8D, given its EIA plant: its plant's rows
    /// under one of its cooling IDs; failing that, the plant's `PLANT` rows; failing that, the rows
    /// under its reviewed EIA-923 cooling ID.
    #[must_use]
    pub fn schedule_8d<'a>(&self, plant: u32, rows: &'a [eia923::Cooling]) -> (Join, Vec<&'a eia923::Cooling>) {
        [Join::CoolingId, Join::Plant, Join::Reviewed]
            .into_iter()
            .map(|join| (join, rows.iter().filter(|row| row.plant == plant && self.joins(join, &row.system)).collect::<Vec<_>>()))
            .find(|(_, joined)| !joined.is_empty())
            .unwrap_or((Join::None, Vec::new()))
    }

    /// Whether Schedule 8D's `system` is the unit's by `join`.
    fn joins(&self, join: Join, system: &str) -> bool {
        match join {
            Join::CoolingId => self.cooling_ids.iter().any(|id| id == system),
            Join::Plant => system == "PLANT",
            Join::Reviewed => self.eia923_cooling_id.as_deref() == Some(system),
            Join::None => false,
        }
    }
}

/// A row's checks, against the catalog's names by docket.
fn check(row: CsvRow, names: &HashMap<&str, &str>) -> Res<UnitCooling> {
    let name = names.get(row.docket.as_str()).with_context(|| format!("{} is not in catalog/units.csv", row.docket))?;
    ensure!(row.name == *name, "{} is {name}, not {:?}", row.docket, row.name);
    let cooling_ids: Vec<String> = row.cooling_ids.split_whitespace().map(str::to_owned).collect();
    ensure!(!cooling_ids.is_empty(), "{} has no cooling ID", row.name);
    let types = row
        .types
        .split('+')
        .map(|code| CoolingType::from_code(code).with_context(|| format!("{}: cooling type {code:?} is not an EIA code", row.name)))
        .collect::<Res<Vec<_>>>()?;
    let water_type = WaterType::from_code(&row.water_type).with_context(|| format!("{}: water type {:?} is not an EIA code", row.name, row.water_type))?;
    let group = Group::of(&types, water_type).with_context(|| format!("{}: no group for {} on {} water", row.name, row.types, water_type.label()))?;
    ensure!(
        !row.water_body.is_empty() && row.water_body.trim() == row.water_body,
        "{}: the water body {:?} is blank or padded",
        row.name,
        row.water_body
    );
    ensure!(row.eia860_year >= FIRST_YEAR, "{}: EIA-860 lists no nuclear cooling in {}", row.name, row.eia860_year);
    ensure!(
        row.eia923_cooling_id.trim() == row.eia923_cooling_id && !row.eia923_cooling_id.contains(' '),
        "{}: the EIA-923 cooling ID {:?} is padded or more than one",
        row.name,
        row.eia923_cooling_id
    );
    ensure!(
        !cooling_ids.contains(&row.eia923_cooling_id),
        "{}: the EIA-923 cooling ID {} is already a cooling ID",
        row.name,
        row.eia923_cooling_id
    );
    Ok(UnitCooling {
        docket: row.docket,
        cooling_ids,
        eia923_cooling_id: Some(row.eia923_cooling_id).filter(|id| !id.is_empty()),
        types,
        water_type,
        water_source: row.water_source,
        water_body: row.water_body,
        eia860_year: row.eia860_year,
        note: row.note,
        group,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use pretty_assertions::assert_eq;

    use super::*;

    const UNITS: &str = "docket,name,nrc_names,en_site,en_unit,eia_plant,eia_generator,commercial,shutdown,restart,source,state
05000259,Browns Ferry 1,Browns Ferry 1,Browns Ferry,1,46,1,,,,,AL
05000275,Diablo Canyon 1,Diablo Canyon 1,Diablo Canyon,1,6099,1,,,,,CA
";
    const HEADER: &str = "docket,name,cooling_ids,eia923_cooling_id,types,water_type,water_source,water_body,eia860_year,note\n";
    const BROWNS_FERRY: &str = "05000259,Browns Ferry 1,SITE,,ON+OT,FR,Tennessee River,Tennessee River,2025,\"OT is the helper towers, run in summer\"\n";
    const DIABLO: &str = "05000275,Diablo Canyon 1,NSS1,1-2,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n";

    fn units() -> Units {
        Units::parse(UNITS).unwrap()
    }

    fn error(rows: &str) -> String {
        format!("{:#}", Cooling::parse(&format!("{HEADER}{rows}"), &units()).unwrap_err())
    }

    #[test]
    fn uat_cooling_catalog_rows_parse_into_codes_and_a_group() {
        let cooling = Cooling::parse(&format!("{HEADER}{BROWNS_FERRY}{DIABLO}"), &units()).unwrap();

        let browns_ferry = cooling.unit("05000259").unwrap();
        assert_eq!(browns_ferry.types, vec![CoolingType::OnceThrough, CoolingType::Other]);
        assert_eq!(browns_ferry.water_type, WaterType::Fresh);
        assert_eq!(browns_ferry.group, Group::HelperTowers);
        assert_eq!(browns_ferry.water_body, "Tennessee River");
        assert_eq!(browns_ferry.note, "OT is the helper towers, run in summer");
        assert_eq!(cooling.unit("05000275").unwrap().group, Group::OnceThroughSea);
        assert_eq!(cooling.all().len(), 2);
        assert_eq!(rows(&format!("{HEADER}{DIABLO}")).unwrap()[0].water_body, "Pacific Ocean");
    }

    #[test]
    fn uat_cooling_catalog_rows_round_trip_through_the_writer() {
        let written = rows(&format!("{HEADER}{BROWNS_FERRY}{DIABLO}")).unwrap();

        assert_eq!(write(&written).unwrap(), format!("{HEADER}{BROWNS_FERRY}{DIABLO}"));
    }

    #[test]
    fn uat_cooling_catalog_rejects_a_bad_row() {
        let cases = [
            ("05000999,Nowhere 1,1,,ON,FR,River,River,2025,\n", "05000999"),
            ("05000275,Diablo Canyon 2,NSS1,,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n", "Diablo Canyon 2"),
            (
                "05000275,Diablo Canyon 1,NSS1,,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n05000275,Diablo Canyon 1,NSS1,,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n",
                "appears twice",
            ),
            ("05000275,Diablo Canyon 1,,,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n", "no cooling ID"),
            ("05000275,Diablo Canyon 1,NSS1,,ON+XX,SA,Pacific Ocean,Pacific Ocean,2025,\n", "\"XX\""),
            ("05000275,Diablo Canyon 1,NSS1,,ON,SA/FR,Pacific Ocean,Pacific Ocean,2025,\n", "\"SA/FR\""),
            ("05000275,Diablo Canyon 1,NSS1,,DC,SA,Pacific Ocean,Pacific Ocean,2025,\n", "no group"),
            ("05000275,Diablo Canyon 1,NSS1,,ON,SA,Pacific Ocean,,2025,\n", "water body"),
            ("05000275,Diablo Canyon 1,NSS1,,ON,SA,Pacific Ocean, Pacific Ocean,2025,\n", "water body"),
            ("05000275,Diablo Canyon 1,NSS1,,ON,SA,Pacific Ocean,Pacific Ocean,2009,\n", "2009"),
            ("05000275,Diablo Canyon 1,NSS1,,ON,SA,Pacific Ocean,Pacific Ocean\n", "line 3"),
            ("05000275,Diablo Canyon 1,NSS1, 2,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n", "\" 2\""),
            ("05000275,Diablo Canyon 1,NSS1,NSS1,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n", "already"),
        ];
        for (row, expected) in cases {
            let error = error(&format!("{BROWNS_FERRY}{row}"));
            assert!(error.contains(expected), "{expected:?} not in {error:?}");
        }
    }

    /// A July Schedule 8D row for `system` at `plant`, its intake averaging `intake` °F.
    fn system(plant: u32, system: &str, intake: f64) -> eia923::Cooling {
        eia923::Cooling {
            plant,
            system: system.to_owned(),
            month: 7,
            intake_avg_f: Some(intake),
            intake_max_f: None,
            discharge_avg_f: None,
            discharge_max_f: None,
        }
    }

    #[test]
    fn uat_cooling_eia923_a_unit_joins_schedule_8d_by_its_cooling_id_then_the_plant_row_then_its_reviewed_id() {
        let cooling = Cooling::parse(&format!("{HEADER}{BROWNS_FERRY}{DIABLO}"), &units()).unwrap();
        let browns_ferry = cooling.unit("05000259").unwrap();
        let diablo = cooling.unit("05000275").unwrap();
        let joined = |unit: &UnitCooling, plant: u32, rows: &[eia923::Cooling]| {
            let (join, rows) = unit.schedule_8d(plant, rows);
            (join, rows.into_iter().map(|row| row.intake_avg_f.unwrap()).collect::<Vec<_>>())
        };

        // Only the unit's own plant counts, and its cooling ID beats the plant row.
        let rows = [system(3, "SITE", 70.0), system(46, "PLANT", 80.0), system(46, "SITE", 88.0), system(6099, "1-2", 60.0)];
        assert_eq!(joined(browns_ferry, 46, &rows), (Join::CoolingId, vec![88.0]));
        assert_eq!(joined(browns_ferry, 46, &[system(46, "PLANT", 80.0), system(46, "OTHER", 70.0)]), (Join::Plant, vec![80.0]));
        // The reviewed ID applies only when neither matches.
        assert_eq!(joined(diablo, 6099, &[system(6099, "1-2", 60.0), system(6099, "3-4", 61.0)]), (Join::Reviewed, vec![60.0]));
        assert_eq!(joined(diablo, 6099, &[system(6099, "PLANT", 59.0), system(6099, "1-2", 60.0)]), (Join::Plant, vec![59.0]));
        assert_eq!(diablo.eia923_cooling_id.as_deref(), Some("1-2"));
        assert_eq!(browns_ferry.eia923_cooling_id, None);
    }

    #[test]
    fn uat_cooling_eia923_a_unit_none_of_whose_plants_rows_match_joins_nothing() {
        let cooling = Cooling::parse(&format!("{HEADER}{BROWNS_FERRY}{DIABLO}"), &units()).unwrap();
        let browns_ferry = cooling.unit("05000259").unwrap();

        assert_eq!(browns_ferry.schedule_8d(46, &[system(46, "OTHER", 70.0), system(6099, "SITE", 60.0)]), (Join::None, Vec::new()));
        assert_eq!(browns_ferry.schedule_8d(46, &[]), (Join::None, Vec::new()));
    }

    #[test]
    fn uat_cooling_catalog_needs_a_row_for_every_unit() {
        let error = error(BROWNS_FERRY);

        assert!(error.contains("Diablo Canyon 1"), "{error}");
    }

    #[test]
    fn uat_cooling_catalog_covers_every_unit() {
        let units = Units::catalog().unwrap();
        let cooling = Cooling::catalog(&units).unwrap();

        assert_eq!(cooling.all().len(), units.all().len());
        let group = |docket: &str| cooling.unit(docket).unwrap().group;
        assert_eq!(group("05000259"), Group::HelperTowers, "Browns Ferry 1");
        assert_eq!(group("05000275"), Group::OnceThroughSea, "Diablo Canyon 1");
        assert_eq!(group("05000250"), Group::Pond, "Turkey Point 3's canals");
        assert_eq!(group("05000528"), Group::Tower, "Palo Verde 1");
        // Salem 1 and 2 share the Delaware estuary, whatever EIA's 2025 file says.
        assert_eq!(cooling.unit("05000272").unwrap().water_type, cooling.unit("05000311").unwrap().water_type);
        // Schedule 8D's own IDs, where neither EIA-860's nor a PLANT row matches (PRD-0010 T-003).
        let reviewed = |docket: &str| cooling.unit(docket).unwrap().eia923_cooling_id.as_deref();
        assert_eq!(reviewed("05000443"), Some("1"), "Seabrook 1 files 1 against EIA-860's 001");
        assert_eq!((reviewed("05000424"), reviewed("05200026")), (Some("1-2"), Some("3-4")), "Vogtle from 2025");
        assert_eq!(reviewed("05000261"), None, "Robinson 2 joins by EIA-860's own 2");
    }
}
