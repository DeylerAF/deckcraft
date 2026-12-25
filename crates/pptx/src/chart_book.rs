//! The workbook behind a chart: the sheet its numbers are changed in.

use std::fmt::Write as _;

use craft_drawingml::chart::{Chart, ChartType, Series};
use craft_opc::{PackageOut, RelsOut};
use craft_xml::{esc, esc_attr};

const SHEET: &str = "Sheet1";
const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Rows and columns of a sheet, and how many cells a workbook made here may have: the numbers of a larger chart are in its own part only.
const ROWS: usize = 1_048_576;
const COLUMNS: usize = 16_384;
const CELLS: usize = 2_000_000;

/// A column: its head in the first row, and what stands below.
struct Column {
    head: String,
    /// The number format of its cells.
    format: Option<String>,
    cells: Vec<Cell>,
}

enum Cell {
    Blank,
    Number(f64),
    Text(String),
}

/// Which columns a series has.
struct Place {
    across: usize,
    values: usize,
    sizes: Option<usize>,
}

pub(crate) struct Book {
    columns: Vec<Column>,
    places: Vec<Place>,
}

fn numbers(values: &[Option<f64>]) -> Vec<Cell> {
    values.iter().map(|v| v.filter(|v| v.is_finite()).map_or(Cell::Blank, Cell::Number)).collect()
}

/// Where the points of a scatter series stand: at 1, 2, 3… when it does not say.
fn across(s: &Series) -> Vec<Option<f64>> {
    if s.x_values.is_empty() { (1..=s.values.len()).map(|v| Some(v as f64)).collect() } else { s.x_values.clone() }
}

/// The name of column `i`: A, B, … Z, AA…
fn letters(i: usize) -> String {
    let (mut n, mut name) = (i + 1, Vec::new());
    while n > 0 {
        name.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    name.iter().rev().map(|c| char::from(*c)).collect()
}

impl Book {
    /// The sheet for `chart`: its categories first, or what its points stand at, then the values of each series below its name. `None` when it would
    /// be too large.
    pub(crate) fn of(chart: &Chart) -> Option<Book> {
        let mut columns = Vec::new();
        let mut places = Vec::new();
        let points = matches!(chart.kind, ChartType::Scatter | ChartType::Bubble);
        let shared = chart.series.windows(2).all(|pair| matches!(pair, [a, b] if across(a) == across(b)));
        let plain = |head: &str, cells| Column { head: head.to_string(), format: None, cells };
        if !points {
            let cell = |i: usize, name: &String| match name.trim().parse::<f64>() {
                // Numbers and dates stay numbers when they have a format to be shown in.
                Ok(v) if chart.category_format.is_some() && v.is_finite() => Cell::Number(v),
                _ => Cell::Text(chart.category_label(i)),
            };
            let cells = chart.categories.iter().enumerate().map(|(i, name)| cell(i, name)).collect();
            columns.push(Column { head: String::new(), format: chart.category_format.clone(), cells });
        } else if let Some(first) = chart.series.first().filter(|_| shared) {
            columns.push(plain("", numbers(&across(first))));
        }
        for s in &chart.series {
            if points && !shared {
                columns.push(plain("", numbers(&across(s))));
            }
            let first = if points && !shared { columns.len().saturating_sub(1) } else { 0 };
            columns.push(Column { head: s.name.clone(), format: s.number_format.clone(), cells: numbers(&s.values) });
            let values = columns.len() - 1;
            let sizes = (chart.kind == ChartType::Bubble).then(|| {
                let own = if s.sizes.is_empty() { s.values.iter().map(|_| Some(1.0)).collect() } else { s.sizes.clone() };
                columns.push(plain("", numbers(&own)));
                columns.len() - 1
            });
            places.push(Place { across: first, values, sizes });
        }
        let book = Book { columns, places };
        let (rows, cells) = (book.rows(), book.columns.iter().map(|c| c.cells.len()).sum::<usize>());
        (rows < ROWS && book.columns.len() <= COLUMNS && cells <= CELLS).then_some(book)
    }

    /// Rows below the heads.
    fn rows(&self) -> usize {
        self.columns.iter().map(|c| c.cells.len()).max().unwrap_or(0)
    }

    /// Says in `chart` which cells each series comes from.
    pub(crate) fn name_ranges(&self, chart: &mut Chart) {
        let range = |i: usize| {
            let last = self.columns.get(i).map_or(1, |c| c.cells.len().max(1)) + 1;
            Some(format!("{SHEET}!${0}$2:${0}${last}", letters(i)))
        };
        for (s, place) in chart.series.iter_mut().zip(&self.places) {
            s.refs.name = Some(format!("{SHEET}!${}$1", letters(place.values)));
            s.refs.categories = range(place.across);
            s.refs.values = range(place.values);
            s.refs.sizes = place.sizes.and_then(range);
        }
    }

    /// The workbook, as a file.
    pub(crate) fn bytes(&self) -> Option<Vec<u8>> {
        let part = |name: &str| format!("application/vnd.openxmlformats-officedocument.spreadsheetml.{name}+xml");
        // The style of each column: one for each number format, after the plain one.
        let mut formats: Vec<&str> = Vec::new();
        let mut styles = Vec::new();
        for c in &self.columns {
            styles.push(match c.format.as_deref().filter(|f| !f.is_empty() && *f != "General") {
                Some(code) => {
                    1 + formats.iter().position(|f| *f == code).unwrap_or_else(|| {
                        formats.push(code);
                        formats.len() - 1
                    })
                }
                None => 0,
            });
        }
        let mut pkg = PackageOut::default();
        let mut rels = RelsOut::default();
        rels.add("officeDocument", "xl/workbook.xml", false);
        pkg.rels("", &rels);
        let mut rels = RelsOut::default();
        let sheet = rels.add("worksheet", "worksheets/sheet1.xml", false);
        rels.add("styles", "styles.xml", false);
        pkg.rels("xl/workbook.xml", &rels);
        let book = format!(
            "{HEAD}<workbook xmlns=\"{NS}\" xmlns:r=\"{NS_R}\"><sheets><sheet name=\"{SHEET}\" sheetId=\"1\" r:id=\"{sheet}\"/></sheets></workbook>"
        );
        pkg.xml_part("xl/workbook.xml", &part("sheet.main"), book.into_bytes());
        pkg.xml_part("xl/styles.xml", &part("styles"), styles_xml(&formats).into_bytes());
        pkg.xml_part("xl/worksheets/sheet1.xml", &part("worksheet"), self.sheet_xml(&styles).into_bytes());
        pkg.finish().ok()
    }

    fn sheet_xml(&self, styles: &[usize]) -> String {
        let mut x = format!("{HEAD}<worksheet xmlns=\"{NS}\"><sheetData>");
        let names: Vec<String> = (0..self.columns.len()).map(letters).collect();
        let text = |x: &mut String, at: &str, row: usize, t: &str| {
            let _ = write!(x, "<c r=\"{at}{row}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", esc(t));
        };
        x.push_str("<row r=\"1\">");
        for (name, c) in names.iter().zip(&self.columns).filter(|(_, c)| !c.head.is_empty()) {
            text(&mut x, name, 1, &c.head);
        }
        x.push_str("</row>");
        for i in 0..self.rows() {
            let row = i + 2;
            let _ = write!(x, "<row r=\"{row}\">");
            for ((name, c), style) in names.iter().zip(&self.columns).zip(styles) {
                match c.cells.get(i) {
                    Some(Cell::Number(v)) if *style == 0 => {
                        let _ = write!(x, "<c r=\"{name}{row}\"><v>{v}</v></c>");
                    }
                    Some(Cell::Number(v)) => {
                        let _ = write!(x, "<c r=\"{name}{row}\" s=\"{style}\"><v>{v}</v></c>");
                    }
                    Some(Cell::Text(t)) => text(&mut x, name, row, t),
                    Some(Cell::Blank) | None => {}
                }
            }
            x.push_str("</row>");
        }
        x.push_str("</sheetData></worksheet>");
        x
    }
}

/// The least a workbook says of its styles, with a cell format for each of the number formats.
fn styles_xml(formats: &[&str]) -> String {
    let mut x = format!("{HEAD}<styleSheet xmlns=\"{NS}\">");
    if !formats.is_empty() {
        let _ = write!(x, "<numFmts count=\"{}\">", formats.len());
        for (i, code) in formats.iter().enumerate() {
            let _ = write!(x, "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>", 164 + i, esc_attr(code));
        }
        x.push_str("</numFmts>");
    }
    x.push_str(
        "<fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>",
    );
    let _ = write!(x, "<cellXfs count=\"{}\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>", formats.len() + 1);
    for i in 0..formats.len() {
        let _ = write!(x, "<xf numFmtId=\"{}\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>", 164 + i);
    }
    x.push_str("</cellXfs></styleSheet>");
    x
}
