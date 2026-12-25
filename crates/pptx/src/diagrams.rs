//! What the file of a diagram says of the shapes it is drawn as.
//!
//! The shared writer gives a diagram its nodes, its drawing and a layout definition, and no points
//! that show the nodes but those of its pictures and titles. PowerPoint then lays the diagram out
//! again, as another one, and there are programs that don't open the presentation. [`patch`] adds
//! those points, and a layout that places the shapes where they are drawn while the diagram has the
//! nodes it has.

use std::collections::HashMap;

use craft_opc::Package;
use craft_xml::El;
use deckcraft_model::{Presentation, Shape, walk};

mod points;
use points::Parts;

/// Whether a slide of `p`, a layout or a master has a diagram.
pub(crate) fn any(p: &Presentation) -> bool {
    let has = |shapes: &[Shape]| {
        let mut found = false;
        walk(shapes, &mut |s, _| found |= s.diagram.is_some());
        found
    };
    p.slides.iter().any(|s| has(&s.shapes)) || p.masters.iter().any(|m| has(&m.shapes) || m.layouts.iter().any(|l| has(&l.shapes)))
}

/// Gives each diagram of `pkg`, as the shared writer made it, the points that show it.
pub(crate) fn patch(pkg: &Package, patches: &mut HashMap<String, Vec<u8>>) {
    for part in pkg.names().filter(|name| name.starts_with("ppt/slide") && name.ends_with(".xml")) {
        let with_diagrams = pkg.get(part).and_then(|b| std::str::from_utf8(b).ok()).filter(|text| text.contains("<dgm:relIds "));
        let Some(root) = with_diagrams.and_then(|text| craft_xml::parse(text.as_bytes()).ok()) else { continue };
        for frame in root.find_all("p:graphicFrame") {
            for (name, new) in completed(pkg, part, frame).unwrap_or_default() {
                patches.insert(name, format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}", new.to_xml()).into_bytes());
            }
        }
    }
}

/// The parts of the diagram in `frame`, of the slide `part`, with the points that show it.
fn completed(pkg: &Package, part: &str, frame: &El) -> Option<Vec<(String, El)>> {
    let ids = frame.path(&["a:graphic", "a:graphicData", "dgm:relIds"])?;
    let size = frame.path(&["p:xfrm", "a:ext"])?;
    let rels = pkg.rels(part);
    let open = |id: &str| {
        let name = rels.target(id)?.to_string();
        let root = craft_xml::parse(pkg.get(&name)?).ok()?;
        Some((name, root))
    };
    let (data_name, data) = open(ids.attr("r:dm")?)?;
    let (layout_name, layout) = open(ids.attr("r:lo")?)?;
    let (drawing_name, drawing) = open(data.find("dsp:dataModelExt")?.attr("relId")?)?;
    let (of_data, of_drawing) = (pkg.rels(&data_name), pkg.rels(&drawing_name));
    let picture = |id: &str| {
        let media = of_drawing.target(id)?;
        of_data.list.iter().find(|rel| rel.target == media).map(|rel| rel.id.clone())
    };
    let new = points::complete(&Parts { data, layout, drawing }, (size.attr_f64("cx")?, size.attr_f64("cy")?), &picture)?;
    Some(vec![(data_name, new.data), (layout_name, new.layout), (drawing_name, new.drawing)])
}

#[cfg(test)]
mod tests;
