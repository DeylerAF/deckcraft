//! What craft-pptx does not model of the masters and layouts: the `p:hf` of a master, notes master
//! and handout master (which footer placeholders new slides get), and the `userDrawn` flag of a
//! layout. They are read after the import and written back on export at their place in the
//! schema order. The header and footer dialog keeps its own state (`Presentation::header_footer`);
//! these flags are not derived from it and are not changed by it.

use craft_xml::{El, Local, Node, Pat};
use deckcraft_model::{MasterHf, Presentation};
use std::collections::HashMap;
use std::sync::Arc;

/// Reads the flags of the file's masters and layouts into the model. Masters and layouts are
/// matched by their order in the file, as craft-pptx reads them.
pub fn post_import(bytes: &[u8], pres: &mut Presentation) {
    let Ok(mut pkg) = craft_opc::LazyPackage::open(bytes, &craft_pptx::LIMITS) else {
        return;
    };
    let root_rels = pkg.rels("").unwrap_or_default();
    let pres_path = root_rels.first("officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "ppt/presentation.xml".into());
    let Ok(Some(pres_bytes)) = pkg.read_limited(&pres_path, craft_pptx::MAX_XML_PART as u64) else {
        return;
    };
    let Ok(pres_el) = craft_drawingml::xmlx::parse(&pres_bytes) else {
        return;
    };
    let pres_rels = pkg.rels(&pres_path).unwrap_or_default();
    let masters = id_targets(&pres_el, "sldMasterIdLst", "sldMasterId", &pres_rels);
    for (i, part) in masters.iter().enumerate() {
        let Some(root) = load(&mut pkg, part) else { continue };
        let Some(m) = pres.masters.get_mut(i) else { break };
        let m = Arc::make_mut(m);
        m.hf = hf_of(&root);
        let layouts = layout_parts(&mut pkg, part, &root);
        for (j, lp) in layouts.iter().enumerate() {
            let Some(lroot) = load(&mut pkg, lp) else { continue };
            if let Some(l) = m.layouts.get_mut(j) {
                l.user_drawn = user_drawn_of(&lroot);
            }
        }
    }
    if let Some(part) = pres_rels.first("notesMaster").map(|r| r.target.clone())
        && let Some(root) = load(&mut pkg, &part)
        && let Some(m) = pres.notes_master.as_mut()
    {
        Arc::make_mut(m).hf = hf_of(&root);
    }
    if let Some(part) = pres_rels.first("handoutMaster").map(|r| r.target.clone())
        && let Some(root) = load(&mut pkg, &part)
        && let Some(m) = pres.handout_master.as_mut()
    {
        Arc::make_mut(m).hf = hf_of(&root);
    }
}

/// Whether any of the flags is set, so that the export has to write them.
pub fn needed(p: &Presentation) -> bool {
    p.masters.iter().any(|m| m.hf.is_some() || m.layouts.iter().any(|l| l.user_drawn))
        || p.notes_master.as_ref().is_some_and(|m| m.hf.is_some())
        || p.handout_master.as_ref().is_some_and(|m| m.hf.is_some())
}

/// Writes the flags into the masters and layouts of the exported package. Only parts whose flags
/// change are replaced.
pub fn patch(p: &Presentation, pkg: &craft_opc::Package, pres_path: &str, patches: &mut HashMap<String, Vec<u8>>) {
    let Some(pres_bytes) = pkg.get(pres_path) else { return };
    let Ok(pres_el) = craft_drawingml::xmlx::parse(pres_bytes) else { return };
    let pres_rels = pkg.rels(pres_path);
    let masters = id_targets(&pres_el, "sldMasterIdLst", "sldMasterId", &pres_rels);
    for (i, part) in masters.iter().enumerate() {
        let Some(m) = p.masters.get(i) else { break };
        let layout_parts: Vec<String> = match pkg.get(part).and_then(|b| craft_drawingml::xmlx::parse(b).ok()) {
            Some(root) => {
                let rels = pkg.rels(part);
                let ids = root
                    .child(Local("sldLayoutIdLst"))
                    .map(|l| l.children(Local("sldLayoutId")).filter_map(|e| e.attr_local("r:id")).collect::<Vec<_>>())
                    .unwrap_or_default();
                ids.into_iter().filter_map(|rid| rels.target(rid).map(str::to_string)).collect()
            }
            None => vec![],
        };
        if m.hf.is_some() {
            let hf = m.hf;
            edit(pkg, part, patches, |root| set_hf(root, hf, &["txStyles", "extLst"]));
        }
        for (j, lp) in layout_parts.iter().enumerate() {
            let Some(l) = m.layouts.get(j) else { continue };
            if l.user_drawn {
                edit(pkg, lp, patches, |root| set_attr(root, "userDrawn", "1"));
            }
        }
    }
    if let Some(part) = pres_rels.first("notesMaster").map(|r| r.target.clone())
        && let Some(m) = p.notes_master.as_deref()
        && m.hf.is_some()
    {
        let hf = m.hf;
        edit(pkg, &part, patches, |root| set_hf(root, hf, &["notesStyle", "extLst"]));
    }
    if let Some(part) = pres_rels.first("handoutMaster").map(|r| r.target.clone())
        && let Some(m) = p.handout_master.as_deref()
        && m.hf.is_some()
    {
        let hf = m.hf;
        edit(pkg, &part, patches, |root| set_hf(root, hf, &["extLst"]));
    }
}

/// The part names of a list in the presentation (`sldMasterIdLst`), in order.
fn id_targets(pres: &El, list: &str, item: &str, rels: &craft_opc::Rels) -> Vec<String> {
    pres.child(Local(list))
        .map(|l| l.children(Local(item)).filter_map(|e| e.attr_local("r:id")).filter_map(|rid| rels.target(rid).map(str::to_string)).collect())
        .unwrap_or_default()
}

fn layout_parts(pkg: &mut craft_opc::LazyPackage, master: &str, root: &El) -> Vec<String> {
    let rels = pkg.rels(master).unwrap_or_default();
    let ids: Vec<String> = root
        .child(Local("sldLayoutIdLst"))
        .map(|l| l.children(Local("sldLayoutId")).filter_map(|e| e.attr_local("r:id")).map(str::to_string).collect())
        .unwrap_or_default();
    ids.iter().filter_map(|rid| rels.target(rid).map(str::to_string)).collect()
}

fn load(pkg: &mut craft_opc::LazyPackage, part: &str) -> Option<El> {
    let bytes = pkg.read_limited(part, craft_pptx::MAX_XML_PART as u64).ok()??;
    craft_drawingml::xmlx::parse(&bytes).ok()
}

fn hf_of(root: &El) -> Option<MasterHf> {
    let hf = root.child(Local("hf"))?;
    let flag = |name: &str| hf.attr_local(name).and_then(craft_xml::value::to_bool).unwrap_or(true);
    Some(MasterHf { sld_num: flag("sldNum"), hdr: flag("hdr"), ftr: flag("ftr"), dt: flag("dt") })
}

fn user_drawn_of(root: &El) -> bool {
    root.attr_local("userDrawn").and_then(craft_xml::value::to_bool).unwrap_or(false)
}

/// `p:hf` goes before the first of `before` (the schema order), and only the attributes that
/// are false are written, as an absent attribute is true.
fn set_hf(root: &mut El, hf: Option<MasterHf>, before: &[&str]) {
    root.children.retain(|n| !matches!(n, Node::El(c) if Local("hf").matches(&c.name)));
    let Some(hf) = hf else { return };
    let mut el = El::new("p:hf");
    for (name, on) in [("sldNum", hf.sld_num), ("hdr", hf.hdr), ("ftr", hf.ftr), ("dt", hf.dt)] {
        if !on {
            el.attrs.push((name.to_string(), "0".to_string()));
        }
    }
    let at = root
        .children
        .iter()
        .position(|n| matches!(n, Node::El(c) if before.iter().any(|b| Local(b).matches(&c.name))))
        .unwrap_or(root.children.len());
    root.children.insert(at, Node::El(el));
}

fn set_attr(root: &mut El, name: &str, value: &str) {
    match root.attrs.iter_mut().find(|(k, _)| k == name) {
        Some(slot) => slot.1 = value.to_string(),
        None => root.attrs.push((name.to_string(), value.to_string())),
    }
}

/// Applies `f` to the part's root and stores the result, unless the part is missing.
fn edit(pkg: &craft_opc::Package, part: &str, patches: &mut HashMap<String, Vec<u8>>, f: impl FnOnce(&mut El)) {
    let base = patches.get(part).map(Vec::as_slice).or_else(|| pkg.get(part));
    let Some(bytes) = base else { return };
    let Ok(mut root) = craft_drawingml::xmlx::parse(bytes) else { return };
    f(&mut root);
    let mut out = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n".to_vec();
    out.extend_from_slice(root.to_xml().as_bytes());
    patches.insert(part.to_string(), out);
}
