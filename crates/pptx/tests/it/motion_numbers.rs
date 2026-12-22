//! Motion paths and grow or shrink are read as the effects their numbers and scales mean, and written with the numbers
//! PowerPoint has for them.

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use deckcraft_engine::Session;
use deckcraft_geom::Xfrm;
use deckcraft_model::{Presentation, Shape, ShapeId, defaults};
use serde_json::json;

/// The motion paths PowerPoint has a number for, with the effect and option each one is, and its number.
const PATHS: &[(&str, &str, u32)] = &[
    ("lines", "down", 42),
    ("lines", "up", 64),
    ("lines", "right", 63),
    ("lines", "left", 35),
    ("arcs", "down", 37),
    ("arcs", "up", 44),
    ("arcs", "right", 58),
    ("arcs", "left", 51),
    ("turns", "down", 50),
    ("turns", "up", 43),
    ("shapes", "circle", 1),
    ("shapes", "diamond", 3),
    ("shapes", "hexagon", 4),
    ("shapes", "square", 7),
    ("shapes", "trapezoid", 8),
    ("shapes", "octagon", 10),
    ("shapes", "triangle", 13),
    ("shapes", "parallelogram", 14),
    ("shapes", "pentagon", 15),
    ("loops", "", 61),
];

/// What craft-pptx wrote before: lines, arcs and turns with one number and the direction in the subtype, read and
/// written as the effect of the direction and PowerPoint's own number for it. Columns: the number and subtype in the
/// file, the effect and option, and the number and subtype that PowerPoint writes.
const OLD: &[(u32, u32, &str, &str, u32, u32)] = &[
    (64, 4, "lines", "down", 42, 0),
    (64, 1, "lines", "up", 64, 0),
    (64, 2, "lines", "right", 63, 0),
    (64, 8, "lines", "left", 35, 0),
    (37, 4, "arcs", "down", 37, 0),
    (37, 1, "arcs", "up", 44, 0),
    (37, 2, "arcs", "right", 58, 0),
    (37, 8, "arcs", "left", 51, 0),
    (43, 4, "turns", "down", 50, 0),
    (43, 1, "turns", "up", 43, 0),
    (43, 2, "turns", "right", 43, 2),
    (43, 8, "turns", "left", 43, 8),
];

/// A slide with one shape, 7, that the effects animate.
fn deck() -> Presentation {
    let mut p = defaults::new_presentation(None);
    let shape = Shape { id: ShapeId(7), name: "Box".into(), xfrm: Some(Xfrm::new(10.0, 10.0, 200.0, 100.0)), ..Default::default() };
    Arc::make_mut(&mut p.slides[0]).shapes = vec![shape];
    p
}

/// The timing of the first slide of a presentation file.
fn timing_xml(pptx: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(pptx)).expect("zip");
    let mut xml = String::new();
    z.by_name("ppt/slides/slide1.xml").expect("slide").read_to_string(&mut xml).expect("read");
    let start = xml.find("<p:timing>").expect("timing");
    xml[start..xml.find("</p:timing>").expect("end") + "</p:timing>".len()].to_string()
}

/// The deck as it opens from a file whose slide has this timing.
fn read(timing: &str) -> Presentation {
    let mut z = zip::ZipArchive::new(Cursor::new(deckcraft_pptx::export(&deck()).expect("export"))).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut d = vec![];
        f.read_to_end(&mut d).expect("read");
        if name == "ppt/slides/slide1.xml" {
            d = String::from_utf8(d).expect("utf8").replace("</p:clrMapOvr>", &format!("</p:clrMapOvr>{timing}")).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(&d).expect("write");
    }
    deckcraft_pptx::import(&out.finish().expect("finish").into_inner()).expect("import")
}

/// The file of a presentation read back from the bytes of `p`.
fn again(p: &Presentation) -> Presentation {
    deckcraft_pptx::import(&deckcraft_pptx::export(p).expect("export")).expect("import")
}

/// A timing that starts one effect on click, the way PowerPoint writes one; `effect` is the effect's time node.
fn timing(effect: &str) -> String {
    format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst><p:par><p:cTn id="3" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="4" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par>{effect}</p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn><p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#
    )
}

/// A motion path that moves the shape 7 along `path`, with the number and subtype the file gives it.
fn motion(preset: u32, way: u32, path: &str) -> String {
    format!(
        r#"<p:cTn id="5" presetID="{preset}" presetClass="path" presetSubtype="{way}" fill="hold" nodeType="clickEffect"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:animMotion origin="layout" path="{path}" pathEditMode="relative" ptsTypes=""><p:cBhvr><p:cTn id="6" dur="2000" fill="hold"/><p:tgtEl><p:spTgt spid="7"/></p:tgtEl><p:attrNameLst><p:attrName>ppt_x</p:attrName><p:attrName>ppt_y</p:attrName></p:attrNameLst></p:cBhvr></p:animMotion></p:childTnLst></p:cTn>"#
    )
}

/// A grow or shrink, which PowerPoint scales by `x` and `y` (100000 is unchanged).
fn grow(x: u32, y: u32) -> String {
    format!(
        r#"<p:cTn id="5" presetID="6" presetClass="emph" presetSubtype="0" fill="hold" nodeType="clickEffect"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:animScale><p:cBhvr><p:cTn id="6" dur="2000" fill="hold"/><p:tgtEl><p:spTgt spid="7"/></p:tgtEl></p:cBhvr><p:by x="{x}" y="{y}"/></p:animScale></p:childTnLst></p:cTn>"#
    )
}

/// The presetID and presetSubtype of the motion path that `xml` writes.
fn numbers_of(xml: &str) -> (String, String) {
    let node = xml.split("<p:cTn ").find(|node| node.contains(r#"presetClass="path""#)).expect("a motion path");
    let attr = |name: &str| node.split(&format!("{name}=\"")).nth(1).and_then(|rest| rest.split('"').next()).unwrap_or("").to_string();
    (attr("presetID"), attr("presetSubtype"))
}

/// The bytes of a presentation with one shape that has the effect `effect` added by the command `animation.add`.
fn added(effect: &str, option: &str) -> Vec<u8> {
    let mut s = Session::with_new();
    let id = s.execute("shape.insert", &json!({"preset": "rect", "rect": [10.0, 10.0, 100.0, 100.0]})).expect("shape")["id"].as_u64().expect("id");
    let mut params = json!({"effect": effect, "ids": [id]});
    if !option.is_empty() {
        params["option"] = json!(option);
    }
    s.execute("animation.add", &params).expect("animation");
    deckcraft_pptx::export(&s.doc().expect("document").doc).expect("export")
}

#[test]
fn every_motion_path_is_read_as_the_effect_its_number_says() {
    for (i, (effect, option, number)) in PATHS.iter().enumerate() {
        let path = format!("M 0 0 L 0.{} -0.5 E", i + 1);
        let p = read(&timing(&motion(*number, 0, &path)));
        let animations = &p.slides[0].animations;
        assert_eq!(animations.len(), 1, "{effect} {option}");
        let a = &animations[0];
        assert_eq!(
            (a.effect.as_str(), a.option.as_str(), a.preset_id, a.path.as_deref()),
            (*effect, *option, Some(*number), Some(path.as_str())),
            "{effect} {option}"
        );
    }
}

#[test]
fn a_written_motion_path_has_the_number_powerpoint_has() {
    for (i, (effect, option, number)) in PATHS.iter().enumerate() {
        let path = format!("M 0 0 L 0.{} -0.5 E", i + 1);
        let mut p = read(&timing(&motion(*number, 0, &path)));
        // An edit of the delay writes the effect anew.
        Arc::make_mut(&mut p.slides[0]).animations[0].delay_ms = 250;
        let xml = timing_xml(&deckcraft_pptx::export(&p).expect("export"));
        assert_eq!(numbers_of(&xml), (number.to_string(), "0".to_string()), "{effect} {option}\n{xml}");
        let back = again(&p);
        let a = &back.slides[0].animations[0];
        assert_eq!((a.effect.as_str(), a.option.as_str(), a.path.as_deref()), (*effect, *option, Some(path.as_str())), "{effect} {option}");
    }
}

#[test]
fn a_motion_path_added_with_the_command_has_the_number_of_its_option() {
    for (effect, option, number) in PATHS {
        let bytes = added(effect, option);
        let xml = timing_xml(&bytes);
        assert_eq!(numbers_of(&xml), (number.to_string(), "0".to_string()), "{effect} {option}\n{xml}");
        let a = &deckcraft_pptx::import(&bytes).expect("import").slides[0].animations[0];
        assert_eq!((a.effect.as_str(), a.option.as_str()), (*effect, *option), "{effect} {option}");
    }
}

#[test]
fn a_file_with_the_direction_in_the_subtype_keeps_its_direction_and_gets_powerpoints_number() {
    for (i, (preset, way, effect, option, number, subtype)) in OLD.iter().enumerate() {
        let path = format!("M 0 0 L 0.{} 0.5 E", i + 1);
        let mut p = read(&timing(&motion(*preset, *way, &path)));
        let a = &p.slides[0].animations[0];
        assert_eq!((a.effect.as_str(), a.option.as_str()), (*effect, *option), "{preset} {way}");
        // Kept as it is, the effect already has PowerPoint's number.
        assert_eq!(
            numbers_of(&timing_xml(&deckcraft_pptx::export(&p).expect("export"))),
            (number.to_string(), subtype.to_string()),
            "{preset} {way}"
        );
        Arc::make_mut(&mut p.slides[0]).animations[0].delay_ms = 250;
        let xml = timing_xml(&deckcraft_pptx::export(&p).expect("export"));
        assert_eq!(numbers_of(&xml), (number.to_string(), subtype.to_string()), "{preset} {way}\n{xml}");
        let back = again(&p);
        let a = &back.slides[0].animations[0];
        assert_eq!((a.effect.as_str(), a.option.as_str(), a.path.as_deref()), (*effect, *option, Some(path.as_str())), "{preset} {way}");
    }
}

#[test]
fn a_custom_path_keeps_its_number() {
    // 36 is PowerPoint's "turn down right", which the model has no effect for: it stays a custom path.
    let path = "M 0 0 C 0.1 0 0.2 0.1 0.3 0.1 E";
    let mut p = read(&timing(&motion(36, 0, path)));
    let a = &p.slides[0].animations[0];
    assert_eq!((a.effect.as_str(), a.preset_id, a.path.as_deref()), ("customPath", Some(36), Some(path)));
    Arc::make_mut(&mut p.slides[0]).animations[0].delay_ms = 250;
    assert_eq!(numbers_of(&timing_xml(&deckcraft_pptx::export(&p).expect("export"))), ("36".to_string(), "0".to_string()));
}

#[test]
fn a_grow_is_read_by_the_side_that_changes() {
    for (x, y, option, amount) in
        [(200_000, 100_000, "horz", 2.0), (100_000, 150_000, "vert", 1.5), (130_000, 130_000, "both", 1.3), (120_000, 160_000, "both", 1.6)]
    {
        let p = read(&timing(&grow(x, y)));
        let a = &p.slides[0].animations[0];
        assert_eq!((a.effect.as_str(), a.option.as_str()), ("growShrink", option), "{x} {y}");
        assert!((a.amount.unwrap_or(0.0) - amount).abs() < 1e-9, "{x} {y}: {:?}", a.amount);
    }
}

#[test]
fn a_grow_is_written_on_the_side_it_changes_and_read_back_the_same() {
    for option in ["horz", "vert", "both"] {
        let bytes = added("growShrink", option);
        let xml = timing_xml(&bytes);
        let (x, y) = match option {
            "horz" => (150_000, 100_000),
            "vert" => (100_000, 150_000),
            _ => (150_000, 150_000),
        };
        assert!(xml.contains(&format!(r#"<p:by x="{x}" y="{y}"/>"#)), "{option}\n{xml}");
        let a = &deckcraft_pptx::import(&bytes).expect("import").slides[0].animations[0];
        assert_eq!((a.option.as_str(), a.amount), (option, Some(1.5)), "{option}");
    }
}
