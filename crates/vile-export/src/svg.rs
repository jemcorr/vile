//! Display list to SVG. Output is deterministic: fixed number format, fixed attribute order.

use std::fmt::Write;

use crate::display::{Anchor, DisplayList, Item, Stroke};
use crate::plan::Weight;

/// At most two decimals, no trailing zeros, no negative zero.
fn num(value: f32) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" || text.is_empty() {
        "0".into()
    } else {
        text.into()
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn paint(out: &mut String, fill: &Option<String>, stroke: &Option<Stroke>) {
    match fill {
        Some(color) => write!(out, " fill=\"{}\"", escape(color)),
        None => write!(out, " fill=\"none\""),
    }
    .unwrap();
    if let Some(stroke) = stroke {
        write!(
            out,
            " stroke=\"{}\" stroke-width=\"{}\"",
            escape(&stroke.color),
            num(stroke.width)
        )
        .unwrap();
    }
}

pub fn to_svg(list: &DisplayList, text_measure: &dyn Fn(&str, f32, Weight) -> f32) -> String {
    let (w, h) = (num(list.width), num(list.height));
    let mut out = String::new();
    writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">"
    )
    .unwrap();
    writeln!(out, "<title>{}</title>", escape(&list.title)).unwrap();
    writeln!(
        out,
        "<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"{}\"/>",
        escape(&list.background)
    )
    .unwrap();
    for item in &list.items {
        match item {
            Item::Rect {
                x,
                y,
                w,
                h,
                fill,
                stroke,
            } => {
                write!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"",
                    num(*x),
                    num(*y),
                    num(*w),
                    num(*h)
                )
                .unwrap();
                paint(&mut out, fill, stroke);
            }
            Item::RoundRect {
                x,
                y,
                w,
                h,
                radius,
                fill,
                stroke,
            } => {
                write!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"",
                    num(*x),
                    num(*y),
                    num(*w),
                    num(*h),
                    num(*radius)
                )
                .unwrap();
                paint(&mut out, fill, stroke);
            }
            Item::Path {
                points,
                fill,
                stroke,
            } => {
                out.push_str("<path d=\"");
                for (i, (x, y)) in points.iter().enumerate() {
                    let command = if i == 0 { 'M' } else { 'L' };
                    if i > 0 {
                        out.push(' ');
                    }
                    write!(out, "{command}{} {}", num(*x), num(*y)).unwrap();
                }
                out.push_str(" Z\"");
                paint(&mut out, fill, stroke);
            }
            Item::Text {
                x,
                y,
                text,
                size,
                weight,
                color,
                anchor,
                max_width,
                rotate,
            } => {
                write!(
                    out,
                    "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" font-weight=\"{}\" fill=\"{}\" text-anchor=\"{}\"",
                    num(*x),
                    num(*y),
                    escape(&list.font),
                    num(*size),
                    if *weight == Weight::Semibold { 600 } else { 400 },
                    escape(color),
                    if *anchor == Anchor::Middle { "middle" } else { "start" },
                )
                .unwrap();
                if let Some(max) = max_width
                    && text_measure(text, *size, *weight) > *max
                {
                    write!(
                        out,
                        " textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\"",
                        num(*max)
                    )
                    .unwrap();
                }
                if *rotate != 0.0 {
                    write!(
                        out,
                        " transform=\"rotate({} {} {})\"",
                        num(*rotate),
                        num(*x),
                        num(*y)
                    )
                    .unwrap();
                }
                writeln!(out, ">{}</text>", escape(text)).unwrap();
                continue;
            }
        }
        out.push_str("/>\n");
    }
    out.push_str("</svg>\n");
    out
}

/// Plans, lays out and writes the SVG for a view, measuring with the given fonts.
pub fn layer_svg(
    view: &crate::plan::LayerExportView,
    fontdb: &std::sync::Arc<usvg::fontdb::Database>,
) -> Result<String, crate::ExportError> {
    use crate::plan::Measure;
    let measure = crate::fonts::FontMeasure::new(fontdb.clone());
    let sheet = crate::plan::plan_layer_sheet(view, &measure);
    sheet.validate()?;
    let list = crate::display::build(&sheet, &measure);
    Ok(to_svg(&list, &|text, size, weight| {
        measure.text_width(text, size, weight)
    }))
}
