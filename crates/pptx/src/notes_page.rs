//! The rest of a notes page. craft-pptx keeps only the speaker notes text of a slide, so the
//! other shapes of its notes page (the slide number, date, header and footer placeholders, and
//! anything else the page holds) are kept here as XML and put back on export.
//!
//! The kept form is one `p:spTree` element that declares the namespaces of the page it came
//! from, so it reads well on its own. Two shapes stand in for the ones craft-pptx writes: the
//! body placeholder that carried the notes text, and the slide picture. Each keeps its `p:spPr`
//! when the page gives it a place of its own; their text and their own properties come from the
//! model and from craft-pptx on export.

use craft_xml::{El, Local, Node, Pat};

/// The notes page of a slide: its `p:spTree` as XML. `root` is the `p:notes` element of the page.
pub fn keep(root: &El) -> Option<String> {
    let tree = root.child(Local("cSld"))?.child(Local("spTree"))?;
    let source = tree.elements().position(|sp| is_sp(sp) && is_body(sp) && sp.child(Local("txBody")).is_some());
    let mut out = El::new("p:spTree");
    out.attrs = root.attrs.iter().filter(|(k, _)| root_attr(k)).cloned().collect();
    for (i, e) in tree.elements().enumerate() {
        if is_sp(e) && (Some(i) == source || is_img(e)) {
            out.children.push(Node::El(stub(e)));
        } else if !has_rel(e) {
            out.children.push(Node::El(e.clone()));
        }
    }
    Some(out.to_xml())
}

/// The page with the slide's own shapes, the number of the slide and unique shape ids. `kept` is
/// the output of [`keep`]; `written` the notes part craft-pptx wrote for the slide.
pub fn compose(kept: &str, written: &[u8], number: u32) -> Option<Vec<u8>> {
    let kept = craft_drawingml::xmlx::parse(kept.as_bytes()).ok()?;
    let mut page = craft_drawingml::xmlx::parse(written).ok()?;
    let written_tree = page.child(Local("cSld"))?.child(Local("spTree"))?.clone();
    let (mut img, mut body) = (None, None);
    for sp in written_tree.elements().filter(|e| is_sp(e)) {
        if is_img(sp) && img.is_none() {
            img = Some(sp.clone());
        } else if is_body(sp) && body.is_none() {
            body = Some(sp.clone());
        }
    }
    let mut tree = El::new("p:spTree");
    tree.attrs = written_tree.attrs.clone();
    // The group properties are the file's; the written ones are only the defaults.
    for name in ["nvGrpSpPr", "grpSpPr"] {
        let kept_group = kept.child(Local(name)).or_else(|| written_tree.child(Local(name)));
        if let Some(g) = kept_group {
            tree.children.push(Node::El(g.clone()));
        }
    }
    let groups = tree.children.len();
    let (mut has_img, mut has_body) = (false, false);
    for e in kept.elements().filter(|e| !matches!(local(&e.name), "nvGrpSpPr" | "grpSpPr")) {
        let shape = if !is_sp(e) {
            Some(e.clone())
        } else if is_img(e) {
            has_img = true;
            img.as_ref().map(|w| fill(w, e))
        } else if is_body(e) && e.child(Local("txBody")).is_some_and(|t| t.children.is_empty()) {
            has_body = true;
            body.as_ref().map(|w| fill(w, e))
        } else {
            Some(e.clone())
        };
        if let Some(shape) = shape {
            tree.children.push(Node::El(shape));
        }
    }
    if !has_img && let Some(w) = img {
        tree.children.insert(groups, Node::El(w));
    }
    if !has_body && let Some(w) = body {
        tree.children.push(Node::El(w));
    }
    // A shape keeps its number, since a connector names the shapes it joins by theirs. One that is
    // there a second time gets a free one.
    let mut taken = std::collections::HashSet::new();
    walk_mut(&mut tree, &mut |e| {
        if local(&e.name) == "cNvPr" {
            let own = e.attr_local("id").and_then(|id| id.parse::<u32>().ok()).filter(|id| *id > 0);
            if !own.is_some_and(|id| taken.insert(id)) {
                set_attr(e, "id", "");
            }
        }
        if local(&e.name) == "fld" && e.attrs.iter().any(|(k, v)| k == "type" && v == "slidenum") {
            set_text(e, &number.to_string());
        }
    });
    let mut free = (1u32..).filter(|id| !taken.contains(id));
    walk_mut(&mut tree, &mut |e| {
        if local(&e.name) == "cNvPr"
            && e.attr_local("id") == Some("")
            && let Some(id) = free.next()
        {
            set_attr(e, "id", &id.to_string());
        }
    });
    let csld = page.children.iter_mut().find_map(|n| match n {
        Node::El(c) if Local("cSld").matches(&c.name) => Some(c),
        _ => None,
    })?;
    let slot = csld.children.iter_mut().find_map(|n| match n {
        Node::El(c) if Local("spTree").matches(&c.name) => Some(c),
        _ => None,
    })?;
    *slot = tree;
    for (k, v) in kept_ns(&kept) {
        if !page.attrs.iter().any(|(name, _)| *name == k) {
            page.attrs.push((k, v));
        }
    }
    let mut out = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".to_vec();
    out.extend_from_slice(page.to_xml().as_bytes());
    Some(out)
}

/// The shape craft-pptx wrote, with the properties and the name of the shape the page had.
fn fill(written: &El, kept: &El) -> El {
    let mut e = written.clone();
    if let Some(nv) = kept.child(Local("nvSpPr")) {
        replace_child(&mut e, "nvSpPr", nv);
    }
    if let Some(sppr) = kept.child(Local("spPr")) {
        replace_child(&mut e, "spPr", sppr);
    }
    e
}

/// Puts `with` in place of the child `name`; a child that is not there goes after `nvSpPr`.
fn replace_child(e: &mut El, name: &str, with: &El) {
    match e.children.iter().position(|n| matches!(n, Node::El(c) if Local(name).matches(&c.name))) {
        Some(i) => e.children[i] = Node::El(with.clone()),
        None => {
            let after = e.children.iter().position(|n| matches!(n, Node::El(c) if Local("nvSpPr").matches(&c.name))).map_or(0, |p| p + 1);
            e.children.insert(after.min(e.children.len()), Node::El(with.clone()));
        }
    }
}

fn stub(sp: &El) -> El {
    let mut s = El::new("p:sp");
    // The page's own naming and locks, unless they name a relationship.
    let nv = match sp.child(Local("nvSpPr")) {
        Some(nv) if !has_rel(nv) => nv.clone(),
        _ => {
            let mut nv = El::new("p:nvSpPr");
            nv.children.push(Node::El(El::new("p:cNvPr").with_attr("id", "0").with_attr("name", "")));
            nv.children.push(Node::El(El::new("p:cNvSpPr")));
            let mut nvpr = El::new("p:nvPr");
            if let Some(ph) = sp.path(&[Local("nvSpPr"), Local("nvPr"), Local("ph")]) {
                nvpr.children.push(Node::El(ph.clone()));
            }
            nv.children.push(Node::El(nvpr));
            nv
        }
    };
    s.children.push(Node::El(nv));
    if let Some(sppr) = sp.child(Local("spPr"))
        && has_xfrm(sppr)
        && !has_rel(sppr)
    {
        s.children.push(Node::El(sppr.clone()));
    }
    if is_body(sp) {
        // Marks the text the model holds; export puts craft-pptx's text in its place.
        s.children.push(Node::El(El::new("p:txBody")));
    }
    s
}

fn is_sp(e: &El) -> bool {
    Local("sp").matches(&e.name)
}

fn is_body(sp: &El) -> bool {
    sp.path(&[Local("nvSpPr"), Local("nvPr"), Local("ph")]).is_some_and(|ph| matches!(ph.attr_local("type"), Some("body") | None))
}

fn is_img(sp: &El) -> bool {
    sp.path(&[Local("nvSpPr"), Local("nvPr"), Local("ph")]).is_some_and(|ph| ph.attr_local("type") == Some("sldImg"))
}

fn has_xfrm(sppr: &El) -> bool {
    sppr.child(Local("xfrm")).is_some()
}

/// A part that needs a relationship (any `r:` attribute inside) is left out, because its part is not kept.
fn has_rel(e: &El) -> bool {
    e.attrs.iter().any(|(k, _)| k.starts_with("r:")) || e.elements().any(has_rel)
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// The attributes of the page root that the kept shapes need: the namespace declarations, and the
/// list of ignorable namespaces (`mc:Ignorable`), which says which of the kept attributes an
/// application may skip.
fn root_attr(name: &str) -> bool {
    name.starts_with("xmlns") || name == "mc:Ignorable"
}

fn kept_ns(kept: &El) -> Vec<(String, String)> {
    kept.attrs.iter().filter(|(k, _)| root_attr(k)).cloned().collect()
}

fn set_attr(e: &mut El, name: &str, value: &str) {
    match e.attrs.iter_mut().find(|(k, _)| k == name) {
        Some(slot) => slot.1 = value.to_string(),
        None => e.attrs.push((name.to_string(), value.to_string())),
    }
}

/// The cached text of a field: its `a:t` child.
fn set_text(field: &mut El, text: &str) {
    match field.children.iter_mut().find_map(|n| match n {
        Node::El(c) if Local("t").matches(&c.name) => Some(c),
        _ => None,
    }) {
        Some(t) => t.children = vec![Node::Text(text.to_string())],
        None => field.children.push(Node::El(El::new("a:t").with_text(text))),
    }
}

fn walk_mut(e: &mut El, f: &mut impl FnMut(&mut El)) {
    f(e);
    for c in e.children.iter_mut() {
        if let Node::El(c) = c {
            walk_mut(c, f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = concat!(
        r#"<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
        r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" "#,
        r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
        r#"<p:cSld><p:spTree>"#,
        r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#,
        r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="Slide Image Placeholder 3"/><p:cNvSpPr><a:spLocks noRot="1"/></p:cNvSpPr>"#,
        r#"<p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr>"#,
        r#"<p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr></p:sp>"#,
        r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="Notes Placeholder 4"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr>"#,
        r#"<p:spPr><a:xfrm><a:off x="5" y="6"/><a:ext cx="7" cy="8"/></a:xfrm></p:spPr>"#,
        r#"<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Words</a:t></a:r></a:p></p:txBody></p:sp>"#,
        r#"<p:sp><p:nvSpPr><p:cNvPr id="6" name="Slide Number Placeholder 5"/><p:cNvSpPr/><p:nvPr><p:ph type="sldNum" sz="quarter" idx="10"/></p:nvPr></p:nvSpPr>"#,
        r#"<p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:fld id="{1}" type="slidenum"><a:rPr lang="en-US"/><a:t>7</a:t></a:fld></a:p></p:txBody></p:sp>"#,
        r#"<p:pic><p:nvPicPr><p:cNvPr id="7" name="Picture 6"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>"#,
        r#"<p:blipFill><a:blip r:embed="rId9"/></p:blipFill><p:spPr/></p:pic>"#,
        r#"</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#,
    );

    const WRITTEN: &str = concat!(
        r#"<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
        r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">"#,
        r#"<p:cSld><p:spTree>"#,
        r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#,
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr/><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>"#,
        r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr>"#,
        r#"<p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Fresh</a:t></a:r></a:p></p:txBody></p:sp>"#,
        r#"</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#,
    );

    fn ids(e: &craft_xml::El, out: &mut Vec<String>) {
        if Local("cNvPr").matches(&e.name) {
            out.push(e.attr_local("id").unwrap_or_default().to_string());
        }
        for c in e.elements() {
            ids(c, out);
        }
    }

    #[test]
    fn keep_leaves_out_what_needs_a_relationship_and_the_text_it_is_given_by_the_model() {
        let root = craft_drawingml::xmlx::parse(PAGE.as_bytes()).expect("page");
        let kept = keep(&root).expect("kept");
        assert!(kept.contains("type=\"sldNum\""), "slide number placeholder kept: {kept}");
        assert!(!kept.contains("<p:pic"), "picture needs a relationship: {kept}");
        assert!(!kept.contains("r:embed"), "{kept}");
        assert!(!kept.contains("Words"), "the notes text belongs to the model: {kept}");
        // The body and the picture keep their own place and properties, without their text.
        assert!(kept.contains("<a:off x=\"5\" y=\"6\"/>"), "{kept}");
        assert!(kept.contains("<a:off x=\"1\" y=\"2\"/>"), "{kept}");
        assert!(kept.contains("xmlns:p="), "namespaces declared on the page: {kept}");
    }

    #[test]
    fn compose_fills_the_model_text_the_slide_number_and_unique_ids() {
        let root = craft_drawingml::xmlx::parse(PAGE.as_bytes()).expect("page");
        let kept = keep(&root).expect("kept");
        let out = compose(&kept, WRITTEN.as_bytes(), 4).expect("composed");
        let text = String::from_utf8(out).expect("utf8");
        assert!(text.contains("<a:t>Fresh</a:t>"), "{text}");
        assert!(!text.contains("Words"), "{text}");
        assert!(text.contains("<a:t>4</a:t>"), "the cached slide number is the slide's: {text}");
        assert!(!text.contains("<a:t>7</a:t>"), "{text}");
        assert!(text.contains("<a:off x=\"5\" y=\"6\"/>"), "{text}");
        let page = craft_drawingml::xmlx::parse(text.as_bytes()).expect("well formed");
        let mut all = vec![];
        ids(&page, &mut all);
        let mut unique = all.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(all.len(), unique.len(), "shape ids unique: {all:?}");
        assert_eq!(all.len(), 4, "group, picture, body, slide number: {all:?}");
    }

    #[test]
    fn compose_keeps_the_shapes_a_connector_joins() {
        let shape =
            |id: u32, name: &str| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#);
        let connector = r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="23" name="Line"/><p:cNvCxnSpPr><a:stCxn id="21" idx="3"/><a:endCxn id="22" idx="1"/></p:cNvCxnSpPr><p:nvPr/></p:nvCxnSpPr><p:spPr/></p:cxnSp>"#;
        let more = [shape(21, "From"), shape(22, "To"), connector.to_string(), shape(21, "Copy"), "</p:spTree>".into()].concat();
        let root = craft_drawingml::xmlx::parse(PAGE.replacen("</p:spTree>", &more, 1).as_bytes()).expect("page");
        let kept = keep(&root).expect("kept");
        let page = craft_drawingml::xmlx::parse(&compose(&kept, WRITTEN.as_bytes(), 4).expect("composed")).expect("well formed");
        let of = |name: &str| page.find_all(Local("cNvPr")).find(|e| e.attr_local("name") == Some(name)).and_then(|e| e.attr_local("id"));
        let joined = |end: &str| page.find(Local(end)).and_then(|e| e.attr_local("id"));
        assert!(of("From").is_some() && of("To").is_some());
        assert_eq!((joined("stCxn"), joined("endCxn")), (of("From"), of("To")));
        let mut all = vec![];
        ids(&page, &mut all);
        let unique: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(all.len(), unique.len(), "shape ids unique: {all:?}");
    }

    #[test]
    fn compose_keeps_the_ignorable_namespaces_of_the_page_root() {
        // A page whose root marks an extension namespace as ignorable, with an attribute in it.
        let page = PAGE
            .replacen(r#"<p:notes xmlns:a="#, r#"<p:notes xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x9="urn:example:x9" mc:Ignorable="x9" xmlns:a="#, 1)
            .replacen(
                "</p:spTree>",
                r#"<p:sp><p:nvSpPr><p:cNvPr id="8" name="Footer"/><p:cNvSpPr/><p:nvPr><p:ph type="ftr" idx="11"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" x9:tag="1"/><a:t>Footer</a:t></a:r></a:p></p:txBody></p:sp></p:spTree>"#,
                1,
            );
        let root = craft_drawingml::xmlx::parse(page.as_bytes()).expect("page");
        let kept = keep(&root).expect("kept");
        let out = compose(&kept, WRITTEN.as_bytes(), 4).expect("composed");
        let text = String::from_utf8(out).expect("utf8");
        assert!(text.contains(r#"mc:Ignorable="x9""#), "the page still says x9 is ignorable: {text}");
        assert!(text.contains("x9:tag=\"1\""), "{text}");
        assert!(text.contains("xmlns:x9="), "{text}");
        craft_drawingml::xmlx::parse(text.as_bytes()).expect("well formed");
    }
}
