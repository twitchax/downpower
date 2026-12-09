//! Each unit's cooling (DESIGN.md Decisions 48 to 50): `catalog/cooling.csv`, written from EIA-860
//! by `cargo xtask cooling` and reviewed by hand. One row per unit stands for every year, since
//! EIA-860 lists no nuclear cooling before 2010 and the types barely change after it.

use std::collections::HashMap;

use anyhow::{Context as _, ensure};
use serde::{Deserialize, Serialize};

use downpower_core::cooling::{CoolingType, Group, WaterType};

use crate::Res;
use crate::units::Units;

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
    Ok(UnitCooling {
        docket: row.docket,
        cooling_ids,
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
    const HEADER: &str = "docket,name,cooling_ids,types,water_type,water_source,water_body,eia860_year,note\n";
    const BROWNS_FERRY: &str = "05000259,Browns Ferry 1,SITE,ON+OT,FR,Tennessee River,Tennessee River,2025,\"OT is the helper towers, run in summer\"\n";
    const DIABLO: &str = "05000275,Diablo Canyon 1,NSS1,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n";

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
            ("05000999,Nowhere 1,1,ON,FR,River,River,2025,\n", "05000999"),
            ("05000275,Diablo Canyon 2,NSS1,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n", "Diablo Canyon 2"),
            (
                "05000275,Diablo Canyon 1,NSS1,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n05000275,Diablo Canyon 1,NSS1,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n",
                "appears twice",
            ),
            ("05000275,Diablo Canyon 1,,ON,SA,Pacific Ocean,Pacific Ocean,2025,\n", "no cooling ID"),
            ("05000275,Diablo Canyon 1,NSS1,ON+XX,SA,Pacific Ocean,Pacific Ocean,2025,\n", "\"XX\""),
            ("05000275,Diablo Canyon 1,NSS1,ON,SA/FR,Pacific Ocean,Pacific Ocean,2025,\n", "\"SA/FR\""),
            ("05000275,Diablo Canyon 1,NSS1,DC,SA,Pacific Ocean,Pacific Ocean,2025,\n", "no group"),
            ("05000275,Diablo Canyon 1,NSS1,ON,SA,Pacific Ocean,,2025,\n", "water body"),
            ("05000275,Diablo Canyon 1,NSS1,ON,SA,Pacific Ocean, Pacific Ocean,2025,\n", "water body"),
            ("05000275,Diablo Canyon 1,NSS1,ON,SA,Pacific Ocean,Pacific Ocean,2009,\n", "2009"),
            ("05000275,Diablo Canyon 1,NSS1,ON,SA,Pacific Ocean,Pacific Ocean\n", "line 3"),
        ];
        for (row, expected) in cases {
            let error = error(&format!("{BROWNS_FERRY}{row}"));
            assert!(error.contains(expected), "{expected:?} not in {error:?}");
        }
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
    }
}
