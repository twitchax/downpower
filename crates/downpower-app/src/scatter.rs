//! Small multiples of a scatter (PRD-0010 T-005): one panel per category on shared axes, since the
//! dataviz skill caps an all-pairs form at three categories. A panel's dots are one SVG path of
//! zero-length, round-capped strokes in a stretched viewBox, which `vector-effect:
//! non-scaling-stroke` keeps round, so thousands of dots cost one element. The pointer takes the
//! nearest dot within reach, and the readout names it.

use std::fmt::Write as _;

use leptos::prelude::*;

use crate::chart::{Figure, Table, TableView};

/// The viewBox a panel's dots are drawn in, as wide as it is tall at 4:3.
const WIDTH: f64 = 1000.0;
const HEIGHT: f64 = 750.0;

/// How far the pointer reaches for a dot, in pixels.
const REACH: f64 = 12.0;

/// A dot: where it sits, as fractions of its panel's width from the left and height from the top,
/// the point it draws, and whether that point lies beyond the y axis and sits on its edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub point: usize,
    pub beyond: bool,
}

/// One category's panel: its CSS class, its title, and its dots.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub class: String,
    pub title: String,
    pub dots: Vec<Dot>,
}

/// Everything the panels draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Scatter {
    pub panels: Vec<Panel>,
    /// Along x, each tick's place as a fraction from the left, and its label.
    pub x_ticks: Vec<(f64, String)>,
    /// Along y, top first, each tick's place as a fraction from the top, and its label.
    pub y_ticks: Vec<(f64, String)>,
    /// The dots beyond the y axis, drawn on its edge.
    pub beyond: usize,
}

/// A panel's dots as path data: those inside the axis, then those on its edge.
#[must_use]
pub fn paths(dots: &[Dot]) -> (String, String) {
    let (mut inside, mut edge) = (String::new(), String::new());
    for dot in dots {
        let path = if dot.beyond { &mut edge } else { &mut inside };
        let _ = write!(path, "M{:.1},{:.1}h0", dot.x * WIDTH, dot.y * HEIGHT);
    }
    (inside, edge)
}

/// The dot nearest a pointer at `x`, `y` pixels in a panel `width` by `height` pixels, if one is
/// within reach.
#[must_use]
pub fn nearest(dots: &[Dot], x: f64, y: f64, width: f64, height: f64) -> Option<Dot> {
    dots.iter()
        .map(|dot| (dot, (dot.x * width - x).hypot(dot.y * height - y)))
        .filter(|(_, distance)| *distance <= REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(dot, _)| *dot)
}

/// A point's readout: its heading and its lines.
pub type Readout = (String, Vec<String>);

/// A figure of small multiples: the caption from `spec`, a panel per category, and the table when
/// `table` is on. `describe` gives the readout of the point a hovered dot draws.
pub(crate) fn figure(spec: Figure, scatter: Memo<Option<(Scatter, Table)>>, table: Memo<bool>, describe: Callback<usize, Option<Readout>>) -> impl IntoView {
    let rows = Memo::new(move |_| scatter.get().map(|(_, table)| table));
    let panels = move || {
        let (scatter, _) = scatter.get()?;
        let Scatter { panels, x_ticks, y_ticks, .. } = scatter;
        Some(
            panels
                .into_iter()
                .map(|panel| view! { <ScatterPanel panel x_ticks=x_ticks.clone() y_ticks=y_ticks.clone() describe /> })
                .collect_view(),
        )
    };
    view! {
        <figure class="scatter" id=spec.id>
            <figcaption class="row">
                <span class="label">{spec.label}</span>
                <span class="meta">{spec.meta}</span>
            </figcaption>
            <div class="facets">{panels}</div>
            {move || {
                let beyond = scatter.with(|scatter| scatter.as_ref().map_or(0, |(scatter, _)| scatter.beyond));
                (beyond > 0).then(|| view! { <p class="meta">{format!("{beyond} unit-months past the y axis sit on its edge, square.")}</p> })
            }}
            {move || table.get().then(|| view! { <TableView table=rows /> })}
        </figure>
    }
}

/// One panel: its title, its dots and gridlines, its axes, and the hovered dot's readout.
#[component]
fn ScatterPanel(panel: Panel, x_ticks: Vec<(f64, String)>, y_ticks: Vec<(f64, String)>, describe: Callback<usize, Option<Readout>>) -> impl IntoView {
    let hovered = RwSignal::new(None::<Dot>);
    let plot = NodeRef::<leptos::html::Div>::new();
    let (inside, edge) = paths(&panel.dots);
    let count = panel.dots.len();
    let dots = StoredValue::new(panel.dots);
    let mut grid = String::new();
    for (y, _) in &y_ticks {
        let _ = write!(grid, "M0,{:.1}H{WIDTH}", y * HEIGHT);
    }
    for (x, _) in &x_ticks {
        let _ = write!(grid, "M{:.1},0V{HEIGHT}", x * WIDTH);
    }
    let class = panel.class;
    let y_labels = y_ticks
        .into_iter()
        .map(|(y, label)| view! { <span class="y-tick" style:top=format!("{:.2}%", y * 100.0)>{label}</span> })
        .collect_view();
    let x_labels = x_ticks
        .into_iter()
        .map(|(x, label)| view! { <span class="tick" class:end=crate::state::hangs_left(x) style:left=format!("{:.2}%", x * 100.0)>{label}</span> })
        .collect_view();
    let ring = move || {
        hovered
            .get()
            .map(|dot| view! { <path class="dot-hover" d=format!("M{:.1},{:.1}h0", dot.x * WIDTH, dot.y * HEIGHT)></path> })
    };
    let readout = move || {
        let dot = hovered.get()?;
        let (heading, lines) = describe.run(dot.point)?;
        let (left, right) = crate::tooltip::beside(&format!("{:.2}%", dot.x * 100.0), dot.x > 0.5);
        let lines = lines.into_iter().map(|line| view! { <div class="value">{line}</div> }).collect_view();
        Some(view! {
            <div class="tooltip" role="status" style:left=left style:right=right style:top=format!("{:.2}%", dot.y * 100.0)>
                <div class="meta">{heading}</div>
                {lines}
            </div>
        })
    };
    view! {
        <div class="facet">
            <div class="row facet-title">
                <span class=format!("swatch line-key {class}")></span>
                <span>{panel.title}</span>
                <span class="meta">{format!("{count} unit-months")}</span>
            </div>
            <div
                class="scatter-plot"
                node_ref=plot
                on:pointermove=move |event| {
                    let Some(plot) = plot.get() else { return };
                    let (width, height) = (f64::from(plot.client_width()), f64::from(plot.client_height()));
                    let found = dots.with_value(|dots| nearest(dots, f64::from(event.offset_x()), f64::from(event.offset_y()), width, height));
                    hovered.set(found);
                }
                on:pointerleave=move |_| hovered.set(None)
            >
                <svg viewBox=format!("0 0 {WIDTH} {HEIGHT}") preserveAspectRatio="none" role="img" aria-label="A scatter of unit-months; the table view sums them by temperature.">
                    <path class="gridline" d=grid></path>
                    <path class=format!("dots {class}") d=inside></path>
                    <path class=format!("dots beyond {class}") d=edge></path>
                    {ring}
                </svg>
                <div class="y-axis" aria-hidden="true">{y_labels}</div>
                {readout}
            </div>
            <div class="axis" aria-hidden="true">{x_labels}</div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const fn dot(x: f64, y: f64, point: usize, beyond: bool) -> Dot {
        Dot { x, y, point, beyond }
    }

    #[test]
    fn a_panels_dots_are_two_paths_of_zero_length_strokes() {
        let (inside, edge) = paths(&[dot(0.5, 0.5, 0, false), dot(0.25, 0.0, 1, true), dot(0.0, 1.0, 2, false)]);
        assert_eq!(inside, "M500.0,375.0h0M0.0,750.0h0");
        assert_eq!(edge, "M250.0,0.0h0");
    }

    #[test]
    fn the_pointer_takes_the_nearest_dot_within_reach() {
        let dots = [dot(0.5, 0.5, 0, false), dot(0.52, 0.5, 1, false)];
        // A 400 by 300 panel: the dots sit at (200, 150) and (208, 150).
        assert_eq!(nearest(&dots, 207.0, 151.0, 400.0, 300.0).map(|dot| dot.point), Some(1));
        assert_eq!(nearest(&dots, 199.0, 150.0, 400.0, 300.0).map(|dot| dot.point), Some(0));
        assert_eq!(nearest(&dots, 100.0, 150.0, 400.0, 300.0), None, "nothing within 12 pixels");
    }
}
