//! The timing of a slide (`p:timing`), written back as it was read.
//!
//! The model names an effect, its way and its length, and craft-pptx writes a plain version of that. A file
//! holds more: how a bounce falls, the letters that come one by one, a chart's categories. So the timing
//! that a slide was read with is kept with it ([`KeptTiming`]), all but its sounds, and
//!
//! - written back whole while the slide's animations and films are the ones that were read;
//! - else effect by effect: the ones nobody changed play what they played, the others are written anew.
//!
//! What craft-pptx writes anew is corrected on the way where it means something else in PowerPoint ([`mend`]).
//! The sounds are not kept: each animation's sound is in the model, and [`sound_on`] puts it on the effects that
//! play the animation, whichever of the two ways the timing is written.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use craft_xml::{El, Local, Node, value};
use deckcraft_model::anim::{AnimClass, Animation, KeptTiming, TextBuild};
use deckcraft_model::{MediaId, Shape, ShapeId, ShapeKind, Slide, find_shape};

/// A sound of an effect as the slide's relationships name it: the relationship and the name the file gives it.
pub struct SoundRef {
    pub id: String,
    pub name: String,
}

/// The deepest a timing is followed.
const MAX_DEPTH: usize = 64;
/// The longest timing that is kept with a slide.
const MAX_KEPT: usize = 8 << 20;
/// The most effects of a slide that are looked at one by one; a slide with more is written as craft-pptx does.
const MAX_EFFECTS: usize = 4000;

/// What the node of an effect says of itself.
struct Effect<'a> {
    node: &'a El,
    shape: u32,
    class: AnimClass,
    preset: u32,
    way: u32,
    paragraph: Option<u32>,
    group: &'a str,
    trigger: Option<u32>,
}

fn number(e: &El, name: &str) -> Option<u32> {
    e.attr_local(name).and_then(value::to_u32_lossy)
}

fn class_of(node: &El) -> Option<AnimClass> {
    Some(match node.attr_local("presetClass")? {
        "exit" => AnimClass::Exit,
        "emph" => AnimClass::Emphasis,
        "path" => AnimClass::Path,
        "mediacall" => AnimClass::Media,
        _ => AnimClass::Entrance,
    })
}

fn is_effect(e: &El) -> bool {
    e.is(Local("cTn")) && e.attr_local("presetClass").is_some()
}

/// The shape whose click starts the effects of a sequence.
fn trigger_of(seq: &El) -> Option<u32> {
    let node = seq.child(Local("cTn")).filter(|node| node.attr_local("nodeType") == Some("interactiveSeq"))?;
    number(node.path(&[Local("stCondLst"), Local("cond"), Local("tgtEl"), Local("spTgt")])?, "spid")
}

/// Every effect of a timing in the order of the file; `None` for one that plays on no shape.
fn effects<'a>(e: &'a El, trigger: Option<u32>, depth: usize, out: &mut Vec<Option<Effect<'a>>>) {
    if depth > MAX_DEPTH {
        return;
    }
    for c in e.elements() {
        if is_effect(c) {
            let target = c.find(Local("spTgt"));
            out.push(target.and_then(|target| number(target, "spid")).zip(class_of(c)).map(|(shape, class)| Effect {
                node: c,
                shape,
                class,
                preset: number(c, "presetID").unwrap_or(0),
                way: number(c, "presetSubtype").unwrap_or(0),
                paragraph: target.and_then(|target| target.path(&[Local("txEl"), Local("pRg")])).and_then(|range| number(range, "st")),
                group: c.attr_local("grpId").unwrap_or("0"),
                trigger,
            }));
            continue;
        }
        let trigger = if c.is(Local("seq")) { trigger_of(c).or(trigger) } else { trigger };
        effects(c, trigger, depth + 1, out);
    }
}

fn effects_of(timing: &El) -> Vec<Option<Effect<'_>>> {
    let mut found = vec![];
    if let Some(nodes) = timing.child(Local("tnLst")) {
        effects(nodes, None, 0, &mut found);
    }
    found
}

/// The effects each animation stands for: one, or one for each paragraph of a text that comes piece by piece.
/// `id` is the number the timing knows a shape by; `read` says that the animations were read from this timing.
fn pair(effects: &[Option<Effect>], animations: &[Animation], id: impl Fn(ShapeId) -> Option<u32>, read: bool) -> Vec<Vec<usize>> {
    let mut taken = vec![false; effects.len()];
    animations
        .iter()
        .map(|a| {
            let build = a.text_build == TextBuild::ByParagraph;
            let fits = |e: &Effect| {
                id(a.shape) == Some(e.shape)
                    && a.class == e.class
                    && a.trigger.and_then(&id) == e.trigger
                    && (!read || (a.preset_id == Some(e.preset) && a.preset_subtype == Some(e.way)))
                    && if build { e.paragraph.is_some() } else { a.paragraph == e.paragraph }
            };
            let mut found: Vec<usize> = vec![];
            for (i, e) in effects.iter().enumerate() {
                let Some(e) = e.as_ref().filter(|e| !taken[i] && fits(e)) else { continue };
                if found.first().and_then(|first| effects[*first].as_ref()).is_none_or(|first| build && first.group == e.group) {
                    found.push(i);
                    if !build {
                        break;
                    }
                }
            }
            for i in &found {
                taken[*i] = true;
            }
            found
        })
        .collect()
}

fn walk(e: &El, depth: usize, visit: &mut impl FnMut(&El)) {
    visit(e);
    if depth < MAX_DEPTH {
        e.elements().for_each(|c| walk(c, depth + 1, visit));
    }
}

fn walk_mut(e: &mut El, depth: usize, visit: &mut impl FnMut(&mut El)) {
    visit(e);
    if depth < MAX_DEPTH {
        e.elements_mut().for_each(|c| walk_mut(c, depth + 1, visit));
    }
}

/// Calls `visit` on the node of every effect, numbered as in [`effects_of`].
fn each_effect(e: &mut El, at: &mut usize, depth: usize, visit: &mut impl FnMut(usize, &mut El)) {
    if depth > MAX_DEPTH {
        return;
    }
    for c in e.elements_mut() {
        if is_effect(c) {
            visit(*at, c);
            *at += 1;
        } else {
            each_effect(c, at, depth + 1, visit);
        }
    }
}

/// Calls `visit` on the node of every effect of a timing.
fn each_effect_of(timing: &mut El, mut visit: impl FnMut(&mut El)) {
    if let Some(nodes) = timing.child_mut(Local("tnLst")) {
        each_effect(nodes, &mut 0, 0, &mut |_, node| visit(node));
    }
}

/// Writes every effect the way PowerPoint numbers it. A timing that is kept and one that is written anew both go
/// through here; amend reads the numbers as the file has them.
fn mend_all(timing: &mut El) {
    each_effect_of(timing, |node| {
        mend(node);
        mend_path(node);
    });
}

/// PowerPoint's number of each motion path that has one of its own, by effect and option. A turn to the right or to
/// the left has none: it keeps craft-pptx's number 43 with its subtype, as a custom path keeps its number.
const PATH_NUMBERS: &[(&str, &str, u32)] = &[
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
];

/// The number PowerPoint has for a motion path of this effect and option, if it has one of its own.
fn path_number(effect: &str, option: &str) -> Option<u32> {
    PATH_NUMBERS.iter().find(|(e, o, _)| *e == effect && *o == option).map(|(_, _, number)| *number)
}

/// The effect and option that a motion path's number says. craft-pptx writes one number for lines, arcs and turns
/// and gives the direction in the subtype (4 down, 1 up, 2 right, 8 left); PowerPoint has a number for each
/// direction, and a file that has the direction in the subtype still means it. `way` is the subtype.
fn path_of_number(preset: u32, way: u32) -> Option<(&'static str, &'static str)> {
    let direction = |default: &'static str| match way {
        4 => "down",
        1 => "up",
        2 => "right",
        8 => "left",
        _ => default,
    };
    Some(match preset {
        64 => ("lines", direction("up")),
        37 => ("arcs", direction("down")),
        43 => ("turns", direction("up")),
        42 => ("lines", "down"),
        63 => ("lines", "right"),
        35 => ("lines", "left"),
        44 => ("arcs", "up"),
        58 => ("arcs", "right"),
        51 => ("arcs", "left"),
        50 => ("turns", "down"),
        1 => ("shapes", "circle"),
        3 => ("shapes", "diamond"),
        4 => ("shapes", "hexagon"),
        7 => ("shapes", "square"),
        8 => ("shapes", "trapezoid"),
        10 => ("shapes", "octagon"),
        13 => ("shapes", "triangle"),
        14 => ("shapes", "parallelogram"),
        15 => ("shapes", "pentagon"),
        _ => return None,
    })
}

/// The number PowerPoint has for the motion path that a number and subtype say, when it has one of its own. A turn to
/// the right or the left and a custom path have none.
fn own_path_number(preset: u32, way: u32) -> Option<u32> {
    let (effect, option) = path_of_number(preset, way)?;
    path_number(effect, option)
}

/// Writes a motion path with the number PowerPoint has for its direction, and subtype 0. A path without a number of
/// its own, a turn to the right or the left or a custom path, keeps its number and subtype.
fn mend_path(node: &mut El) {
    if class_of(node) != Some(AnimClass::Path) {
        return;
    }
    let Some(preset) = number(node, "presetID") else { return };
    let way = number(node, "presetSubtype").unwrap_or(0);
    if let Some(own) = own_path_number(preset, way) {
        node.set_attr("presetID", own);
        node.set_attr("presetSubtype", 0);
    }
}

/// The animation as its kept timing has its effect: [`mend_path`] writes a motion path with its own number and subtype
/// 0, while the model keeps the number the file gives. Kept effects are paired with the animations as they are here.
fn as_kept(a: &Animation) -> Animation {
    let own = a.preset_id.filter(|_| a.class == AnimClass::Path).and_then(|preset| own_path_number(preset, a.preset_subtype.unwrap_or(0)));
    match own {
        Some(own) => Animation { preset_id: Some(own), preset_subtype: Some(0), ..a.clone() },
        None => a.clone(),
    }
}

/// Where a vertical move goes at the end (`#ppt_y+.1`) or comes from.
fn falls(node: &El) -> Option<bool> {
    let moves = node.find_all(Local("anim")).find(|e| e.find(Local("attrName")).is_some_and(|name| name.text() == "ppt_y"))?;
    let far = moves.find_all(Local("strVal")).filter_map(|e| e.attr_local("val")).find(|v| v.starts_with("#ppt_y") && v.len() > "#ppt_y".len())?;
    Some(far.contains('+'))
}

/// Says an effect the way PowerPoint does. craft-pptx has some of the numbers the other way round: a wipe from
/// the bottom is `wipe(down)` in PowerPoint's files, a split of kind 21 is the vertical one and the float out
/// of kind 42 goes down. Nothing changes in a node that PowerPoint wrote.
fn mend(node: &mut El) {
    let Some(class) = class_of(node).filter(|class| matches!(class, AnimClass::Entrance | AnimClass::Exit)) else { return };
    let filter = node.find(Local("animEffect")).and_then(|e| e.attr_local("filter")).unwrap_or("").to_string();
    match (number(node, "presetID"), number(node, "presetSubtype").unwrap_or(0)) {
        (Some(22), way) => {
            let way = match way {
                1 => "wipe(up)",
                2 => "wipe(right)",
                4 => "wipe(down)",
                8 => "wipe(left)",
                _ => return,
            };
            if filter.starts_with("wipe(") && filter != way {
                walk_mut(node, 0, &mut |e| {
                    if e.is(Local("animEffect")) {
                        e.set_attr("filter", way);
                    }
                });
            }
        }
        (Some(16), _) => match filter.as_str() {
            "barn(inHorizontal)" => node.set_attr("presetSubtype", 26),
            "barn(inVertical)" => node.set_attr("presetSubtype", 21),
            _ => {}
        },
        (Some(6), _) => {
            let shape = filter.split('(').next().unwrap_or("");
            if let Some((_, preset)) = [("box", 4), ("diamond", 8), ("plus", 13)].into_iter().find(|(name, _)| *name == shape) {
                node.set_attr("presetID", preset);
            }
        }
        (Some(42 | 47), _) if class == AnimClass::Exit => match falls(node) {
            Some(true) => node.set_attr("presetID", 42),
            Some(false) => node.set_attr("presetID", 47),
            None => {}
        },
        _ => {}
    }
}

/// Gives the animations that were read from `timing` the way they go, where craft-pptx has it the other way round.
pub fn amend(slide: &mut Slide, timing: &El) {
    let mut timing = timing.clone();
    // Entrances and exits are mended as they are read; a motion path keeps the number the file gives it.
    each_effect_of(&mut timing, mend);
    let found = effects_of(&timing);
    if found.len() > MAX_EFFECTS || !found.iter().flatten().any(|e| misread(e.class, e.preset, e.way)) {
        return;
    }
    let pairs = {
        // The kinds that were read are the file's, before they were mended.
        let kind = |a: &Animation| a.preset_id.is_some_and(|preset| misread(a.class, preset, a.preset_subtype.unwrap_or(0)));
        let animations: Vec<Animation> = slide.animations.iter().map(|a| Animation { preset_id: None, ..a.clone() }).collect();
        let pairs = pair(&found, &animations, |id| Some(id.0), false);
        slide.animations.iter().zip(pairs).map(|(a, of)| kind(a).then_some(of).and_then(|of| of.first().copied())).collect::<Vec<_>>()
    };
    for (a, of) in slide.animations.iter_mut().zip(pairs) {
        let Some(e) = of.and_then(|i| found.get(i)).and_then(Option::as_ref) else { continue };
        if a.preset_id != Some(e.preset) && !matches!((a.preset_id, e.preset), (Some(42), 47) | (Some(47), 42)) {
            continue;
        }
        match a.class {
            AnimClass::Path => read_path(a, e.preset, e.way),
            AnimClass::Emphasis => read_grow(a, e.node),
            _ => read_entrance_exit(a, e),
        }
    }
}

/// An entrance or exit that craft-pptx reads as another effect, by the number PowerPoint gives it.
fn read_entrance_exit(a: &mut Animation, e: &Effect<'_>) {
    let option = match (a.class, e.preset, e.way) {
        (AnimClass::Entrance | AnimClass::Exit, 16, 21) => "vertIn",
        (AnimClass::Entrance | AnimClass::Exit, 16, 26) => "horzIn",
        (AnimClass::Exit, 42, _) => "d",
        (AnimClass::Exit, 47, _) => "u",
        (AnimClass::Entrance, 13, way) => {
            a.effect = "shape".into();
            if way == 32 { "plusOut" } else { "plusIn" }
        }
        _ => return,
    };
    a.option = option.into();
    a.preset_id = Some(e.preset);
    a.preset_subtype = Some(e.way);
}

/// A motion path read by its number: the effect and option that the number says. The number and subtype stay.
fn read_path(a: &mut Animation, preset: u32, way: u32) {
    if let Some((effect, option)) = path_of_number(preset, way) {
        a.effect = effect.into();
        a.option = option.into();
    }
}

/// A grow or shrink, which PowerPoint gives a scale for each side (`p:animScale/p:by`, 100000 is unchanged). A side
/// that changes alone is the option, and its scale the amount; when both change, `both` takes the larger change.
fn read_grow(a: &mut Animation, node: &El) {
    const UNCHANGED: f64 = 100_000.0;
    let Some(by) = node.find(Local("animScale")).and_then(|scale| scale.child(Local("by"))) else { return };
    let (Some(x), Some(y)) = (by.attr_local("x").and_then(value::to_f64), by.attr_local("y").and_then(value::to_f64)) else {
        return;
    };
    let (dx, dy) = ((x - UNCHANGED).abs(), (y - UNCHANGED).abs());
    let (option, scale) = match (dx > 0.0, dy > 0.0) {
        (true, false) => ("horz", x),
        (false, true) => ("vert", y),
        (true, true) if dy > dx => ("both", y),
        _ => ("both", x),
    };
    a.option = option.into();
    a.amount = Some(scale / UNCHANGED);
}

/// Whether craft-pptx reads a preset as something other than PowerPoint means, so that amend corrects it.
fn misread(class: AnimClass, preset: u32, way: u32) -> bool {
    match class {
        AnimClass::Path => path_of_number(preset, way).is_some(),
        AnimClass::Emphasis => preset == 6,
        _ => matches!(preset, 13 | 16 | 42 | 47),
    }
}

/// The sound of each animation that the timing gives one: the animation's index, and the relationship and the name
/// of its `p:sndTgt`. The first effect of an animation that has a sound counts. A sound is read from the slide's
/// relationships by the caller, so a sound with no relationship or no part leaves its effect silent.
pub fn sounds(timing: &El, animations: &[Animation]) -> Vec<(usize, String, String)> {
    let found = effects_of(timing);
    if found.len() > MAX_EFFECTS {
        return vec![];
    }
    pair(&found, animations, |id| Some(id.0), false)
        .iter()
        .enumerate()
        .filter_map(|(j, effects)| {
            effects.iter().find_map(|&e| {
                let target = found.get(e)?.as_ref()?.node.find(Local("sndTgt"))?;
                let rid = target.attr_local("embed").filter(|rid| !rid.is_empty())?;
                Some((j, rid.to_string(), target.attr_local("name").unwrap_or("").to_string()))
            })
        })
        .collect()
}

/// What else of a slide its timing speaks of: how many paragraphs the texts have that come piece by piece, and
/// the settings of the films. `None` when it speaks of a shape that is not there.
fn about<'a>(timing: &El, shape: impl Fn(u32) -> Option<&'a Shape>) -> Option<String> {
    let mut seen: Vec<(u32, bool)> = vec![];
    let mut note = |id: Option<u32>, paragraphs: bool| {
        if let Some(id) = id {
            match seen.iter_mut().find(|(known, _)| *known == id) {
                Some((_, some)) => *some |= paragraphs,
                None => seen.push((id, paragraphs)),
            }
        }
    };
    walk(timing, 0, &mut |e| {
        if e.is(Local("spTgt")) {
            note(number(e, "spid"), e.find(Local("pRg")).is_some());
        } else if e.attr_local("spid").is_some() {
            note(number(e, "spid"), e.attr_local("build").is_some_and(|build| build != "whole"));
        }
    });
    let mut out = String::new();
    for (id, paragraphs) in seen {
        let shape = shape(id)?;
        if paragraphs {
            out += &format!("{} paragraphs;", shape.text.as_ref().map_or(0, |text| text.paragraphs.len()));
        }
        if let ShapeKind::Media(clip) = &shape.kind {
            let set = (
                clip.video,
                clip.volume,
                clip.autoplay,
                clip.loop_play,
                clip.rewind,
                clip.play_across_slides,
                clip.hide_while_not_playing,
                clip.full_screen,
            );
            out += &format!("{set:?};");
        }
    }
    Some(out)
}

/// Takes out what the written slide has no place for: the additions of later versions, and sounds, whose parts
/// are not kept. `false` when the timing cannot be kept.
fn clean(e: &mut El, depth: usize) -> bool {
    if depth > MAX_DEPTH || !matches!(e.prefix(), "p" | "a") {
        return false;
    }
    e.attrs.retain(|(name, _)| !name.contains(':') && name != "xmlns");
    e.children.retain(|node| match node {
        Node::El(e) => !e.is(Local("extLst")) && !(e.is(Local("audio")) && e.find(Local("sndTgt")).is_some()),
        _ => true,
    });
    if !e.elements_mut().all(|c| clean(c, depth + 1)) {
        return false;
    }
    e.children.retain(|node| !matches!(node, Node::El(e) if e.is(Local("subTnLst")) && e.elements().next().is_none()));
    true
}

/// Keeps the timing that the slide's animations were read from. `root` is the element of the slide.
pub fn keep(slide: &mut Slide, root: &El, timing: &El) {
    let means =
        |prefix: &str, end: &str| root.attr(prefix).is_some_and(|uri| uri.starts_with("http://schemas.openxmlformats.org/") && uri.ends_with(end));
    if !means("xmlns:p", "/presentationml/2006/main") || !means("xmlns:a", "/drawingml/2006/main") {
        return;
    }
    let mut timing = timing.clone();
    mend_all(&mut timing);
    if effects_of(&timing).len() > MAX_EFFECTS || !clean(&mut timing, 0) {
        return;
    }
    let Some(about) = about(&timing, |id| find_shape(&slide.shapes, ShapeId(id))) else { return };
    let xml = timing.to_xml();
    if xml.len() <= MAX_KEPT {
        slide.timing = Some(Arc::new(KeptTiming { xml, animations: slide.animations.clone(), about }));
    }
}

/// The shapes that now play what others played when the timing was read, if the animations are the same but for
/// that: a copy of a slide has shapes of its own.
fn renamed(now: &[Animation], was: &[Animation]) -> Option<HashMap<u32, u32>> {
    if now.len() != was.len() {
        return None;
    }
    let mut ids = HashMap::new();
    for (now, was) in now.iter().zip(was) {
        // A sound is written from the model whatever the timing says, so a changed sound keeps the timing.
        let same = Animation { shape: was.shape, trigger: was.trigger, sound: was.sound, ..now.clone() };
        if now.trigger.is_some() != was.trigger.is_some() || same != *was {
            return None;
        }
        for (now, was) in std::iter::once((now.shape, was.shape)).chain(now.trigger.zip(was.trigger)) {
            if *ids.entry(was.0).or_insert(now.0) != now.0 {
                return None;
            }
        }
    }
    let mut taken = HashSet::new();
    ids.values().all(|id| taken.insert(*id)).then_some(ids)
}

/// The timing the slide was read with, when it still says what the slide does, and the sounds it plays.
fn whole(slide: &Slide, kept: &KeptTiming, written: &HashMap<u32, u32>, sounds: &HashMap<MediaId, SoundRef>) -> Option<(String, HashSet<MediaId>)> {
    let ids = renamed(&slide.animations, &kept.animations)?;
    let now = |id: u32| ids.get(&id).copied().unwrap_or(id);
    let mut timing = craft_drawingml::xmlx::parse(kept.xml.as_bytes()).ok()?;
    if about(&timing, |id| find_shape(&slide.shapes, ShapeId(now(id))))? != kept.about {
        return None;
    }
    // The effects of each animation as they were read, before the shapes are renumbered.
    let kept_numbers: Vec<Animation> = kept.animations.iter().map(as_kept).collect();
    let of = pair(&effects_of(&timing), &kept_numbers, |id| Some(id.0), true);
    let mut lost = false;
    walk_mut(&mut timing, 0, &mut |e| {
        if let Some(id) = number(e, "spid") {
            match written.get(&now(id)) {
                Some(id) => e.set_attr("spid", id),
                None => lost = true,
            }
        }
    });
    if lost {
        return None;
    }
    let played = sound_on(&mut timing, &of, &slide.animations, sounds);
    Some((timing.to_xml(), played))
}

/// Does the animation still play what it played? When it starts and how long it takes may have changed.
fn plays_the_same(now: &Animation, was: &Animation) -> bool {
    let plays = |a: &Animation| Animation {
        start: was.start,
        delay_ms: 0,
        duration_ms: 0,
        repeat: 1,
        rewind: false,
        smooth_start: 0.0,
        smooth_end: 0.0,
        bounce_end: 0.0,
        auto_reverse: false,
        trigger: None,
        sound: None,
        paragraph: a.paragraph.map(|_| 0),
        ..a.clone()
    };
    plays(now) == plays(was)
}

/// The effect that was written anew as `made`, playing what `kept` played for `was`. `name` tells its time nodes
/// from the others' until [`count`] numbers them all.
fn graft(made: &El, kept: &El, now: &Animation, was: &Animation, name: &str) -> Option<El> {
    let mut node = kept.clone();
    let mut ids = HashMap::new();
    walk(&node, 0, &mut |e| {
        if e.is(Local("cTn"))
            && let Some(id) = e.attr_local("id")
        {
            let k = ids.len();
            ids.entry(id.to_string()).or_insert_with(|| format!("{name}-{k}"));
        }
    });
    let target = made.find(Local("spTgt"))?;
    let shape = target.attr_local("spid")?;
    let paragraph = target.find(Local("pRg")).and_then(|range| range.attr_local("st"));
    let ratio =
        if now.duration_ms == was.duration_ms || was.duration_ms == 0 { 1.0 } else { f64::from(now.duration_ms) / f64::from(was.duration_ms) };
    let longer = |e: &mut El, name: &str, least: f64| {
        if ratio != 1.0
            && let Some(ms) = e.attr_local(name).and_then(|ms| ms.parse::<f64>().ok()).filter(|ms| *ms > least)
        {
            e.set_attr(name, (ms * ratio).round().max(1.0) as i64);
        }
    };
    let mut fits = true;
    let turns = now.auto_reverse != was.auto_reverse;
    walk_mut(&mut node, 0, &mut |e| match e.local() {
        "cTn" => {
            if let Some(id) = e.attr_local("id").and_then(|id| ids.get(id)) {
                e.set_attr("id", id);
            }
            if turns {
                e.remove_attr("autoRev");
            }
            longer(e, "dur", 1.0);
        }
        "cond" => longer(e, "delay", 0.0),
        "tn" => match e.attr_local("val").and_then(|id| ids.get(id)) {
            Some(id) => e.set_attr("val", id),
            None => fits = false,
        },
        "spTgt" => {
            fits &= number(e, "spid") == Some(was.shape.0);
            e.set_attr("spid", shape);
        }
        "pRg" => {
            if let Some(paragraph) = paragraph {
                e.set_attr("st", paragraph);
                e.set_attr("end", paragraph);
            }
        }
        _ => {}
    });
    let mut like = |names: &[&str], changed: bool| {
        if changed {
            for name in names {
                node.remove_attr(name);
                if let Some(v) = made.attr(name) {
                    node.set_attr(name, v);
                }
            }
        }
    };
    like(&["grpId", "nodeType"], true);
    like(&["repeatCount", "repeatDur"], now.repeat != was.repeat);
    like(&["fill"], now.rewind != was.rewind);
    like(&["accel"], now.smooth_start != was.smooth_start);
    like(&["decel"], now.smooth_end != was.smooth_end);
    like(&["bounceEnd"], now.bounce_end != was.bounce_end);
    like(&["autoRev"], turns);
    node.children.retain(|c| !matches!(c, Node::El(e) if e.is(Local("stCondLst"))));
    node.children.splice(0..0, made.child(Local("stCondLst")).cloned().map(Node::El));
    fits.then_some(node)
}

/// Numbers the time nodes from one on and lets the conditions that name one follow.
fn count(timing: &mut El) {
    let mut ids = HashMap::new();
    walk_mut(timing, 0, &mut |e| {
        if e.is(Local("cTn")) {
            let n = ids.len() + 1;
            let was = e.attr_local("id").map_or_else(|| format!("none-{n}"), str::to_string);
            let n = *ids.entry(was).or_insert(n);
            e.set_attr("id", n);
        }
    });
    walk_mut(timing, 0, &mut |e| {
        if e.is(Local("tn"))
            && let Some(n) = e.attr_local("val").and_then(|id| ids.get(id))
        {
            e.set_attr("val", n);
        }
    });
}

/// The entry of `p:bldLst` for a group of a shape's effects.
fn build_of<'a>(timing: &'a El, shape: u32, group: &str) -> Option<&'a El> {
    timing.child(Local("bldLst"))?.elements().find(|e| number(e, "spid") == Some(shape) && e.attr_local("grpId").unwrap_or("0") == group)
}

/// Gives the effects of a timing written anew what the ones that nobody changed played.
fn regrow(made: &mut El, slide: &Slide, kept: &KeptTiming, of: &[Vec<usize>]) {
    let Ok(old) = craft_drawingml::xmlx::parse(kept.xml.as_bytes()) else { return };
    let before = effects_of(&old);
    let kept_numbers: Vec<Animation> = kept.animations.iter().map(as_kept).collect();
    let of_before = pair(&before, &kept_numbers, |id| Some(id.0), true);
    let mut plan: HashMap<usize, El> = HashMap::new();
    let mut builds: Vec<El> = vec![];
    {
        let after = effects_of(made);
        let mut used = vec![false; kept.animations.len()];
        // A chart that comes piece by piece is one group of effects.
        let mut groups: HashMap<(u32, &str), String> = HashMap::new();
        for (now, to) in slide.animations.iter().zip(of) {
            let same = |i: &usize| !used[*i] && kept.animations.get(*i).is_some_and(|was| was.shape == now.shape && plays_the_same(now, was));
            let Some(i) = (0..used.len()).find(same) else { continue };
            used[i] = true;
            for at in to {
                let Some(e) = after[*at].as_ref() else { continue };
                let from = of_before[i].iter().filter_map(|j| before[*j].as_ref());
                let Some(source) = from.clone().find(|old| old.paragraph == e.paragraph).or(from.clone().next_back()) else { continue };
                let Some(mut node) = graft(e.node, source.node, now, &kept.animations[i], &format!("kept-{at}")) else { continue };
                if let Some(build) = build_of(&old, source.shape, source.group) {
                    let mut build = build.clone();
                    let mut group = e.group.to_string();
                    if !build.is(Local("bldP")) {
                        group = groups.entry((source.shape, source.group)).or_insert(group).clone();
                        node.set_attr("grpId", &group);
                    }
                    build.set_attr("spid", e.shape);
                    build.set_attr("grpId", &group);
                    if !builds.contains(&build) {
                        builds.push(build);
                    }
                }
                plan.insert(*at, node);
            }
        }
    }
    if plan.is_empty() {
        return;
    }
    if let Some(nodes) = made.child_mut(Local("tnLst")) {
        each_effect(nodes, &mut 0, 0, &mut |at, node| {
            if let Some(kept) = plan.remove(&at) {
                *node = kept;
            }
        });
    }
    if !builds.is_empty() {
        if made.child(Local("bldLst")).is_none() {
            made.push(El::new("p:bldLst"));
        }
        if let Some(list) = made.child_mut(Local("bldLst")) {
            let key = |e: &El| (number(e, "spid"), e.attr_local("grpId").unwrap_or("0").to_string());
            for build in builds {
                let same = list.children.iter().position(|c| matches!(c, Node::El(e) if key(e) == key(&build)));
                match same.and_then(|i| list.children.get_mut(i)) {
                    // A text that now comes in another way keeps what was written for that.
                    Some(Node::El(e)) if e.attr_local("build").is_some() == build.attr_local("build").is_some() || !build.is(Local("bldP")) => {
                        *e = build
                    }
                    Some(_) => {}
                    None => list.push(build),
                }
            }
        }
    }
}

/// The bytes of the slide's own `p:timing`, or where one goes: after everything but the slide's `p:extLst`.
fn place(xml: &str) -> Option<std::ops::Range<usize>> {
    let end = xml.rfind("</p:sld>")?;
    if let Some(start) = xml.rfind("<p:timing>") {
        return Some(start..start + xml[start..end].find("</p:timing>")? + "</p:timing>".len());
    }
    // What follows the slide's shapes and their colours has no list of additions inside it but its own.
    let after = xml.rfind("</p:cSld>")?;
    let at = xml[after..end].find("<p:extLst").map_or(end, |at| after + at);
    Some(at..at)
}

/// The number a time node added now takes: one more than the largest in the timing. `None` when the largest is the
/// last number there is.
fn next_time_node(timing: &El) -> Option<u32> {
    let mut max = 0;
    walk(timing, 0, &mut |e| {
        if e.is(Local("cTn")) {
            max = max.max(number(e, "id").unwrap_or(0));
        }
    });
    max.checked_add(1)
}

/// Adds a sound to an effect as PowerPoint writes it: a `p:audio` in the effect's `p:subTnLst`, with a media node
/// of its own that names the sound's part. `id` is the next free number: the media node's time node takes it. `false`
/// when no number is left, and the effect is then left as it is.
fn attach_sound(effect: &mut El, id: &mut u32, sound: &SoundRef) -> bool {
    let Some(next) = id.checked_add(1) else { return false };
    if effect.child(Local("subTnLst")).is_none() {
        effect.push(El::new("p:subTnLst"));
    }
    let time_id = *id;
    *id = next;
    let time = El::new("p:cTn").with_attr("id", time_id).with_attr("fill", "hold").with_attr("display", "0");
    let time = time.with_child(El::new("p:stCondLst").with_child(El::new("p:cond").with_attr("delay", "0")));
    let media = El::new("p:cMediaNode").with_child(time);
    let target = El::new("p:tgtEl").with_child(El::new("p:sndTgt").with_attr("r:embed", &sound.id).with_attr("name", &sound.name));
    let node = El::new("p:audio").with_child(media.with_child(target));
    if let Some(list) = effect.child_mut(Local("subTnLst")) {
        list.push(node);
    }
    true
}

/// Puts each animation's sound on the effects that play it, and returns the sounds that went on an effect. `of[j]`
/// are the effects of animation `j`, numbered as [`effects_of`] numbers them. An animation with no sound, one whose
/// sound has no part, or one that plays no effect, puts nothing anywhere.
fn sound_on(timing: &mut El, of: &[Vec<usize>], animations: &[Animation], sounds: &HashMap<MediaId, SoundRef>) -> HashSet<MediaId> {
    let mut on: HashMap<usize, (MediaId, &SoundRef)> = HashMap::new();
    for (animation, effects) in animations.iter().zip(of) {
        if let Some((media, sound)) = animation.sound.and_then(|m| sounds.get(&m).map(|sound| (m, sound))) {
            on.extend(effects.iter().map(|&e| (e, (media, sound))));
        }
    }
    let mut played = HashSet::new();
    if on.is_empty() {
        return played;
    }
    // A timing whose last number is taken is numbered from one first, so the sounds have numbers of their own.
    if next_time_node(timing).is_none() {
        count(timing);
    }
    let Some(mut id) = next_time_node(timing) else { return played };
    if let Some(nodes) = timing.child_mut(Local("tnLst")) {
        each_effect(nodes, &mut 0, 0, &mut |at, node| {
            if let Some((media, sound)) = on.get(&at)
                && attach_sound(node, &mut id, sound)
            {
                played.insert(*media);
            }
        });
    }
    played
}

/// Gives each motion path of a timing written anew the number its effect and option have in PowerPoint. craft-pptx
/// writes the same number for every shape of the "Shapes" path, and its XML does not say which shape it is, so the
/// option comes from the animation. `of[j]` are the effects of animation `j`, as in [`sound_on`].
fn number_paths(timing: &mut El, of: &[Vec<usize>], animations: &[Animation]) {
    let mut on: HashMap<usize, u32> = HashMap::new();
    for (animation, effects) in animations.iter().zip(of) {
        if animation.class != AnimClass::Path {
            continue;
        }
        if let Some(number) = path_number(&animation.effect, &animation.option) {
            on.extend(effects.iter().map(|&at| (at, number)));
        }
    }
    if on.is_empty() {
        return;
    }
    if let Some(nodes) = timing.child_mut(Local("tnLst")) {
        each_effect(nodes, &mut 0, 0, &mut |at, node| {
            if let Some(number) = on.get(&at) {
                node.set_attr("presetID", *number);
            }
        });
    }
}

/// A written slide with the timing it should have, and the sounds that timing plays. `written` are the numbers its
/// shapes were written with, and `sounds` the relationship of each sound the slide plays.
pub fn restore(xml: &str, slide: &Slide, written: &HashMap<u32, u32>, sounds: &HashMap<MediaId, SoundRef>) -> Option<(String, HashSet<MediaId>)> {
    let place = place(xml)?;
    let (timing, played) = match slide.timing.as_ref().and_then(|kept| whole(slide, kept, written, sounds)) {
        Some(done) => done,
        None if place.is_empty() => return None,
        None => {
            let mut timing = craft_drawingml::xmlx::parse(&xml.as_bytes()[place.clone()]).ok()?;
            mend_all(&mut timing);
            // The effects of each animation as they are written, before what was kept replaces some of them.
            let of = pair(&effects_of(&timing), &slide.animations, |id| written.get(&id.0).copied(), false);
            number_paths(&mut timing, &of, &slide.animations);
            if let Some(kept) = &slide.timing {
                regrow(&mut timing, slide, kept, &of);
            }
            count(&mut timing);
            let played = sound_on(&mut timing, &of, &slide.animations, sounds);
            (timing.to_xml(), played)
        }
    };
    Some(([&xml[..place.start], &timing, &xml[place.end..]].concat(), played))
}

/// Does a slide have a timing to restore or to mend?
pub fn has_timing(slide: &Slide) -> bool {
    slide.timing.is_some() || !slide.animations.is_empty()
}
