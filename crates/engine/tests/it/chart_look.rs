//! A chart made here says in its file how it looks and what its numbers are, so that it is the same in any program that opens it. The files
//! are made and read here.

use std::io::{Cursor, Read};
use std::sync::Arc;

use craft_xml::{El, Local};
use deckcraft_color::Rgba;
use deckcraft_engine::Session;
use deckcraft_engine::cmd::{base64_decode, base64_encode};
use deckcraft_geom::Xfrm;
use deckcraft_model::chart::{Chart, ChartType, Series};
use deckcraft_model::style::{ColorRef, Fill, Line};
use deckcraft_model::{Presentation, Shape, ShapeId, ShapeKind, defaults};
use deckcraft_render::{Image, RenderOpts, render_slide};
use serde_json::json;

/// The kinds a file has as they are: a surface is written as areas.
const KINDS: [ChartType; 19] = [
    ChartType::Column,
    ChartType::StackedColumn,
    ChartType::PercentColumn,
    ChartType::Bar,
    ChartType::StackedBar,
    ChartType::PercentBar,
    ChartType::Line,
    ChartType::LineMarkers,
    ChartType::StackedLine,
    ChartType::Area,
    ChartType::StackedArea,
    ChartType::Pie,
    ChartType::Doughnut,
    ChartType::Scatter,
    ChartType::Bubble,
    ChartType::Radar,
    ChartType::FilledRadar,
    ChartType::Stock,
    ChartType::Combo,
];

fn deck(chart: Chart) -> Presentation {
    let mut p = defaults::new_presentation(None);
    let id = ShapeId(p.alloc_id().expect("an id"));
    let slide = Arc::make_mut(&mut p.slides[0]);
    slide.shapes = vec![Shape { id, xfrm: Some(Xfrm::new(40.0, 40.0, 440.0, 330.0)), kind: ShapeKind::Chart(Box::new(chart)), ..Default::default() }];
    p
}

fn chart_of(p: &Presentation) -> &Chart {
    let ShapeKind::Chart(c) = &p.slides[0].shapes[0].kind else { panic!("a chart") };
    c
}

fn saved(chart: Chart) -> Vec<u8> {
    deckcraft_pptx::export(&deck(chart)).expect("a file")
}

fn reopened(chart: Chart) -> Chart {
    chart_of(&deckcraft_pptx::import(&saved(chart)).expect("the file opens")).clone()
}

/// A chart of `kind` with everything most charts have.
fn full(kind: ChartType) -> Chart {
    let mut c = Chart::sample(kind);
    c.title = Some("Sales & costs".into());
    c.data_labels = true;
    if !matches!(kind, ChartType::Pie | ChartType::Doughnut | ChartType::Radar | ChartType::FilledRadar) {
        c.axis_titles = (Some("Quarter".into()), Some("Amount".into()));
    }
    c
}

fn part(package: &[u8], name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(package)).expect("a package");
    let mut out = vec![];
    zip.by_name(name).unwrap_or_else(|e| panic!("{name}: {e}")).read_to_end(&mut out).expect("a part");
    out
}

/// The chart part of a file, parsed.
fn xml_of(package: &[u8]) -> El {
    craft_xml::parse(&part(package, "ppt/charts/chart1.xml")).expect("well-formed")
}

fn all<'a>(e: &'a El, name: &str, out: &mut Vec<&'a El>) {
    if e.is(Local(name)) {
        out.push(e);
    }
    e.elements().for_each(|kid| all(kid, name, out));
}

fn found<'a>(e: &'a El, name: &str) -> Vec<&'a El> {
    let mut out = vec![];
    all(e, name, &mut out);
    out
}

/// How many points of two drawings differ by more than a shade.
fn differing(a: &Image, b: &Image) -> usize {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let apart = |(a, b): (&[u8; 4], &[u8; 4])| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 6);
    a.pixels.as_chunks::<4>().0.iter().zip(b.pixels.as_chunks::<4>().0).filter(|pair| apart(*pair)).count()
}

fn draw(chart: Chart) -> Image {
    render_slide(&deck(chart), 0, &RenderOpts { scale: 1.0, ..Default::default() })
}

/// What a person can change of a chart's look, one thing at a time.
fn changed(kind: ChartType) -> Vec<(&'static str, Chart)> {
    let red = || Fill::solid(ColorRef::rgb(Rgba::rgb(200, 30, 30)));
    let change = |f: &dyn Fn(&mut Chart)| {
        let mut c = full(kind);
        f(&mut c);
        c
    };
    vec![
        ("as it comes", Chart::sample(kind)),
        ("with everything", full(kind)),
        ("in shades of one colour", change(&|c| c.palette = "monochrome1".into())),
        (
            "with large red text",
            change(&|c| (c.text_size, c.title_size, c.text_color) = (Some(16.0), Some(28.0), Some(ColorRef::rgb(Rgba::rgb(200, 30, 30))))),
        ),
        (
            "on a coloured ground",
            change(&|c| (c.chart_fill, c.plot_fill) = (Some(red()), Some(Fill::solid(ColorRef::rgb(Rgba::rgb(240, 240, 200)))))),
        ),
        ("without lines and values", change(&|c| (c.gridlines, c.y_hidden) = (false, true))),
        ("in steps of two", change(&|c| (c.y_max, c.y_major) = (Some(12.0), Some(2.0)))),
        (
            "with colours of its own",
            change(&|c| {
                for s in &mut c.series {
                    s.fill = Some(red());
                    if kind.is_line_like() {
                        s.line = Some(Line { fill: Some(red()), width: Some(4.0), ..Default::default() });
                    }
                }
            }),
        ),
        (
            "with nine series",
            change(&|c| {
                let more: Vec<Series> = c.series.iter().cycle().take(9).cloned().collect();
                c.series = more;
                // A legend names the series of a combination by their kind once it was saved.
                c.legend = c.legend.take().filter(|_| kind != ChartType::Combo);
                for (i, s) in c.series.iter_mut().enumerate() {
                    s.name = format!("Series {}", i + 1);
                    s.values.iter_mut().flatten().for_each(|v| *v += i as f64 * 0.3);
                }
            }),
        ),
    ]
}

#[test]
fn a_chart_is_drawn_the_same_after_it_was_saved() {
    let failed: Vec<String> = std::thread::scope(|scope| {
        let one = |kind: ChartType| {
            let several = |(what, chart): (&str, Chart)| {
                let n = differing(&draw(chart.clone()), &draw(reopened(chart)));
                (n > 0).then(|| format!("{kind:?} {what}: {n} points differ"))
            };
            changed(kind).into_iter().filter_map(several).collect::<Vec<_>>()
        };
        let runs: Vec<_> = KINDS.iter().map(|kind| scope.spawn(move || one(*kind))).collect();
        runs.into_iter().flat_map(|run| run.join().expect("drawn")).collect()
    });
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// What the file says of a series, without what its kind of chart gives it.
fn said(s: &Series) -> impl PartialEq + std::fmt::Debug + use<> {
    (s.name.clone(), s.values.clone(), s.x_values.clone(), s.sizes.clone(), s.data_labels, s.smooth)
}

/// The colour of its own that a series has: a line has it, or what is filled. Slices have one each.
fn color(kind: ChartType, s: &Series) -> Option<&Fill> {
    match kind {
        ChartType::Pie | ChartType::Doughnut => None,
        _ if kind.is_line_like() => s.line.as_ref()?.fill.as_ref(),
        _ => s.fill.as_ref(),
    }
}

#[test]
fn a_chart_reads_back_as_it_was_made() {
    for kind in KINDS {
        for (what, chart) in changed(kind) {
            let back = reopened(chart.clone());
            assert_eq!(back.kind, kind, "{what}");
            // The series of a combination stand in the file by their kind.
            for s in &chart.series {
                let again = back.series.iter().find(|b| b.name == s.name).unwrap_or_else(|| panic!("{kind:?} {what}: {} is there", s.name));
                assert_eq!(said(again), said(s), "{kind:?} {what}");
                assert_eq!(back.series_kind(again), chart.series_kind(s), "{kind:?} {what}");
                assert!(color(chart.series_kind(s), s).is_none() || color(kind, again) == color(kind, s), "{kind:?} {what}: {again:?}");
            }
            assert_eq!(back.series.len(), chart.series.len(), "{kind:?} {what}");
            assert_eq!((&back.title, &back.legend), (&chart.title, &chart.legend), "{kind:?} {what}");
            let without_axes = matches!(kind, ChartType::Pie | ChartType::Doughnut);
            assert!(without_axes || (back.gridlines, back.y_hidden) == (chart.gridlines, chart.y_hidden), "{kind:?} {what}");
            let numbered = matches!(kind, ChartType::Scatter | ChartType::Bubble);
            assert!(numbered || back.categories == chart.categories, "{kind:?} {what}: {:?}", back.categories);
            assert!(chart.text_color.is_none() || back.text_color == chart.text_color, "{kind:?} {what}");
        }
    }
}

/// The children the schema has, in its order.
const ORDER: [(&str, &[&str]); 12] = [
    (
        "chartSpace",
        &[
            "date1904",
            "lang",
            "roundedCorners",
            "AlternateContent",
            "style",
            "clrMapOvr",
            "pivotFmts",
            "protection",
            "chart",
            "spPr",
            "txPr",
            "externalData",
        ],
    ),
    (
        "chart",
        &["title", "autoTitleDeleted", "pivotFmts", "view3D", "floor", "sideWall", "backWall", "plotArea", "legend", "plotVisOnly", "dispBlanksAs"],
    ),
    ("title", &["tx", "layout", "overlay", "spPr", "txPr"]),
    ("legend", &["legendPos", "legendEntry", "layout", "overlay", "spPr", "txPr"]),
    (
        "ser",
        &[
            "idx",
            "order",
            "tx",
            "spPr",
            "invertIfNegative",
            "marker",
            "explosion",
            "dPt",
            "dLbls",
            "trendline",
            "errBars",
            "cat",
            "val",
            "xVal",
            "yVal",
            "smooth",
            "bubbleSize",
            "bubble3D",
        ],
    ),
    ("marker", &["symbol", "size", "spPr"]),
    (
        "dLbls",
        &[
            "numFmt",
            "spPr",
            "txPr",
            "dLblPos",
            "showLegendKey",
            "showVal",
            "showCatName",
            "showSerName",
            "showPercent",
            "showBubbleSize",
            "separator",
        ],
    ),
    (
        "catAx",
        &[
            "axId",
            "scaling",
            "delete",
            "axPos",
            "majorGridlines",
            "minorGridlines",
            "title",
            "numFmt",
            "majorTickMark",
            "minorTickMark",
            "tickLblPos",
            "spPr",
            "txPr",
            "crossAx",
            "crosses",
            "auto",
            "lblAlgn",
            "lblOffset",
            "noMultiLvlLbl",
        ],
    ),
    (
        "valAx",
        &[
            "axId",
            "scaling",
            "delete",
            "axPos",
            "majorGridlines",
            "minorGridlines",
            "title",
            "numFmt",
            "majorTickMark",
            "minorTickMark",
            "tickLblPos",
            "spPr",
            "txPr",
            "crossAx",
            "crosses",
            "crossBetween",
            "majorUnit",
            "minorUnit",
            "dispUnits",
        ],
    ),
    ("lineChart", &["grouping", "varyColors", "ser", "dLbls", "dropLines", "hiLowLines", "upDownBars", "marker", "smooth", "axId"]),
    ("barChart", &["barDir", "grouping", "varyColors", "ser", "dLbls", "gapWidth", "overlap", "serLines", "axId"]),
    ("stockChart", &["ser", "dLbls", "dropLines", "hiLowLines", "upDownBars", "axId"]),
];

#[test]
fn the_parts_of_a_chart_stand_in_the_order_of_the_schema() {
    for kind in KINDS {
        for (what, chart) in changed(kind) {
            let xml = xml_of(&saved(chart));
            for (name, order) in ORDER {
                let mut here = found(&xml, name);
                if xml.is(Local(name)) {
                    here = vec![&xml];
                }
                for e in here.into_iter().filter(|e| e.elements().next().is_some()) {
                    let at = |kid: &El| {
                        order.iter().position(|n| *n == kid.local()).unwrap_or_else(|| panic!("{kind:?} {what}: {} in {name}", kid.local()))
                    };
                    let places: Vec<usize> = e.elements().map(at).collect();
                    assert!(places.is_sorted(), "{kind:?} {what}: {name} has {:?}", e.elements().map(El::local).collect::<Vec<_>>());
                }
            }
        }
    }
}

/// The value of the cell a range of one column names in place `i`.
fn cell(sheet: &El, range: &str, i: usize) -> Option<String> {
    let place = range.strip_prefix("Sheet1!$")?;
    let (column, rest) = place.split_once('$')?;
    let first: usize = rest.split(':').next()?.parse().ok()?;
    let name = format!("{column}{}", first + i);
    let cell = found(sheet, "c").into_iter().find(|c| c.attr_local("r") == Some(name.as_str()))?;
    Some(found(cell, if cell.attr_local("t") == Some("inlineStr") { "t" } else { "v" }).first()?.text().into_owned())
}

/// The name of the one file a package holds for its chart.
fn embedded(package: &[u8]) -> String {
    let zip = zip::ZipArchive::new(Cursor::new(package)).expect("a package");
    let mut names = zip.file_names().filter(|n| n.starts_with("ppt/embeddings/"));
    let name = names.next().expect("a workbook").to_string();
    assert!(names.next().is_none() && name.ends_with(".xlsx"), "{name}");
    name
}

#[test]
fn a_chart_has_its_numbers_in_a_workbook() {
    for kind in KINDS {
        let package = saved(full(kind));
        let xml = xml_of(&package);
        let rels = String::from_utf8(part(&package, "ppt/charts/_rels/chart1.xml.rels")).expect("text");
        assert!(rels.contains("Id=\"rId1\"") && rels.contains("relationships/package\""), "{rels}");
        assert_eq!(found(&xml, "externalData").len(), 1, "{kind:?}");
        let book = part(&package, embedded(&package).as_str());
        let sheet = craft_xml::parse(&part(&book, "xl/worksheets/sheet1.xml")).expect("well-formed");
        let mut checked = 0;
        for from in found(&xml, "numRef").into_iter().chain(found(&xml, "strRef")) {
            let range = found(from, "f").first().expect("a range").text();
            for pt in found(from, "pt") {
                let i: usize = pt.attr_local("idx").and_then(|v| v.parse().ok()).expect("a place");
                let shown = found(pt, "v").first().expect("a value").text();
                assert_eq!(cell(&sheet, &range, i).as_deref(), Some(&*shown), "{kind:?} {range} {i}");
                checked += 1;
            }
        }
        assert!(checked > 0, "{kind:?}");
    }
}

#[test]
fn a_series_against_the_other_side_has_axes_of_its_own() {
    let mut chart = full(ChartType::Combo);
    if let Some(last) = chart.series.last_mut() {
        last.secondary_axis = true;
        last.values.iter_mut().flatten().for_each(|v| *v *= 100.0);
    }
    (chart.y2_min, chart.y2_max, chart.y2_major) = (Some(0.0), Some(600.0), Some(150.0));
    let package = saved(chart.clone());
    let xml = xml_of(&package);
    let ids = |group: &str| -> Vec<String> {
        let group = found(&xml, group);
        group.iter().flat_map(|g| g.children(Local("axId"))).filter_map(|a| a.attr_local("val").map(String::from)).collect()
    };
    let (bars, line) = (ids("barChart"), ids("lineChart"));
    assert_eq!((bars.len(), line.len()), (2, 2));
    assert!(bars.iter().all(|id| !line.contains(id)), "{bars:?} {line:?}");
    assert_eq!(ids("catAx").len() + ids("valAx").len(), 4);
    let back = reopened(chart.clone());
    assert_eq!(back.series.iter().map(|s| s.secondary_axis).collect::<Vec<_>>(), [false, false, true]);
    assert_eq!((back.y2_min, back.y2_max, back.y2_major), (chart.y2_min, chart.y2_max, chart.y2_major));
    assert_eq!(differing(&draw(chart), &draw(back)), 0);
}

#[test]
fn another_type_keeps_the_colour_of_a_series() {
    let red = ColorRef::rgb(Rgba::rgb(200, 30, 30));
    let mut chart = Chart::sample(ChartType::Line);
    chart.series[0].line = Some(Line { fill: Some(Fill::solid(red.clone())), width: Some(3.0), ..Default::default() });
    let mut s = Session::new();
    s.execute("file.new", &json!({})).expect("new");
    let p = deck(chart);
    let id = p.slides[0].shapes[0].id;
    s.execute("file.openBytes", &json!({"name": "a.pptx", "data": base64_encode(&deckcraft_pptx::export(&p).expect("a file"))})).expect("opened");
    s.execute("chart.type", &json!({"type": "column", "id": id.0})).expect("columns");
    let bytes = s.execute("file.saveBytes", &json!({"format": "pptx"})).expect("saved");
    let bytes = base64_decode(bytes["data"].as_str().expect("the file")).expect("base64");
    let back = deckcraft_pptx::import(&bytes).expect("the file opens");
    let first = &chart_of(&back).series[0];
    assert_eq!((chart_of(&back).kind, first.fill.as_ref()), (ChartType::Column, Some(&Fill::solid(red))));
    assert!(first.line.is_none(), "{:?}", first.line);
}

#[test]
fn slices_that_become_columns_stand_before_lines() {
    let mut s = Session::new();
    let bytes = base64_encode(&saved(full(ChartType::Pie)));
    s.execute("file.openBytes", &json!({"name": "a.pptx", "data": bytes})).expect("opened");
    let id = s.doc().expect("a presentation").doc.slides[0].shapes[0].id;
    s.execute("chart.type", &json!({"type": "column", "id": id.0})).expect("columns");
    assert!(chart_of(&s.doc().expect("a presentation").doc).gridlines);
}

#[test]
fn points_stand_at_categories_that_are_numbers() {
    let mut s = Session::new();
    s.execute("file.new", &json!({})).expect("new");
    let series = json!([{"name": "Height", "values": [1.5, 2.5, 4.0]}]);
    s.execute("insert.chart", &json!({"type": "scatter", "categories": ["2", "5", "9.5"], "series": series})).expect("a chart");
    let doc = &s.doc().expect("a presentation").doc;
    let chart = doc.slides[0].shapes.iter().find_map(|sh| if let ShapeKind::Chart(c) = &sh.kind { Some(c) } else { None }).expect("a chart");
    assert_eq!(chart.series[0].x_values, [Some(2.0), Some(5.0), Some(9.5)]);
}

/// The chart of the first slide.
fn first_chart(s: &Session) -> Chart {
    let mut shapes = s.doc().expect("a presentation").doc.slides[0].shapes.iter();
    shapes.find_map(|sh| if let ShapeKind::Chart(c) = &sh.kind { Some((**c).clone()) } else { None }).expect("a chart")
}

#[test]
fn a_combination_begins_with_its_last_series_as_a_line() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"size": [960, 540]})).expect("new");
    let series = json!([{"name": "A", "values": [1, 2]}, {"name": "B", "values": [3, 4]}, {"name": "C", "values": [5, 6]}]);
    s.execute("insert.chart", &json!({"type": "combo", "categories": ["x", "y"], "series": series})).expect("a chart");
    let kinds = |s: &Session| first_chart(s).series.iter().map(|s| s.kind).collect::<Vec<_>>();
    let mixed = [Some(ChartType::Column), Some(ChartType::Column), Some(ChartType::Line)];
    assert_eq!(kinds(&s), mixed);

    // One made of another kind becomes the same, and the colour of the last goes to its line.
    let red = Fill::solid(ColorRef::rgb(Rgba::rgb(200, 30, 30)));
    let mut plain = full(ChartType::Column);
    plain.series.iter_mut().for_each(|s| s.fill = Some(red.clone()));
    s.execute("file.openBytes", &json!({"name": "a.pptx", "data": base64_encode(&saved(plain))})).expect("opened");
    let id = s.doc().expect("a presentation").doc.slides[0].shapes[0].id;
    s.execute("chart.type", &json!({"type": "combo", "id": id.0})).expect("a combination");
    let chart = first_chart(&s);
    let (first, last) = (chart.series.first().expect("series"), chart.series.last().expect("series"));
    assert_eq!((first.kind, first.fill.as_ref()), (Some(ChartType::Column), Some(&red)));
    let shown = last.line.as_ref().and_then(|l| l.fill.as_ref()).or(last.fill.as_ref());
    assert_eq!((last.kind, shown), (Some(ChartType::Line), Some(&red)));
}

#[test]
fn categories_of_ones_own_have_no_groups_of_the_sample() {
    let mut s = Session::new();
    s.execute("file.new", &json!({"size": [960, 540]})).expect("new");
    let data = json!({"type": "treemap", "categories": ["x", "y"], "series": [{"name": "A", "values": [1, 2]}]});
    s.execute("insert.chart", &data).expect("a chart");
    assert!(first_chart(&s).category_levels.is_empty());
    let mut grouped = data;
    grouped["levels"] = json!([["one", "two"]]);
    s.execute("edit.undo", &json!({})).expect("undone");
    s.execute("insert.chart", &grouped).expect("a chart");
    assert_eq!(first_chart(&s).category_levels, [["one", "two"]]);
}
