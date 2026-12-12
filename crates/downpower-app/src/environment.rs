//! `/environment` (PRD-0009 T-004, DESIGN.md Decision 51): output lost to the environment as a
//! share of each cooling group's net capacity, by month of the year and by year, one line per group,
//! and a unit table with each unit's cooling. The page reads the shared `ViewState`'s range, layer
//! and causes, and `table=1` opens every chart's table.
//!
//! Each chart is built natively into a [`Chart`] and a [`Table`] from the data, as the trends
//! page's are, so what it shows is tested without a browser.

use std::fmt::Write as _;
use std::sync::Arc;

use chrono::Datelike as _;
use leptos::prelude::*;
use leptos_router::hooks::use_query_map;

use downpower_core::cooling::Group;
use downpower_core::environment::{self as series, Cause, Causes, Coverage, Point, Season, Series, Share, Shortfall, UnitRow, Year};
use downpower_core::trends::DAYS_PER_YEAR;

use crate::area::{self, WIDTH};
use crate::bars;
use crate::chart::{self, Chart, Column, Figure, Line, MIN_UNIT_DAYS, MONTHS, Mark, Table, gwh, one, percent, scale_between, scale_over, tick_label, year_label};
use crate::filters::{Layers, Range, navigator};
use crate::findings::FindingsOn;
use crate::scatter::{self, Dot, Panel, Readout, Scatter};
use crate::state::ViewState;
use crate::status::thousands;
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

/// One line per group through its columns' centers, in [`Group::ALL`]'s order, on a scale from
/// `bottom` to `top`. A segment into a partial column is a faded mark of its own, a column without
/// a value breaks the line, and a value with no neighbor is a level stroke across its column.
fn lines(columns: &[Column], values: &[[Option<f64>; 5]], bottom: f64, top: f64) -> Vec<Mark> {
    let count = columns.len();
    let partial = |index: usize| columns.get(index).is_some_and(|column| column.partial);
    let mut marks = Vec::new();
    for group in Group::ALL {
        let class = format!("line {}", class(group));
        let point = |index: usize| {
            let value = values.get(index)?[group.index()]?;
            Some((bars::center(index, count) * WIDTH, area::y_in(value, bottom, top)))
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

/// What a group chart says: each column's readout heading, the table's first header and caption,
/// and what a share is a share of.
struct Words {
    headings: Vec<String>,
    first: &'static str,
    of: &'static str,
    caption: String,
}

/// The chart and table of each group's share in each of `columns`, `values` by group and
/// `totals` over every group, one of each per column.
fn group_chart(columns: Vec<Column>, values: &[[Option<f64>; 5]], totals: &[Option<f64>], words: Words) -> (Chart, Table) {
    let shown = || values.iter().flatten().flatten().copied();
    let (bottom, top, ticks) = scale_between(shown().fold(0.0, f64::min), shown().fold(0.0, f64::max), "%");
    let marks = lines(&columns, values, bottom, top);
    let readouts = words
        .headings
        .into_iter()
        .zip(values)
        .zip(totals)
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
            (format!("{heading} · {} {}, all groups", cell(*total), words.of), lines)
        })
        .collect();
    let mut head = vec![words.first.to_owned(), "All groups".to_owned()];
    head.extend(Group::ALL.map(|group| group.label().to_owned()));
    let rows = columns
        .iter()
        .zip(values)
        .zip(totals)
        .map(|((column, values), total)| {
            let mut row = vec![column.label.clone(), cell(*total)];
            row.extend(values.iter().map(|value| cell(*value)));
            row
        })
        .collect();
    (
        Chart {
            columns,
            bottom,
            top,
            ticks,
            marks,
            readouts,
        },
        Table { caption: words.caption, head, rows },
    )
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
    let values: Vec<[Option<f64>; 5]> = seasons.iter().map(|season| shares(&season.groups, causes)).collect();
    let totals: Vec<Option<f64>> = seasons.iter().map(|season| total(&season.groups, causes)).collect();
    let words = Words {
        headings: MONTHS.map(str::to_owned).to_vec(),
        first: "Month",
        of: "of capacity",
        caption: "Lost output as a share of each cooling group's net capacity, by calendar month across the range".to_owned(),
    };
    group_chart(columns, &values, &totals, words)
}

/// Each group's full-power shortfall as a share of its winter output by calendar month, from
/// `seasons` (Decision 54). A month that beats its winter reads below zero.
#[must_use]
pub fn shortfall_by_month(seasons: &[[Shortfall; 5]; 12]) -> (Chart, Table) {
    let columns = MONTHS
        .iter()
        .map(|month| Column {
            label: (*month).to_owned(),
            partial: false,
        })
        .collect();
    let values: Vec<[Option<f64>; 5]> = seasons.iter().map(|groups| Group::ALL.map(|group| groups[group.index()].percent())).collect();
    let totals: Vec<Option<f64>> = seasons
        .iter()
        .map(|groups| {
            let mut all = Shortfall::default();
            for group in groups {
                all += *group;
            }
            all.percent()
        })
        .collect();
    let words = Words {
        headings: MONTHS.map(str::to_owned).to_vec(),
        first: "Month",
        of: "of winter output",
        caption: "The full-power shortfall as a share of each cooling group's winter output, by calendar month across the range".to_owned(),
    };
    group_chart(columns, &values, &totals, words)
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
    let values: Vec<[Option<f64>; 5]> = years.iter().map(|year| shares(&year.groups, causes)).collect();
    let totals: Vec<Option<f64>> = years.iter().map(|year| total(&year.groups, causes)).collect();
    let words = Words {
        headings: years.iter().map(|year| format!("{}{}", year.year, if year.partial { " (partial)" } else { "" })).collect(),
        first: "Year",
        of: "of capacity",
        caption: "Lost output as a share of each cooling group's net capacity, by year".to_owned(),
    };
    group_chart(columns, &values, &totals, words)
}

/// Of a scatter's points, how many per thousand at each end sit past its y axis, on the edge: a
/// month EIA books to the wrong unit would otherwise flatten every other.
const PAST_THE_AXIS_PER_THOUSAND: usize = 1;

/// Where `value` sits from `low` to `high`, as a fraction, held to the axis.
fn place(value: f64, low: f64, high: f64) -> f64 {
    if high <= low { 0.0 } else { ((value - low) / (high - low)).clamp(0.0, 1.0) }
}

/// The full-power shortfall against intake temperature (Decision 56): a panel per cooling group on
/// shared axes, each dot a unit-month of `points`, and its table, the shortfall by each step of
/// intake temperature. The rare months past the y axis's ends sit on its edge.
#[must_use]
pub fn intake_scatter(series: &Series, points: &[Point]) -> (Scatter, Table) {
    let shown: Vec<(usize, &Point, f64, Group)> = points
        .iter()
        .enumerate()
        .filter_map(|(index, point)| Some((index, point, point.shortfall.percent()?, series.units.get(point.unit)?.cooling.group)))
        .collect();
    let mut percents: Vec<f64> = shown.iter().map(|(_, _, percent, _)| *percent).collect();
    percents.sort_by(f64::total_cmp);
    let past = percents.len() / 1_000 * PAST_THE_AXIS_PER_THOUSAND;
    let low = percents.get(past).copied().unwrap_or(0.0);
    let high = percents.len().checked_sub(past + 1).and_then(|index| percents.get(index)).copied().unwrap_or(0.0);
    let (bottom, top, y_ticks) = scale_between(low, high, "%");
    let temperatures = || shown.iter().map(|(_, point, _, _)| point.intake_f);
    let (cold, warm) = (temperatures().fold(f64::INFINITY, f64::min), temperatures().fold(f64::NEG_INFINITY, f64::max));
    let (left, right, x_ticks) = scale_over(cold, warm, 4, " °F");

    let panels = Group::ALL
        .map(|group| Panel {
            class: class(group),
            title: group.label().to_owned(),
            dots: shown
                .iter()
                .filter(|(_, _, _, of)| *of == group)
                .map(|(index, point, percent, _)| Dot {
                    x: place(point.intake_f, left, right),
                    y: 1.0 - place(*percent, bottom, top),
                    point: *index,
                    beyond: *percent < bottom || *percent > top,
                })
                .collect(),
        })
        .to_vec();
    let beyond = panels.iter().flat_map(|panel| &panel.dots).filter(|dot| dot.beyond).count();

    let mut head = vec!["Intake".to_owned(), "All groups".to_owned()];
    head.extend(Group::ALL.map(|group| group.label().to_owned()));
    // The table steps finer than the axis, which has a panel's width for its labels.
    let (_, _, steps) = area::ticks_over(cold, warm, 8);
    let rows = if shown.is_empty() { Vec::new() } else { bins(&steps, &shown) };
    let table = Table {
        caption: "The full-power shortfall as a share of winter output by intake temperature, with the unit-months in each".to_owned(),
        head,
        rows,
    };
    let scatter = Scatter {
        panels,
        x_ticks: x_ticks.into_iter().map(|(tick, label)| (place(tick, left, right), label)).collect(),
        y_ticks: y_ticks.into_iter().rev().map(|(tick, label)| (1.0 - place(tick, bottom, top), label)).collect(),
        beyond,
    };
    (scatter, table)
}

/// The scatter's table rows: a row per step between `steps`, the last taking its top, each
/// group's shortfall summed with its unit-months, and all groups'.
fn bins(steps: &[f64], shown: &[(usize, &Point, f64, Group)]) -> Vec<Vec<String>> {
    steps
        .windows(2)
        .enumerate()
        .map(|(index, step)| {
            let last = index + 2 == steps.len();
            let (mut all, mut groups) = (Shortfall::default(), [Shortfall::default(); 5]);
            for (_, point, _, group) in shown {
                let intake = point.intake_f;
                if intake >= step[0] && (intake < step[1] || last && intake <= step[1]) {
                    all += point.shortfall;
                    groups[group.index()] += point.shortfall;
                }
            }
            let summed = |sum: Shortfall| if sum.months == 0 { "–".to_owned() } else { format!("{} ({})", cell(sum.percent()), sum.months) };
            let mut row = vec![format!("{}–{} °F", tick_label(step[0]), tick_label(step[1])), summed(all)];
            row.extend(Group::ALL.map(|group| summed(groups[group.index()])));
            row
        })
        .collect()
}

/// A dot's readout: its unit and month, then its shortfall as a share of winter output and in
/// energy, and its intake temperature.
#[must_use]
pub fn describe(series: &Series, point: &Point) -> Readout {
    let name = series.units.get(point.unit).map_or("", |unit| unit.name.as_str());
    let month = series
        .month(usize::from(point.month))
        .map(|date| format!("{} {}", MONTHS.get(date.month0() as usize).copied().unwrap_or_default(), date.year()))
        .unwrap_or_default();
    #[allow(clippy::cast_precision_loss, reason = "a unit-month's energy, shown to a tenth of a GWh")]
    let energy = point.shortfall.kwh.unsigned_abs() as f64 / 1_000_000.0;
    let energy = if point.shortfall.kwh < 0 {
        format!("{energy:.1} GWh over its winter")
    } else {
        format!("{energy:.1} GWh short")
    };
    (
        format!("{name} · {month}"),
        vec![format!("{} of winter output", cell(point.shortfall.percent())), energy, format!("{:.1} °F intake", point.intake_f)],
    )
}

/// Energy in whole gigawatt-hours, rounded, below zero when a unit beat its winter.
fn signed_gwh(kwh: i64) -> String {
    (kwh + 500_000).div_euclid(1_000_000).to_string()
}

/// The coverage line under the shortfall: what it counts over the range and what it leaves out.
fn coverage_line(coverage: Coverage) -> String {
    let Coverage {
        months,
        excluded_months,
        excluded_cycles,
        disagreements,
    } = coverage;
    let count = |count: usize, one: &str, many: &str| format!("{} {}", thousands(count as u64), if count == 1 { one } else { many });
    format!(
        "{} counted. Left out: {} in {} without a winter at full power, and {} whose EIA generation is under half or over one and a half times the unit's capacity.",
        count(months, "full-power unit-month", "full-power unit-months"),
        thousands(excluded_months as u64),
        count(excluded_cycles, "fuel cycle", "fuel cycles"),
        thousands(disagreements as u64),
    )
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

/// The unit table's header: a column per counted cause, then the full-power shortfall.
#[must_use]
pub fn unit_head(causes: Causes) -> Vec<String> {
    let mut head = ["Unit", "Cooling", "EIA codes", "Water body", "Water", "Unit-years"].map(str::to_owned).to_vec();
    head.extend(causes.iter().map(|cause| cause.label().to_owned()));
    head.extend(["Share of capacity", "Full-power shortfall, GWh", "Of winter output"].map(str::to_owned));
    head
}

/// A unit's cells after its name and group: its cooling, its unit-years, the gigawatt-hours it lost
/// to each counted cause, their share of its capacity, and its full-power shortfall in energy and
/// against its winter output.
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
    if row.shortfall.months == 0 {
        cells.extend(["–", "–"].map(str::to_owned));
    } else {
        cells.extend([signed_gwh(row.shortfall.kwh), cell(row.shortfall.percent())]);
    }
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

/// The page's figures, in order (PRD-0008 T-002). A new one goes last, so a finding's index holds.
pub const FIGURES: [Figure; 4] = [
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
    Figure {
        id: "shortfall-by-month",
        label: "Full-power shortfall by month of the year",
        meta: "% of each cooling group's winter output, each calendar month across the range",
    },
    Figure {
        id: "shortfall-by-intake",
        label: "Full-power shortfall against intake temperature",
        meta: "% of winter output, a dot per full-power unit-month with an intake temperature (Schedule 8D, from 2010)",
    },
];

/// The series and charts at a state, and what the page says beside them. The shortfall follows
/// the range alone, so a layer or a cause doesn't rebuild it.
#[derive(Clone, Copy)]
struct Model {
    series: Memo<Option<Arc<Series>>>,
    charts: Memo<Option<[(Chart, Table); 2]>>,
    shortfall: Memo<Option<[(Chart, Table); 1]>>,
    points: Memo<Option<Arc<Vec<Point>>>>,
    scatter: Memo<Option<(Scatter, Table)>>,
    coverage: Memo<Option<Coverage>>,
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
    let range = Memo::new(move |_| state.with(|view| (view.from, view.to)));
    let shortfall = Memo::new(move |_| {
        let (from, to) = range.get();
        let data = loaded.get()?;
        Some([shortfall_by_month(&series::shortfall_seasons(&data, from, to))])
    });
    let points = Memo::new(move |_| {
        let (from, to) = range.get();
        let data = loaded.get()?;
        Some(Arc::new(series::points(&data, from, to)))
    });
    let scatter = Memo::new(move |_| {
        let (data, points) = (loaded.get()?, points.get()?);
        Some(intake_scatter(&data, &points))
    });
    let coverage = Memo::new(move |_| {
        let (from, to) = range.get();
        let data = loaded.get()?;
        Some(series::coverage(&data, from, to))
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
    Model {
        series: loaded,
        charts,
        shortfall,
        points,
        scatter,
        coverage,
        status,
        note,
    }
}

/// Figure `index` of [`FIGURES`] at `state`.
fn draw(model: Model, state: Memo<ViewState>, index: usize) -> Option<AnyView> {
    let table = Memo::new(move |_| state.get().table);
    let spec = *FIGURES.get(index)?;
    Some(match index {
        0 | 1 => chart::figure(spec, model.charts, index, table, Some(legend())).into_any(),
        2 => chart::figure(spec, model.shortfall, 0, table, Some(legend())).into_any(),
        _ => {
            let readout = Callback::new(move |point: usize| {
                let data = model.series.get()?;
                let point = *model.points.get()?.get(point)?;
                Some(describe(&data, &point))
            });
            scatter::figure(spec, model.scatter, table, readout).into_any()
        }
    })
}

/// What the shortfall counts over the range, and what it leaves out.
fn coverage(model: Model) -> impl IntoView {
    move || model.coverage.get().map(|coverage| view! { <p class="meta">{coverage_line(coverage)}</p> })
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
                "Output lost to heat, weather, marine life and unspecified environmental conditions, as a share of each cooling group's net capacity. Once-through plants return their heat to the sea or a river, the rest to a pond, a lake or cooling towers. The losses are the derates the NRC's daily reports show. What a plant still at 100% power makes short of its winter shows further down, from EIA's monthly generation. The range applies to every chart; the layer and causes apply to the derates alone."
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
        {draw(model, state, 0)}
        {draw(model, state, 1)}
        <section class="shortfall">
            <div class="label">"At full power"</div>
            <p class="muted">
                "A unit at 100% power all month can still make less than it does in winter. Each month a unit spends at full power is set against its fuel cycle's winter: the output per hour of the December, January and February it spent at full power, from EIA-923. The shortfall is what the month made under that rate, and a month that beats its winter reads below zero. No day here carries a cause, so the layer and causes don't apply."
            </p>
            {coverage(model)}
            {draw(model, state, 2)}
            {draw(model, state, 3)}
        </section>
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
        {(index >= 2).then(|| coverage(model))}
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
                            "Units with a year or more in service over the range, the largest share of capacity lost first, with GWh lost to each counted cause and the full-power shortfall against each unit's winter output. All units: {} of capacity.",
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
    use downpower_core::environment::{Cause, Cooling, Share, Shortfall};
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

    /// Each calendar month's shortfall: helper towers 4% short in July and 0.6% over in January, the
    /// sea 1% short every month, no other group.
    fn shortfall_seasons() -> [[Shortfall; 5]; 12] {
        std::array::from_fn(|index| {
            let mut groups = [Shortfall::default(); 5];
            let helper = match index {
                0 => -6,
                6 => 40,
                _ => 0,
            };
            groups[Group::HelperTowers.index()] = Shortfall {
                kwh: helper,
                winter_kwh: 1_000,
                months: 1,
            };
            groups[Group::OnceThroughSea.index()] = Shortfall { kwh: 30, winter_kwh: 3_000, months: 3 };
            groups
        })
    }

    #[test]
    fn the_shortfall_chart_reads_out_each_groups_share_of_winter_output_and_reaches_below_zero() {
        let (chart, table) = shortfall_by_month(&shortfall_seasons());

        assert_eq!((chart.bottom, chart.top), (-1.0, 4.0), "January's helper towers beat their winter");
        assert_eq!(chart.ticks.first().map(|(_, label)| label.as_str()), Some("-1%"));
        assert_eq!(chart.readouts[6].0, "Jul · 1.75% of winter output, all groups");
        let lines: Vec<(&str, &str)> = chart.readouts[6].1.iter().map(|line| (line.label.as_str(), line.value.as_str())).collect();
        assert_eq!(lines, [("Once-through with helper towers", "4.00%"), ("Once-through, sea or estuary", "1.00%")]);
        assert_eq!(table.head[..2], ["Month", "All groups"]);
        assert_eq!(table.rows[0], ["Jan", "0.60%", "1.00%", "–", "-0.60%", "–", "–"]);
        assert_eq!(
            table.caption,
            "The full-power shortfall as a share of each cooling group's winter output, by calendar month across the range"
        );
    }

    /// A series of two units, Browns Ferry 1 (helper towers) and Palo Verde 1 (a tower), for the
    /// points to name.
    fn two_units() -> Series {
        let unit = |docket: &str, name: &str, group| downpower_core::environment::UnitSeries {
            docket: docket.to_owned(),
            name: name.to_owned(),
            cooling: Cooling {
                group,
                types: "ON".to_owned(),
                water_type: WaterType::Fresh,
                water_body: "A river".to_owned(),
            },
            days: Vec::new(),
            capacity_kwh: Vec::new(),
            lost: Vec::new(),
            full_power: Vec::new(),
            disagreements: Vec::new(),
        };
        Series {
            first: "2010-01-01".parse().ok(),
            last: "2019-12-31".parse().ok(),
            units: vec![unit("05000259", "Browns Ferry 1", Group::HelperTowers), unit("05000528", "Palo Verde 1", Group::Tower)],
        }
    }

    fn point(unit: usize, month: u16, intake_f: f64, kwh: i64) -> series::Point {
        series::Point {
            unit,
            month,
            intake_f,
            shortfall: Shortfall { kwh, winter_kwh: 1_000, months: 1 },
        }
    }

    #[test]
    fn the_intake_scatter_draws_a_panel_per_group_and_pins_the_rare_extremes_to_its_edge() {
        // 999 helper-tower months from 40 to 89.9 °F, each 2% short, and one 30% short at 95 °F; one
        // tower month at 60 °F and 1% short. Of 1,001 points, one at each end lies past the axis.
        let mut points: Vec<series::Point> = (0..999_u16).map(|index| point(0, index % 120, 40.0 + f64::from(index) * 0.05, 20)).collect();
        points.push(point(0, 7, 95.0, 300));
        points.push(point(1, 6, 60.0, 10));

        let (scatter, table) = intake_scatter(&two_units(), &points);

        assert_eq!(
            scatter.panels.iter().map(|panel| (panel.class.as_str(), panel.dots.len())).collect::<Vec<_>>(),
            [
                ("group-once-through-sea", 0),
                ("group-once-through-river", 0),
                ("group-helper-towers dashed", 1_000),
                ("group-pond", 0),
                ("group-tower", 1),
            ],
            "every group's panel, in order"
        );
        assert_eq!(
            scatter.x_ticks.iter().map(|(_, label)| label.as_str()).collect::<Vec<_>>(),
            ["40", "60", "80", "100 °F"],
            "the unit once, at the top"
        );
        assert_eq!(scatter.y_ticks.first().map(|(_, label)| label.as_str()), Some("2%"), "the top tick first");
        assert_eq!(scatter.y_ticks.last().map(|(_, label)| label.as_str()), Some("0%"));
        let extreme = &scatter.panels[2].dots[999];
        assert_eq!((extreme.point, extreme.beyond, extreme.y), (999, true, 0.0), "30% sits on the 2% edge");
        let tower = &scatter.panels[4].dots[0];
        assert_eq!((tower.point, tower.beyond), (1_000, false));
        assert!((tower.x - 1.0 / 3.0).abs() < 1e-9 && (tower.y - 0.5).abs() < 1e-9, "60 °F of 40 to 100, 1% of 0 to 2: {tower:?}");
        assert_eq!(scatter.beyond, 1);
        assert_eq!(
            table.head,
            [
                "Intake",
                "All groups",
                "Once-through, sea or estuary",
                "Once-through, river or lake",
                "Once-through with helper towers",
                "Pond, lake or canal",
                "Cooling tower"
            ]
        );
        assert_eq!(table.rows[2], ["60–70 °F", "2.00% (201)", "–", "–", "2.00% (200)", "–", "1.00% (1)"]);
        assert_eq!(table.rows.len(), 6, "a row per 10 °F from 40 to 100, finer than the axis");
    }

    #[test]
    fn the_intake_scatter_of_nothing_draws_empty_panels() {
        let (scatter, table) = intake_scatter(&two_units(), &[]);
        assert_eq!(scatter.panels.iter().map(|panel| panel.dots.len()).sum::<usize>(), 0);
        assert_eq!(table.rows, Vec::<Vec<String>>::new());
    }

    #[test]
    fn a_points_readout_names_its_unit_month_and_temperature() {
        let series = two_units();
        assert_eq!(
            describe(&series, &point(0, 114, 86.0, 41)),
            (
                "Browns Ferry 1 · Jul 2019".to_owned(),
                vec!["4.10% of winter output".to_owned(), "0.0 GWh short".to_owned(), "86.0 °F intake".to_owned()]
            )
        );
        assert_eq!(describe(&series, &point(1, 0, 50.0, -2_000_000)).1[1], "2.0 GWh over its winter");
    }

    #[test]
    fn the_coverage_line_counts_what_the_shortfall_takes_and_leaves_out() {
        let line = |months, excluded_months, excluded_cycles, disagreements| {
            coverage_line(Coverage {
                months,
                excluded_months,
                excluded_cycles,
                disagreements,
            })
        };
        assert_eq!(
            line(14_170, 536, 125, 7),
            "14,170 full-power unit-months counted. Left out: 536 in 125 fuel cycles without a winter at full power, and 7 whose EIA generation is under half or over one and a half times the unit's capacity."
        );
        assert_eq!(
            line(1, 1, 1, 1),
            "1 full-power unit-month counted. Left out: 1 in 1 fuel cycle without a winter at full power, and 1 whose EIA generation is under half or over one and a half times the unit's capacity."
        );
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
            shortfall: series::Shortfall::default(),
        }
    }

    #[test]
    fn the_unit_table_ranks_by_share_of_capacity_and_drops_units_with_under_a_year() {
        let rows = ranked(vec![unit("A", 3_653, 1_000, 10), unit("B", 1_000, 1_000, 30), unit("C", 200, 1_000, 90)], Causes::DEFAULT);
        assert_eq!(rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(), ["B", "A"]);
    }

    #[test]
    fn a_units_cells_give_its_cooling_and_each_counted_cause() {
        let mut row = unit("Browns Ferry 1", 3_653, 100_000_000_000, 1_400_000_000);
        row.shortfall = Shortfall {
            kwh: 2_600_000_000,
            winter_kwh: 100_000_000_000,
            months: 90,
        };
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
                "Share of capacity",
                "Full-power shortfall, GWh",
                "Of winter output"
            ]
        );
        assert_eq!(
            unit_cells(&row, Causes::DEFAULT),
            ["ON+OT", "Tennessee River", "fresh", "10.0", "1400", "0", "0", "0", "1.40%", "2600", "2.60%"]
        );
        let all = unit_cells(&row, Causes::ALL);
        assert_eq!(all[8..10], ["2000", "3.40%"], "condenser inefficiency adds a column and its share");
        assert_eq!(unit_head(Causes::NONE).len(), 9);
        row.shortfall = Shortfall {
            kwh: -1_600_000_000,
            winter_kwh: 100_000_000_000,
            months: 3,
        };
        assert_eq!(unit_cells(&row, Causes::DEFAULT)[9..], ["-1600", "-1.60%"], "a unit that beats its winter");
        row.shortfall = Shortfall::default();
        assert_eq!(unit_cells(&row, Causes::DEFAULT)[9..], ["–", "–"], "no full-power month with a winter");
    }
}
