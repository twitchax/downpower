//! EIA-923's annual zips (DESIGN.md Decisions 53 and 55, PRD-0010): each nuclear unit's monthly net
//! generation from Page 1, and each cooling system's monthly water temperatures from Schedule 8D.
//!
//! EIA renames the workbooks inside every year's zip, moved the header from row 8 to row 6 when it
//! switched from `.xls` to `.xlsx` in 2011, and respells its columns (`NETGEN_JAN`, `Netgen_Jan`,
//! `Netgen\nJanuary`). So a workbook is found by a name rule, a sheet's header by its `Plant ID`
//! cell, and a column by its name with everything but letters and digits dropped.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read as _};
use std::path::Path;

use anyhow::{Context as _, bail, ensure};
use calamine::{Data, Range, Reader as _, open_workbook_auto_from_rs};
use chrono::{Datelike as _, NaiveDate};

use crate::fetch::{Fetcher, Summary};
use crate::raw::{Hash, RawStore, Series};
use crate::units::{EiaGenerator, Units};
use crate::{Res, Void};

/// eia.gov, which serves the zips under [`FOLDER`].
pub const BASE_URL: &str = "https://www.eia.gov";

const FOLDER: &str = "/electricity/data/eia923";

/// The first year whose Page 1 gives every nuclear row a unit ID (DESIGN.md Decision 53).
pub const FIRST_YEAR: i32 = 2003;

/// Page 1's sheet. 2024 adds `Page 1 Puerto Rico` and `Page 1 Energy Storage` beside it.
const GENERATION_SHEET: &str = "Page 1 Generation and Fuel Data";

/// Plant 99999, "State-Fuel Level Increment": EIA's imputed remainder, not a plant.
const STATE_INCREMENT: u32 = 99_999;

const MONTHS: [(&str, &str); 12] = [
    ("jan", "january"),
    ("feb", "february"),
    ("mar", "march"),
    ("apr", "april"),
    ("may", "may"),
    ("jun", "june"),
    ("jul", "july"),
    ("aug", "august"),
    ("sep", "september"),
    ("oct", "october"),
    ("nov", "november"),
    ("dec", "december"),
];

/// One nuclear unit's year of net generation, as Page 1 reports it, its rows summed.
#[derive(Debug, Clone, PartialEq)]
pub struct Generation {
    /// EIA's plant ID, `units.csv`'s `eia_plant`.
    pub plant: u32,
    /// EIA's nuclear unit ID, which equals the unit's EIA-860 generator ID (`eia_generator`).
    pub unit: String,
    /// Net generation per month in megawatt-hours, `None` where EIA leaves the month blank. Negative during
    /// outages, when the station draws more than it makes.
    pub net_mwh: [Option<f64>; 12],
}

/// One cooling system's month, as Schedule 8D reports it. Temperatures are in °F.
#[derive(Debug, Clone, PartialEq)]
pub struct Cooling {
    pub plant: u32,
    /// The cooling system ID, or `PLANT` where the plant reports one row for all its systems.
    pub system: String,
    /// 1 to 12.
    pub month: u32,
    pub intake_avg_f: Option<f64>,
    pub intake_max_f: Option<f64>,
    pub discharge_avg_f: Option<f64>,
    pub discharge_max_f: Option<f64>,
}

/// What one year's zip says about nuclear units.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Year {
    pub generation: Vec<Generation>,
    /// The cooling systems of plants with nuclear rows. Empty before 2010, when Schedule 8D was
    /// annual.
    pub cooling: Vec<Cooling>,
}

/// Parses one year's zip.
///
/// # Errors
///
/// When the bytes aren't a zip, it has no generation workbook, or a sheet's layout has changed.
pub fn parse(zip: &[u8]) -> Res<Year> {
    let mut archive = zip::ZipArchive::new(Cursor::new(zip)).context("reading an EIA-923 zip")?;
    let mut workbooks = archive
        .file_names()
        .map(|name| name.map(Cow::into_owned))
        .collect::<Result<Vec<_>, _>>()
        .context("listing an EIA-923 zip")?;
    workbooks.retain(|name| is_workbook(name));

    let member = workbooks
        .iter()
        .find(|name| is_generation(name))
        .with_context(|| format!("no generation workbook among {workbooks:?}"))?;
    let generation = generation(&read(&mut archive, member)?).with_context(|| format!("Page 1 of {member}"))?;

    let mut cooling = match workbooks.iter().find(|name| is_schedule_8(name)) {
        Some(member) => cooling(&read(&mut archive, member)?).with_context(|| format!("Schedule 8D of {member}"))?,
        None => Vec::new(),
    };
    // Schedule 8D lists every thermal plant's cooling; keep the plants Page 1 has nuclear rows for.
    let nuclear: BTreeSet<u32> = generation.iter().map(|unit| unit.plant).collect();
    cooling.retain(|system| nuclear.contains(&system.plant));
    Ok(Year { generation, cooling })
}

fn read(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, member: &str) -> Res<Vec<u8>> {
    let mut bytes = Vec::new();
    archive
        .by_name(member)
        .with_context(|| format!("opening {member}"))?
        .read_to_end(&mut bytes)
        .with_context(|| format!("reading {member}"))?;
    Ok(bytes)
}

/// A member's file name, lower-cased.
fn file_name(member: &str) -> String {
    Path::new(member).file_name().map_or_else(String::new, |name| name.to_string_lossy().to_ascii_lowercase())
}

fn is_workbook(member: &str) -> bool {
    let name = file_name(member);
    [".xls", ".xlsx", ".xlsm"].iter().any(|extension| name.ends_with(extension))
}

/// `f906920_2003.xls`, `eia923December2008.xls`, `EIA923 SCHEDULES 2_3_4_5 Final 2010.xls`,
/// `EIA923_Schedules_2_3_4_5_M_12_2024_Final.xlsx`.
fn is_generation(member: &str) -> bool {
    let name = file_name(member);
    name.contains("2_3_4_5") || name.starts_with("f906920") || name.starts_with("eia923december")
}

/// `SCHEDULE 3A 5A 8A 8B 8C 8D 8E 8F 2010 on NOV 30 2011.xls`,
/// `EIA923_Schedule_8_Annual_Envir_Infor_2024_Final.xlsx`.
fn is_schedule_8(member: &str) -> bool {
    let name = file_name(member);
    name.contains("schedule_8") || name.contains("8d")
}

fn generation(bytes: &[u8]) -> Res<Vec<Generation>> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes)).context("opening the workbook")?;
    let range = workbook.worksheet_range(GENERATION_SHEET).with_context(|| format!("sheet {GENERATION_SHEET:?}"))?;
    let (header, rows) = table(&range)?;
    let plant = column(&header, "plantid")?;
    let unit = column(&header, "nuclearunitid")?;
    let fuel = column(&header, "reportedfueltypecode")?;
    let mut netgen = [0; 12];
    for (slot, (short, long)) in netgen.iter_mut().zip(MONTHS) {
        *slot = header
            .iter()
            .position(|key| key.strip_prefix("netgen").is_some_and(|month| month == short || month == long))
            .with_context(|| format!("no net generation column for {long}"))?;
    }

    let mut units: Vec<Generation> = Vec::new();
    for row in rows {
        let Some(plant) = plant_id(row, plant)? else { continue };
        if text(cell(row, fuel)) != "NUC" || plant == STATE_INCREMENT {
            continue;
        }
        let unit = text(cell(row, unit));
        ensure!(!is_blank(&unit), "plant {plant}'s nuclear row has no unit ID");
        let mut net_mwh = [None; 12];
        for (slot, &column) in net_mwh.iter_mut().zip(&netgen) {
            *slot = value(cell(row, column)).with_context(|| format!("plant {plant} unit {unit}"))?;
        }
        // EIA sometimes splits a unit's month across two rows (plant 6122 in June 2004), so a
        // unit's rows are summed into one.
        match units.iter_mut().find(|known| known.plant == plant && known.unit == unit) {
            Some(known) => {
                for (total, more) in known.net_mwh.iter_mut().zip(net_mwh) {
                    *total = match (*total, more) {
                        (Some(a), Some(b)) => Some(a + b),
                        (a, b) => a.or(b),
                    };
                }
            }
            None => units.push(Generation { plant, unit, net_mwh }),
        }
    }
    Ok(units)
}

fn cooling(bytes: &[u8]) -> Res<Vec<Cooling>> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes)).context("opening the workbook")?;
    let sheet = workbook
        .sheet_names()
        .into_iter()
        .find(|sheet| sheet == "Cooling Operations" || sheet.starts_with("8D"))
        .context("no Schedule 8D sheet")?;
    let range = workbook.worksheet_range(&sheet).with_context(|| format!("sheet {sheet:?}"))?;
    let (header, rows) = table(&range)?;
    // 2008 and 2009 report one annual peak per season, with no months to read.
    let Ok(month) = column(&header, "month") else { return Ok(Vec::new()) };
    let plant = column(&header, "plantid")?;
    let system = column(&header, "coolingsystemid")?;
    let temperatures = [
        prefixed(&header, "intakeaveragetemperature")?,
        prefixed(&header, "intakemaximumtemperature")?,
        prefixed(&header, "dischargeaveragetemperature")?,
        prefixed(&header, "dischargemaximumtemperature")?,
    ];

    let mut systems = Vec::new();
    for row in rows {
        let Some(plant) = plant_id(row, plant)? else { continue };
        let system = text(cell(row, system));
        let month_text = text(cell(row, month));
        let month: u32 = month_text.parse().with_context(|| format!("plant {plant} system {system}: month {month_text:?}"))?;
        ensure!((1..=12).contains(&month), "plant {plant} system {system}: month {month}");
        let mut temps = [None; 4];
        for (slot, &column) in temps.iter_mut().zip(&temperatures) {
            // A plant that didn't measure files 0 °F as often as `.`; no cooling water is that cold.
            *slot = value(cell(row, column))
                .with_context(|| format!("plant {plant} system {system} month {month}"))?
                .filter(|temperature| *temperature != 0.0);
        }
        let [intake_avg_f, intake_max_f, discharge_avg_f, discharge_max_f] = temps;
        systems.push(Cooling {
            plant,
            system,
            month,
            intake_avg_f,
            intake_max_f,
            discharge_avg_f,
            discharge_max_f,
        });
    }
    Ok(systems)
}

/// The header, as column keys, and the rows below it. EIA puts a title above the header, so the
/// header is the first row with a `Plant ID` cell.
fn table(range: &Range<Data>) -> Res<(Vec<String>, impl Iterator<Item = &[Data]>)> {
    let mut rows = range.rows();
    let header = rows.by_ref().find(|row| row.iter().any(|cell| key(cell) == "plantid")).context("no header with a Plant ID column")?;
    Ok((header.iter().map(key).collect(), rows))
}

/// A header cell as a column key: lower-case letters and digits only, so `Nuclear Unit I.D.` and
/// `Nuclear Unit Id` are both `nuclearunitid`.
fn key(cell: &Data) -> String {
    text(cell).chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

fn column(header: &[String], name: &str) -> Res<usize> {
    header.iter().position(|key| key == name).with_context(|| format!("no {name} column"))
}

/// The column whose key starts with `prefix`, for names that carry a unit (`… Temperature (ºF)`).
fn prefixed(header: &[String], prefix: &str) -> Res<usize> {
    header.iter().position(|key| key.starts_with(prefix)).with_context(|| format!("no {prefix} column"))
}

fn cell(row: &[Data], column: usize) -> &Data {
    row.get(column).unwrap_or(&Data::Empty)
}

/// The row's plant, `None` for a row without one (EIA's notes below a table).
fn plant_id(row: &[Data], column: usize) -> Res<Option<u32>> {
    let plant = text(cell(row, column));
    if plant.is_empty() {
        return Ok(None);
    }
    plant.parse().map(Some).with_context(|| format!("plant ID {plant:?}"))
}

/// A cell as text, trimmed, with a whole float written as an integer (`.xls` stores unit IDs and
/// plant IDs as floats).
fn text(cell: &Data) -> String {
    match cell {
        Data::Float(value) if value.fract() == 0.0 => format!("{value:.0}"),
        other => other.to_string().trim().to_owned(),
    }
}

/// EIA's blank: `.`, or nothing.
fn is_blank(text: &str) -> bool {
    text.is_empty() || text == "."
}

/// A numeric cell, `None` when blank.
fn value(cell: &Data) -> Res<Option<f64>> {
    match cell {
        Data::Empty => Ok(None),
        Data::Float(value) => Ok(Some(*value)),
        Data::Int(value) => Ok(Some(f64::from(i32::try_from(*value).with_context(|| format!("{value} is out of range"))?))),
        Data::String(text) if is_blank(text.trim()) => Ok(None),
        Data::String(text) => text.trim().replace(',', "").parse().map(Some).with_context(|| format!("{text:?} is not a number")),
        other => bail!("{other:?} is not a number"),
    }
}

impl Year {
    /// Fails when a nuclear row names a unit the units catalog lacks.
    ///
    /// # Errors
    ///
    /// Listing every unknown (plant, unit).
    pub fn check(&self, units: &Units) -> Void {
        let unknown: Vec<String> = self
            .generation
            .iter()
            .filter(|unit| {
                units
                    .by_eia(&EiaGenerator {
                        plant: unit.plant,
                        generator: unit.unit.clone(),
                    })
                    .is_none()
            })
            .map(|unit| format!("{} {}", unit.plant, unit.unit))
            .collect();
        ensure!(unknown.is_empty(), "EIA-923 names nuclear units catalog/units.csv lacks (plant unit): {}", unknown.join(", "));
        Ok(())
    }
}

/// The day a year's records carry, January 1, so the raw store keeps the newest body per year.
///
/// # Errors
///
/// When `year` is out of chrono's range.
pub fn date(year: i32) -> Res<NaiveDate> {
    NaiveDate::from_ymd_opt(year, 1, 1).with_context(|| format!("year {year}"))
}

/// Each year's newest stored zip in `raw`, by its hash. A year's newest record may be a 404 (a
/// try at the folder the file has left), so a year keeps the newest record that has a body.
///
/// # Errors
///
/// When the manifest can't be read.
pub fn stored(raw: &RawStore) -> Res<BTreeMap<i32, Hash>> {
    let mut years = BTreeMap::new();
    for record in raw.records()? {
        if record.series == Series::Eia923
            && let Some(hash) = record.sha256
        {
            years.insert(record.date.year(), hash);
        }
    }
    Ok(years)
}

/// The zip's path on eia.gov. EIA-906/920 files cover the years before 2008.
fn path(year: i32, archived: bool) -> String {
    let folder = if archived { "archive/xls" } else { "xls" };
    let prefix = if year < 2008 { "f906920" } else { "f923" };
    format!("{FOLDER}/{folder}/{prefix}_{year}.zip")
}

/// Fetches `year`'s zip into the raw store, through a fetcher pointed at [`BASE_URL`]. EIA keeps
/// the current year to date and the newest final year under `xls/` and moves a year to
/// `archive/xls/` once a newer final year replaces it, so a year from `current_year - 1` on is
/// tried under `xls/` first and an older one under `archive/xls/`, each falling back to the other
/// on a 404.
///
/// # Errors
///
/// As for [`Fetcher::run`]: a 403 stops it.
pub async fn fetch(fetcher: &mut Fetcher, year: i32, current_year: i32) -> Res<Summary> {
    let date = date(year)?;
    let recent = year >= current_year - 1;
    let mut summary = Summary::default();
    for archived in [!recent, recent] {
        let tried = fetcher.dated_file(Series::Eia923, &path(year, archived), date).await?;
        summary += tried;
        if tried.missing == 0 {
            break;
        }
    }
    Ok(summary)
}
