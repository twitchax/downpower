//! EIA-923's annual zips (PRD-0010 T-001): Page 1's per-unit monthly net generation and Schedule
//! 8D's monthly cooling-water temperatures, in each layout from 2003 on. The fixtures, and the
//! script that writes them, are in `tests/fixtures/eia923`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use pretty_assertions::assert_eq;

use downpower_ingest::eia923::{self, Cooling, Generation};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/eia923/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn generation(plant: u32, unit: &str, net_mwh: [Option<f64>; 12]) -> Generation {
    Generation { plant, unit: unit.to_owned(), net_mwh }
}

fn months(values: [f64; 12]) -> [Option<f64>; 12] {
    values.map(Some)
}

fn cooling(plant: u32, system: &str, month: u32, temps: [Option<f64>; 4]) -> Cooling {
    let [intake_avg_f, intake_max_f, discharge_avg_f, discharge_max_f] = temps;
    Cooling {
        plant,
        system: system.to_owned(),
        month,
        intake_avg_f,
        intake_max_f,
        discharge_avg_f,
        discharge_max_f,
    }
}

#[test]
fn uat_eia923_parse_reads_the_906_920_layout_of_2003_without_schedule_8() {
    let year = eia923::parse(&fixture("f906920_2003.zip")).unwrap();

    // The coal row and plant 99999's state-level increment are dropped; float unit IDs read as text.
    assert_eq!(
        year.generation,
        [
            generation(
                46,
                "2",
                months([
                    801_234.0, 722_000.5, 790_000.0, 512_000.0, 0.0, -3_210.0, 640_000.0, 650_500.0, 700_000.0, 790_000.0, 780_000.0, 805_000.0
                ])
            ),
            generation(
                46,
                "3",
                months([
                    790_000.0, 790_000.0, 790_000.0, 790_000.0, 790_000.0, 790_000.0, 655_000.0, 641_000.0, 770_000.0, 770_000.0, 770_000.0, 770_000.0
                ])
            ),
        ]
    );
    assert_eq!(year.cooling, []);
}

#[test]
fn uat_eia923_parse_skips_the_annual_cooling_sheet_of_2008_and_2009() {
    let year = eia923::parse(&fixture("f923_2009.zip")).unwrap();

    // The generation workbook's extension is upper-case `.XLS` this year.
    assert_eq!(year.generation, [generation(46, "1", months([900_000.0; 12]))]);
    assert_eq!(year.cooling, [], "an annual Schedule 8D has no months to read");
}

#[test]
fn uat_eia923_parse_reads_the_2010_xls_layout_with_monthly_cooling() {
    let year = eia923::parse(&fixture("f923_2010.zip")).unwrap();

    assert_eq!(
        year.generation,
        [generation(
            46,
            "1",
            months([
                900_000.0, 820_000.0, 905_000.0, 870_000.0, 880_000.0, 760_000.0, 621_000.0, 459_000.0, 767_000.0, 890_000.0, 880_000.0, 905_000.0
            ])
        )]
    );
    // Plant 3 (Barry) burns coal, so its cooling system isn't kept.
    assert_eq!(
        year.cooling,
        [
            cooling(46, "SITE", 7, [Some(88.0), Some(92.0), Some(90.0), Some(91.0)]),
            cooling(46, "SITE", 8, [Some(89.0), Some(92.0), Some(89.0), Some(91.0)]),
        ]
    );
}

#[test]
fn uat_eia923_parse_reads_the_2011_xlsx_layout() {
    let year = eia923::parse(&fixture("f923_2011.zip")).unwrap();

    assert_eq!(
        year.generation,
        [generation(
            46,
            "2",
            months([
                900_001.0, 820_002.0, 905_003.0, 870_004.0, 880_005.0, 760_006.0, 700_007.0, 690_008.0, 767_009.0, 890_010.0, 880_011.0, 905_012.0
            ])
        )]
    );
    assert_eq!(year.cooling, [cooling(46, "SITE", 6, [Some(84.0), Some(88.0), Some(90.0), Some(90.0)])]);
}

#[test]
fn uat_eia923_parse_reads_the_2024_layout_with_blanks_and_without_puerto_rico() {
    let year = eia923::parse(&fixture("f923_2024.zip")).unwrap();

    // December is `.` (not yet reported), the gas row has unit `.`, and Puerto Rico's sheet is ignored.
    let mut bf3 = months([
        899_000.0, 385_000.0, 162_000.0, 904_000.0, 914_000.0, 834_000.0, 877_000.0, 875_000.0, 860_000.0, 669_000.0, 905_000.0, 0.0,
    ]);
    bf3[11] = None;
    assert_eq!(
        year.generation,
        [generation(46, "3", bf3), generation(869, "2", months([700_000.0; 12])), generation(6001, "1", months([600_000.0; 12]))]
    );
    assert_eq!(
        year.cooling,
        [
            cooling(46, "SITE", 7, [Some(87.0), Some(90.0), Some(89.0), Some(90.0)]),
            cooling(6001, "PLANT", 7, [None; 4]),
            cooling(869, "PLANT", 7, [Some(75.0), Some(81.0), Some(95.0), Some(99.0)]),
        ]
    );
}

#[test]
fn uat_eia923_parse_fails_on_a_zip_without_a_generation_workbook() {
    let error = eia923::parse(&fixture("../eia/nuc_status.txt")).unwrap_err();
    assert!(format!("{error:#}").contains("zip"), "{error:#}");
}
