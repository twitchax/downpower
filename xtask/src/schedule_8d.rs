//! `cargo xtask schedule-8d`: how each generating unit's cooling joins each year of Schedule 8D in
//! the raw store (PRD-0010 T-003, DESIGN.md Decision 55), for reviewing `catalog/cooling.csv`'s
//! `eia923_cooling_id`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Context as _;

use downpower_ingest::cooling::{Cooling, Join};
use downpower_ingest::eia923::{self, Year};
use downpower_ingest::raw::RawStore;
use downpower_ingest::units::Units;

/// One year's join, over the units with positive net generation that year.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Read {
    /// How many units joined each way.
    pub joins: BTreeMap<Join, usize>,
    /// The units that joined nothing, each with its cooling IDs and the systems its plant files.
    pub unjoined: Vec<String>,
    /// The units whose joined rows leave every intake average blank.
    pub blank: Vec<String>,
}

/// Joins each unit generating in `year` to its Schedule 8D rows.
///
/// # Errors
///
/// When a unit has no row in `cooling`.
pub fn read(year: &Year, units: &Units, cooling: &Cooling) -> anyhow::Result<Read> {
    let generating: BTreeSet<(u32, &str)> = year
        .generation
        .iter()
        .filter(|unit| unit.net_mwh.iter().flatten().any(|mwh| *mwh > 0.0))
        .map(|unit| (unit.plant, unit.unit.as_str()))
        .collect();
    let mut read = Read::default();
    for unit in units.all() {
        if !generating.contains(&(unit.eia.plant, unit.eia.generator.as_str())) {
            continue;
        }
        let unit_cooling = cooling.unit(unit.docket.as_str()).with_context(|| format!("{} has no cooling row", unit.name))?;
        let (join, rows) = unit_cooling.schedule_8d(unit.eia.plant, &year.cooling);
        *read.joins.entry(join).or_default() += 1;
        if join == Join::None {
            let filed: BTreeSet<&str> = year.cooling.iter().filter(|row| row.plant == unit.eia.plant).map(|row| row.system.as_str()).collect();
            read.unjoined.push(format!(
                "{}: cooling IDs {}; the plant files {}",
                unit.name,
                unit_cooling.cooling_ids.join(" "),
                if filed.is_empty() {
                    "nothing".to_owned()
                } else {
                    filed.into_iter().collect::<Vec<_>>().join(" ")
                }
            ));
        } else if rows.iter().all(|row| row.intake_avg_f.is_none()) {
            read.blank.push(unit.name.clone());
        }
    }
    Ok(read)
}

/// Prints [`read`] for every stored year with monthly Schedule 8D.
///
/// # Errors
///
/// When the store, the catalog or a stored year can't be read.
pub fn run(data_dir: &Path) -> anyhow::Result<()> {
    let raw = RawStore::open(data_dir)?;
    let units = Units::catalog()?;
    let cooling = Cooling::catalog(&units)?;
    let mut without = Vec::new();
    for (year, hash) in eia923::stored(&raw)? {
        let parsed = eia923::parse(&raw.get(&hash)?).with_context(|| format!("parsing EIA-923 {year}"))?;
        if parsed.cooling.is_empty() {
            without.push(year.to_string());
            continue;
        }
        let read = read(&parsed, &units, &cooling)?;
        println!("{year}: {:?}", read.joins);
        for line in &read.unjoined {
            println!("  joins nothing: {line}");
        }
        if !read.blank.is_empty() {
            println!("  no intake temperatures: {}", read.blank.join(", "));
        }
    }
    println!("no monthly Schedule 8D: {}", without.join(", "));
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use pretty_assertions::assert_eq;

    use downpower_ingest::eia923::Generation;

    use super::*;

    const UNITS: &str = "docket,name,nrc_names,en_site,en_unit,eia_plant,eia_generator,commercial,shutdown,restart,source,state
05000259,Browns Ferry 1,Browns Ferry 1,Browns Ferry,1,46,1,,,,,AL
05000443,Seabrook 1,Seabrook 1,Seabrook,1,6115,1,,,,,NH
05000528,Palo Verde 1,Palo Verde 1,Palo Verde,1,6008,1,,,,,AZ
05000302,Crystal River 3,Crystal River 3,Crystal River,3,628,3,,,,,FL
";
    const COOLING: &str = "docket,name,cooling_ids,eia923_cooling_id,types,water_type,water_source,water_body,eia860_year,note
05000259,Browns Ferry 1,SITE,,ON+OT,FR,Tennessee River,Tennessee River,2025,
05000443,Seabrook 1,001,,ON,SA,Atlantic Ocean,Atlantic Ocean,2025,
05000528,Palo Verde 1,1,,RN,OT,Wastewater,Phoenix wastewater,2025,
05000302,Crystal River 3,3,,ON,SA,Gulf of Mexico,Gulf of Mexico,2012,
";

    fn generation(plant: u32, mwh: f64) -> Generation {
        Generation {
            plant,
            unit: if plant == 628 { "3" } else { "1" }.to_owned(),
            net_mwh: [Some(mwh); 12],
        }
    }

    fn system(plant: u32, system: &str, intake: Option<f64>) -> eia923::Cooling {
        eia923::Cooling {
            plant,
            system: system.to_owned(),
            month: 7,
            intake_avg_f: intake,
            intake_max_f: None,
            discharge_avg_f: None,
            discharge_max_f: None,
        }
    }

    #[test]
    fn uat_cooling_eia923_xtask_lists_the_units_that_join_nothing_or_report_no_temperatures() {
        let units = Units::parse(UNITS).unwrap();
        let cooling = Cooling::parse(COOLING, &units).unwrap();
        let year = Year {
            // Crystal River 3 generated nothing, so it isn't read.
            generation: vec![generation(46, 800_000.0), generation(6115, 900_000.0), generation(6008, 950_000.0), generation(628, -2_000.0)],
            cooling: vec![system(46, "SITE", Some(88.0)), system(6115, "1", Some(60.0)), system(6008, "PLANT", None), system(628, "1", Some(80.0))],
        };

        let read = read(&year, &units, &cooling).unwrap();

        assert_eq!(
            read,
            Read {
                joins: BTreeMap::from([(Join::CoolingId, 1), (Join::Plant, 1), (Join::None, 1)]),
                unjoined: vec!["Seabrook 1: cooling IDs 001; the plant files 1".to_owned()],
                blank: vec!["Palo Verde 1".to_owned()],
            }
        );
    }
}
