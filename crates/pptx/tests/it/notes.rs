//! Speaker notes keep their run and paragraph formatting: a bold heading, indented points with
//! custom bullets, plain lines.

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use deckcraft_model::text::{Bullet, ParaProps, TextBody};
use deckcraft_model::{MediaId, ShapeKind, defaults};

const NOTES: &str = "ppt/notesSlides/notesSlide1.xml";

/// A notes slide written the way PowerPoint writes one (Slovak text): a bold heading, a plain
/// line, two level-2 points with a hanging indent and a Wingdings square bullet (one mixing a bold
/// label and plain text), a level-2 paragraph with buNone, and a closing plain line.
const NOTES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="sk-SK" b="1" dirty="0"/><a:t>Metodický prehľad</a:t></a:r></a:p><a:p><a:r><a:rPr lang="sk-SK" dirty="0"/><a:t>Žiaci pracujú vo dvojiciach.</a:t></a:r></a:p><a:p><a:pPr marL="285750" lvl="1" indent="-285750"><a:buFont typeface="Wingdings" panose="05000000000000000000" pitchFamily="2" charset="2"/><a:buChar char="&#167;"/></a:pPr><a:r><a:rPr lang="sk-SK" b="1" dirty="0"/><a:t>Cieľ: </a:t></a:r><a:r><a:rPr lang="sk-SK" dirty="0"/><a:t>vysvetliť cyklus</a:t></a:r></a:p><a:p><a:pPr marL="285750" lvl="1" indent="-285750"><a:buFont typeface="Wingdings" panose="05000000000000000000" pitchFamily="2" charset="2"/><a:buChar char="&#167;"/></a:pPr><a:r><a:rPr lang="sk-SK" i="1" dirty="0"/><a:t>Reflexia</a:t></a:r></a:p><a:p><a:pPr marL="285750" lvl="1" indent="-285750"><a:buNone/></a:pPr><a:r><a:rPr lang="sk-SK" dirty="0"/><a:t>Bez odrážky</a:t></a:r></a:p><a:p><a:r><a:rPr lang="sk-SK" dirty="0"/><a:t>Pomôcky: počítač</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#;
const EMPTY_NOTES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#;

fn empty_notes_deck() -> Vec<u8> {
    let mut p = defaults::new_presentation(None);
    Arc::make_mut(&mut p.slides[0]).notes = TextBody::from_text("placeholder");
    let bytes = deckcraft_pptx::export(&p).expect("export");
    let mut src = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut found = false;
    for i in 0..src.len() {
        let mut f = src.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        if name == NOTES {
            data = EMPTY_NOTES_XML.as_bytes().to_vec();
            found = true;
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(&data).expect("write");
    }
    assert!(found, "the export has no {NOTES}");
    out.finish().expect("finish").into_inner()
}

/// A deck with one notes slide, its notes replaced by [`NOTES_XML`].
fn deck() -> Vec<u8> {
    let mut p = defaults::new_presentation(None);
    Arc::make_mut(&mut p.slides[0]).notes = TextBody::from_text("placeholder");
    let bytes = deckcraft_pptx::export(&p).expect("export");
    let mut src = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut found = false;
    for i in 0..src.len() {
        let mut f = src.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        if name == NOTES {
            data = NOTES_XML.as_bytes().to_vec();
            found = true;
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(&data).expect("write");
    }
    assert!(found, "the export has no {NOTES}");
    out.finish().expect("finish").into_inner()
}

fn assert_formatted(notes: &TextBody) {
    assert_eq!(notes.text(), "Metodický prehľad\nŽiaci pracujú vo dvojiciach.\nCieľ: vysvetliť cyklus\nReflexia\nBez odrážky\nPomôcky: počítač");
    let [head, plain, goal, reflect, unbulleted, closing] = notes.paragraphs.as_slice() else { panic!("six paragraphs: {notes:?}") };
    assert_eq!(head.runs[0].props.bold, Some(true), "bold heading");
    for para in [head, plain, closing] {
        assert_eq!((para.level, &para.props), (0, &ParaProps::default()), "{:?}", para.text());
    }
    assert_eq!(plain.runs[0].props.bold, None);
    for para in [goal, reflect] {
        assert_eq!(para.level, 1, "level 2");
        assert_eq!(para.props.margin_left, Some(22.5), "marL 285750 EMU");
        assert_eq!(para.props.indent, Some(-22.5), "hanging indent");
        assert_eq!(para.props.bullet, Some(Bullet::Char { char: "§".into() }));
        assert_eq!(para.props.bullet_font.as_deref(), Some("Wingdings"));
    }
    assert_eq!((goal.runs[0].text.as_str(), goal.runs[0].props.bold), ("Cieľ: ", Some(true)), "bold label");
    assert_eq!((goal.runs[1].text.as_str(), goal.runs[1].props.bold), ("vysvetliť cyklus", None), "then plain");
    assert_eq!(reflect.runs[0].props.italic, Some(true));
    assert_eq!((unbulleted.level, unbulleted.props.bullet.clone(), unbulleted.props.margin_left), (1, Some(Bullet::None), Some(22.5)));
}

#[test]
fn notes_import_keeps_bold_levels_and_indents() {
    let p = deckcraft_pptx::import(&deck()).expect("import");
    assert_formatted(&p.slides[0].notes);
}

#[test]
fn notes_formatting_survives_a_round_trip() {
    let p = deckcraft_pptx::import(&deck()).expect("import");
    let again = deckcraft_pptx::import(&deckcraft_pptx::export(&p).expect("export")).expect("reimport");
    assert_formatted(&again.slides[0].notes);
    // And the written XML says so, for PowerPoint.
    let bytes = deckcraft_pptx::export(&again).expect("export");
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut xml = String::new();
    z.by_name(NOTES).expect("notes part").read_to_string(&mut xml).expect("utf-8");
    assert!(xml.contains(r#"b="1""#), "{xml}");
    assert!(xml.contains(r#"lvl="1""#) && xml.contains(r#"marL="285750""#) && xml.contains(r#"indent="-285750""#), "{xml}");
    assert!(xml.contains(r#"<a:buFont typeface="Wingdings""#) && xml.contains("<a:buChar") && xml.contains("<a:buNone/>"), "{xml}");
}

#[test]
fn empty_notes_slide_is_preserved_on_save_and_reopen() {
    let raw = empty_notes_deck();
    let p = deckcraft_pptx::import(&raw).expect("import");
    assert!(p.slides[0].notes.is_empty(), "imported notes text is empty");
    assert!(p.slides[0].has_notes_slide, "slide notes presence is captured");

    let saved = deckcraft_pptx::export(&p).expect("export");
    let mut z = zip::ZipArchive::new(Cursor::new(&saved)).expect("zip");
    assert!(z.by_name(NOTES).is_ok(), "empty notes slide part is kept in saved package");
    let mut rels_xml = String::new();
    z.by_name("ppt/slides/_rels/slide1.xml.rels").expect("slide rels").read_to_string(&mut rels_xml).expect("read slide rels");
    assert!(rels_xml.contains("notesSlide"), "slide points to notes slide: {rels_xml}");

    let again = deckcraft_pptx::import(&saved).expect("reimport");
    assert!(again.slides[0].notes.is_empty());
    assert!(again.slides[0].has_notes_slide, "notes slide presence survives roundtrip");

    let saved_again = deckcraft_pptx::export(&again).expect("export again");
    let mut z2 = zip::ZipArchive::new(Cursor::new(saved_again)).expect("zip");
    assert!(z2.by_name(NOTES).is_ok(), "empty notes slide part is kept on subsequent export");
}

/// Copies a package entry by entry: `edit` returns the new bytes of an entry, or `None` to keep it.
fn rewrite_package(bytes: &[u8], mut edit: impl FnMut(&str, &[u8]) -> Option<Vec<u8>>) -> Vec<u8> {
    let mut src = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..src.len() {
        let mut f = src.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        let data = edit(&name, &data).unwrap_or(data);
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(&data).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

#[test]
fn a_notes_page_stays_with_its_own_slide_when_an_earlier_slide_is_lost() {
    // Two slides with notes; the first slide's part is unreadable, so the file opens with one slide
    // (the second). Its notes page must not take the first slide's footer.
    let mut p = defaults::new_presentation(None);
    Arc::make_mut(&mut p.slides[0]).notes = TextBody::from_text("first");
    let mut second = (*p.slides[0]).clone();
    second.id = deckcraft_model::SlideId(1_000_001);
    second.notes = TextBody::from_text("second");
    p.slides.push(Arc::new(second));
    let bytes = deckcraft_pptx::export(&p).expect("export");

    const FOOTER: &str = concat!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="90" name="Footer Placeholder 9"/><p:cNvSpPr/>"#,
        r#"<p:nvPr><p:ph type="ftr" sz="quarter" idx="11"/></p:nvPr></p:nvSpPr><p:spPr/>"#,
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>first footer</a:t></a:r></a:p></p:txBody></p:sp>"#,
    );
    let mut footer_added = false;
    let damaged = rewrite_package(&bytes, |name, data| match name {
        "ppt/slides/slide1.xml" => Some(b"not xml".to_vec()),
        n if n == NOTES => {
            footer_added = true;
            let xml = String::from_utf8(data.to_vec()).expect("utf8");
            Some(xml.replacen("</p:spTree>", &format!("{FOOTER}</p:spTree>"), 1).into_bytes())
        }
        _ => None,
    });
    assert!(footer_added, "the export has no {NOTES}");

    let q = deckcraft_pptx::import(&damaged).expect("import");
    assert_eq!(q.slides.len(), 1, "the unreadable slide is left out");
    assert_eq!(q.slides[0].notes.text(), "second", "the surviving slide keeps its own notes");
    let page = q.slides[0].notes_page.clone().unwrap_or_default();
    assert!(!page.contains("first footer"), "the lost slide's footer must not move to the next slide: {page}");
}

// A notes page's pictures and links: they stay with the page, with their bytes, under the relationship ids the notes
// part has free.

const PNG_A: &[u8] = b"\x89PNG\r\n\x1a\nthe first picture";
const PNG_B: &[u8] = b"\x89PNG\r\n\x1a\nthe second picture";

/// A notes page with the slide number and the speaker words, and `shapes` after them.
fn page_xml(shapes: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr/><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Speaker words</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="Slide Number Placeholder 3"/><p:cNvSpPr/><p:nvPr><p:ph type="sldNum" sz="quarter" idx="10"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld id="{{1}}" type="slidenum"><a:rPr lang="en-US"/><a:t>7</a:t></a:fld></a:p></p:txBody></p:sp>{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#
    )
}

/// A picture of the page: its shape id and the relationship id it names.
fn picture(shape_id: u32, rid: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{shape_id}" name="Picture {shape_id}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="6400000" y="6000000"/><a:ext cx="1200000" cy="750000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    )
}

/// The notes part's relationships: the notes master and the slide under their usual ids, and `extra` as given
/// (id, kind, target, external).
fn notes_rels(extra: &[(&str, &str, &str, bool)]) -> String {
    notes_rels_with_ids("rId1", "rId2", extra)
}

/// [`notes_rels`] with the ids of the notes master and the slide given.
fn notes_rels_with_ids(master: &str, slide: &str, extra: &[(&str, &str, &str, bool)]) -> String {
    const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
    let mut out = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="{master}" Type="{RT}notesMaster" Target="../notesMasters/notesMaster1.xml"/><Relationship Id="{slide}" Type="{RT}slide" Target="../slides/slide1.xml"/>"#
    );
    for (id, kind, target, external) in extra {
        let mode = if *external { r#" TargetMode="External""# } else { "" };
        let ty = if kind.starts_with("http") { kind.to_string() } else { format!("{RT}{kind}") };
        out.push_str(&format!(r#"<Relationship Id="{id}" Type="{ty}" Target="{target}"{mode}/>"#));
    }
    out.push_str("</Relationships>");
    out
}

/// Every entry of a package, by name.
fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).expect("entry");
            let mut data = vec![];
            f.read_to_end(&mut data).expect("read");
            (f.name().to_string(), data)
        })
        .collect()
}

fn entry(bytes: &[u8], name: &str) -> Vec<u8> {
    entries(bytes).into_iter().find(|(n, _)| n == name).map(|(_, d)| d).unwrap_or_else(|| panic!("no {name}"))
}

/// The package with `set` replacing or adding its entries, and a `png` default when the content types lack one.
fn with_entries(bytes: &[u8], set: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut all = entries(bytes);
    for (name, data) in set {
        match all.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = data.clone(),
            None => all.push((name.to_string(), data.clone())),
        }
    }
    let types = String::from_utf8(all.iter().find(|(n, _)| n == "[Content_Types].xml").expect("types").1.clone()).expect("utf8");
    if !types.contains(r#"Extension="png""#) {
        let fixed = types.replacen("</Types>", r#"<Default Extension="png" ContentType="image/png"/></Types>"#, 1);
        all.iter_mut().find(|(n, _)| n == "[Content_Types].xml").expect("types").1 = fixed.into_bytes();
    }
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in &all {
        out.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(data).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

/// A deck with one notes slide whose page is `page`, its relationships `rels`, and the media parts `media` (name, bytes).
fn notes_deck(page: &str, rels: &str, media: &[(&str, &[u8])]) -> Vec<u8> {
    let mut p = defaults::new_presentation(None);
    Arc::make_mut(&mut p.slides[0]).notes = TextBody::from_text("placeholder");
    let base = deckcraft_pptx::export(&p).expect("export");
    let mut set: Vec<(&str, Vec<u8>)> =
        vec![(NOTES, page.as_bytes().to_vec()), ("ppt/notesSlides/_rels/notesSlide1.xml.rels", rels.as_bytes().to_vec())];
    for (name, data) in media {
        set.push((name, data.to_vec()));
    }
    with_entries(&base, &set)
}

/// The pictures of the notes page of a package, in the page's order: each relationship id the page names, and the bytes
/// of the part that relationship leads to.
fn notes_pictures(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let page = String::from_utf8(entry(bytes, NOTES)).expect("utf8");
    let rels = String::from_utf8(entry(bytes, "ppt/notesSlides/_rels/notesSlide1.xml.rels")).expect("utf8");
    let mut out = vec![];
    for chunk in page.split(r#"r:embed=""#).skip(1) {
        let rid = chunk.split('"').next().expect("id").to_string();
        let target = rel_target(&rels, &rid).unwrap_or_else(|| panic!("the page names {rid}, which the part does not relate: {rels}"));
        let part = target.trim_start_matches("../").to_string();
        out.push((rid, entry(bytes, &format!("ppt/{part}"))));
    }
    out
}

/// The bytes of the pictures of the notes page, in the page's order.
fn picture_bytes(bytes: &[u8]) -> Vec<Vec<u8>> {
    notes_pictures(bytes).into_iter().map(|(_, data)| data).collect()
}

/// The target of the relationship `rid` in a relationships part.
fn rel_target(rels: &str, rid: &str) -> Option<String> {
    let element = rels.split("<Relationship ").find(|e| e.contains(&format!(r#"Id="{rid}""#)))?;
    let target = element.split(r#"Target=""#).nth(1)?;
    Some(target.split('"').next()?.to_string())
}

#[test]
fn a_picture_of_the_notes_page_keeps_its_bytes_through_a_round_trip() {
    let src = notes_deck(
        &page_xml(&picture(20, "rId9")),
        &notes_rels(&[("rId9", "image", "../media/image9.png", false)]),
        &[("ppt/media/image9.png", PNG_A)],
    );
    let p = deckcraft_pptx::import(&src).expect("import");
    let slide = &p.slides[0];
    assert_eq!(slide.notes_parts.len(), 1, "the picture is a part of the model: {:?}", slide.notes_parts);
    assert!(slide.notes_page.as_deref().is_some_and(|page| page.contains(r#"r:embed="rId9""#)), "{:?}", slide.notes_page);
    let saved = deckcraft_pptx::export(&p).expect("export");
    assert_eq!(picture_bytes(&saved), vec![PNG_A.to_vec()]);
    let again = deckcraft_pptx::import(&saved).expect("reimport");
    assert_eq!(again.slides[0].notes_parts.len(), 1);
    let item = again.media.iter().find(|m| m.id == again.slides[0].notes_parts[0].2).expect("the picture's item");
    assert_eq!(item.data.as_slice(), PNG_A);
}

#[test]
fn two_pictures_with_ids_that_clash_with_the_written_ones_stay_apart() {
    // The file's ids rId1 and rId2 are the pictures, and craft-pptx writes rId1 and rId2 for the notes master and the
    // slide: the pictures' ids clash with the written ones. The first picture's shape id is the slide image placeholder's.
    let rels =
        notes_rels_with_ids("rId3", "rId4", &[("rId1", "image", "../media/image1.png", false), ("rId2", "image", "../media/image2.png", false)]);
    let shapes = format!("{}{}", picture(2, "rId1"), picture(21, "rId2"));
    let src = notes_deck(&page_xml(&shapes), &rels, &[("ppt/media/image1.png", PNG_A), ("ppt/media/image2.png", PNG_B)]);
    let p = deckcraft_pptx::import(&src).expect("import");
    let saved = deckcraft_pptx::export(&p).expect("export");
    let pictures = notes_pictures(&saved);
    assert_eq!(picture_bytes(&saved), vec![PNG_A.to_vec(), PNG_B.to_vec()], "both pictures, in order");
    assert_ne!(pictures[0].0, pictures[1].0, "two relationships, two ids");
    let page = String::from_utf8(entry(&saved, NOTES)).expect("utf8");
    let ids: Vec<&str> = page.split(r#"<p:cNvPr id=""#).skip(1).map(|c| c.split('"').next().unwrap_or("")).collect();
    let unique: std::collections::HashSet<&&str> = ids.iter().collect();
    assert_eq!(ids.len(), unique.len(), "shape ids unique: {ids:?}");
}

#[test]
fn the_same_picture_on_the_slide_and_on_its_notes_is_one_part() {
    let mut p = defaults::new_presentation(None);
    let media = p.add_media("pic.png", "image/png", PNG_A.to_vec()).expect("media");
    let id = p.alloc_id().expect("id");
    let mut pic = deckcraft_model::Shape { id: deckcraft_model::ShapeId(id), name: "Picture".into(), ..Default::default() };
    pic.kind = ShapeKind::Picture { fill: deckcraft_model::style::PictureFill { media, ..Default::default() } };
    let s = Arc::make_mut(&mut p.slides[0]);
    s.shapes.push(pic);
    s.has_notes_slide = true;
    s.notes = TextBody::from_text("words");
    s.notes_page = Some(page_xml(&picture(20, "rId9")));
    s.notes_parts = vec![("rId9".into(), "image".into(), media)];
    let saved = deckcraft_pptx::export(&p).expect("export");
    let copies = entries(&saved).iter().filter(|(_, data)| data.as_slice() == PNG_A).count();
    assert_eq!(copies, 1, "one part for the bytes, however many show it");
    assert_eq!(picture_bytes(&saved), vec![PNG_A.to_vec()]);
}

#[test]
fn a_link_on_the_notes_page_stays_external_with_its_address() {
    let url = "https://example.com/a?b=1&c=2";
    let mut p = defaults::new_presentation(None);
    let id = MediaId(p.alloc_id().expect("id"));
    p.media.push(deckcraft_model::MediaItem { id, name: url.into(), content_type: String::new(), data: Arc::new(vec![]), link: Some(url.into()) });
    let s = Arc::make_mut(&mut p.slides[0]);
    s.has_notes_slide = true;
    s.notes = TextBody::from_text("words");
    s.notes_page = Some(page_xml(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="30" name="Link"><a:hlinkClick r:id="rId9"/></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Go</a:t></a:r></a:p></p:txBody></p:sp>"#,
    ));
    s.notes_parts = vec![("rId9".into(), "hyperlink".into(), id)];
    let saved = deckcraft_pptx::export(&p).expect("export");
    let page = String::from_utf8(entry(&saved, NOTES)).expect("utf8");
    let rels = String::from_utf8(entry(&saved, "ppt/notesSlides/_rels/notesSlide1.xml.rels")).expect("utf8");
    let rid = page.split(r#"<a:hlinkClick r:id=""#).nth(1).and_then(|c| c.split('"').next()).expect("the link names a relationship");
    assert_ne!(rid, "rId9", "the page's id is renamed, since rId9 may be taken: {page}");
    let element = rels.split("<Relationship ").find(|e| e.contains(&format!(r#"Id="{rid}""#))).expect("the relationship");
    assert!(element.contains("/hyperlink\"") && element.contains(r#"TargetMode="External""#), "{element}");
    assert!(element.contains("https://example.com/a?b=1&amp;c=2"), "the address, escaped in XML: {element}");
    let again = deckcraft_pptx::import(&saved).expect("reimport");
    let linked = again.media.iter().find(|m| m.id == again.slides[0].notes_parts[0].2).expect("the link");
    assert_eq!(linked.link.as_deref(), Some(url));
    assert!(linked.data.is_empty());
}

/// The address that the first link after `text` in a notes page leads to.
fn link_after(saved: &[u8], text: &str) -> Option<String> {
    let page = String::from_utf8(entry(saved, NOTES)).expect("utf8");
    let rels = String::from_utf8(entry(saved, "ppt/notesSlides/_rels/notesSlide1.xml.rels")).expect("utf8");
    let after = page.split_once(text).unwrap_or_else(|| panic!("no {text}: {page}")).1;
    let rid = after.split(r#"<a:hlinkClick r:id=""#).nth(1)?.split('"').next()?;
    Some(rel_target(&rels, rid).unwrap_or_else(|| panic!("the page names {rid}, which the part does not relate: {rels}")))
}

/// The words of the notes are written anew, with ids of their own for their links, which the ids that the kept shapes
/// had in the file may be equal to.
#[test]
fn a_link_in_the_notes_text_stays_beside_the_pictures_and_links_of_the_page() {
    let linked = |shapes: &str, rid: &str| {
        let page = page_xml(shapes);
        let plain = r#"<a:rPr lang="en-US"/><a:t>Speaker words"#;
        assert!(page.contains(plain));
        page.replace(plain, &format!(r#"<a:rPr lang="en-US"><a:hlinkClick r:id="{rid}"/></a:rPr><a:t>Speaker words"#))
    };
    let shape = r#"<p:sp><p:nvSpPr><p:cNvPr id="30" name="Shape 30"><a:hlinkClick r:id="rId4"/></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr></p:sp>"#;
    let alone = notes_deck(&linked("", "rId3"), &notes_rels(&[("rId3", "hyperlink", "https://example.org/words", true)]), &[]);
    let beside = notes_deck(
        &linked(&format!("{}{shape}", picture(20, "rId3")), "rId5"),
        &notes_rels(&[
            ("rId3", "image", "../media/image9.png", false),
            ("rId4", "hyperlink", "https://example.org/shape", true),
            ("rId5", "hyperlink", "https://example.org/words", true),
        ]),
        &[("ppt/media/image9.png", PNG_A)],
    );
    for (src, pictures) in [(alone, vec![]), (beside, vec![PNG_A.to_vec()])] {
        let saved = deckcraft_pptx::export(&deckcraft_pptx::import(&src).expect("import")).expect("export");
        let again = deckcraft_pptx::import(&saved).expect("reimport");
        assert_eq!(again.slides[0].notes.text(), "Speaker words");
        assert_eq!(link_after(&saved, r#"name="Notes Placeholder 2""#).as_deref(), Some("https://example.org/words"));
        assert_eq!(picture_bytes(&saved), pictures);
        if !pictures.is_empty() {
            assert_eq!(link_after(&saved, r#"name="Shape 30""#).as_deref(), Some("https://example.org/shape"));
        }
    }
}

#[test]
fn a_picture_whose_part_is_missing_leaves_the_rest_of_the_page() {
    let src = notes_deck(&page_xml(&picture(20, "rId9")), &notes_rels(&[("rId9", "image", "../media/missing.png", false)]), &[]);
    let p = deckcraft_pptx::import(&src).expect("import");
    let slide = &p.slides[0];
    assert!(slide.notes_parts.is_empty(), "{:?}", slide.notes_parts);
    let page = slide.notes_page.as_deref().expect("the page is kept");
    assert!(!page.contains("r:embed") && !page.contains("<p:pic"), "{page}");
    assert!(page.contains(r#"type="sldNum""#), "the slide number stays: {page}");
    let saved = deckcraft_pptx::export(&p).expect("export");
    let written = String::from_utf8(entry(&saved, NOTES)).expect("utf8");
    assert!(!written.contains("r:embed") && written.contains("sldNum"), "{written}");
}

/// A link to a slide, an action, and the layer that the effects of a picture are worked out from: the page cannot keep
/// the first and the last, and their shape and their picture stay without them.
#[test]
fn a_shape_of_the_notes_page_loses_only_the_link_that_cannot_be_kept() {
    let link = |id: u32, link: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}">{link}</p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr></p:sp>"#
        )
    };
    let layer = r#"<a:extLst><a:ext uri="{BEBA8EAE-BF5A-486C-A8C5-ECC9F3942E4B}"><a14:imgProps xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><a14:imgLayer r:embed="rId11"/></a14:imgProps></a:ext></a:extLst>"#;
    let shapes = [
        link(30, r#"<a:hlinkClick r:id="rId9" action="ppaction://hlinksldjump"/>"#),
        link(31, r#"<a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=nextslide"/>"#),
        picture(20, "rId10").replace(r#"<a:blip r:embed="rId10"/>"#, &format!(r#"<a:blip r:embed="rId10">{layer}</a:blip>"#)),
    ];
    let rels = notes_rels(&[
        ("rId9", "slide", "../slides/slide1.xml", false),
        ("rId10", "image", "../media/image9.png", false),
        ("rId11", "http://schemas.microsoft.com/office/2007/relationships/hdphoto", "../media/hdphoto1.wdp", false),
    ]);
    let src = notes_deck(&page_xml(&shapes.concat()), &rels, &[("ppt/media/image9.png", PNG_A), ("ppt/media/hdphoto1.wdp", b"layer")]);
    let saved = deckcraft_pptx::export(&deckcraft_pptx::import(&src).expect("import")).expect("export");
    let page = String::from_utf8(entry(&saved, NOTES)).expect("utf8");
    assert!(page.contains(r#"name="Shape 30""#) && !page.contains("hlinksldjump"), "{page}");
    assert!(page.contains(r#"name="Shape 31""#) && page.contains(r#"action="ppaction://hlinkshowjump?jump=nextslide""#), "{page}");
    assert!(!page.contains("imgLayer"), "{page}");
    assert_eq!(picture_bytes(&saved), [PNG_A.to_vec()]);
}

#[test]
fn a_picture_on_the_notes_page_survives_an_edit_of_its_text() {
    let src = notes_deck(
        &page_xml(&picture(20, "rId9")),
        &notes_rels(&[("rId9", "image", "../media/image9.png", false)]),
        &[("ppt/media/image9.png", PNG_A)],
    );
    let mut p = deckcraft_pptx::import(&src).expect("import");
    Arc::make_mut(&mut p.slides[0]).notes = TextBody::from_text("Edited words");
    let saved = deckcraft_pptx::export(&p).expect("export");
    let again = deckcraft_pptx::import(&saved).expect("reimport");
    assert_eq!(again.slides[0].notes.text(), "Edited words");
    assert_eq!(picture_bytes(&saved), vec![PNG_A.to_vec()]);
}

#[test]
fn a_duplicated_slide_keeps_its_notes_picture_once() {
    let src = notes_deck(
        &page_xml(&picture(20, "rId9")),
        &notes_rels(&[("rId9", "image", "../media/image9.png", false)]),
        &[("ppt/media/image9.png", PNG_A)],
    );
    let mut p = deckcraft_pptx::import(&src).expect("import");
    let mut copy = (*p.slides[0]).clone();
    copy.id = deckcraft_model::SlideId(1_000_002);
    p.slides.push(Arc::new(copy));
    let saved = deckcraft_pptx::export(&p).expect("export");
    assert_eq!(entries(&saved).iter().filter(|(_, data)| data.as_slice() == PNG_A).count(), 1);
    let second = String::from_utf8(entry(&saved, "ppt/notesSlides/_rels/notesSlide2.xml.rels")).expect("utf8");
    assert!(second.contains("image"), "the second notes page relates the picture too: {second}");
    let again = deckcraft_pptx::import(&saved).expect("reimport");
    assert_eq!(again.slides.len(), 2);
    assert_eq!(again.slides[1].notes_parts.len(), 1);
}

#[test]
fn an_empty_picture_is_not_taken_for_a_link_with_no_bytes() {
    // A link has no bytes, so an empty picture part looks like one unless the import keeps the two apart: the
    // picture would then be written as an external relationship to the link's address.
    let link = r#"<p:sp><p:nvSpPr><p:cNvPr id="30" name="Link"><a:hlinkClick r:id="rId20"/></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Go</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let src = notes_deck(
        &page_xml(&format!("{link}{}", picture(20, "rId9"))),
        &notes_rels(&[("rId20", "hyperlink", "https://example.org/x", true), ("rId9", "image", "../media/image9.png", false)]),
        &[("ppt/media/image9.png", b"")],
    );
    let p = deckcraft_pptx::import(&src).expect("import");
    let saved = deckcraft_pptx::export(&p).expect("export");
    let rels = String::from_utf8(entry(&saved, "ppt/notesSlides/_rels/notesSlide1.xml.rels")).expect("utf8");
    let image_links: Vec<&str> = rels.split("<Relationship ").filter(|e| e.contains("/image\"") && e.contains("External")).collect();
    assert!(image_links.is_empty(), "an empty picture became a link to the web: {image_links:?}");
    assert_eq!(p.slides[0].notes_parts.len(), 1, "the picture with nothing in it is not kept, nor what it names: {:?}", p.slides[0].notes_parts);
    assert!(rels.contains(r#"Target="https://example.org/x" TargetMode="External""#), "the hyperlink stays: {rels}");
}

#[test]
fn many_pictures_of_a_notes_page_keep_their_own_bytes_in_order() {
    let n = 300usize;
    let mut shapes = String::new();
    let mut rels = vec![];
    let mut media: Vec<(String, Vec<u8>)> = vec![];
    for k in 0..n {
        let rid = format!("rId{}", k + 10);
        shapes.push_str(&picture(100 + k as u32, &rid));
        rels.push((rid, "image".to_string(), format!("../media/image{k}.png"), false));
        media.push((format!("ppt/media/image{k}.png"), format!("PNG picture {k:08}").into_bytes()));
    }
    let rel_refs: Vec<(&str, &str, &str, bool)> = rels.iter().map(|(a, b, c, d)| (a.as_str(), b.as_str(), c.as_str(), *d)).collect();
    let media_refs: Vec<(&str, &[u8])> = media.iter().map(|(a, b)| (a.as_str(), b.as_slice())).collect();
    let src = notes_deck(&page_xml(&shapes), &notes_rels(&rel_refs), &media_refs);
    let p = deckcraft_pptx::import(&src).expect("import");
    let saved = deckcraft_pptx::export(&p).expect("export");
    let expected: Vec<Vec<u8>> = media.iter().map(|(_, data)| data.clone()).collect();
    assert_eq!(picture_bytes(&saved), expected, "every picture, in the page's order, with its own bytes");
    let parts = entries(&saved).iter().filter(|(name, _)| name.starts_with("ppt/media/")).count();
    assert_eq!(parts, n, "one part for each picture");
}
