//! The sounds that animation effects play, read into the model and written back into the package.
//!
//! An effect's sound is an embedded part that its `p:sndTgt` names through a relationship of the slide. The reader
//! gives each animation the media item of its sound, and the writer adds one part for each sound, however many
//! effects and slides play it, and relates the slide to it. The timing itself is in [`crate::timing`].

use std::collections::{HashMap, HashSet};

use craft_opc::{ContentTypes, LazyPackage, Package};
use craft_xml::El;
use deckcraft_model::anim::Animation;
use deckcraft_model::{MediaId, Presentation, Slide};

use crate::timing::{self, SoundRef};

const CONTENT_TYPES: &str = "[Content_Types].xml";
const EMPTY_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#;

/// The media item of each sound part that a package's slides have been read with, by part name; `None` for a part
/// that could not be read. It lives as long as the package's read, so a part is read once however many effects play it.
pub(crate) type Known = HashMap<String, Option<MediaId>>;

/// Reads the sounds of a slide's effects. Returns each sound's animation (its index in the slide) with the media item
/// the sound became. A sound whose relationship is missing, external or not a media one, or whose part is missing, is
/// left out, so its effect plays without one.
pub(crate) fn read(
    pkg: &mut LazyPackage,
    types: &ContentTypes,
    slide_path: &str,
    timing: &El,
    pres: &mut Presentation,
    slide: usize,
    known: &mut Known,
) -> Vec<(usize, MediaId)> {
    let animations = pres.slides.get(slide).map(|s| s.animations.clone()).unwrap_or_default();
    let found = timing::sounds(timing, &animations);
    if found.is_empty() {
        return vec![];
    }
    let rels = pkg.rels(slide_path).unwrap_or_default();
    let mut read = vec![];
    for (animation, rid, name) in found {
        let Some(rel) = rels.by_id(&rid).filter(|rel| !rel.external && matches!(rel.kind(), "audio" | "media")) else { continue };
        let part = rel.target.clone();
        // Each read counts against the package's read budget, so a part that many effects play is read only once.
        let id = match known.get(&part) {
            Some(id) => *id,
            None => {
                let id = add_sound(pkg, types, &part, &name, pres);
                known.insert(part, id);
                id
            }
        };
        if let Some(id) = id {
            read.push((animation, id));
        }
    }
    read
}

/// Reads a sound part into the model. `None` when the part cannot be read.
fn add_sound(pkg: &mut LazyPackage, types: &ContentTypes, part: &str, name: &str, pres: &mut Presentation) -> Option<MediaId> {
    let Ok(Some(data)) = pkg.read_limited(part, craft_pptx::MAX_PART) else { return None };
    let name = if name.is_empty() { craft_opc::file_of(part).to_string() } else { name.to_string() };
    let content = types.of(part).filter(|ct| !ct.is_empty()).map_or_else(|| audio_type(extension(part)).to_string(), str::to_string);
    pres.add_media(&name, &content, data)
}

/// The parts that a save adds for sounds: one part for each sound, however many effects and slides play it.
pub(crate) struct Parts<'a> {
    /// The media items as the package writer has them, so a sound converted to WAV is the converted one.
    media: HashMap<u32, &'a craft_pptx::MediaItem>,
    /// The package's content types, which tell a sound part already in the package from a picture.
    types: ContentTypes,
    /// The part each sound was given in this save, by media id.
    written: HashMap<u32, String>,
    /// The parts added to the package, with their content types and bytes.
    added: Vec<(String, String, Vec<u8>)>,
    /// Whether the package declares its parts in a content types part, which the new parts need.
    usable: bool,
}

/// What a slide's sounds need in the save, worked out before the slide is written. Nothing of it is kept until the
/// slide's timing is written ([`Parts::commit`]), and then only the sounds that the timing plays keep their parts and
/// relationships, so a sound that no effect plays adds nothing.
#[derive(Default)]
pub(crate) struct Plan {
    /// The relationship of each sound, for [`timing::restore`].
    pub(crate) sounds: HashMap<MediaId, SoundRef>,
    /// The slide's relationships part, and its bytes before this slide's sounds are related.
    rels: Option<(String, String)>,
    /// The relationship element of each sound, which the slide's relationships part gets when the timing plays it.
    related: Vec<(MediaId, String)>,
    /// The parts this slide adds, with their content types and bytes.
    parts: Vec<(String, String, Vec<u8>)>,
    /// The part each sound of this slide was given, by media id.
    given: Vec<(u32, String)>,
}

impl<'a> Parts<'a> {
    pub(crate) fn new(pkg: &Package, exported: &'a craft_pptx::Presentation) -> Parts<'a> {
        let mut media = HashMap::new();
        for item in &exported.media {
            media.entry(item.id.0).or_insert(item);
        }
        let usable = pkg.get(CONTENT_TYPES).is_some_and(|xml| std::str::from_utf8(xml).is_ok_and(|xml| xml.contains("</Types>")));
        Parts { media, types: pkg.content_types(), written: HashMap::new(), added: vec![], usable }
    }

    /// Works out the sounds of a slide: their relationships and parts, and the relationships part they change.
    /// `patches` are the parts changed so far in this save.
    pub(crate) fn plan(&self, pkg: &Package, patches: &HashMap<String, Vec<u8>>, slide_part: &str, slide: &Slide) -> Plan {
        let mut plan = Plan::default();
        if !self.usable {
            return plan;
        }
        let rels_part = craft_opc::rels_path(slide_part);
        let current = patches.get(&rels_part).map(Vec::as_slice).or_else(|| pkg.get(&rels_part));
        let xml = match current {
            None => EMPTY_RELATIONSHIPS.to_string(),
            Some(bytes) => match std::str::from_utf8(bytes) {
                Ok(xml) if xml.contains("</Relationships>") => xml.to_string(),
                _ => return plan,
            },
        };
        let mut last = craft_opc::Rels::parse(xml.as_bytes(), slide_part)
            .list
            .iter()
            .filter_map(|rel| rel.id.strip_prefix("rId")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        for id in sound_ids(&slide.animations) {
            let Some(item) = self.media.get(&id.0).copied().filter(|item| !item.data.is_empty()) else { continue };
            let Some(part) = self.part(pkg, &mut plan, id.0, item) else { continue };
            last = last.saturating_add(1);
            let rid = format!("rId{last}");
            let target = craft_opc::relative(slide_part, &part);
            let element = format!(r#"<Relationship Id="{rid}" Type="{}audio" Target="{target}"/>"#, craft_opc::RT_BASE);
            plan.related.push((id, element));
            plan.sounds.insert(id, SoundRef { id: rid, name: item.name.clone() });
        }
        if !plan.sounds.is_empty() {
            plan.rels = Some((rels_part, xml));
        }
        plan
    }

    /// The part of a sound: the one it was given already in this save, a part of the package or of this slide with
    /// the same bytes, or a new one. The plan records what it gives.
    fn part(&self, pkg: &Package, plan: &mut Plan, id: u32, item: &craft_pptx::MediaItem) -> Option<String> {
        if let Some(part) = self.written.get(&id).or_else(|| plan.given.iter().find(|(given, _)| *given == id).map(|(_, part)| part)) {
            return Some(part.clone());
        }
        let data = item.data.as_slice();
        // Only an audio part of the package is reused: a picture with the same bytes is not a sound.
        let existing = pkg
            .names()
            .filter(|name| name.starts_with("ppt/media/") && self.types.of(name).is_some_and(|ct| ct.starts_with("audio/")))
            .find(|name| pkg.get(name) == Some(data))
            .map(str::to_string)
            .or_else(|| self.added.iter().chain(&plan.parts).find(|(_, _, bytes)| bytes.as_slice() == data).map(|(name, _, _)| name.clone()));
        let part = match existing {
            Some(part) => part,
            None => {
                let ext = sound_extension(&item.name);
                let taken = |name: &str| self.added.iter().chain(&plan.parts).any(|(added, _, _)| added == name);
                let part = (1..=u32::MAX).map(|k| format!("ppt/media/media{k}.{ext}")).find(|name| pkg.get(name).is_none() && !taken(name))?;
                plan.parts.push((part.clone(), sound_type(&ext, &item.content_type), data.to_vec()));
                part
            }
        };
        plan.given.push((id, part.clone()));
        Some(part)
    }

    /// Keeps the parts and the relationships of a plan in the save, once its slide is written. Only the sounds that
    /// the timing plays (`played`) keep one: a sound that no effect plays adds neither a relationship nor a part.
    pub(crate) fn commit(&mut self, plan: Plan, played: &HashSet<MediaId>, patches: &mut HashMap<String, Vec<u8>>) {
        let Plan { rels, related, parts, given, .. } = plan;
        let added: String = related.iter().filter(|(id, _)| played.contains(id)).map(|(_, element)| element.as_str()).collect();
        if let Some((part, xml)) = rels.filter(|_| !added.is_empty()) {
            patches.insert(part, xml.replacen("</Relationships>", &format!("{added}</Relationships>"), 1).into_bytes());
        }
        let given: Vec<(u32, String)> = given.into_iter().filter(|(id, _)| played.contains(&MediaId(*id))).collect();
        self.added.extend(parts.into_iter().filter(|(part, _, _)| given.iter().any(|(_, name)| name == part)));
        self.written.extend(given);
    }

    /// The parts added, as the package writer's entries.
    pub(crate) fn entries(&self) -> Vec<(String, Vec<u8>)> {
        self.added.iter().map(|(name, _, data)| (name.clone(), data.clone())).collect()
    }

    /// The content types part with an override for each part added. `None` when it has no place for them.
    pub(crate) fn declare(&self, xml: Vec<u8>) -> Option<Vec<u8>> {
        let mut xml = String::from_utf8(xml).ok()?;
        let at = xml.rfind("</Types>")?;
        let overrides: String =
            self.added.iter().map(|(part, content, _)| format!(r#"<Override PartName="/{part}" ContentType="{content}"/>"#)).collect();
        xml.insert_str(at, &overrides);
        Some(xml.into_bytes())
    }

    /// Whether any part was added.
    pub(crate) fn any(&self) -> bool {
        !self.added.is_empty()
    }
}

/// The media items of the distinct sounds the animations play, in the order of the animations.
fn sound_ids(animations: &[Animation]) -> Vec<MediaId> {
    let mut ids: Vec<MediaId> = vec![];
    for id in animations.iter().filter_map(|a| a.sound) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// The extension of a part name, lower case; empty when it has none.
fn extension(part: &str) -> &str {
    part.rsplit_once('.').map_or("", |(_, ext)| ext)
}

/// The extension a sound's part gets: its file name's when that is short and alphanumeric, else `wav`.
fn sound_extension(name: &str) -> String {
    let ext = extension(name);
    if !ext.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()) { ext.to_ascii_lowercase() } else { "wav".into() }
}

/// The content type of a sound part: `audio/wav` for WAV as PowerPoint writes it, else the one the package declared
/// when it is a plain media type, else the type of its extension.
fn sound_type(ext: &str, declared: &str) -> String {
    let plain = !declared.is_empty() && declared.contains('/') && declared.chars().all(|c| c.is_ascii_alphanumeric() || "/+.-".contains(c));
    if ext.eq_ignore_ascii_case("wav") {
        "audio/wav".into()
    } else if plain {
        declared.to_string()
    } else {
        audio_type(ext).to_string()
    }
}

/// The content type of a sound by its extension.
fn audio_type(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "wma" => "audio/x-ms-wma",
        "flac" => "audio/flac",
        _ => "application/octet-stream",
    }
}
