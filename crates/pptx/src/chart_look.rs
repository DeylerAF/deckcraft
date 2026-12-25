//! What the file of a chart made here says of its look and its numbers.
//!
//! The shared writer says what a chart shows and leaves how to the program that opens the file, which then draws it as the charts of 2007
//! were: with black grid lines, marks of other shapes and letters of one size. It gives no workbook either, so the numbers cannot be
//! changed there. [`finish`] adds the look `deckcraft_render` draws the chart with, and a workbook with its numbers.

use craft_drawingml::chart::write::chart_xml;
use craft_drawingml::chart::{Chart, ChartKept, ChartPart, ChartRel, ChartType, Series};
use craft_drawingml::style::Fill;
use craft_xml::{El, Local, Node, Writer, esc};

use crate::chart_book::Book;

const WORKBOOK: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PACKAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/package";
/// The axes the shared writer makes, and those of the series against the other side.
const VALUES: &str = "50002";
const OTHER: (&str, &str) = ("50003", "50004");

/// No fill and no line.
const PLAIN: &str = "<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>";
/// The fill of the line around a slice or a bubble: the background shows between them.
const EDGE: &str = "<a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill>";

/// Gives `chart`, that is not written as it was read, its look in a frame of `size` points and a workbook of its own. The series of `unmarked` have
/// no marks at their points in a kind of chart that has them.
pub(crate) fn finish(chart: &mut Chart, unmarked: &[usize], size: Option<(f64, f64)>) {
    if chart.verbatim || chart.kind.is_chartex() || chart.raw.is_some() && chart_xml(chart).1 {
        return;
    }
    for i in unmarked {
        if let Some(s) = chart.series.get_mut(*i) {
            s.marker = Some("none".into());
        }
    }
    (chart.raw, chart.kept) = (None, ChartKept::default());
    let book = Book::of(chart);
    if let Some(book) = &book {
        book.name_ranges(chart);
    }
    let Ok(mut root) = craft_xml::parse(&chart_xml(chart).0) else { return };
    Look::of(chart, size).dress(&mut root);
    if let Some(bytes) = book.and_then(|book| book.bytes()) {
        let name = "ppt/embeddings/Microsoft_Excel_Worksheet.xlsx";
        let rel = ChartRel { id: "rId1".into(), rel_type: PACKAGE.into(), target: format!("/{name}"), part: name.into(), external: false };
        chart.kept.rels.push(rel);
        chart.kept.parts.push(ChartPart { name: name.into(), content_type: WORKBOOK.into(), bytes, native_entry: None });
        put(&mut root, "<c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData>", &["printSettings", "userShapes", "extLst"]);
    }
    chart.raw = Some(root.to_xml());
    chart.verbatim = true;
}

/// Puts the element of `xml` into `parent` where the schema has it: before the first child named in `before`, or last. One of its name that is there
/// already makes room for it.
fn put(parent: &mut El, xml: &str, before: &[&str]) {
    let Ok(new) = craft_xml::parse(xml.as_bytes()) else { return };
    parent.children.retain(|n| !matches!(n, Node::El(e) if e.local() == new.local()));
    let at = parent.children.iter().position(|n| matches!(n, Node::El(e) if before.contains(&e.local())));
    parent.children.insert(at.unwrap_or(parent.children.len()), Node::El(new));
}

fn set(parent: &mut El, name: &str, value: &str) {
    if let Some(e) = parent.child_mut(Local(name)) {
        e.set_attr("val", value);
    }
}

/// A part of the theme's text colour, in thousandths of a percent of its light, with the rest of it white: the grey of the lines.
fn grey(part: u32) -> String {
    format!("<a:solidFill><a:schemeClr val=\"tx1\"><a:lumMod val=\"{part}\"/><a:lumOff val=\"{}\"/></a:schemeClr></a:solidFill>", 100_000 - part)
}

fn thin(fill: &str) -> String {
    format!("<c:spPr><a:ln w=\"9525\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\">{fill}<a:round/></a:ln></c:spPr>")
}

fn emu(points: f64) -> u32 {
    (points * 12_700.0).round().clamp(0.0, 20_116_800.0) as u32
}

/// The colour of series or slice `i`: the seventh begins the accents again, darker or lighter, and a chart in one colour goes through its
/// shades.
fn color_of(palette: &str, i: usize) -> String {
    let mono = palette.starts_with("monochrome");
    let change = match if mono { i } else { i / 6 } {
        0 => String::new(),
        1 => "<a:shade val=\"60000\"/>".to_string(),
        2 => "<a:tint val=\"60000\"/>".to_string(),
        n => format!("<a:lumMod val=\"{}\"/>", 100_000 - (n % 5) * 12_000),
    };
    let accent = if mono { 1 } else { i % 6 + 1 };
    format!("<a:solidFill><a:schemeClr val=\"accent{accent}\">{change}</a:schemeClr></a:solidFill>")
}

/// The same, where a program would not give it by itself.
fn further_color(palette: &str, i: usize) -> Option<String> {
    let first = if palette.starts_with("monochrome") { 1 } else { 6 };
    (i >= first).then(|| color_of(palette, i))
}

/// Whether the file has the series of a combination chart in another order: it lists them by their kind, and whoever reads it numbers them so.
fn regrouped(chart: &Chart) -> bool {
    let kinds: Vec<ChartType> = chart.series.iter().map(|s| s.kind.unwrap_or(ChartType::Column)).collect();
    let mut seen: Vec<ChartType> = Vec::new();
    let again = |kind: &ChartType| {
        let again = seen.contains(kind) && seen.last() != Some(kind);
        seen.push(*kind);
        again
    };
    chart.kind == ChartType::Combo && kinds.iter().any(again)
}

/// The fill of one colour that `fill` is, as an element.
fn solid(fill: Option<&Fill>) -> Option<String> {
    let Some(Fill::Solid { color }) = fill else { return None };
    let mut w = Writer::new();
    craft_drawingml::write::solid(&mut w, color);
    String::from_utf8(w.into_bytes()).ok()
}

struct Look<'a> {
    chart: &'a Chart,
    /// The size of the letters and of those of the title, in hundredths of a point.
    letters: u32,
    title: u32,
    ink: String,
}

impl<'a> Look<'a> {
    fn of(chart: &'a Chart, size: Option<(f64, f64)>) -> Self {
        // As it is drawn: letters that suit the frame, unless they have a size.
        let own = chart.text_size.unwrap_or_else(|| (size.map_or(264.0, |(w, h)| w.min(h)) / 22.0).clamp(7.0, 18.0));
        let hundredths = |points: f64| (points * 100.0).round().clamp(100.0, 40_000.0) as u32;
        let ink = chart.text_color.clone().map(|color| Fill::Solid { color });
        Look {
            chart,
            letters: hundredths(own),
            title: hundredths(chart.title_size.unwrap_or(own * 1.4)),
            ink: solid(ink.as_ref()).unwrap_or_else(|| grey(65_000)),
        }
    }

    fn dress(&self, root: &mut El) {
        if let Some(lang) = &self.chart.lang {
            put(root, &format!("<c:lang val=\"{}\"/>", esc(lang)), &["roundedCorners", "AlternateContent", "style", "pivotSource", "chart"]);
        }
        frame(root, self.chart.chart_fill.is_some(), &["txPr"]);
        put(root, &self.text(self.letters), &["externalData", "printSettings", "userShapes", "extLst"]);
        let Some(chart) = root.child_mut(Local("chart")) else { return };
        if let Some(title) = &self.chart.title {
            put(chart, &self.title(title, self.title, false), &["autoTitleDeleted"]);
        }
        if let Some(legend) = chart.child_mut(Local("legend")) {
            put(legend, &self.text(self.letters), &[]);
        }
        let Some(area) = chart.child_mut(Local("plotArea")) else { return };
        frame(area, self.chart.plot_fill.is_some(), &[]);
        for part in area.elements_mut() {
            match part.local().to_string().as_str() {
                "catAx" | "valAx" => self.dress_axis(part),
                "dTable" => {
                    put(part, &thin(&grey(25_000)), &[]);
                    put(part, &self.text(self.letters), &[]);
                }
                name if name.ends_with("Chart") => self.dress_group(part, name),
                _ => {}
            }
        }
        if self.chart.kind == ChartType::Combo {
            self.other_side(area);
        }
    }

    fn run(&self, name: &str, size: u32) -> String {
        format!("<a:{name} sz=\"{size}\" b=\"0\">{}</a:{name}>", self.ink)
    }

    fn text(&self, size: u32) -> String {
        let all = self.run("defRPr", size);
        format!("<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr>{all}</a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>")
    }

    /// The title `text`, read upwards when it stands beside an axis (`upright`).
    fn title(&self, text: &str, size: u32, upright: bool) -> String {
        let turn = if upright { " rot=\"-5400000\" vert=\"horz\"" } else { "" };
        let line = |line: &str| {
            format!("<a:p><a:pPr>{}</a:pPr><a:r>{}<a:t>{}</a:t></a:r></a:p>", self.run("defRPr", size), self.run("rPr", size), esc(line))
        };
        let lines: String = text.split('\n').map(line).collect();
        format!("<c:title><c:tx><c:rich><a:bodyPr{turn}/><a:lstStyle/>{lines}</c:rich></c:tx><c:overlay val=\"0\"/></c:title>")
    }

    fn dress_axis(&self, axis: &mut El) {
        let values = axis.child_attr(Local("axId"), "val") == Some(VALUES);
        let upright = matches!(axis.child_attr(Local("axPos"), "val"), Some("l" | "r"));
        for name in ["majorGridlines", "minorGridlines"] {
            if let Some(lines) = axis.child_mut(Local(name)) {
                put(lines, &thin(&grey(if name == "majorGridlines" { 15_000 } else { 5_000 })), &[]);
            }
        }
        let titles = &self.chart.axis_titles;
        if let Some(title) = if values { &titles.1 } else { &titles.0 } {
            put(axis, &self.title(title, self.letters, upright), &["numFmt", "majorTickMark"]);
        }
        set(axis, "majorTickMark", "none");
        // At the edge of the plot, also where the axis itself crosses it further in, at zero.
        set(axis, "tickLblPos", "low");
        // The lines from the middle of a radar chart are those of its values.
        let radar = matches!(self.chart.kind, ChartType::Radar | ChartType::FilledRadar);
        let line = match (values, radar) {
            (true, false) => PLAIN.to_string(),
            (_, true) => thin(&grey(15_000)),
            _ => thin(&grey(25_000)),
        };
        put(axis, &line, &["txPr", "crossAx"]);
        put(axis, &self.text(self.letters), &["crossAx"]);
        if values {
            if self.chart.y_hidden {
                set(axis, "delete", "1");
            }
            unit(axis, self.chart.y_major);
        }
    }

    fn dress_group(&self, group: &mut El, name: &str) {
        for series in group.elements_mut().filter(|e| e.is(Local("ser"))) {
            let i = series.child_attr(Local("idx"), "val").and_then(|v| v.parse().ok()).unwrap_or(0);
            if let Some(s) = self.chart.series.get(i) {
                self.dress_series(series, name, i, s);
            }
        }
        if let Some(labels) = group.child_mut(Local("dLbls")) {
            self.dress_labels(labels, name);
        }
        if let Some(lines) = group.child_mut(Local("hiLowLines")) {
            put(lines, &thin(&grey(75_000)).replace("9525", "12700"), &[]);
        }
        if let Some(bars) = group.child_mut(Local("upDownBars")) {
            for (which, fill) in [("upBars", EDGE.to_string()), ("downBars", grey(75_000))] {
                let body = format!("<c:spPr>{fill}<a:ln w=\"12700\">{}</a:ln></c:spPr>", grey(75_000));
                put(bars, &format!("<c:{which}>{body}</c:{which}>"), &["downBars"]);
            }
        }
    }

    fn dress_series(&self, series: &mut El, group: &str, i: usize, s: &Series) {
        const AFTER: [&str; 11] = ["invertIfNegative", "marker", "explosion", "dPt", "dLbls", "trendline", "errBars", "cat", "val", "xVal", "yVal"];
        let palette = &self.chart.palette;
        let further = if regrouped(self.chart) { Some(color_of(palette, i)) } else { further_color(palette, i) };
        let fill = || solid(s.fill.as_ref()).or_else(|| further.clone());
        let stated = |look: &str| format!("<c:spPr>{look}</c:spPr>");
        match group {
            "lineChart" | "scatterChart" | "radarChart" if self.chart.kind != ChartType::FilledRadar => {
                let color = solid(s.line.as_ref().and_then(|l| l.fill.as_ref())).or_else(fill).unwrap_or_default();
                // Where no line has the colour of the points, the fill does: it is not drawn.
                let line = stroke(s, &color);
                let own = if line.contains("<a:noFill/>") { color.as_str() } else { "" };
                put(series, &stated(&format!("{own}{line}")), &AFTER);
                put(series, &mark(self.chart, s, &color), &AFTER[3..]);
            }
            "stockChart" if s.line.is_none() => {
                // The dash of the last one, the close, beside the lines from the highest to the lowest.
                let color = fill().unwrap_or_default();
                let boxes = self.chart.up_down_bars && self.chart.series.len() >= 4;
                let symbol = if i + 1 == self.chart.series.len() && !boxes { "dash" } else { "none" };
                put(series, &stated(&format!("{color}<a:ln w=\"19050\"><a:noFill/></a:ln>")), &AFTER);
                put(series, &marker(symbol, &color), &AFTER[3..]);
            }
            "pieChart" | "doughnutChart" => {
                put(series, &stated(&format!("<a:ln w=\"12700\">{EDGE}</a:ln>")), &AFTER);
                self.dress_slices(series, s, true);
            }
            "bubbleChart" => {
                let color = solid(s.fill.as_ref()).unwrap_or_else(|| see_through(further.as_deref(), i));
                put(series, &stated(&format!("{color}<a:ln w=\"9525\">{EDGE}</a:ln>")), &AFTER);
            }
            "barChart" | "areaChart" | "radarChart" if s.fill.is_none() => {
                if let Some(color) = further {
                    put(series, &stated(&color), &AFTER);
                }
                self.dress_slices(series, s, false);
            }
            _ => {}
        }
        if let Some(labels) = series.child_mut(Local("dLbls")) {
            self.dress_labels(labels, group);
        }
        // Numbers are shown in the format of the cells they come from.
        if let Some(code) = &s.number_format {
            for name in ["val", "yVal"] {
                let cache = series.child_mut(Local(name)).and_then(|v| v.child_mut(Local("numRef"))).and_then(|v| v.child_mut(Local("numCache")));
                if let Some(cache) = cache {
                    put(cache, &format!("<c:formatCode>{}</c:formatCode>", esc(code)), &["ptCount"]);
                }
            }
        }
    }

    /// The slices of `series`, or its columns where each has a colour of its own: the line around them (`edge`), and the colours of those after the
    /// sixth.
    fn dress_slices(&self, series: &mut El, s: &Series, edge: bool) {
        let line = if edge { format!("<a:ln w=\"12700\">{EDGE}</a:ln>") } else { String::new() };
        for point in series.elements_mut().filter(|e| e.is(Local("dPt"))) {
            if let Some(look) = point.child_mut(Local("spPr")).filter(|_| edge) {
                put(look, &line, &[]);
            }
        }
        if !(edge || self.chart.vary_colors && self.chart.series.len() == 1) {
            return;
        }
        for at in 0..s.values.len().min(1000) {
            let Some(color) = further_color(&self.chart.palette, at).filter(|_| s.point_fills.iter().all(|(own, _)| *own != at)) else { continue };
            let kind = if edge { "bubble3D" } else { "invertIfNegative" };
            let point = format!("<c:dPt><c:idx val=\"{at}\"/><c:{kind} val=\"0\"/><c:spPr>{color}{line}</c:spPr></c:dPt>");
            let Ok(point) = craft_xml::parse(point.as_bytes()) else { continue };
            // The points stand in their order, after what they are the points of.
            let later = |e: &El| {
                e.is(Local("dPt")) && e.child_attr(Local("idx"), "val").and_then(|v| v.parse::<usize>().ok()).is_some_and(|own| own > at)
                    || ["dLbls", "trendline", "errBars", "cat", "val"].contains(&e.local())
            };
            let place = series.children.iter().position(|n| matches!(n, Node::El(e) if later(e))).unwrap_or(series.children.len());
            series.children.insert(place, Node::El(point));
        }
    }

    fn dress_labels(&self, labels: &mut El, group: &str) {
        if labels.child_attr(Local("showVal"), "val") != Some("1") {
            return;
        }
        // The slices of a pie have letters as large as the rest; everything else has them a little smaller.
        let size = if group == "pieChart" || group == "doughnutChart" { self.letters } else { (self.letters * 9 / 10).max(100) };
        let place = match group {
            "barChart" if self.chart.kind.stacked() => "ctr",
            "barChart" if self.chart.kind != ChartType::Combo => "outEnd",
            "lineChart" | "scatterChart" | "bubbleChart" => "t",
            "pieChart" => "bestFit",
            _ => "",
        };
        put(labels, PLAIN, &["txPr", "dLblPos", "showLegendKey"]);
        put(labels, &self.text(size), &["dLblPos", "showLegendKey"]);
        if !place.is_empty() {
            put(labels, &format!("<c:dLblPos val=\"{place}\"/>"), &["showLegendKey"]);
        }
    }

    /// Moves the series of a combination chart that go by the axis on the right to groups and axes of their own.
    fn other_side(&self, area: &mut El) {
        let there = |e: &El| {
            let i = e.child_attr(Local("idx"), "val").and_then(|v| v.parse::<usize>().ok());
            e.is(Local("ser")) && i.and_then(|i| self.chart.series.get(i)).is_some_and(|s| s.secondary_axis)
        };
        let all = self.chart.series.iter().filter(|s| s.secondary_axis).count();
        if all == 0 || all == self.chart.series.len() {
            return;
        }
        let mut moved = Vec::new();
        for group in area.elements_mut().filter(|e| e.local().ends_with("Chart")) {
            let mut other = group.clone();
            group.children.retain(|n| !matches!(n, Node::El(e) if there(e)));
            other.children.retain(|n| !matches!(n, Node::El(e) if e.is(Local("ser")) && !there(e)));
            if other.child(Local("ser")).is_none() {
                continue;
            }
            for (axis, id) in other.elements_mut().filter(|e| e.is(Local("axId"))).zip([OTHER.0, OTHER.1]) {
                axis.set_attr("val", id);
            }
            moved.push(Node::El(other));
        }
        area.children.retain(|n| !matches!(n, Node::El(e) if e.local().ends_with("Chart") && e.child(Local("ser")).is_none()));
        let first_axis = area.children.iter().position(|n| matches!(n, Node::El(e) if e.local().ends_with("Ax"))).unwrap_or(area.children.len());
        let mut axes: Vec<El> = area.elements().filter(|e| e.local().ends_with("Ax")).cloned().collect();
        for axis in &mut axes {
            self.turn_axis(axis);
        }
        let last_axis = first_axis + axes.len();
        area.children.splice(last_axis..last_axis, axes.into_iter().rev().map(Node::El));
        area.children.splice(first_axis..first_axis, moved);
    }

    /// Makes a copy of an axis one of those on the other side: its values at the right, its categories hidden.
    fn turn_axis(&self, axis: &mut El) {
        let c = self.chart;
        let values = axis.child_attr(Local("axId"), "val") == Some(VALUES);
        axis.children.retain(|n| !matches!(n, Node::El(e) if ["majorGridlines", "minorGridlines", "title", "majorUnit"].contains(&e.local())));
        let (own, across) = if values { (OTHER.1, OTHER.0) } else { OTHER };
        set(axis, "axId", own);
        set(axis, "crossAx", across);
        if !values {
            set(axis, "delete", "1");
            return;
        }
        set(axis, "delete", if c.y2_hidden { "1" } else { "0" });
        set(axis, "axPos", "r");
        set(axis, "crosses", "max");
        set(axis, "tickLblPos", "nextTo");
        if let Some(scale) = axis.child_mut(Local("scaling")) {
            scale.children.retain(|n| matches!(n, Node::El(e) if e.is(Local("orientation"))));
            for (name, v) in [("max", c.y2_max), ("min", c.y2_min)] {
                if let Some(v) = v.filter(|v| v.is_finite()) {
                    put(scale, &format!("<c:{name} val=\"{v}\"/>"), &["min"]);
                }
            }
        }
        let format = match c.y2_format.as_deref().filter(|f| !f.is_empty()) {
            Some(code) => format!("<c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/>", craft_xml::esc_attr(code)),
            None => "<c:numFmt formatCode=\"General\" sourceLinked=\"1\"/>".to_string(),
        };
        put(axis, &format, &["majorTickMark"]);
        unit(axis, c.y2_major);
    }
}

/// `spPr` of the chart or of its plot: without a line, and without a fill unless it has one (`filled`).
fn frame(parent: &mut El, filled: bool, before: &[&str]) {
    match parent.child_mut(Local("spPr")).filter(|_| filled) {
        Some(look) => put(look, "<a:ln><a:noFill/></a:ln>", &[]),
        None => put(parent, PLAIN, before),
    }
}

/// How far the lines of an axis stand apart, when that is fixed.
fn unit(axis: &mut El, step: Option<f64>) {
    if let Some(step) = step.filter(|v| v.is_finite() && *v > 0.0) {
        put(axis, &format!("<c:majorUnit val=\"{step}\"/>"), &["minorUnit", "dispUnits", "extLst"]);
    }
}

/// The line through the points of `s`: as wide as it is drawn, in `color`, or in the series' own when that is empty.
fn stroke(s: &Series, color: &str) -> String {
    if matches!(s.line.as_ref().and_then(|l| l.fill.as_ref()), Some(Fill::None)) {
        return "<a:ln w=\"19050\"><a:noFill/></a:ln>".into();
    }
    let width = s.line.as_ref().and_then(|l| l.width).filter(|w| w.is_finite() && *w > 0.0).unwrap_or(2.25).clamp(0.25, 20.0);
    format!("<a:ln w=\"{}\" cap=\"rnd\">{color}<a:round/></a:ln>", emu(width))
}

/// The marks at the points of `s`: round where it does not say, as they are drawn.
fn mark(chart: &Chart, s: &Series, color: &str) -> String {
    let kind = if chart.kind == ChartType::Combo { s.kind.unwrap_or(ChartType::Column) } else { chart.kind };
    let symbol = match s.marker.as_deref().filter(|m| !m.is_empty() && m.chars().all(|c| c.is_ascii_alphanumeric())) {
        Some(own) => own,
        None if matches!(kind, ChartType::LineMarkers | ChartType::Scatter) => "circle",
        None => "none",
    };
    marker(symbol, color)
}

fn marker(symbol: &str, color: &str) -> String {
    if symbol == "none" {
        return "<c:marker><c:symbol val=\"none\"/></c:marker>".into();
    }
    format!("<c:marker><c:symbol val=\"{symbol}\"/><c:size val=\"7\"/><c:spPr>{color}<a:ln><a:noFill/></a:ln></c:spPr></c:marker>")
}

/// The fill of the bubbles of series `i`: its colour, with a quarter of what is behind let through.
fn see_through(further: Option<&str>, i: usize) -> String {
    match further {
        Some(own) => own.replace("</a:schemeClr>", "<a:alpha val=\"75000\"/></a:schemeClr>"),
        None => format!("<a:solidFill><a:schemeClr val=\"accent{}\"><a:alpha val=\"75000\"/></a:schemeClr></a:solidFill>", i % 6 + 1),
    }
}
