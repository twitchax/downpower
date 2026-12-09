//! Reading EIA-860's zips, for `capacity` and `cooling`.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use anyhow::Context as _;
use calamine::Data;

/// The first member of `zip` whose lowercase name `matches`, described as `what` in errors.
pub fn member(zip: &Path, what: &str, matches: impl Fn(&str) -> bool) -> anyhow::Result<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(File::open(zip).with_context(|| format!("opening {}", zip.display()))?)?;
    let index = (0..archive.len())
        .find(|&index| archive.name_for_index(index).is_some_and(|member| member.is_ok_and(|member| matches(&member.to_ascii_lowercase()))))
        .with_context(|| format!("{} has no {what}", zip.display()))?;
    let mut bytes = Vec::new();
    archive.by_index(index)?.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// A spreadsheet or dBase cell as text, trimmed.
pub fn text(cell: &Data) -> String {
    match cell {
        Data::Float(value) if value.fract() == 0.0 => format!("{value:.0}"),
        other => other.to_string().trim().to_owned(),
    }
}
