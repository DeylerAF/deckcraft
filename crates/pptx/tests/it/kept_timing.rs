//! What a file's effects play stays as it was read, and what is written anew says what PowerPoint's files say.

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use deckcraft_geom::Xfrm;
use deckcraft_model::anim::{AnimClass, AnimStart, Animation, TextBuild};
use deckcraft_model::{Presentation, Shape, ShapeId, SlideId, defaults, text::TextBody};

/// A presentation of one slide with the shapes 7, 8 and 9; the last one has two paragraphs.
fn deck() -> Presentation {
    let mut p = defaults::new_presentation(None);
    let shape = |id: u32, text: &str| Shape {
        id: ShapeId(id),
        name: format!("Box {id}"),
        xfrm: Some(Xfrm::new(10.0, 10.0, 200.0, 100.0)),
        text: Some(TextBody::from_text(text)),
        ..Default::default()
    };
    Arc::make_mut(&mut p.slides[0]).shapes = vec![shape(7, "One"), shape(8, "Two"), shape(9, "First\nSecond")];
    p
}

fn slide_of(pptx: &[u8], n: usize) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(pptx)).expect("zip");
    let mut xml = String::new();
    z.by_name(&format!("ppt/slides/slide{n}.xml")).expect("slide").read_to_string(&mut xml).expect("read");
    xml
}

fn timing_of(p: &Presentation) -> String {
    let xml = slide_of(&deckcraft_pptx::export(p).expect("export"), 1);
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

fn node(id: u32, rest: &str) -> String {
    format!(r#"<p:cTn id="{id}" {rest}"#)
}

fn on(shape: u32) -> String {
    format!(r#"<p:tgtEl><p:spTgt spid="{shape}"/></p:tgtEl>"#)
}

/// A bounce as PowerPoint writes one (shortened), on click, from the time node `id` on.
fn bounce(id: u32, shape: u32) -> String {
    let (a, b, c, d) = (
        node(id, r#"fill="hold">"#),
        node(id + 1, r#"fill="hold">"#),
        node(id + 2, r#"presetID="26" presetClass="entr" presetSubtype="0" fill="hold" nodeType="clickEffect">"#),
        on(shape),
    );
    let (e, f, g) = (
        node(id + 3, r#"dur="1" fill="hold">"#),
        node(id + 4, r#"dur="580">"#),
        node(id + 5, r#"dur="664" tmFilter="0.0,0.0; 0.25,0.07; 1.0,1.0">"#),
    );
    format!(
        r##"<p:par>{a}<p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par>{b}<p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par>{c}<p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:set><p:cBhvr>{e}<p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn>{d}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set><p:animEffect transition="in" filter="wipe(down)"><p:cBhvr>{f}<p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn>{d}</p:cBhvr></p:animEffect><p:anim calcmode="lin" valueType="num"><p:cBhvr>{g}<p:stCondLst><p:cond delay="664"/></p:stCondLst></p:cTn>{d}<p:attrNameLst><p:attrName>ppt_y</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst><p:tav tm="0" fmla="#ppt_y-sin(pi*$)/9"><p:val><p:fltVal val="0"/></p:val></p:tav><p:tav tm="100000"><p:val><p:fltVal val="1"/></p:val></p:tav></p:tavLst></p:anim></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"##
    )
}

fn timing(effects: &str, builds: &str) -> String {
    format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{effects}</p:childTnLst></p:cTn><p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst>{builds}</p:timing>"#
    )
}

fn one(p: &mut Presentation, a: Animation) {
    Arc::make_mut(&mut p.slides[0]).animations.push(a);
}

/// Every time node has a number of its own.
fn numbered(xml: &str) -> bool {
    let ids: Vec<&str> = xml.split("<p:cTn id=\"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
    ids.iter().enumerate().all(|(i, id)| *id == (i + 1).to_string())
}

#[test]
fn a_timing_nobody_changed_is_written_back_as_it_was() {
    let file = timing(&[bounce(3, 7), bounce(9, 8)].concat(), "");
    let mut p = read(&file);
    assert_eq!(p.slides[0].animations.len(), 2);
    assert_eq!(timing_of(&p), file);
    // The words of a shape that comes as a whole have no say in it, nor has another shape.
    let slide = Arc::make_mut(&mut p.slides[0]);
    slide.shapes[0].text = Some(TextBody::from_text("One\nand a half"));
    slide.shapes.retain(|s| s.id.0 != 9);
    assert_eq!(timing_of(&p), file);
    // It is read and written the same a second time.
    let again = deckcraft_pptx::import(&deckcraft_pptx::export(&p).expect("export")).expect("import");
    assert_eq!(timing_of(&again), file);
}

#[test]
fn a_copy_of_a_slide_plays_on_its_own_shapes() {
    let mut p = read(&timing(&bounce(3, 7), ""));
    let mut copy = (*p.slides[0]).clone();
    copy.id = SlideId(900);
    copy.shapes[0].id = ShapeId(77);
    copy.animations[0].shape = ShapeId(77);
    p.slides.push(Arc::new(copy));
    let xml = slide_of(&deckcraft_pptx::export(&p).expect("export"), 2);
    assert!(xml.contains("sin(pi*$)/9") && xml.contains(r#"<p:spTgt spid="77"/>"#) && !xml.contains(r#"spid="7""#), "{xml}");
}

#[test]
fn what_changes_is_written_anew_and_the_rest_is_kept() {
    let mut p = read(&timing(&[bounce(3, 7), bounce(9, 8)].concat(), ""));
    let slide = Arc::make_mut(&mut p.slides[0]);
    slide.animations[1].effect = "fade".into();
    slide.animations[0].start = AnimStart::WithPrevious;
    slide.animations.swap(0, 1);
    slide.animations.push(Animation { shape: ShapeId(9), effect: "wipe".into(), option: "b".into(), ..Default::default() });
    let xml = timing_of(&p);
    assert_eq!(xml.matches("sin(pi*$)/9").count(), 1, "{xml}");
    assert_eq!(xml.matches(r#"filter="fade""#).count(), 1, "{xml}");
    assert!(xml.find(r#"filter="fade""#) < xml.find("sin(pi*$)/9"), "{xml}");
    assert!(xml.contains(r#"presetID="26" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="withEffect""#), "{xml}");
    assert!(numbered(&xml), "{xml}");
}

#[test]
fn an_effect_that_takes_longer_is_the_same_effect() {
    let mut p = read(&timing(&bounce(3, 7), ""));
    let slide = Arc::make_mut(&mut p.slides[0]);
    assert_eq!(slide.animations[0].duration_ms, 664);
    slide.animations[0].duration_ms = 1328;
    slide.animations[0].delay_ms = 250;
    let xml = timing_of(&p);
    assert!(
        xml.contains(r#"dur="1328" tmFilter="0.0,0.0; 0.25,0.07; 1.0,1.0""#) && xml.contains(r#"delay="1328""#) && xml.contains(r#"dur="1160""#),
        "{xml}"
    );
    assert!(xml.contains(r#"nodeType="clickEffect"><p:stCondLst><p:cond delay="250"/>"#), "{xml}");
    assert!(xml.contains(r#"<p:cTn id="6" dur="1" fill="hold">"#), "{xml}");
}

/// The effect of one paragraph of the shape 9, whose words come one by one.
fn by_word(id: u32, paragraph: u32, node_type: &str) -> String {
    let target = format!(r#"<p:tgtEl><p:spTgt spid="9"><p:txEl><p:pRg st="{paragraph}" end="{paragraph}"/></p:txEl></p:spTgt></p:tgtEl>"#);
    let (a, b, c, d) = (
        node(id, r#"fill="hold">"#),
        node(id + 1, r#"fill="hold">"#),
        node(id + 2, &format!(r#"presetID="10" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="{node_type}">"#)),
        node(id + 3, r#"dur="500"/>"#),
    );
    format!(
        r#"<p:par>{a}<p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par>{b}<p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par>{c}<p:stCondLst><p:cond delay="0"/></p:stCondLst><p:iterate type="wd"><p:tmPct val="10000"/></p:iterate><p:childTnLst><p:animEffect transition="in" filter="fade"><p:cBhvr>{d}{target}</p:cBhvr></p:animEffect></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#
    )
}

#[test]
fn a_text_that_comes_by_paragraphs_follows_its_paragraphs() {
    let build = r#"<p:bldLst><p:bldP spid="9" grpId="0" uiExpand="1" build="p" bldLvl="2"/></p:bldLst>"#;
    let file = timing(&[by_word(3, 0, "clickEffect"), by_word(7, 1, "clickEffect")].concat(), build);
    let mut p = read(&file);
    assert_eq!(p.slides[0].animations.len(), 1);
    assert_eq!(p.slides[0].animations[0].text_build, TextBuild::ByParagraph);
    assert_eq!(timing_of(&p), file);
    // A paragraph more: it comes too, and as the others do.
    Arc::make_mut(&mut p.slides[0]).shapes[2].text = Some(TextBody::from_text("First\nSecond\nThird"));
    let xml = timing_of(&p);
    assert_eq!(xml.matches(r#"<p:iterate type="wd">"#).count(), 3, "{xml}");
    assert!(xml.contains(r#"<p:pRg st="2" end="2"/>"#) && xml.contains(build) && numbered(&xml), "{xml}");
}

#[test]
fn a_chart_that_comes_by_series_stays_one_group() {
    let target = |k: i32| {
        format!(
            r#"<p:tgtEl><p:spTgt spid="8"><p:graphicEl><a:chart seriesIdx="{k}" categoryIdx="-3" bldStep="series"/></p:graphicEl></p:spTgt></p:tgtEl>"#
        )
    };
    let effect = |id: u32, k: i32| {
        let (a, b, c, d) = (
            node(id, r#"fill="hold">"#),
            node(id + 1, r#"fill="hold">"#),
            node(id + 2, r#"presetID="10" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="clickEffect">"#),
            node(id + 3, r#"dur="500"/>"#),
        );
        format!(
            r#"<p:par>{a}<p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par>{b}<p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par>{c}<p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:animEffect transition="in" filter="fade"><p:cBhvr>{d}{}</p:cBhvr></p:animEffect></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#,
            target(k)
        )
    };
    let build = r#"<p:bldGraphic spid="8" grpId="0"><p:bldSub><a:bldChart bld="series"/></p:bldSub></p:bldGraphic>"#;
    let mut p = read(&timing(&[effect(3, 0), effect(7, 1)].concat(), &format!("<p:bldLst>{build}</p:bldLst>")));
    one(&mut p, Animation { shape: ShapeId(7), ..Default::default() });
    let xml = timing_of(&p);
    assert!(xml.contains(r#"<a:chart seriesIdx="0" "#) && xml.contains(r#"<a:chart seriesIdx="1" "#) && xml.contains(build), "{xml}");
    assert_eq!(xml.matches(r#"presetSubtype="0" fill="hold" grpId="0""#).count(), 3, "{xml}");
}

#[test]
fn what_is_written_anew_says_what_powerpoint_says() {
    let plays = |class: AnimClass, effect: &str, option: &str| {
        let mut p = deck();
        one(&mut p, Animation { shape: ShapeId(7), class, effect: effect.into(), option: option.into(), ..Default::default() });
        let xml = timing_of(&p);
        let of = |name: &str| xml.split(&format!("{name}=\"")).nth(1).and_then(|rest| rest.split('"').next()).unwrap_or("").to_string();
        let back = deckcraft_pptx::import(&deckcraft_pptx::export(&p).expect("export")).expect("import");
        assert_eq!((back.slides[0].animations[0].effect.as_str(), back.slides[0].animations[0].option.as_str()), (effect, option));
        (of("presetID"), of("presetSubtype"), of("filter"))
    };
    let is = |found: (String, String, String), preset: &str, way: &str, filter: &str| {
        assert_eq!((found.0.as_str(), found.1.as_str(), found.2.as_str()), (preset, way, filter))
    };
    use AnimClass::{Entrance, Exit};
    is(plays(Entrance, "wipe", "b"), "22", "4", "wipe(down)");
    is(plays(Entrance, "wipe", "l"), "22", "8", "wipe(left)");
    is(plays(Exit, "wipeOut", "t"), "22", "1", "wipe(up)");
    is(plays(Entrance, "split", "vertIn"), "16", "21", "barn(inVertical)");
    is(plays(Entrance, "split", "horzIn"), "16", "26", "barn(inHorizontal)");
    is(plays(Exit, "splitOut", "vertOut"), "16", "37", "barn(outVertical)");
    is(plays(Entrance, "float", "u"), "42", "0", "fade");
    is(plays(Exit, "floatOut", "d"), "42", "0", "fade");
    is(plays(Exit, "floatOut", "u"), "47", "0", "fade");
}

#[test]
fn a_film_keeps_its_settings_and_a_shape_that_is_gone_its_silence() {
    let film = |id: u32| {
        format!(
            r#"<p:video><p:cMediaNode vol="80000"><p:cTn id="{id}" fill="hold" display="0"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst></p:cTn>{}</p:cMediaNode></p:video>"#,
            on(8)
        )
    };
    let file = timing(&bounce(3, 7), "").replace("</p:seq>", &format!("</p:seq>{}", film(9)));
    let mut p = read(&file);
    assert_eq!(timing_of(&p), file);
    let slide = Arc::make_mut(&mut p.slides[0]);
    slide.shapes.retain(|s| s.id.0 != 8);
    let xml = timing_of(&p);
    assert!(xml.contains("sin(pi*$)/9") && !xml.contains("p:video") && !xml.contains(r#"spid="8""#), "{xml}");
}
