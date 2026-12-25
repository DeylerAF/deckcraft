use std::collections::HashSet;

use deckcraft_engine::Session;
use deckcraft_engine::cmd::smartart::LAYOUTS;
use deckcraft_model::Diagram;
use serde_json::json;

use super::*;

/// The axes the standard has.
const AXES: [&str; 13] =
    ["none", "self", "ch", "des", "desOrSelf", "par", "ancst", "ancstOrSelf", "followSib", "precedSib", "follow", "preced", "root"];

/// A presentation with a slide for each layout, of nodes in others, two of the same text and one without any.
fn deck() -> Presentation {
    let mut s = Session::with_new();
    for (i, (kind, _)) in LAYOUTS.iter().enumerate() {
        s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        let mut nodes = vec![json!({"text": "One", "level": 0}), json!({"text": "Two", "level": 0}), json!({"text": "in two", "level": 1})];
        nodes.extend([json!({"text": "also in two", "level": 1}), json!({"text": "Two", "level": 0}), json!({"text": "", "level": 0})]);
        if kind.ends_with("OrgChart") {
            nodes.insert(1, json!({"text": "Helper", "level": 1, "assistant": true}));
            nodes[0]["title"] = json!("Head");
        }
        s.execute("insert.smartArt", &json!({"kind": kind, "nodes": nodes})).unwrap();
        if i % 2 == 1 {
            s.execute("smartArt.style", &json!({"style": "outline"})).unwrap();
        }
    }
    let mut p = Presentation::clone(&s.doc().unwrap().doc);
    p.slides.remove(0);
    p
}

/// A diagram as it is in a file.
struct Drawn {
    data: El,
    layout: El,
    drawing: El,
    size: (f64, f64),
}

/// The diagrams of the slides of a file, in order.
fn drawn(bytes: &[u8]) -> Vec<Drawn> {
    let pkg = Package::open(bytes, &craft_pptx::LIMITS).unwrap();
    let of = |i: usize| {
        let part = format!("ppt/slides/slide{i}.xml");
        let root = craft_xml::parse(pkg.get(&part)?).unwrap();
        let (frame, rels) = (root.find("p:graphicFrame").unwrap(), pkg.rels(&part));
        let ids = frame.find("dgm:relIds").unwrap();
        let open = |id: &str| craft_xml::parse(pkg.get(rels.target(id).unwrap()).unwrap()).unwrap();
        let data = open(ids.attr("r:dm").unwrap());
        let drawing = open(data.find("dsp:dataModelExt").unwrap().attr("relId").unwrap());
        let ext = frame.path(&["p:xfrm", "a:ext"]).unwrap();
        Some(Drawn { data, layout: open(ids.attr("r:lo").unwrap()), drawing, size: (ext.attr_f64("cx").unwrap(), ext.attr_f64("cy").unwrap()) })
    };
    (1..).map_while(of).collect()
}

fn points<'a>(d: &'a Drawn, kinds: &'a [&str]) -> impl Iterator<Item = &'a El> {
    d.data.child("dgm:ptLst").unwrap().children("dgm:pt").filter(move |p| kinds.contains(&p.attr("type").unwrap_or("node")))
}

/// The points of the shapes, in order. (One that has the title of a node no shape shows is no shape's.)
fn of_shapes(d: &Drawn) -> Vec<&El> {
    points(d, &["pres"]).filter(|p| p.child_attr("dgm:prSet", "presStyleIdx").is_some()).collect()
}

/// The links of a kind: from, to, and the place `order` says.
fn links<'a>(d: &'a Drawn, kind: &'a str, order: &'a str) -> impl Iterator<Item = (&'a str, &'a str, u32)> {
    let all = d.data.child("dgm:cxnLst").unwrap().children("dgm:cxn").filter(move |c| c.attr("type") == Some(kind));
    all.map(move |c| (c.attr("srcId").unwrap(), c.attr("destId").unwrap(), c.attr_u32(order).unwrap()))
}

fn letters(e: &El) -> String {
    e.find_all("a:t").map(El::deep_text).collect()
}

fn id(e: &El) -> &str {
    e.attr("modelId").unwrap()
}

fn shapes(d: &Drawn) -> Vec<&El> {
    d.drawing.child("dsp:spTree").unwrap().children("dsp:sp").collect()
}

fn diagrams(p: &Presentation) -> Vec<&Diagram> {
    p.slides.iter().map(|s| s.shapes.iter().find_map(|s| s.diagram.as_ref()).unwrap()).collect()
}

#[test]
fn every_shape_of_a_diagram_is_shown_by_a_point_and_every_node_by_a_shape() {
    let p = deck();
    let all = drawn(&crate::export(&p).unwrap());
    assert_eq!(all.len(), LAYOUTS.len());
    for (d, (kind, _)) in all.iter().zip(LAYOUTS) {
        let shapes = shapes(d);
        let root = points(d, &["pres"]).find(|p| p.child_attr("dgm:prSet", "presStyleCnt") == Some("0")).unwrap();
        let own = of_shapes(d);
        // The shapes in order, all of the first point.
        assert_eq!(own.iter().map(|p| id(p)).collect::<Vec<_>>(), shapes.iter().map(|s| id(s)).collect::<Vec<_>>(), "{kind}");
        let parts: Vec<_> = links(d, "presParOf", "srcOrd").collect();
        assert_eq!(parts, shapes.iter().zip(0..).map(|(s, at)| (id(root), id(s), at)).collect::<Vec<_>>(), "{kind}");
        // Each paragraph of a shape is the text of the node it shows there, or the title of one.
        let nodes: HashMap<&str, String> = points(d, &["node", "asst"]).map(|p| (id(p), letters(p))).collect();
        for (shape, own) in shapes.iter().zip(&own) {
            let paragraphs = shape.child("dsp:txBody").map(|t| t.children("a:p").map(letters).collect::<Vec<_>>()).unwrap_or_default();
            let shown: Vec<_> =
                links(d, "presOf", "destOrd").filter(|(_, to, _)| *to == id(shape)).map(|(from, _, at)| (at, nodes[from].clone())).collect();
            if let Some(title) = own.child("dgm:t").map(letters).filter(|t| !t.is_empty()) {
                assert_eq!((shown.len(), paragraphs), (0, vec![title]), "{kind}");
            } else {
                assert_eq!(shown, (0..).zip(paragraphs).collect::<Vec<_>>(), "{kind}");
            }
        }
        // (three gears are drawn whatever the nodes are)
        let shown: HashSet<&str> = links(d, "presOf", "destOrd").map(|(from, ..)| from).collect();
        assert_eq!(nodes.keys().filter(|n| !shown.contains(*n)).count(), usize::from(kind == "gear"), "{kind}");
    }
}

#[test]
fn the_layout_of_a_diagram_places_the_shapes_where_they_are_drawn() {
    for (d, (kind, _)) in drawn(&crate::export(&deck()).unwrap()).iter().zip(LAYOUTS) {
        let choice = d.layout.child("dgm:layoutNode").unwrap().child("dgm:choose").unwrap();
        let (drawn, other) = (choice.child("dgm:if").unwrap(), choice.child("dgm:else").unwrap());
        assert_eq!(drawn.attr_u32("val"), Some(points(d, &["node", "asst"]).count() as u32), "{kind}");
        assert!(other.child("dgm:alg").is_some(), "{kind}: the layout for other numbers of nodes is still there");
        let names: Vec<&str> = of_shapes(d).into_iter().map(|p| p.child_attr("dgm:prSet", "presName").unwrap()).collect();
        let limits = drawn.child("dgm:constrLst").unwrap();
        for (shape, name) in shapes(d).into_iter().zip(names) {
            let frame = shape.path(&["dsp:spPr", "a:xfrm"]).unwrap();
            let of = |part: &str, name: &str| frame.child(part).unwrap().attr_f64(name).unwrap();
            let sides =
                [("l", "a:off", "x", d.size.0), ("t", "a:off", "y", d.size.1), ("w", "a:ext", "cx", d.size.0), ("h", "a:ext", "cy", d.size.1)];
            for (side, part, at, whole) in sides {
                let limit = limits.children("dgm:constr").find(|c| c.attr("type") == Some(side) && c.attr("forName") == Some(name)).unwrap();
                assert!((limit.attr_f64("fact").unwrap() * whole - of(part, at)).abs() < 10.0, "{kind}: {side} of {name}");
            }
        }
        for axis in d.layout.descendants().filter_map(|e| e.attr("axis")) {
            assert!(axis.split(' ').all(|a| AXES.contains(&a)), "{kind}: {axis}");
        }
    }
}

#[test]
fn a_text_alone_in_its_shape_is_in_the_middle_of_it_in_the_file_too() {
    let mut met = HashSet::new();
    for d in drawn(&crate::export(&deck()).unwrap()) {
        let block = d.layout.attr("uniqueId").is_some_and(|id| id.ends_with("/default"));
        for body in shapes(&d).into_iter().filter(|_| block).filter_map(|s| s.child("dsp:txBody")) {
            let alone = body.children("a:p").count() == 1;
            assert_eq!(body.child_attr("a:bodyPr", "anchor"), Some(if alone { "ctr" } else { "t" }));
            met.insert(alone);
        }
    }
    assert_eq!(met.len(), 2);
}

#[test]
fn a_diagram_is_read_back_the_same_and_saved_again_the_same() {
    let p = deck();
    let bytes = crate::export(&p).unwrap();
    let again = crate::import(&bytes).unwrap();
    for ((new, old), (kind, _)) in diagrams(&again).into_iter().zip(diagrams(&p)).zip(LAYOUTS) {
        assert_eq!(new.nodes, old.nodes, "{kind}");
    }
    let (first, second) = (drawn(&bytes), drawn(&crate::export(&again).unwrap()));
    for ((a, b), (kind, _)) in first.iter().zip(&second).zip(LAYOUTS) {
        if a.layout != b.layout {
            let (x, y) = (a.layout.to_xml(), b.layout.to_xml());
            let at = x.bytes().zip(y.bytes()).take_while(|(a, b)| a == b).count().saturating_sub(120);
            panic!("{kind}\n{}\n{}", x.get(at..at + 300).unwrap_or(""), y.get(at..at + 300).unwrap_or(""));
        }
        assert_eq!(points(a, &["pres"]).count(), points(b, &["pres"]).count(), "{kind}");
    }
}

#[test]
fn the_picture_of_a_node_is_on_the_point_of_the_shape_that_shows_it() {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    s.execute("insert.smartArt", &json!({"kind": "pictureList", "items": ["One", "Two"]})).unwrap();
    s.execute("smartArt.picture", &json!({"index": 1, "data": png})).unwrap();
    let mut p = Presentation::clone(&s.doc().unwrap().doc);
    p.slides.remove(0);
    let bytes = crate::export(&p).unwrap();
    let all = drawn(&bytes);
    let of = |e: &El, name: &str| e.path(&[name, "a:blipFill", "a:blip"]).is_some();
    let pictures: Vec<&str> = shapes(&all[0]).into_iter().filter(|s| of(s, "dsp:spPr")).map(id).collect();
    assert_eq!(pictures.len(), 1);
    assert_eq!(points(&all[0], &["pres"]).filter(|p| of(p, "dgm:spPr")).map(id).collect::<Vec<_>>(), pictures);
    let has = |p: &Presentation| diagrams(p)[0].nodes.iter().map(|n| n.picture.is_some()).collect::<Vec<_>>();
    assert_eq!(has(&crate::import(&bytes).unwrap()), [false, true]);
}
