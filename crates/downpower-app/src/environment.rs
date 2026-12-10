//! `/environment` (PRD-0009 T-004, DESIGN.md Decision 51): output lost to the environment as a
//! share of each cooling group's net capacity, by month of the year and by year, one line per group,
//! and a unit table with each unit's cooling. The page reads the shared `ViewState`'s range, layer
//! and causes, and `table=1` opens every chart's table.
//!
//! Each chart is built natively into a [`Chart`] and a [`Table`] from the data, as the trends
//! page's are, so what it shows is tested without a browser.

use std::fmt::Write as _;
use std::sync::Arc;

use leptos::prelude::*;
use leptos_router::hooks::use_query_map;

use downpower_core::cooling::Group;
use downpower_core::environment::{self as series, Cause, Causes, Season, Series, Share, UnitRow, Year};
use downpower_core::trends::DAYS_PER_YEAR;

use crate::area::{self, WIDTH};
use crate::bars;
use crate::chart::{self, Chart, Column, Figure, Line, MIN_UNIT_DAYS, MONTHS, Mark, Table, gwh, one, percent, scale, year_label};
use crate::filters::{Layers, Range, navigator};
use crate::findings::FindingsOn;
use crate::state::ViewState;
use crate::views::View;

/// A group's CSS classes: its slug with hyphens, and `dashed` for helper towers, the one group that
/// cools both ways and the one whose violet the sea's blue is nearest (`style/_groups.scss`).
fn class(group: Group) -> String {
    let dashed = if group == Group::HelperTowers { " dashed" } else { "" };
    format!("group-{}{dashed}", group.slug().replace('_', "-"))
}

/// Each group's losses to `causes` as a share of its capacity, none where it had no capacity.
fn shares(groups: &[Share; 5], causes: Causes) -> [Option<f64>; 5] {
    Group::ALL.map(|group| groups[group.index()].percent(causes))
}

/// Every group's losses to `causes` over all their capacity.
fn total(groups: &[Share; 5], causes: Causes) -> Option<f64> {
    let mut all = Share::default();
    for share in groups {
        all += *share;
    }
    all.percent(causes)
}

/// A share as a readout or a table shows it: `–` without capacity.
fn cell(value: Option<f64>) -> String {
    value.map_or_else(|| "–".to_owned(), percent)
}

/// Ends the path being drawn, if any, as a mark.
fn end(marks: &mut Vec<Mark>, class: &str, run: Option<(String, bool)>) {
    if let Some((path, partial)) = run {
        marks.push(Mark::Line { class: class.to_owned(), path, partial });
    }
}

/// One line per group through its columns' centers, in [`Group::ALL`]'s order. A segment into a
/// partial column is a faded mark of its own, a column without capacity breaks the line, and a
/// value with no neighbor is a level stroke across its column.
fn lines(columns: &[Column], values: &[[Option<f64>; 5]], top: f64) -> Vec<Mark> {
    let count = columns.len();
    let partial = |index: usize| columns.get(index).is_some_and(|column| column.partial);
    let mut marks = Vec::new();
    for group in Group::ALL {
        let class = format!("line {}", class(group));
        let point = |index: usize| {
            let value = values.get(index)?[group.index()]?;
            Some((bars::center(index, count) * WIDTH, area::y(value, top)))
        };
        // The path being drawn, and whether it runs into a partial column.
        let mut run: Option<(String, bool)> = None;
        for index in 0..count {
            let Some((x, y)) = point(index) else { continue };
            if let Some((from_x, from_y)) = index.checked_sub(1).and_then(point) {
                let faded = partial(index - 1) || partial(index);
                match &mut run {
                    Some((path, kind)) if *kind == faded => {
                        let _ = write!(path, "L{x:.1},{y:.2}");
                    }
                    _ => {
                        end(&mut marks, &class, run.take());
                        run = Some((format!("M{from_x:.1},{from_y:.2}L{x:.1},{y:.2}"), faded));
                    }
                }
            } else {
                end(&mut marks, &class, run.take());
                if point(index + 1).is_none() {
                    let (left, width) = bars::column(index, count);
                    marks.push(Mark::Line {
                        class: class.clone(),
                        path: format!("M{left:.1},{y:.2}H{:.1}", left + width),
                        partial: partial(index),
                    });
                }
            }
        }
        end(&mut marks, &class, run);
    }
    marks
}

/// The chart and table of each group's share in each of `columns`, from `groups`, one per column.
fn group_chart(columns: Vec<Column>, groups: &[[Share; 5]], causes: Causes, headings: Vec<String>, first: &str, caption: String) -> (Chart, Table) {
    let values: Vec<[Option<f64>; 5]> = groups.iter().map(|column| shares(column, causes)).collect();
    let totals: Vec<Option<f64>> = groups.iter().map(|column| total(column, causes)).collect();
    let peak = values.iter().flatten().flatten().copied().fold(0.0, f64::max);
    let (top, ticks) = scale(peak, "%");
    let marks = lines(&columns, &values, top);
    let readouts = headings
        .into_iter()
        .zip(&values)
        .zip(&totals)
        .map(|((heading, column), total)| {
            let mut shown: Vec<(Group, f64)> = Group::ALL.into_iter().filter_map(|group| Some((group, column[group.index()]?))).collect();
            // Highest first, as the lines stand; a stable sort keeps ties in the groups' order.
            shown.sort_by(|a, b| b.1.total_cmp(&a.1));
            let lines = shown
                .into_iter()
                .map(|(group, value)| Line {
                    swatch: Some(format!("key {}", class(group))),
                    value: percent(value),
                    label: group.label().to_owned(),
                })
                .collect();
            (format!("{heading} · {} of capacity, all groups", cell(*total)), lines)
        })
        .collect();
    let mut head = vec![first.to_owned(), "All groups".to_owned()];
    head.extend(Group::ALL.map(|group| group.label().to_owned()));
    let rows = columns
        .iter()
        .zip(&values)
        .zip(&totals)
        .map(|((column, values), total)| {
            let mut row = vec![column.label.clone(), cell(*total)];
            row.extend(values.iter().map(|value| cell(*value)));
            row
        })
        .collect();
    (Chart { columns, top, ticks, marks, readouts }, Table { caption, head, rows })
}

/// Each group's share of capacity by calendar month, across the range's years.
#[must_use]
pub fn loss_by_month(seasons: &[Season; 12], causes: Causes) -> (Chart, Table) {
    let columns = MONTHS
        .iter()
        .map(|month| Column {
            label: (*month).to_owned(),
            partial: false,
        })
        .collect();
    let groups: Vec<[Share; 5]> = seasons.iter().map(|season| season.groups).collect();
    let caption = "Lost output as a share of each cooling group's net capacity, by calendar month across the range".to_owned();
    group_chart(columns, &groups, causes, MONTHS.map(str::to_owned).to_vec(), "Month", caption)
}

/// Each group's share of capacity by year, starred where the days shown leave part of it out.
#[must_use]
pub fn loss_by_year(years: &[Year], causes: Causes) -> (Chart, Table) {
    let columns = years
        .iter()
        .map(|year| Column {
            label: year_label(year.year, year.partial),
            partial: year.partial,
        })
        .collect();
    let groups: Vec<[Share; 5]> = years.iter().map(|year| year.groups).collect();
    let headings = years.iter().map(|year| format!("{}{}", year.year, if year.partial { " (partial)" } else { "" })).collect();
    let caption = "Lost output as a share of each cooling group's net capacity, by year".to_owned();
    group_chart(columns, &groups, causes, headings, "Year", caption)
}

/// The unit table's rows: units with a year or more in service over the range, the largest share
/// of capacity lost to `causes` first.
#[must_use]
pub fn ranked(units: Vec<UnitRow>, causes: Causes) -> Vec<UnitRow> {
    let mut rows: Vec<UnitRow> = units.into_iter().filter(|row| row.unit_days >= MIN_UNIT_DAYS).collect();
    // Compares lost over capacity by cross-multiplying, exact in u128.
    rows.sort_by(|a, b| {
        (u128::from(b.share.lost(causes)) * u128::from(a.share.capacity_kwh))
            .cmp(&(u128::from(a.share.lost(causes)) * u128::from(b.share.capacity_kwh)))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

/// The unit table's header: a column per counted cause.
#[must_use]
pub fn unit_head(causes: Causes) -> Vec<String> {
    let mut head = ["Unit", "Cooling", "EIA codes", "Water body", "Water", "Unit-years"].map(str::to_owned).to_vec();
    head.extend(causes.iter().map(|cause| cause.label().to_owned()));
    head.push("Share of capacity".to_owned());
    head
}

/// A unit's cells after its name and group: its cooling, its unit-years, the gigawatt-hours it lost
/// to each counted cause, and their share of its capacity.
#[must_use]
pub fn unit_cells(row: &UnitRow, causes: Causes) -> Vec<String> {
    let mut cells = vec![
        row.cooling.types.clone(),
        row.cooling.water_body.clone(),
        row.cooling.water_type.label().to_owned(),
        one(f64::from(row.unit_days) / DAYS_PER_YEAR),
    ];
    cells.extend(causes.iter().map(|cause| gwh(row.share.lost_kwh[cause.index()])));
    cells.push(cell(row.share.percent(causes)));
    cells
}

#[cfg(feature = "hydrate")]
async fn load_series() -> Result<Arc<Series>, String> {
    let bytes = crate::browser::fetch("/api/environment").await?.ok_or("no environment series yet")?;
    serde_json::from_slice(&bytes).map(Arc::new).map_err(|error| error.to_string())
}

#[cfg(not(feature = "hydrate"))]
#[allow(clippy::unused_async, reason = "the browser's version awaits")]
async fn load_series() -> Result<Arc<Series>, String> {
    Err("the environment series loads in the browser".to_owned())
}

/// A group's swatch: a short line, dashed for helper towers.
fn swatch(group: Group) -> impl IntoView {
    view! {
        <span class="legend-key">
            <span class=format!("swatch line-key {}", class(group))></span>
            {group.label()}
        </span>
    }
}

/// The groups' legend, in [`Group::ALL`]'s order.
fn legend() -> AnyView {
    let items = Group::ALL.map(swatch).collect_view();
    view! { <span class="row legend-keys">{items}</span> }.into_any()
}

/// The page's figures, in order (PRD-0008 T-002).
pub const FIGURES: [Figure; 2] = [
    Figure {
        id: "loss-by-month",
        label: "Lost output by month of the year",
        meta: "% of each cooling group's net capacity, each calendar month across the range",
    },
    Figure {
        id: "loss-by-year",
        label: "Lost output by year",
        meta: "% of each cooling group's net capacity",
    },
];

/// The series and charts at a state, and what the page says beside them.
#[derive(Clone, Copy)]
struct Model {
    series: Memo<Option<Arc<Series>>>,
    charts: Memo<Option<[(Chart, Table); 2]>>,
    status: Memo<Option<String>>,
    note: Memo<Option<String>>,
}

/// Loads the environment series and builds the charts at `state`.
fn model(state: Memo<ViewState>) -> Model {
    let resource = LocalResource::new(load_series);
    let loaded = Memo::new(move |_| resource.get()?.ok());
    let charts = Memo::new(move |_| {
        let data = loaded.get()?;
        let view = state.get();
        let seasons = series::seasons(&data, view.layer, view.from, view.to);
        let years = series::years(&data, view.layer, view.from, view.to);
        Some([loss_by_month(&seasons, view.causes), loss_by_year(&years, view.causes)])
    });
    let status = Memo::new(move |_| match resource.get() {
        Some(Err(error)) => Some(error),
        Some(Ok(_)) => None,
        None => Some("loading…".to_owned()),
    });
    let note = Memo::new(move |_| {
        let last = loaded.get()?.last?;
        Some(format!(
            "* partial: the range or the data covers part of the year. The data runs through {last}, and the last 28 days await their reasons."
        ))
    });
    Model { series: loaded, charts, status, note }
}

/// Figure `index` of [`FIGURES`] at `state`.
fn draw(model: Model, state: Memo<ViewState>, index: usize) -> impl IntoView {
    let table = Memo::new(move |_| state.get().table);
    FIGURES.get(index).map(|spec| chart::figure(*spec, model.charts, index, table, Some(legend())))
}

#[component]
pub fn EnvironmentPage() -> impl IntoView {
    let query = use_query_map();
    let state = Memo::new(move |_| query.with(|query| ViewState::from_query(|name| query.get(name))));
    let model = model(state);
    let go = navigator();
    let table = Memo::new(move |_| state.get().table);
    view! {
        <header class="intro">
            <h1>"Environmental losses"</h1>
            <p class="muted">
                "Output lost to heat, weather, marine life and unspecified environmental conditions, as a share of each cooling group's net capacity. Once-through plants return their heat to the sea or a river, the rest to a pond, a lake or cooling towers. The losses are the derates the NRC's daily reports show, so what a warm intake costs a plant still at 100% power never shows here. The range, layer and causes above drive every chart."
            </p>
            <FindingsOn view=View::Environment />
        </header>
        <div class="filters">
            <Layers state />
            <Range state />
            <CauseFilter state />
        </div>
        <div class="row">
            <button class="btn" aria-pressed=move || table.get().to_string() on:click=move |_| go(ViewState { table: !table.get_untracked(), ..state.get_untracked() })>
                "Tables"
            </button>
            {move || model.status.get().map(|status| view! { <span class="meta">{status}</span> })}
            {move || model.note.get().map(|note| view! { <span class="meta">{note}</span> })}
        </div>
        {(0..FIGURES.len()).map(|index| draw(model, state, index)).collect_view()}
        <UnitTable series=model.series state />
        <Caveats />
    }
}

/// One of the page's figures alone at `state`, for a finding's page (DESIGN.md Decision 45).
#[component]
pub(crate) fn EnvironmentFigure(state: Memo<ViewState>, index: usize) -> impl IntoView {
    let model = model(state);
    view! {
        {move || model.status.get().map(|status| view! { <p class="meta">{status}</p> })}
        {draw(model, state, index)}
        {move || model.note.get().map(|note| view! { <p class="meta">{note}</p> })}
    }
}

/// The counted causes, each a toggle. Condenser inefficiency is off until a reader adds it, so the
/// environmental total means what it says (Decision 51).
#[component]
fn CauseFilter(state: Memo<ViewState>) -> impl IntoView {
    let go = navigator();
    let buttons = Cause::ALL
        .map(|cause| {
            let go = go.clone();
            let title = (cause == Cause::Condenser).then_some("Main condenser inefficiency: an equipment cause that warm cooling water can drive, off until added");
            view! {
                <button
                    class="btn"
                    aria-pressed=move || state.get().causes.contains(cause).to_string()
                    title=title
                    on:click=move |_| {
                        let view = state.get_untracked();
                        go(ViewState { causes: view.causes.toggled(cause), ..view });
                    }
                >
                    {cause.label()}
                </button>
            }
        })
        .collect_view();
    view! { <div class="row" role="group" aria-label="Causes counted">{buttons}</div> }
}

/// The unit table: each unit's cooling and what it lost to the counted causes over the range.
#[component]
fn UnitTable(series: Memo<Option<Arc<Series>>>, state: Memo<ViewState>) -> impl IntoView {
    let units = move || {
        let data = series.get()?;
        let view = state.get();
        let units = series::units(&data, view.layer, view.from, view.to);
        let mut fleet = Share::default();
        for row in &units {
            fleet += row.share;
        }
        let head = unit_head(view.causes).into_iter().map(|cell| view! { <th scope="col">{cell}</th> }).collect_view();
        let rows = ranked(units, view.causes)
            .into_iter()
            .map(|row| {
                let cells = unit_cells(&row, view.causes).into_iter().map(|cell| view! { <td>{cell}</td> }).collect_view();
                view! {
                    <tr>
                        <th scope="row">{row.name}</th>
                        <td>{swatch(row.cooling.group)}</td>
                        {cells}
                    </tr>
                }
            })
            .collect_view();
        Some(view! {
            <div class="table-scroll">
                <table class="totals cooling">
                    <caption class="meta">
                        {format!(
                            "Units with a year or more in service over the range, the largest share of capacity lost first, with GWh lost to each counted cause. All units: {} of capacity.",
                            cell(fleet.percent(view.causes))
                        )}
                    </caption>
                    <thead>
                        <tr>{head}</tr>
                    </thead>
                    <tbody>{rows}</tbody>
                </table>
            </div>
        })
    };

    view! {
        <section class="units">
            <div class="label">"By unit"</div>
            {units}
        </section>
    }
}

/// Where each unit's cooling comes from, and what a day's cause can and can't say.
#[component]
fn Caveats() -> impl IntoView {
    view! {
        <section class="caveats muted">
            <p>
                "Each unit's cooling is one reviewed row of EIA-860, from the newest file that describes it, and it stands for every year since 1999: EIA lists no nuclear plant's cooling before 2010, and the types barely change after. A plant with helper towers runs once-through but cools its discharge before it returns, mostly in summer. A pond includes the lakes and canals built for cooling, such as Turkey Point's."
            </p>
            <p>
                "A day counts under the one cause its reason is attributed to, as on every other view, so a day attributed to equipment ahead of the weather stays with equipment. Condenser inefficiency is the exception this page offers: an equipment cause warm cooling water can drive, off until added. A report of environmental conditions with nothing more said counts as unspecified, never as heat."
            </p>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use downpower_core::cooling::WaterType;
    use downpower_core::environment::{Cause, Cooling, Share};
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::chart::{MONTHS, Mark};

    /// A share of `capacity_kwh` with `lost` kWh to each cause listed.
    fn share(capacity_kwh: u64, lost: &[(Cause, u64)]) -> Share {
        let mut share = Share { capacity_kwh, ..Share::default() };
        for (cause, kwh) in lost {
            share.lost_kwh[cause.index()] = *kwh;
        }
        share
    }

    /// The marks drawn for `group`, each as its partial flag and whether it is a level stroke.
    fn lines_of(chart: &Chart, group: &str) -> Vec<(bool, bool)> {
        chart
            .marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Line { class, path, partial } if class.split(' ').any(|word| word == format!("group-{group}")) => Some((*partial, path.contains('H'))),
                _ => None,
            })
            .collect()
    }

    /// Twelve months: the sea at 1%, the river at 3% in July, helper towers at 2% in July, and no
    /// pond or tower capacity.
    fn seasons() -> [Season; 12] {
        std::array::from_fn(|index| {
            let july = index == 6;
            let mut groups = [Share::default(); 5];
            groups[Group::OnceThroughSea.index()] = share(1_000, &[(Cause::Heat, 10), (Cause::Condenser, if index == 0 { 50 } else { 0 })]);
            groups[Group::OnceThroughRiver.index()] = share(1_000, &[(Cause::Heat, if july { 30 } else { 0 })]);
            groups[Group::HelperTowers.index()] = share(1_000, &[(Cause::MarineLife, if july { 20 } else { 0 })]);
            Season {
                month: u32::try_from(index + 1).unwrap_or_default(),
                groups,
            }
        })
    }

    #[test]
    fn the_month_chart_draws_a_line_per_group_and_reads_out_the_highest_first() {
        let (chart, table) = loss_by_month(&seasons(), Causes::DEFAULT);
        assert_eq!(chart.columns.iter().map(|column| column.label.as_str()).collect::<Vec<_>>(), MONTHS);
        let classes: Vec<&str> = chart
            .marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Line { class, .. } => Some(class.as_str()),
                Mark::Rect { .. } => None,
            })
            .collect();
        assert_eq!(
            classes,
            ["line group-once-through-sea", "line group-once-through-river", "line group-helper-towers dashed"],
            "a line per group with capacity, helper towers dashed"
        );
        assert_eq!(chart.readouts[6].0, "Jul · 2.00% of capacity, all groups");
        let lines: Vec<(&str, &str, Option<&str>)> = chart.readouts[6].1.iter().map(|line| (line.label.as_str(), line.value.as_str(), line.swatch.as_deref())).collect();
        assert_eq!(
            lines,
            [
                ("Once-through, river or lake", "3.00%", Some("key group-once-through-river")),
                ("Once-through with helper towers", "2.00%", Some("key group-helper-towers dashed")),
                ("Once-through, sea or estuary", "1.00%", Some("key group-once-through-sea")),
            ],
            "the highest first, as the lines stand"
        );
        assert_eq!(table.head[..3], ["Month", "All groups", "Once-through, sea or estuary"]);
        assert_eq!(table.rows[6], ["Jul", "2.00%", "1.00%", "3.00%", "2.00%", "–", "–"], "a group without capacity reads –");
    }

    #[test]
    fn the_charts_count_condenser_inefficiency_only_when_asked() {
        let (default, _) = loss_by_month(&seasons(), Causes::DEFAULT);
        assert_eq!(default.readouts[0].1[0].value, "1.00%");
        let (all, table) = loss_by_month(&seasons(), Causes::ALL);
        assert_eq!(all.readouts[0].1[0].value, "6.00%");
        assert_eq!(table.rows[0][2], "6.00%");
    }

    #[test]
    fn the_year_chart_fades_the_way_into_a_partial_year_and_breaks_where_a_group_has_no_capacity() {
        let year = |year: i32, partial: bool, river: bool| {
            let mut groups = [Share::default(); 5];
            groups[Group::OnceThroughSea.index()] = share(1_000, &[(Cause::Heat, 10)]);
            if river {
                groups[Group::OnceThroughRiver.index()] = share(1_000, &[(Cause::Weather, 5)]);
            }
            Year { year, partial, groups }
        };
        let (chart, table) = loss_by_year(&[year(2023, false, true), year(2024, false, false), year(2025, true, true)], Causes::DEFAULT);
        assert_eq!(chart.columns.iter().map(|column| column.label.as_str()).collect::<Vec<_>>(), ["2023", "2024", "2025*"]);
        assert_eq!(lines_of(&chart, "once-through-sea"), [(false, false), (true, false)], "solid through 2024, faded into 2025");
        assert_eq!(lines_of(&chart, "once-through-river"), [(false, true), (true, true)], "a level stroke for each lone year");
        assert_eq!(chart.readouts[2].0, "2025 (partial) · 0.75% of capacity, all groups");
        assert_eq!(table.rows[1], ["2024", "1.00%", "1.00%", "–", "–", "–", "–"]);
        assert_eq!(chart.ticks.last().map(|(_, label)| label.as_str()), Some("1%"));
    }

    fn unit(name: &str, unit_days: u32, capacity_kwh: u64, heat: u64) -> UnitRow {
        UnitRow {
            docket: name.to_owned(),
            name: name.to_owned(),
            cooling: Cooling {
                group: Group::OnceThroughRiver,
                types: "ON+OT".to_owned(),
                water_type: WaterType::Fresh,
                water_body: "Tennessee River".to_owned(),
            },
            unit_days,
            share: share(capacity_kwh, &[(Cause::Heat, heat), (Cause::Condenser, 2_000_000_000)]),
        }
    }

    #[test]
    fn the_unit_table_ranks_by_share_of_capacity_and_drops_units_with_under_a_year() {
        let rows = ranked(vec![unit("A", 3_653, 1_000, 10), unit("B", 1_000, 1_000, 30), unit("C", 200, 1_000, 90)], Causes::DEFAULT);
        assert_eq!(rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(), ["B", "A"]);
    }

    #[test]
    fn a_units_cells_give_its_cooling_and_each_counted_cause() {
        let row = unit("Browns Ferry 1", 3_653, 100_000_000_000, 1_400_000_000);
        assert_eq!(
            unit_head(Causes::DEFAULT),
            [
                "Unit",
                "Cooling",
                "EIA codes",
                "Water body",
                "Water",
                "Unit-years",
                "Heat",
                "Weather",
                "Marine life",
                "Unspecified",
                "Share of capacity"
            ]
        );
        assert_eq!(unit_cells(&row, Causes::DEFAULT), ["ON+OT", "Tennessee River", "fresh", "10.0", "1400", "0", "0", "0", "1.40%"]);
        let all = unit_cells(&row, Causes::ALL);
        assert_eq!(all[8..], ["2000", "3.40%"], "condenser inefficiency adds a column and its share");
        assert_eq!(unit_head(Causes::NONE).len(), 7);
    }
}
