//! `cargo xtask cooling`: each unit's cooling systems from EIA-860 into `catalog/cooling.csv`
//! (DESIGN.md Decision 48). EIA-860 has no generator-to-cooling link: a generator links to a
//! stand-in boiler (`NSS1`) on the association file's `Boiler Generator` sheet, and the boiler to a
//! cooling ID on its `Boiler Cooling` sheet. The systems are on the equipment file's `Cooling`
//! sheet.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Cursor;
use std::path::Path;

use anyhow::{Context as _, ensure};
use calamine::{Reader as _, Xlsx};

use downpower_ingest::cooling::{self, CsvRow};
use downpower_ingest::units::{EiaGenerator, Units};

use crate::eia860::{member, text};

/// The files that between them link every unit, newest first: 2025 carries the retired units EIA
/// still lists (with `RE` rows), 2020 adds Indian Point 2 and 3 and Duane Arnold, 2016 Pilgrim,
/// and 2012 Kewaunee and Vermont Yankee.
pub const YEARS: [i32; 4] = [2025, 2020, 2016, 2012];

/// Each unit's row from the newest of `years` whose files, `eia860{year}.zip` in `dir`, link it,
/// keeping the reviewed columns (water body, water type, note, EIA-923 cooling ID) of its row in
/// `existing`. Also
/// returns what the reviewer should look at: where EIA's water type differs from the kept one.
///
/// # Errors
///
/// When a file or sheet is missing or malformed, or no file links a unit.
pub fn build(dir: &Path, years: &[i32], units: &Units, existing: &[CsvRow]) -> anyhow::Result<(Vec<CsvRow>, Vec<String>)> {
    let tables = years.iter().map(|&year| Ok((year, Year::read(dir, year)?))).collect::<anyhow::Result<Vec<_>>>()?;
    let kept: HashMap<&str, &CsvRow> = existing.iter().map(|row| (row.docket.as_str(), row)).collect();
    let mut rows = Vec::new();
    let mut review = Vec::new();
    let mut unlinked = Vec::new();
    for unit in units.all() {
        let Some((year, systems)) = tables.iter().find_map(|(year, table)| {
            let systems = table.link(&unit.eia);
            (!systems.is_empty()).then_some((*year, systems))
        }) else {
            unlinked.push(unit.name.as_str());
            continue;
        };
        let types: BTreeSet<&str> = systems.values().flat_map(|system| system.types.iter().map(String::as_str)).collect();
        let water_type = distinct(systems.values().map(|system| system.water_type.as_str())).join("/");
        let mut row = CsvRow {
            docket: unit.docket.as_str().to_owned(),
            name: unit.name.clone(),
            cooling_ids: systems.keys().copied().collect::<Vec<_>>().join(" "),
            eia923_cooling_id: String::new(),
            types: types.into_iter().collect::<Vec<_>>().join("+"),
            water_type: water_type.clone(),
            water_source: distinct(systems.values().map(|system| system.source.as_str())).join("; "),
            water_body: String::new(),
            eia860_year: year,
            note: String::new(),
        };
        if let Some(old) = kept.get(row.docket.as_str()) {
            if old.water_type != water_type {
                review.push(format!("{}: EIA's water type is {water_type}; the row keeps {}", unit.name, old.water_type));
            }
            row.water_type.clone_from(&old.water_type);
            row.water_body.clone_from(&old.water_body);
            row.note.clone_from(&old.note);
            row.eia923_cooling_id.clone_from(&old.eia923_cooling_id);
        }
        rows.push(row);
    }
    ensure!(unlinked.is_empty(), "no EIA-860 file of {years:?} links {}", unlinked.join(", "));
    Ok((rows, review))
}

/// Rewrites `out` from the EIA-860 zips in `dir`.
///
/// # Errors
///
/// When [`build`] fails or `out` can't be read or written.
pub fn run(dir: &Path, out: &Path) -> anyhow::Result<()> {
    let units = Units::catalog()?;
    let existing = match fs::read_to_string(out) {
        Ok(text) => cooling::rows(&text).with_context(|| format!("reading {}", out.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error).with_context(|| format!("reading {}", out.display())),
    };
    let (rows, review) = build(dir, &YEARS, &units, &existing)?;
    fs::write(out, cooling::write(&rows)?).with_context(|| format!("writing {}", out.display()))?;
    let mut by_year: BTreeMap<i32, usize> = BTreeMap::new();
    for row in &rows {
        *by_year.entry(row.eia860_year).or_default() += 1;
    }
    println!("{} units, by the EIA-860 file each came from: {by_year:?}", rows.len());
    let unreviewed: Vec<&str> = rows.iter().filter(|row| row.water_body.is_empty()).map(|row| row.name.as_str()).collect();
    println!("{} rows need a water body: {unreviewed:?}", unreviewed.len());
    for line in review {
        println!("review: {line}");
    }
    Ok(())
}

/// `values` in first-seen order, without blanks or repeats.
fn distinct<'a>(values: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = Vec::new();
    for value in values {
        if !value.is_empty() && !seen.contains(&value) {
            seen.push(value);
        }
    }
    seen
}

/// One cooling system on the equipment file's `Cooling` sheet.
#[derive(Debug)]
struct System {
    /// `Cooling Type 1` to `4`, without blanks.
    types: Vec<String>,
    water_type: String,
    source: String,
}

/// One year's associations and cooling systems, keyed by plant.
#[derive(Debug, Default)]
struct Year {
    /// (plant, generator) → its boilers.
    boilers: HashMap<(u32, String), Vec<String>>,
    /// (plant, boiler) → its cooling IDs.
    coolers: HashMap<(u32, String), Vec<String>>,
    /// (plant, cooling ID) → the system.
    systems: HashMap<(u32, String), System>,
}

impl Year {
    fn read(dir: &Path, year: i32) -> anyhow::Result<Self> {
        let zip = dir.join(format!("eia860{year}.zip"));
        let mut assoc = workbook(&zip, "enviroassoc")?;
        let mut equip = workbook(&zip, "enviroequip")?;
        let mut table = Self::default();
        for row in sheet(&mut assoc, &["Boiler Generator"]).with_context(|| format!("{}", zip.display()))? {
            let Some(plant) = plant(&row)? else { continue };
            table
                .boilers
                .entry((plant, field(&row, "Generator ID")?.to_owned()))
                .or_default()
                .push(field(&row, "Boiler ID")?.to_owned());
        }
        // 2012 calls the sheet `Boiler Cooler`.
        for row in sheet(&mut assoc, &["Boiler Cooling", "Boiler Cooler"]).with_context(|| format!("{}", zip.display()))? {
            let Some(plant) = plant(&row)? else { continue };
            table
                .coolers
                .entry((plant, field(&row, "Boiler ID")?.to_owned()))
                .or_default()
                .push(field(&row, "Cooling ID")?.to_owned());
        }
        for row in sheet(&mut equip, &["Cooling"]).with_context(|| format!("{}", zip.display()))? {
            let Some(plant) = plant(&row)? else { continue };
            let mut types = Vec::new();
            for slot in 1..=4 {
                let kind = field(&row, &format!("Cooling Type {slot}"))?;
                if !kind.is_empty() {
                    types.push(kind.to_owned());
                }
            }
            let system = System {
                types,
                water_type: field(&row, "Water Type Code")?.to_owned(),
                source: field(&row, "Cooling Water Source")?.to_owned(),
            };
            table.systems.insert((plant, field(&row, "Cooling ID")?.to_owned()), system);
        }
        Ok(table)
    }

    /// The systems `generator` links to, by cooling ID.
    fn link(&self, generator: &EiaGenerator) -> BTreeMap<&str, &System> {
        let mut systems = BTreeMap::new();
        for boiler in self.boilers.get(&(generator.plant, generator.generator.clone())).into_iter().flatten() {
            for cooling in self.coolers.get(&(generator.plant, boiler.clone())).into_iter().flatten() {
                if let Some((key, system)) = self.systems.get_key_value(&(generator.plant, cooling.clone())) {
                    systems.insert(key.1.as_str(), system);
                }
            }
        }
        systems
    }
}

/// The workbook in `zip` whose lowercase name holds `name`.
fn workbook(zip: &Path, name: &str) -> anyhow::Result<Xlsx<Cursor<Vec<u8>>>> {
    let bytes = member(zip, name, |member| {
        member.contains(name) && Path::new(member).extension().is_some_and(|extension| extension.eq_ignore_ascii_case("xlsx"))
    })?;
    Xlsx::new(Cursor::new(bytes)).with_context(|| format!("reading {name} in {}", zip.display()))
}

/// The rows of the first sheet in `names`, as column → text. EIA puts a title above the header,
/// so the header is the first row that names `Plant Code`.
fn sheet(workbook: &mut Xlsx<Cursor<Vec<u8>>>, names: &[&str]) -> anyhow::Result<Vec<BTreeMap<String, String>>> {
    let name = workbook
        .sheet_names()
        .into_iter()
        .find(|sheet| names.contains(&sheet.as_str()))
        .with_context(|| format!("no sheet {names:?}"))?;
    let range = workbook.worksheet_range(&name).with_context(|| format!("sheet {name}"))?;
    let mut lines = range.rows();
    let header: Vec<String> = lines
        .by_ref()
        .find(|line| line.iter().any(|cell| text(cell) == "Plant Code"))
        .with_context(|| format!("sheet {name} has no header"))?
        .iter()
        // 2012's association sheet misspells it.
        .map(|cell| match text(cell).as_str() {
            "Cooloing ID" => "Cooling ID".to_owned(),
            column => column.to_owned(),
        })
        .collect();
    Ok(lines.map(|line| header.iter().cloned().zip(line.iter().map(text)).collect()).collect())
}

fn field<'a>(row: &'a BTreeMap<String, String>, column: &str) -> anyhow::Result<&'a str> {
    row.get(column).map(String::as_str).with_context(|| format!("no {column} column"))
}

/// The row's plant, `None` for a row without one (EIA's notes below a table).
fn plant(row: &BTreeMap<String, String>) -> anyhow::Result<Option<u32>> {
    let plant = field(row, "Plant Code")?;
    if plant.is_empty() {
        return Ok(None);
    }
    plant.parse().map(Some).with_context(|| format!("plant code {plant:?}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::fmt::Write as _;
    use std::io::{Cursor, Write as _};

    use pretty_assertions::assert_eq;
    use zip::write::SimpleFileOptions;

    use super::*;

    const UNITS: &str = "docket,name,nrc_names,en_site,en_unit,eia_plant,eia_generator,commercial,shutdown,restart,source,state
05000259,Browns Ferry 1,Browns Ferry 1,Browns Ferry,1,46,1,,,,,AL
05000260,Browns Ferry 2,Browns Ferry 2,Browns Ferry,2,46,2,,,,,AL
05000305,Kewaunee,Kewaunee,Kewaunee,1,8024,1,,,,,WI
05000261,Robinson 2,Robinson 2,Robinson,2,3251,2,,,,,SC
";

    fn escape(text: &str) -> String {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    fn column(mut index: usize) -> String {
        let mut letters = Vec::new();
        loop {
            letters.push(b'A' + u8::try_from(index % 26).unwrap());
            if index < 26 {
                break;
            }
            index = index / 26 - 1;
        }
        letters.reverse();
        String::from_utf8(letters).unwrap()
    }

    /// A minimal workbook: each sheet's rows as text, numbers written as numbers, as EIA's are.
    fn xlsx(sheets: &[(&str, Vec<Vec<&str>>)]) -> Vec<u8> {
        const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
        const DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut put = |name: &str, body: String| {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        };
        let mut types = String::new();
        let mut entries = String::new();
        let mut rels = String::new();
        for (index, (name, rows)) in sheets.iter().enumerate() {
            let number = index + 1;
            write!(
                types,
                r#"<Override PartName="/xl/worksheets/sheet{number}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
            )
            .unwrap();
            write!(entries, r#"<sheet name="{}" sheetId="{number}" r:id="rId{number}"/>"#, escape(name)).unwrap();
            write!(rels, r#"<Relationship Id="rId{number}" Type="{DOC}/worksheet" Target="worksheets/sheet{number}.xml"/>"#).unwrap();
            let mut data = String::new();
            for (row, cells) in rows.iter().enumerate() {
                let row = row + 1;
                write!(data, r#"<row r="{row}">"#).unwrap();
                for (col, cell) in cells.iter().enumerate() {
                    let at = format!("{}{row}", column(col));
                    if cell.is_empty() {
                        continue;
                    }
                    if cell.parse::<f64>().is_ok() {
                        write!(data, r#"<c r="{at}"><v>{cell}</v></c>"#).unwrap();
                    } else {
                        write!(data, r#"<c r="{at}" t="inlineStr"><is><t>{}</t></is></c>"#, escape(cell)).unwrap();
                    }
                }
                data.push_str("</row>");
            }
            put(
                &format!("xl/worksheets/sheet{number}.xml"),
                format!(r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}"><sheetData>{data}</sheetData></worksheet>"#),
            );
        }
        put(
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>{types}</Types>"#
            ),
        );
        put(
            "_rels/.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="{DOC}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
        );
        put(
            "xl/workbook.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{MAIN}" xmlns:r="{DOC}"><sheets>{entries}</sheets></workbook>"#),
        );
        put(
            "xl/_rels/workbook.xml.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}">{rels}</Relationships>"#),
        );
        zip.finish().unwrap().into_inner()
    }

    fn year_zip(dir: &Path, year: i32, members: &[(&str, Vec<u8>)]) {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in members {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        std::fs::write(dir.join(format!("eia860{year}.zip")), zip.finish().unwrap().into_inner()).unwrap();
    }

    /// 2025's layout, each sheet under a title row.
    fn layout_2025(dir: &Path) {
        year_zip(dir, 2025, &[("6_1_EnviroAssoc_Y2025.xlsx", assoc_2025()), ("6_2_EnviroEquip_Y2025.xlsx", equip_2025())]);
    }

    /// Schedule 6A's associations: Browns Ferry's units share one system, and Robinson 2 links to two.
    fn assoc_2025() -> Vec<u8> {
        fn title(what: &str) -> Vec<&str> {
            vec!["2025 Form EIA-860 Data - Schedule 6A", what]
        }
        xlsx(&[
            (
                "Boiler Generator",
                vec![
                    title("'Boiler / Generator Associations'"),
                    vec!["Utility ID", "Utility Name", "Plant Code", "Plant Name", "Boiler ID", "Generator ID", "Steam Plant Type"],
                    vec!["18642", "TVA", "46", "Browns Ferry", "NSS1", "1", "1"],
                    vec!["18642", "TVA", "46", "Browns Ferry", "NSS2", "2", "1"],
                    vec!["3046", "Duke", "3251", "H B Robinson", "NSS2", "2", "1"],
                ],
            ),
            (
                "Boiler Cooling",
                vec![
                    title("'Boiler / Cooling System Associations'"),
                    vec!["Utility ID", "Utility Name", "Plant Code", "Plant Name", "Boiler ID", "Cooling ID", "Steam Plant Type"],
                    vec!["18642", "TVA", "46", "Browns Ferry", "NSS1", "SITE", "1"],
                    vec!["18642", "TVA", "46", "Browns Ferry", "NSS2", "SITE", "1"],
                    vec!["3046", "Duke", "3251", "H B Robinson", "NSS2", "1", "1"],
                    vec!["3046", "Duke", "3251", "H B Robinson", "NSS2", "2", "1"],
                ],
            ),
        ])
    }

    /// Schedule 6D's systems.
    fn equip_2025() -> Vec<u8> {
        let header = vec![
            "Utility ID",
            "Utility Name",
            "Plant Code",
            "Plant Name",
            "State",
            "Cooling ID",
            "Cooling Status",
            "Inservice Month",
            "Inservice Year",
            "Cooling Type 1",
            "Cooling Type 2",
            "Cooling Type 3",
            "Cooling Type 4",
            "Percent Dry Cooling",
            "Cooling Water Source",
            "Cooling Water Discharge",
            "Water Source Code",
            "Water Type Code",
        ];
        xlsx(&[(
            "Cooling",
            vec![
                vec!["2025 Form EIA-860 Data - Schedule 6D, 'Cooling System Data'"],
                header,
                vec![
                    "18642",
                    "TVA",
                    "46",
                    "Browns Ferry",
                    "AL",
                    "SITE",
                    "OP",
                    "8",
                    "1974",
                    "ON",
                    "OT",
                    "",
                    "",
                    "",
                    "Tennessee River",
                    "Tennessee River",
                    "SW",
                    "FR",
                ],
                vec![
                    "3046",
                    "Duke",
                    "3251",
                    "H B Robinson",
                    "SC",
                    "1",
                    "OP",
                    "3",
                    "1960",
                    "RC",
                    "",
                    "",
                    "",
                    "",
                    "Lake Robinson",
                    "",
                    "SW",
                    "FR",
                ],
                vec![
                    "3046",
                    "Duke",
                    "3251",
                    "H B Robinson",
                    "SC",
                    "2",
                    "OP",
                    "3",
                    "1971",
                    "RC",
                    "",
                    "",
                    "",
                    "",
                    "Lake Robinson",
                    "",
                    "SW",
                    "FR",
                ],
            ],
        )])
    }

    /// 2012's layout: the association sheet is `Boiler Cooler` and spells its column `Cooloing
    /// ID`. Kewaunee appears only here; Browns Ferry 1 here too, with the code `OF` 2025 replaced.
    fn layout_2012(dir: &Path) {
        let assoc = xlsx(&[
            (
                "Boiler Generator",
                vec![
                    vec!["2012 Form EIA-860 Data - Schedule 6, 'Boiler / Generator Associations'"],
                    vec!["Utility ID", "Plant Code", "Boiler ID", "Generator ID", "Generator Association"],
                    vec!["18642", "46", "NSS1", "1", "A"],
                    vec!["4715", "8024", "NSS1", "1", "A"],
                ],
            ),
            (
                "Boiler Cooler",
                vec![
                    vec!["2012 Form EIA-860 Data - Schedule 6, 'Boiler / Cooling System Associations'"],
                    vec!["Utility ID", "Plant Code", "Boiler ID", "Cooloing ID"],
                    vec!["18642", "46", "NSS1", "SITE"],
                    vec!["4715", "8024", "NSS1", "CW"],
                ],
            ),
        ]);
        let equip = xlsx(&[(
            "Cooling",
            vec![
                vec!["2012 Form EIA-860 Data - Schedule 6, 'Cooling System Data'"],
                vec![
                    "Utility ID",
                    "Utility Name",
                    "Plant Code",
                    "Plant Name",
                    "State",
                    "Cooling ID",
                    "Cooling Status",
                    "Cooling Type 1",
                    "Cooling Type 2",
                    "Cooling Type 3",
                    "Cooling Type 4",
                    "Cooling Water Source",
                    "Percent Dry Cooling",
                    "Water Source Code",
                    "Water Type Code",
                ],
                vec!["18642", "TVA", "46", "Browns Ferry", "AL", "SITE", "OP", "OF", "OT", "", "", "Tennessee River", "", "SW", "FR"],
                vec!["4715", "Dominion", "8024", "Kewaunee", "WI", "CW", "OP", "ON", "", "", "", "Lake Michigan", "", "SW", "FR"],
            ],
        )]);
        year_zip(dir, 2012, &[("EnviroAssocY2012.xlsx", assoc), ("EnviroEquipY2012.xlsx", equip)]);
    }

    fn fixtures() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        layout_2025(dir.path());
        layout_2012(dir.path());
        dir
    }

    fn row(docket: &str, name: &str, cooling_ids: &str, types: &str, water_source: &str, eia860_year: i32) -> CsvRow {
        CsvRow {
            docket: docket.to_owned(),
            name: name.to_owned(),
            cooling_ids: cooling_ids.to_owned(),
            eia923_cooling_id: String::new(),
            types: types.to_owned(),
            water_type: "FR".to_owned(),
            water_source: water_source.to_owned(),
            water_body: String::new(),
            eia860_year,
            note: String::new(),
        }
    }

    #[test]
    fn uat_cooling_xtask_links_each_unit_from_the_newest_file_that_has_it() {
        let dir = fixtures();
        let units = Units::parse(UNITS).unwrap();

        let (rows, review) = build(dir.path(), &[2025, 2012], &units, &[]).unwrap();

        assert_eq!(
            rows,
            vec![
                row("05000259", "Browns Ferry 1", "SITE", "ON+OT", "Tennessee River", 2025),
                row("05000260", "Browns Ferry 2", "SITE", "ON+OT", "Tennessee River", 2025),
                row("05000305", "Kewaunee", "CW", "ON", "Lake Michigan", 2012),
                row("05000261", "Robinson 2", "1 2", "RC", "Lake Robinson", 2025),
            ]
        );
        assert!(review.is_empty(), "{review:?}");
    }

    #[test]
    fn uat_cooling_xtask_keeps_the_reviewed_columns_on_a_rerun() {
        let dir = fixtures();
        let units = Units::parse(UNITS).unwrap();
        let mut reviewed = row("05000259", "Browns Ferry 1", "SITE", "OF+OT", "Tennessee River", 2012);
        reviewed.water_body = "Tennessee River (Wheeler Reservoir)".to_owned();
        reviewed.note = "OT is the helper towers".to_owned();
        reviewed.eia923_cooling_id = "PLANT2".to_owned();
        let mut kewaunee = row("05000305", "Kewaunee", "CW", "ON", "Lake Michigan", 2012);
        kewaunee.water_type = "SA".to_owned();
        kewaunee.water_body = "Lake Michigan".to_owned();

        let (rows, review) = build(dir.path(), &[2025, 2012], &units, &[reviewed, kewaunee]).unwrap();

        let mut expected = row("05000259", "Browns Ferry 1", "SITE", "ON+OT", "Tennessee River", 2025);
        expected.water_body = "Tennessee River (Wheeler Reservoir)".to_owned();
        expected.note = "OT is the helper towers".to_owned();
        expected.eia923_cooling_id = "PLANT2".to_owned();
        assert_eq!(rows[0], expected);
        assert_eq!((rows[2].water_type.as_str(), rows[2].water_body.as_str()), ("SA", "Lake Michigan"));
        assert_eq!(review, vec!["Kewaunee: EIA's water type is FR; the row keeps SA".to_owned()]);
    }

    #[test]
    fn uat_cooling_xtask_fails_on_a_unit_no_file_links() {
        let dir = fixtures();
        let units = Units::parse(&format!("{UNITS}05000400,Harris 1,Harris 1,Harris,1,6015,1,,,,,NC\n")).unwrap();

        let error = format!("{:#}", build(dir.path(), &[2025, 2012], &units, &[]).unwrap_err());

        assert!(error.contains("Harris 1"), "{error}");
    }

    #[test]
    fn uat_cooling_xtask_names_a_missing_file() {
        let dir = fixtures();

        let error = format!("{:#}", build(dir.path(), &[2020], &Units::parse(UNITS).unwrap(), &[]).unwrap_err());

        assert!(error.contains("eia8602020.zip"), "{error}");
    }
}
