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
use deckcraft_model::MediaId;

use crate::effect_sounds::Parts;

/// A relationship a kept page needs: its id as the page writes it, its kind (`image`, `hyperlink`) and its media item.
pub type Part = (String, String, MediaId);

/// How a kept page's relationship is resolved on import: its kind and media item, or `None` when it cannot be kept.
pub type Resolve<'a> = &'a mut dyn FnMut(&str) -> Option<(String, MediaId)>;

/// The notes page of a slide: its `p:spTree` as XML, and the relationships the kept shapes use. `root` is the `p:notes`
/// element of the page. A shape that names a relationship `resolve` cannot keep is left out, as a group does only for
/// that member; the rest of the page stays.
pub fn keep(root: &El, resolve: Resolve) -> Option<(String, Vec<Part>)> {
    let tree = root.child(Local("cSld"))?.child(Local("spTree"))?;
    let source = tree.elements().position(|sp| is_sp(sp) && is_body(sp) && sp.child(Local("txBody")).is_some());
    let mut out = El::new("p:spTree");
    out.attrs = root.attrs.iter().filter(|(k, _)| root_attr(k)).cloned().collect();
    let mut parts = vec![];
    for (i, e) in tree.elements().enumerate() {
        if is_sp(e) && (Some(i) == source || is_img(e)) {
            out.children.push(Node::El(stub(e)));
        } else if let Some(kept) = keep_el(e, resolve, &mut parts) {
            out.children.push(Node::El(kept));
        }
    }
    Some((out.to_xml(), parts))
}

/// One element of a page, or `None` when it needs a relationship that cannot be kept. `parts` gets the relationships
/// of the element when it is kept, and nothing of a left-out one.
fn keep_el(e: &El, resolve: Resolve, parts: &mut Vec<Part>) -> Option<El> {
    let mark = parts.len();
    let kept = if local(&e.name) == "grpSp" { keep_group(e, resolve, parts) } else { relations_kept(e, resolve, parts).then(|| e.clone()) };
    if kept.is_none() {
        parts.truncate(mark);
    }
    kept
}

/// A group with the members that can be kept. Its own properties must be kept, or the group is left out.
fn keep_group(g: &El, resolve: Resolve, parts: &mut Vec<Part>) -> Option<El> {
    let mut out = g.clone();
    out.children.clear();
    for n in &g.children {
        match n {
            Node::El(c) if matches!(local(&c.name), "nvGrpSpPr" | "grpSpPr") => {
                if !relations_kept(c, resolve, parts) {
                    return None;
                }
                out.children.push(n.clone());
            }
            Node::El(c) => {
                if let Some(kept) = keep_el(c, resolve, parts) {
                    out.children.push(Node::El(kept));
                }
            }
            other => out.children.push(other.clone()),
        }
    }
    Some(out)
}

/// Whether every relationship that `e` and its descendants name can be kept, adding each to `parts` once.
fn relations_kept(e: &El, resolve: Resolve, parts: &mut Vec<Part>) -> bool {
    e.attrs.iter().filter(|(k, _)| k.starts_with("r:")).all(|(_, rid)| part_kept(rid, resolve, parts))
        && e.elements().all(|c| relations_kept(c, resolve, parts))
}

fn part_kept(rid: &str, resolve: Resolve, parts: &mut Vec<Part>) -> bool {
    if parts.iter().any(|(id, _, _)| id == rid) {
        return true;
    }
    match resolve(rid) {
        Some((kind, media)) => {
            parts.push((rid.to_string(), kind, media));
            true
        }
        None => false,
    }
}

/// The relationship ids a kept page gets in its notes part: free ones after the part's own (`rId1` and `rId2` are the
/// notes master and the slide). `part` is the notes part; `rels` is its relationships part as it will be written.
pub(crate) fn renames(rels: Option<&str>, part: &str, page: &[Part], usable: impl Fn(MediaId) -> bool) -> Vec<(String, String)> {
    let mut last = rels
        .map(|xml| craft_opc::Rels::parse(xml.as_bytes(), part))
        .unwrap_or_default()
        .list
        .iter()
        .filter_map(|rel| rel.id.strip_prefix("rId")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    let mut out = vec![];
    for (rid, _, media) in page {
        if usable(*media) {
            last = last.saturating_add(1);
            out.push((rid.clone(), format!("rId{last}")));
        }
    }
    out
}

/// The relationships part of a notes part as the save has it so far, or an empty one. `None` when it cannot be read.
pub(crate) fn current_rels(patches: &std::collections::HashMap<String, Vec<u8>>, pkg: &craft_opc::Package, part: &str) -> Option<String> {
    let rels_part = craft_opc::rels_path(part);
    match patches.get(&rels_part).map(Vec::as_slice).or_else(|| pkg.get(&rels_part)) {
        None => Some(EMPTY_RELATIONSHIPS.to_string()),
        Some(bytes) => std::str::from_utf8(bytes).ok().filter(|xml| xml.contains("</Relationships>")).map(str::to_string),
    }
}

const EMPTY_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#;

/// Adds the relationships of a kept page to its notes part, under the ids `renames` gives. A picture is a part of the
/// package (one part for the same bytes, however many pages and slides show it); a link is an external relationship.
pub(crate) fn relate(
    pkg: &craft_opc::Package,
    patches: &mut std::collections::HashMap<String, Vec<u8>>,
    parts: &mut Parts<'_>,
    part: &str,
    page: &[Part],
    renames: &[(String, String)],
) {
    let rels_part = craft_opc::rels_path(part);
    let Some(xml) = current_rels(patches, pkg, part) else { return };
    let mut added = String::new();
    for (rid, kind, media) in page {
        let Some((_, new)) = renames.iter().find(|(old, _)| old == rid) else { continue };
        let Some(item) = parts.item(*media) else { continue };
        let (target, external) = if item.data.is_empty() {
            let Some(link) = item.link.as_deref() else { continue };
            (link.to_string(), true)
        } else {
            let Some(name) = parts.media_part(pkg, &item.name, &item.content_type, &item.data) else { continue };
            (craft_opc::relative(part, &name), false)
        };
        let mode = if external { r#" TargetMode="External""# } else { "" };
        added.push_str(&format!(r#"<Relationship Id="{new}" Type="{}{kind}" Target="{}"{mode}/>"#, craft_opc::RT_BASE, escape(&target)));
    }
    if !added.is_empty() {
        patches.insert(rels_part, xml.replacen("</Relationships>", &format!("{added}</Relationships>"), 1).into_bytes());
    }
}

/// The content type of a picture by its file name's extension, `application/octet-stream` when it has none it knows.
pub(crate) fn picture_type(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext).to_ascii_lowercase();
    PICTURE_TYPES.iter().find(|(known, _)| *known == ext).map_or("application/octet-stream", |(_, content)| content)
}

/// The extension of a picture's content type, when it is one of [`PICTURE_TYPES`].
pub(crate) fn picture_extension_of(content: &str) -> Option<&'static str> {
    PICTURE_TYPES.iter().find(|(_, known)| known.eq_ignore_ascii_case(content)).map(|(ext, _)| *ext)
}

const PICTURE_TYPES: [(&str, &str); 10] = [
    ("png", "image/png"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("gif", "image/gif"),
    ("bmp", "image/bmp"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("svg", "image/svg+xml"),
    ("emf", "image/x-emf"),
    ("wmf", "image/x-wmf"),
];

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The page with the slide's own shapes, the number of the slide and unique shape ids. `kept` is
/// the output of [`keep`]; `written` the notes part craft-pptx wrote for the slide. `renames` gives
/// the new relationship id of each kept one (see [`renames`]); a shape that names any other is left out.
pub fn compose(kept: &str, written: &[u8], number: u32, renames: &[(String, String)]) -> Option<Vec<u8>> {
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
    drop_unrelated(&mut tree, renames);
    walk_mut(&mut tree, &mut |e| {
        for (k, v) in e.attrs.iter_mut() {
            if k.starts_with("r:")
                && let Some((_, new)) = renames.iter().find(|(old, _)| old == v)
            {
                *v = new.clone();
            }
        }
    });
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

/// Takes out each shape that names a relationship that is not in `renames`. A group loses only its members that do.
fn drop_unrelated(e: &mut El, renames: &[(String, String)]) {
    e.children.retain_mut(|n| match n {
        Node::El(c) if local(&c.name) == "grpSp" => {
            drop_unrelated(c, renames);
            true
        }
        Node::El(c) => !names_unrelated(c, renames),
        _ => true,
    });
}

fn names_unrelated(e: &El, renames: &[(String, String)]) -> bool {
    e.attrs.iter().any(|(k, v)| k.starts_with("r:") && !renames.iter().any(|(old, _)| old == v)) || e.elements().any(|c| names_unrelated(c, renames))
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

/// A part that needs a relationship (any `r:` attribute inside). The shapes the page keeps relate
/// their own (see [`relations_kept`]); the placeholders the export fills in keep none.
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

    /// A resolver that keeps nothing: every relationship of the page is missing from the file.
    fn nothing(_: &str) -> Option<(String, MediaId)> {
        None
    }

    /// A resolver that keeps `rId9` as an image.
    fn picture_rid9(rid: &str) -> Option<(String, MediaId)> {
        (rid == "rId9").then(|| ("image".to_string(), MediaId(9)))
    }

    #[test]
    fn keep_leaves_out_what_needs_a_relationship_and_the_text_it_is_given_by_the_model() {
        let root = craft_drawingml::xmlx::parse(PAGE.as_bytes()).expect("page");
        // The picture's relationship is missing from the file: the picture is left out.
        let (kept, parts) = keep(&root, &mut nothing).expect("kept");
        assert!(kept.contains("type=\"sldNum\""), "slide number placeholder kept: {kept}");
        assert!(!kept.contains("<p:pic"), "picture whose relationship is missing: {kept}");
        assert!(!kept.contains("r:embed"), "{kept}");
        assert!(parts.is_empty(), "{parts:?}");
        assert!(!kept.contains("Words"), "the notes text belongs to the model: {kept}");
        // The body and the picture keep their own place and properties, without their text.
        assert!(kept.contains("<a:off x=\"5\" y=\"6\"/>"), "{kept}");
        assert!(kept.contains("<a:off x=\"1\" y=\"2\"/>"), "{kept}");
        assert!(kept.contains("xmlns:p="), "namespaces declared on the page: {kept}");
        // With the relationship kept, the picture stays with its id and the part it names.
        let (kept, parts) = keep(&root, &mut picture_rid9).expect("kept");
        assert!(kept.contains("<p:pic") && kept.contains(r#"r:embed="rId9""#), "{kept}");
        assert_eq!(parts, vec![("rId9".to_string(), "image".to_string(), MediaId(9))]);
    }

    #[test]
    fn a_group_loses_only_the_member_whose_relationship_is_missing() {
        let page = PAGE.replacen(
            "</p:spTree>",
            concat!(
                r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="40" name="Group 40"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#,
                r#"<p:pic><p:nvPicPr><p:cNvPr id="41" name="Lost"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>"#,
                r#"<p:blipFill><a:blip r:embed="rId5"/></p:blipFill><p:spPr/></p:pic>"#,
                r#"<p:sp><p:nvSpPr><p:cNvPr id="42" name="Member"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#,
                r#"</p:grpSp></p:spTree>"#,
            ),
            1,
        );
        let root = craft_drawingml::xmlx::parse(page.as_bytes()).expect("page");
        let (kept, parts) = keep(&root, &mut picture_rid9).expect("kept");
        assert!(kept.contains("Group 40") && kept.contains("Member"), "the group stays with its other member: {kept}");
        assert!(!kept.contains("Lost") && !kept.contains("rId5"), "{kept}");
        assert_eq!(parts.len(), 1, "only the kept picture: {parts:?}");
    }

    #[test]
    fn compose_renames_the_kept_relationships_and_drops_the_rest() {
        let root = craft_drawingml::xmlx::parse(PAGE.as_bytes()).expect("page");
        let (kept, _) = keep(&root, &mut picture_rid9).expect("kept");
        let renamed = compose(&kept, WRITTEN.as_bytes(), 4, &[("rId9".into(), "rId3".into())]).expect("composed");
        let text = String::from_utf8(renamed).expect("utf8");
        assert!(text.contains(r#"r:embed="rId3""#) && !text.contains("rId9"), "{text}");
        // A relationship the caller did not relate: its shape goes, so no r: id points nowhere.
        let dropped = compose(&kept, WRITTEN.as_bytes(), 4, &[]).expect("composed");
        let text = String::from_utf8(dropped).expect("utf8");
        assert!(!text.contains("r:embed") && !text.contains("<p:pic"), "{text}");
        assert!(text.contains("type=\"sldNum\""), "{text}");
    }

    #[test]
    fn compose_fills_the_model_text_the_slide_number_and_unique_ids() {
        let root = craft_drawingml::xmlx::parse(PAGE.as_bytes()).expect("page");
        let (kept, _) = keep(&root, &mut nothing).expect("kept");
        let out = compose(&kept, WRITTEN.as_bytes(), 4, &[]).expect("composed");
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
        let (kept, _) = keep(&root, &mut nothing).expect("kept");
        let page = craft_drawingml::xmlx::parse(&compose(&kept, WRITTEN.as_bytes(), 4, &[]).expect("composed")).expect("well formed");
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
        let (kept, _) = keep(&root, &mut nothing).expect("kept");
        let out = compose(&kept, WRITTEN.as_bytes(), 4, &[]).expect("composed");
        let text = String::from_utf8(out).expect("utf8");
        assert!(text.contains(r#"mc:Ignorable="x9""#), "the page still says x9 is ignorable: {text}");
        assert!(text.contains("x9:tag=\"1\""), "{text}");
        assert!(text.contains("xmlns:x9="), "{text}");
        craft_drawingml::xmlx::parse(text.as_bytes()).expect("well formed");
    }
}
