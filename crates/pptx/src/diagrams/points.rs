//! The points of a diagram that show it, and a layout that says where they are.
//!
//! A diagram's data part lists what it says (its nodes) and what shows it (its presentation points,
//! linked to the nodes and to each other); each shape of its drawing has the id of such a point. Its
//! layout definition says how a program places those points when it lays the diagram out.

use std::collections::{HashMap, HashSet};

use craft_xml::{El, Node};

/// The name of the choice, in a layout, between the diagram as it is drawn and any other number of nodes.
const CHOICE: &str = "asDrawn";
/// The label of the quick style and the colours of a shape.
const LABEL: &str = "node1";
/// The first number of the ids made here: those of the nodes, their links and the shapes are lower.
pub(crate) const FIRST: usize = 0x40_0000;
/// The sign of a list.
const SIGN: char = '•';
/// More shapes or nodes than this are left as they are.
const MOST: usize = 1000;

/// The parts of a diagram.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Parts {
    pub data: El,
    pub layout: El,
    pub drawing: El,
}

/// A node, in the order of the outline.
struct Item<'a> {
    id: &'a str,
    text: String,
    /// Its place among its siblings, and before it those of the nodes it is in, from 1.
    path: Vec<usize>,
    /// How many nodes it is with those in it.
    whole: usize,
}

/// What a shape shows.
enum Shown {
    Nothing,
    /// The `count` nodes from `first`: one, with those in it when `deep`.
    Node {
        first: usize,
        count: usize,
        deep: bool,
    },
    /// `siblings` whole nodes from `first`, `count` with those in them.
    Siblings {
        first: usize,
        count: usize,
        siblings: usize,
    },
    /// A presentation point that has a text or a picture of its own.
    Own(usize),
}

pub(crate) fn is(e: &El, name: &str, value: &str) -> bool {
    e.attr(name) == Some(value)
}

/// The letters of `e`, spaces and ends of lines left out, and a sign of a list that is written as one.
fn letters(e: &El) -> String {
    let all: String = e.find_all("a:t").flat_map(|t| t.deep_text().chars().collect::<Vec<_>>()).filter(|c| !c.is_whitespace()).collect();
    all.strip_prefix(SIGN).map(str::to_string).unwrap_or(all)
}

fn paragraphs(sp: &El) -> Vec<&El> {
    sp.child("dsp:txBody").map(|t| t.children("a:p").collect()).unwrap_or_default()
}

/// The nodes under the document point `document`, each before those in it.
fn outline<'a>(data: &'a El, document: &'a str) -> Option<Vec<Item<'a>>> {
    let mut texts: HashMap<&str, String> = HashMap::new();
    for p in data.child("dgm:ptLst")?.children("dgm:pt").filter(|p| matches!(p.attr("type"), None | Some("node" | "asst"))) {
        texts.insert(p.attr("modelId")?, p.child("dgm:t").map(letters).unwrap_or_default());
    }
    let mut within: HashMap<&str, Vec<(u32, &str)>> = HashMap::new();
    for c in data.child("dgm:cxnLst")?.children("dgm:cxn").filter(|c| matches!(c.attr("type"), None | Some("parOf"))) {
        let (from, to) = (c.attr("srcId")?, c.attr("destId")?);
        if texts.contains_key(to) {
            within.entry(from).or_default().push((c.attr_u32("srcOrd").unwrap_or(0), to));
        }
    }
    let mut below = |id: &str, path: &[usize]| {
        let mut nodes = within.remove(id).unwrap_or_default();
        nodes.sort_by_key(|(order, _)| *order);
        nodes.into_iter().enumerate().rev().map(|(k, (_, id))| (id, [path, &[k + 1]].concat())).collect::<Vec<_>>()
    };
    let mut items: Vec<Item> = Vec::new();
    // A node that is in itself is met once: what is in it is taken out of the map.
    let mut next = below(document, &[]);
    while let Some((id, path)) = next.pop() {
        if items.len() >= MOST {
            return None;
        }
        next.extend(below(id, &path));
        items.push(Item { id, text: texts.remove(id).unwrap_or_default(), path, whole: 1 });
    }
    for i in 0..items.len() {
        let depth = items.get(i)?.path.len();
        items.get_mut(i)?.whole = 1 + items.iter().skip(i + 1).take_while(|n| n.path.len() > depth).count();
    }
    Some(items)
}

/// Finds what each shape shows: the nodes whose texts are its paragraphs, each node once.
struct Finder<'a> {
    items: &'a [Item<'a>],
    used: HashSet<usize>,
    /// The presentation points there are, with what they show, until a shape takes them.
    own: Vec<(usize, Own)>,
}

/// What a presentation point shows of its own.
#[derive(PartialEq)]
enum Own {
    Text(String),
    /// A relation of the data part.
    Picture(String),
}

impl Own {
    fn of(point: &El) -> Option<Self> {
        let picture = point.child("dgm:spPr").and_then(|look| look.path(&["a:blipFill", "a:blip"])).and_then(|blip| blip.attr("r:embed"));
        let text = || point.child("dgm:t").map(letters).filter(|t| !t.is_empty()).map(Own::Text);
        picture.map(|id| Own::Picture(id.to_string())).or_else(text)
    }
}

impl Finder<'_> {
    fn shown(&mut self, sp: &El, picture: Option<String>) -> Shown {
        let texts: Vec<String> = paragraphs(sp).into_iter().map(letters).collect();
        let own = picture.map(Own::Picture).or_else(|| (!texts.is_empty()).then(|| Own::Text(texts.concat())));
        if let Some(at) = own.and_then(|own| self.own.iter().position(|(_, o)| *o == own)) {
            return Shown::Own(self.own.remove(at).0);
        }
        let count = texts.len();
        let same = |first: usize| self.items.get(first..first + count).is_some_and(|run| run.iter().map(|n| &n.text).eq(&texts));
        let free = |first: &usize| (*first..first + count).all(|i| !self.used.contains(&i));
        let starts = || (0..self.items.len()).filter(|first| count > 0 && same(*first));
        let Some(first) = starts().find(free).or_else(|| starts().next()) else { return Shown::Nothing };
        self.used.extend(first..first + count);
        let whole = |i: usize| self.items.get(i).map_or(0, |n| n.whole);
        if count == 1 || whole(first) >= count {
            return Shown::Node { first, count, deep: count > 1 };
        }
        let (mut siblings, mut end) = (0, first);
        while end < first + count && whole(end) > 0 {
            (siblings, end) = (siblings + 1, end + whole(end));
        }
        Shown::Siblings { first, count: end.min(self.items.len()) - first, siblings }
    }
}

/// The ids of what is made here, in order.
struct Ids {
    prefix: String,
    next: usize,
}

impl Ids {
    fn make(&mut self) -> String {
        self.next += 1;
        format!("{}{:012X}}}", self.prefix, FIRST + self.next)
    }
}

/// The links between points, made one after the other.
struct Links<'a> {
    ids: Ids,
    layout: &'a str,
    made: Vec<El>,
    /// How many points show each node.
    shows: HashMap<&'a str, usize>,
}

impl<'a> Links<'a> {
    fn link(&mut self, kind: &str, from: &str, to: &str, order: (usize, usize)) {
        let link = El::new("dgm:cxn").with_attr("modelId", self.ids.make()).with_attr("type", kind).with_attr("srcId", from).with_attr("destId", to);
        self.made.push(link.with_attr("srcOrd", order.0).with_attr("destOrd", order.1).with_attr("presId", self.layout));
    }

    /// The point `to` shows `node`, behind `before` others.
    fn show(&mut self, node: &'a str, to: &str, before: usize) {
        let shown = self.shows.entry(node).or_default();
        let order = *shown;
        *shown += 1;
        self.link("presOf", node, to, (order, before));
    }
}

/// `parts`, of a diagram of `size`, with a point for each shape and a layout that places them as they
/// are drawn. `picture` is the relation of the data part to the picture of a relation of the drawing.
/// `None` when the diagram has such points, or is not as the shared writer makes it.
pub(crate) fn complete(parts: &Parts, size: (f64, f64), picture: &dyn Fn(&str) -> Option<String>) -> Option<Parts> {
    let Parts { data, layout, drawing } = parts;
    let points = data.child("dgm:ptLst")?;
    if data.child("dgm:cxnLst")?.children("dgm:cxn").any(|c| is(c, "type", "presParOf")) || size.0 <= 0.0 || size.1 <= 0.0 {
        return None;
    }
    let document = points.children("dgm:pt").find(|p| is(p, "type", "doc"))?.attr("modelId")?;
    let prefix = document.get(..document.len().checked_sub(13)?)?.to_string();
    let items = outline(data, document)?;
    let shapes: Vec<&El> = drawing.child("dsp:spTree")?.children("dsp:sp").take(MOST + 1).collect();
    if shapes.len() > MOST {
        return None;
    }
    let own = points.children("dgm:pt").enumerate().filter(|(_, p)| is(p, "type", "pres")).filter_map(|(i, p)| Some((i, Own::of(p)?))).collect();
    let mut finder = Finder { items: &items, used: HashSet::new(), own };
    let mut links = Links { ids: Ids { prefix, next: 0 }, layout: layout.attr("uniqueId")?, made: Vec::new(), shows: HashMap::new() };
    let mut new = parts.clone();

    let old = Definition::of(&mut new.layout)?;
    let root = links.ids.make();
    let mut top = El::new("dgm:prSet").with_attr("presAssocID", document).with_attr("presName", &old.name).with_attr("presStyleCnt", 0);
    if let Some(settings) = &old.settings {
        top.push(El { name: "dgm:presLayoutVars".into(), ..settings.clone() });
    }
    let mut made = vec![point(&root, top, El::new("dgm:spPr"))];
    links.show(document, &root, 0);
    let mut places = Places { size, limits: El::new("dgm:constrLst"), nodes: Vec::new() };
    let mut texts = Texts::default();
    let mut ids = Vec::new();
    for (i, sp) in shapes.iter().enumerate() {
        let frame = sp.path(&["dsp:spPr", "a:xfrm"])?;
        let embedded = sp.path(&["dsp:spPr", "a:blipFill", "a:blip"]).and_then(|blip| blip.attr("r:embed")).and_then(picture);
        let shown = finder.shown(sp, embedded.clone());
        let taken = if let Shown::Own(at) = shown { points.children("dgm:pt").nth(at) } else { None };
        let id = taken.and_then(|p| p.attr("modelId")).map_or_else(|| links.ids.make(), str::to_string);
        let title = taken.is_some_and(|p| p.child("dgm:t").is_some());
        let name = format!("{}{}", if title { "titleText" } else { "shape" }, i + 1);
        let about = match shown {
            Shown::Nothing => document,
            Shown::Own(_) => taken?.child_attr("dgm:prSet", "presAssocID")?,
            Shown::Node { first, .. } => items.get(first)?.id,
            Shown::Siblings { first, .. } => parent(&items, first).map_or(document, |p| p.id),
        };
        let mut says = El::new("dgm:prSet").with_attr("presAssocID", about).with_attr("presName", &name);
        says = says.with_attr("presStyleLbl", LABEL).with_attr("presStyleIdx", i).with_attr("presStyleCnt", shapes.len());
        // A turn of the layout is one the shape is made smaller for; these are the shape's own.
        if let Some(turn) = frame.attr("rot").filter(|turn| *turn != "0") {
            says.set_attr("custAng", turn);
        }
        for (flip, name) in [("flipH", "custFlipHor"), ("flipV", "custFlipVert")] {
            if frame.flag(flip, false) && !rising(sp) {
                says.set_attr(name, 1);
            }
        }
        let mut point = point(&id, says, look(sp, taken.and(embedded.as_deref())));
        if let Some(text) = taken.and_then(|p| p.child("dgm:t")) {
            point.push(text.clone());
        }
        made.push(point);
        links.link("presParOf", &root, &id, (i, 0));
        if let Shown::Node { first, count, .. } | Shown::Siblings { first, count, .. } = shown {
            for (k, item) in items.iter().skip(first).take(count).enumerate() {
                links.show(item.id, &id, k);
                texts.tell(sp, k, item.id);
            }
        }
        places.add(sp, &name, &shown, &items, about, document)?;
        ids.push(id);
    }

    let kept: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let list = new.data.child_mut("dgm:ptLst")?;
    list.children.retain(|n| !matches!(n, Node::El(p) if p.attr("modelId").is_some_and(|id| kept.contains(id))));
    texts.write(list);
    list.children.extend(made.into_iter().map(Node::El));
    new.data.child_mut("dgm:cxnLst")?.children.extend(links.made.into_iter().map(Node::El));
    for (sp, id) in new.drawing.child_mut("dsp:spTree")?.elements_mut().filter(|e| e.name == "dsp:sp").zip(&ids) {
        sp.set_attr("modelId", id);
    }
    old.put(&mut new.layout, places, items.len())?;
    Some(new)
}

fn parent<'a>(items: &'a [Item<'a>], child: usize) -> Option<&'a Item<'a>> {
    let path = &items.get(child)?.path;
    items.iter().find(|n| Some(n.path.as_slice()) == path.get(..path.len() - 1))
}

fn point(id: &str, says: El, look: El) -> El {
    El::new("dgm:pt").with_attr("modelId", id).with_attr("type", "pres").with_child(says).with_child(look)
}

/// The preset without settings that is the geometry of `sp`; the layout says it, and any other geometry is the point's own.
fn plain(sp: &El) -> Option<&str> {
    let preset = sp.path(&["dsp:spPr", "a:prstGeom"])?;
    let set = preset.child("a:avLst").is_some_and(|list| list.elements().next().is_some());
    preset.attr("prst").filter(|_| !set && !rising(sp))
}

/// Whether `sp` is a line that goes up to the right: a mirrored one, which is drawn falling where mirrors are left out.
fn rising(sp: &El) -> bool {
    let line = sp.path(&["dsp:spPr", "a:prstGeom"]).and_then(|g| g.attr("prst")) == Some("line");
    line && sp.path(&["dsp:spPr", "a:xfrm"]).is_some_and(|frame| frame.flag("flipH", false) != frame.flag("flipV", false))
}

/// The geometry of a line that goes up to the right in the frame of `sp`.
fn rise(sp: &El) -> Option<El> {
    let size = sp.path(&["dsp:spPr", "a:xfrm", "a:ext"])?;
    let (w, h) = (size.attr("cx")?, size.attr("cy")?);
    let to = |step: &str, x: &str, y: &str| El::new(step).with_child(El::new("a:pt").with_attr("x", x).with_attr("y", y));
    let path = El::new("a:path").with_attr("w", w).with_attr("h", h).with_attr("fill", "none");
    let path = path.with_child(to("a:moveTo", "0", h)).with_child(to("a:lnTo", w, "0"));
    let mut own = El::new("a:custGeom");
    for list in ["a:avLst", "a:gdLst", "a:ahLst", "a:cxnLst"] {
        own.push(El::new(list));
    }
    own.push(El::new("a:rect").with_attr("l", "0").with_attr("t", "0").with_attr("r", "r").with_attr("b", "b"));
    Some(own.with_child(El::new("a:pathLst").with_child(path)))
}

/// How the point of the shape `sp` looks: as the shape does, but for its place and what the layout says.
fn look(sp: &El, picture: Option<&str>) -> El {
    let mut look = El::new("dgm:spPr");
    for e in sp.child("dsp:spPr").into_iter().flat_map(El::elements) {
        match e.name.as_str() {
            "a:xfrm" => {}
            "a:prstGeom" if plain(sp).is_some() => {}
            "a:prstGeom" if rising(sp) => look.children.extend(rise(sp).map(Node::El)),
            "a:blipFill" => {
                let Some(id) = picture else { continue };
                let mut fill = e.clone();
                if let Some(blip) = fill.child_mut("a:blip") {
                    *blip = El::new("a:blip").with_attr("r:embed", id);
                }
                look.push(fill);
            }
            _ => look.push(e.clone()),
        }
    }
    look
}

/// What the texts of the nodes say of their looks that the layout can't.
#[derive(Default)]
struct Texts {
    looks: HashMap<String, (Option<El>, Option<String>)>,
}

impl Texts {
    /// Keeps the colour and the side of paragraph `k` of `sp`, which shows `node`.
    fn tell(&mut self, sp: &El, k: usize, node: &str) {
        let all = paragraphs(sp);
        let Some(p) = all.get(k) else { return };
        let ink = p.find("a:rPr").and_then(|r| r.child("a:solidFill")).filter(|ink| ink.child_attr("a:schemeClr", "val") != Some("lt1"));
        let side = (k == 0 && side(p) != all.get(1).map_or(side(p), |next| side(next))).then(|| side(p).to_string());
        self.looks.entry(node.to_string()).or_insert_with(|| (ink.cloned(), side));
    }

    fn write(mut self, points: &mut El) {
        for p in points.elements_mut() {
            let Some((ink, side)) = p.attr("modelId").and_then(|id| self.looks.remove(id)) else { continue };
            for p in p.child_mut("dgm:t").into_iter().flat_map(El::elements_mut).filter(|p| p.name == "a:p") {
                if let (Some(ink), Some(run)) = (&ink, p.child_mut("a:r").and_then(|r| r.child_mut("a:rPr"))) {
                    run.children.insert(0, Node::El(ink.clone()));
                }
                if let Some(side) = &side {
                    p.children.insert(0, Node::El(El::new("a:pPr").with_attr("algn", side)));
                }
            }
        }
    }
}

fn side(p: &El) -> &str {
    p.child_attr("a:pPr", "algn").unwrap_or("l")
}

/// The layout definition a diagram had: what its first node says, without a choice made here.
struct Definition {
    name: String,
    settings: Option<El>,
    rest: Vec<Node>,
}

impl Definition {
    /// Takes it out of `layout`.
    fn of(layout: &mut El) -> Option<Self> {
        let first = layout.child_mut("dgm:layoutNode")?;
        let name = first.attr("name").unwrap_or("diagram").to_string();
        let mut rest = std::mem::take(&mut first.children);
        let settings = rest.iter().position(|n| matches!(n, Node::El(e) if e.name == "dgm:varLst")).map(|at| rest.remove(at));
        let choice =
            rest.iter_mut().find_map(|n| if let Node::El(e) = n { (e.name == "dgm:choose" && is(e, "name", CHOICE)).then_some(e) } else { None });
        if let Some(other) = choice.and_then(|choice| choice.child_mut("dgm:else")) {
            rest = std::mem::take(&mut other.children);
        }
        Some(Definition { name, settings: if let Some(Node::El(e)) = settings { Some(e) } else { None }, rest })
    }

    /// Puts it back, for any number of nodes but `count`, for which `places` say where the shapes are.
    fn put(self, layout: &mut El, places: Places, count: usize) -> Option<()> {
        let first = layout.child_mut("dgm:layoutNode")?;
        let drawn = El::new("dgm:if").with_attr("name", "drawn").with_attr("axis", "des").with_attr("ptType", "node").with_attr("func", "cnt");
        let mut drawn =
            drawn.with_attr("op", "equ").with_attr("val", count).with_child(algorithm("composite", &[("horzAlign", "none"), ("vertAlign", "none")]));
        for e in [El::new("dgm:shape").with_child(El::new("dgm:adjLst")), El::new("dgm:presOf"), places.limits, El::new("dgm:ruleLst")] {
            drawn.push(e);
        }
        drawn.children.extend(places.nodes.into_iter().map(Node::El));
        let other = El { children: self.rest, ..El::new("dgm:else").with_attr("name", "other") };
        first.children = self.settings.into_iter().map(Node::El).collect();
        first.push(El::new("dgm:choose").with_attr("name", CHOICE).with_child(drawn).with_child(other));
        Some(())
    }
}

fn algorithm(kind: &str, says: &[(&str, &str)]) -> El {
    let mut algorithm = El::new("dgm:alg").with_attr("type", kind);
    for (what, value) in says {
        algorithm.push(El::new("dgm:param").with_attr("type", what).with_attr("val", value));
    }
    algorithm
}

fn limit(kind: &str) -> El {
    El::new("dgm:constr").with_attr("type", kind)
}

/// A number as short as it is said with six decimals.
fn number(x: f64) -> String {
    let text = format!("{x:.6}");
    let short = text.trim_end_matches('0').trim_end_matches('.');
    if short == "-0" { "0".into() } else { short.to_string() }
}

/// Where the shapes are, for the layout.
struct Places {
    size: (f64, f64),
    limits: El,
    nodes: Vec<El>,
}

impl Places {
    /// The shape `sp`, called `name`, that shows `shown` of the point `about`.
    fn add(&mut self, sp: &El, name: &str, shown: &Shown, items: &[Item], about: &str, document: &str) -> Option<()> {
        let frame = sp.path(&["dsp:spPr", "a:xfrm"])?;
        let of = |part: &str, name: &str| frame.child(part).and_then(|e| e.attr_f64(name)).filter(|v| v.is_finite());
        let (x, y, w, h) = (of("a:off", "x")?, of("a:off", "y")?, of("a:ext", "cx")?, of("a:ext", "cy")?);
        let (width, height) = self.size;
        for (kind, part, whole) in [("l", x / width, "w"), ("t", y / height, "h"), ("w", w / width, "w"), ("h", h / height, "h")] {
            let limit = limit(kind).with_attr("for", "ch").with_attr("forName", name).with_attr("refType", whole);
            self.limits.push(limit.with_attr("fact", number(part)));
        }
        let shape = El::new("dgm:shape").with_attr("type", plain(sp).unwrap_or("rect")).with_child(El::new("dgm:adjLst"));
        let own = El::new("dgm:layoutNode").with_attr("name", name).with_attr("styleLbl", LABEL);
        let all = paragraphs(sp);
        let own = if all.is_empty() {
            own.with_child(algorithm("sp", &[])).with_child(shape).with_child(El::new("dgm:presOf")).with_child(El::new("dgm:constrLst"))
        } else {
            for (kind, p) in ["primFontSz", "secFontSz"].into_iter().zip([all.first(), all.last().filter(|_| all.len() > 1)]) {
                if let Some(size) = p.and_then(|p| p.descendants().find_map(|e| e.attr_f64("sz"))) {
                    self.limits.push(limit(kind).with_attr("for", "ch").with_attr("forName", name).with_attr("val", number(size / 100.0)));
                }
            }
            own.with_child(algorithm("tx", &words(sp, &all))).with_child(shape).with_child(which(shown, items)).with_child(margins(sp, [x, y, w, h]))
        };
        let own = own.with_child(El::new("dgm:ruleLst"));
        // What is of a node is laid out from that node.
        let path = (about != document).then(|| items.iter().find(|n| n.id == about)).flatten().map(|n| &n.path);
        self.nodes.push(match path {
            Some(path) => {
                let each = |word: &str| vec![word; path.len()].join(" ");
                let from = path.iter().map(usize::to_string).collect::<Vec<_>>().join(" ");
                let each_of =
                    El::new("dgm:forEach").with_attr("name", format!("{name}Of")).with_attr("axis", each("ch")).with_attr("ptType", each("node"));
                each_of.with_attr("st", from).with_attr("cnt", each("1")).with_child(own)
            }
            None => own,
        });
        Some(())
    }
}

/// Which of the points of a layout node's own a shape shows.
fn which(shown: &Shown, items: &[Item]) -> El {
    let of = |axis: &str, kind: &str| El::new("dgm:presOf").with_attr("axis", axis).with_attr("ptType", kind);
    match shown {
        Shown::Node { deep: true, .. } => of("desOrSelf", "node"),
        Shown::Node { .. } => of("self", "node"),
        Shown::Siblings { first, siblings, .. } => {
            let place = items.get(*first).and_then(|n| n.path.last()).copied().unwrap_or(1);
            of("ch desOrSelf", "node node").with_attr("st", format!("{place} 1")).with_attr("cnt", format!("{siblings} 0"))
        }
        Shown::Nothing | Shown::Own(_) => El::new("dgm:presOf"),
    }
}

/// How the text of `sp`, of the paragraphs `all`, stands in it.
fn words(sp: &El, all: &[&El]) -> Vec<(&'static str, &'static str)> {
    let across = |p: Option<&&El>| match p.map_or("l", |p| side(p)) {
        "ctr" => "ctr",
        "r" => "r",
        _ => "l",
    };
    let down = match sp.path(&["dsp:txBody", "a:bodyPr"]).and_then(|b| b.attr("anchor")) {
        Some("ctr") => "mid",
        Some("b") => "b",
        _ => "t",
    };
    // Lines as high as their letters ask for, and nothing between paragraphs.
    let mut says = vec![("lnSpPar", "100"), ("lnSpCh", "100"), ("lnSpAfParP", "0"), ("lnSpAfChP", "0")];
    if all.len() < 2 {
        says.extend([("parTxLTRAlign", across(all.first())), ("txAnchorVert", down)]);
        return says;
    }
    says.extend([("shpTxLTRAlignCh", across(all.get(1))), ("txAnchorVertCh", down)]);
    let signed = |p: &&El| p.path(&["a:pPr", "a:buNone"]).is_none() || p.find("a:t").is_some_and(|t| t.text().starts_with(SIGN));
    if !all.get(1).is_some_and(signed) {
        says.push(("stBulletLvl", "0"));
    }
    says
}

/// The room between the text of `sp`, whose place is `frame`, and its sides.
fn margins(sp: &El, [x, y, w, h]: [f64; 4]) -> El {
    let body = sp.path(&["dsp:txBody", "a:bodyPr"]);
    let own = |name: &str, usual: f64| body.and_then(|b| b.attr_f64(name)).unwrap_or(usual);
    let mut room = [own("lIns", 91_440.0), own("tIns", 45_720.0), own("rIns", 91_440.0), own("bIns", 45_720.0)];
    // A text with a place of its own has it whatever its shape; the layout measures from where the shape has room for one.
    if let Some(place) = sp.child("dsp:txXfrm")
        && let (Some(off), Some(ext)) = (place.child("a:off"), place.child("a:ext"))
    {
        let of = |e: &El, name: &str| e.attr_f64(name).unwrap_or(0.0);
        let (left, top) = (of(off, "x") - x, of(off, "y") - y);
        let sides = [left, top, w - left - of(ext, "cx"), h - top - of(ext, "cy")];
        let round = |by: f64| [w * by, h * by, w * by, h * by];
        let has = match plain(sp) {
            Some("rect") => [0.0; 4],
            Some("roundRect") => [w.min(h) * 0.166_67 * 0.292_89; 4],
            Some("ellipse") => round(0.146_45),
            _ => sides,
        };
        for (room, (side, has)) in room.iter_mut().zip(sides.iter().zip(has)) {
            *room += side - has;
        }
    }
    let mut list = El::new("dgm:constrLst");
    for (kind, room) in ["lMarg", "tMarg", "rMarg", "bMarg"].into_iter().zip(room) {
        list.push(limit(kind).with_attr("val", number(room.max(0.0) / 12_700.0)));
    }
    list
}
