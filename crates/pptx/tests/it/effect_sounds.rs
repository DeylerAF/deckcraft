//! The sounds of animation effects: read from a file into the model, kept with the timing and written back into
//! the package with one part for each sound.

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use craft_xml::Local;
use deckcraft_geom::Xfrm;
use deckcraft_model::anim::{AnimClass, Animation};
use deckcraft_model::{Presentation, Shape, ShapeId, SlideId, defaults};

/// The relationship id that the fixtures give their sound.
const SOUND_REL: &str = "rId90";
const AUDIO: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/audio";

/// A short mono WAV file of 16-bit samples that depend on `seed`, so two sounds differ.
fn wav(seed: u16) -> Vec<u8> {
    let samples: Vec<u8> = (0..160u16).flat_map(|i| (i.wrapping_mul(97).wrapping_add(seed) as i16).to_le_bytes()).collect();
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&8000u32.to_le_bytes());
    out.extend_from_slice(&16_000u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    out.extend_from_slice(&samples);
    out
}

/// An MP3 stream that depends on `seed`: an ID3 tag, then bytes that stand for its frames.
fn mp3(seed: u8) -> Vec<u8> {
    let mut out = b"ID3\x03\x00\x00\x00\x00\x00\x00".to_vec();
    out.extend((0..160u8).map(|i| i.wrapping_mul(31).wrapping_add(seed)));
    out
}

/// A deck of `slides` slides, each with the shapes 7 and 8.
fn deck(slides: usize) -> Presentation {
    let mut p = defaults::new_presentation(None);
    let shape = |id: u32| Shape { id: ShapeId(id), name: format!("Box {id}"), xfrm: Some(Xfrm::new(10.0, 10.0, 200.0, 100.0)), ..Default::default() };
    Arc::make_mut(&mut p.slides[0]).shapes = vec![shape(7), shape(8)];
    for n in 1..slides {
        let mut copy = (*p.slides[0]).clone();
        copy.id = SlideId(900 + n as u32);
        p.slides.push(Arc::new(copy));
    }
    p
}

/// What one slide of a fixture file has: its timing, and the relationships that the timing names.
struct Slide {
    timing: String,
    rels: String,
}

/// A file with `slides` as its slides and `parts` as sound parts (name and bytes), each declared as WAV audio.
fn file(slides: &[Slide], parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let typed: Vec<(&str, &str, Vec<u8>)> = parts.iter().map(|(part, bytes)| (*part, "audio/wav", bytes.clone())).collect();
    file_typed(slides, &typed)
}

/// A file like [`file`], whose sound parts are declared with the content types given (part, type and bytes).
fn file_typed(slides: &[Slide], parts: &[(&str, &str, Vec<u8>)]) -> Vec<u8> {
    let base = deckcraft_pptx::export(&deck(slides.len())).expect("export");
    let mut z = zip::ZipArchive::new(Cursor::new(base)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("entry");
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).expect("read");
        for (n, slide) in slides.iter().enumerate() {
            let text = String::from_utf8(data.clone()).unwrap_or_default();
            if name == format!("ppt/slides/slide{}.xml", n + 1) {
                data = text.replace("</p:clrMapOvr>", &format!("</p:clrMapOvr>{}", slide.timing)).into_bytes();
            } else if name == format!("ppt/slides/_rels/slide{}.xml.rels", n + 1) {
                data = text.replace("</Relationships>", &format!("{}</Relationships>", slide.rels)).into_bytes();
            }
        }
        if name == "[Content_Types].xml" {
            let overrides: String =
                parts.iter().map(|(part, content, _)| format!(r#"<Override PartName="/{part}" ContentType="{content}"/>"#)).collect();
            data = String::from_utf8(data).unwrap_or_default().replace("</Types>", &format!("{overrides}</Types>")).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(&data).expect("write");
    }
    for (part, _, bytes) in parts {
        out.start_file(*part, zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(bytes).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

/// The relationship that names a sound part of the package, `ppt/media/<file>`, from a slide.
fn sound_rel(file: &str) -> String {
    format!(r#"<Relationship Id="{SOUND_REL}" Type="{AUDIO}" Target="../media/{file}"/>"#)
}

/// The `p:timing` of a slide with these effects.
fn timing(effects: &str) -> String {
    format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{effects}</p:childTnLst></p:cTn><p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#
    )
}

/// The `p:subTnLst` of an effect that plays the sound `SOUND_REL` under the name `name`, its media node at `id`.
fn audio_sub(id: u32, name: &str) -> String {
    format!(
        r#"<p:subTnLst><p:audio><p:cMediaNode><p:cTn id="{id}" fill="hold" display="0"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn><p:tgtEl><p:sndTgt r:embed="{SOUND_REL}" name="{name}"/></p:tgtEl></p:cMediaNode></p:audio></p:subTnLst>"#
    )
}

/// An on-click fade of `shape` that starts `delay` ms into its click, from time node `id` on, with `sub` after its
/// children (a `p:subTnLst`, or nothing). It takes the time nodes `id` to `id + 3`.
fn fade(id: u32, shape: u32, delay: u32, sub: &str) -> String {
    format!(
        r#"<p:par><p:cTn id="{id}" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{}" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{}" presetID="10" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" nodeType="clickEffect"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst><p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn id="{}" dur="500"/><p:tgtEl><p:spTgt spid="{shape}"/></p:tgtEl></p:cBhvr></p:animEffect></p:childTnLst>{sub}</p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#,
        id + 1,
        id + 2,
        id + 3
    )
}

fn read_file(bytes: &[u8]) -> Presentation {
    deckcraft_pptx::import(bytes).expect("import")
}

fn save(p: &Presentation) -> Vec<u8> {
    deckcraft_pptx::export(p).expect("export")
}

fn slide_xml(pptx: &[u8], n: usize) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(pptx)).expect("zip");
    let mut xml = String::new();
    z.by_name(&format!("ppt/slides/slide{n}.xml")).expect("slide").read_to_string(&mut xml).expect("read");
    xml
}

fn timing_of(pptx: &[u8], n: usize) -> String {
    let xml = slide_xml(pptx, n);
    let start = xml.find("<p:timing>").expect("timing");
    xml[start..xml.find("</p:timing>").expect("end") + "</p:timing>".len()].to_string()
}

/// The parts of the package that hold sounds.
fn sound_parts(pptx: &[u8]) -> Vec<String> {
    let pkg = craft_opc::Package::open(pptx, &craft_pptx::LIMITS).expect("package");
    pkg.names().filter(|name| name.starts_with("ppt/media/")).map(str::to_string).collect()
}

/// The sounds a saved slide plays, as its timing names them, each with the name the file gives it and the part that
/// its relationship resolves to. Every one is checked: it has a relationship of audio type, the part is in the
/// package, and the content types declare it.
fn sounds_of(pptx: &[u8], n: usize) -> Vec<(String, String)> {
    let pkg = craft_opc::Package::open(pptx, &craft_pptx::LIMITS).expect("package");
    let slide = format!("ppt/slides/slide{n}.xml");
    let xml = craft_drawingml::xmlx::parse(pkg.get(&slide).expect("slide")).expect("slide XML");
    let rels = pkg.rels(&slide);
    let types = pkg.content_types();
    let Some(timing) = xml.child(Local("timing")) else { return vec![] };
    timing
        .find_all(Local("sndTgt"))
        .map(|target| {
            let rid = target.attr_local("embed").expect("the sound names a relationship");
            let rel = rels.by_id(rid).expect("the slide relates the sound");
            assert!(!rel.external && rel.kind() == "audio", "{rid} is an audio relationship of the package");
            assert!(pkg.get(&rel.target).is_some(), "{} is a part of the package", rel.target);
            assert!(types.of(&rel.target).is_some(), "{} has a content type", rel.target);
            (target.attr_local("name").unwrap_or("").to_string(), rel.target.clone())
        })
        .collect()
}

/// The bytes of a part of the package.
fn part_bytes(pptx: &[u8], part: &str) -> Vec<u8> {
    let pkg = craft_opc::Package::open(pptx, &craft_pptx::LIMITS).expect("package");
    pkg.get(part).expect("the part").to_vec()
}

/// The content type that the package declares for a part.
fn content_type_of(pptx: &[u8], part: &str) -> Option<String> {
    let pkg = craft_opc::Package::open(pptx, &craft_pptx::LIMITS).expect("package");
    let types = pkg.content_types();
    types.of(part).map(str::to_string)
}

/// One slide whose only effect plays the sound `sound_file`, with the bytes `data`.
fn with_sound(effects: &str, sound_file: &str, data: &[u8]) -> Vec<u8> {
    let slide = Slide { timing: timing(effects), rels: sound_rel(sound_file) };
    file(&[slide], &[(&format!("ppt/media/{sound_file}"), data.to_vec())])
}

/// The media item an effect plays.
fn sound_of(p: &Presentation, animation: usize) -> Option<&deckcraft_model::MediaItem> {
    let id = p.slides[0].animations.get(animation)?.sound?;
    p.media.iter().find(|m| m.id == id)
}

#[test]
fn a_sound_is_read_into_the_model_with_its_effect() {
    let applause = wav(1);
    let bytes = with_sound(&fade(3, 7, 0, &audio_sub(7, "Applause.wav")), "sound1.wav", &applause);
    let p = read_file(&bytes);
    assert_eq!(p.slides[0].animations.len(), 1);
    let media = sound_of(&p, 0).expect("the effect has its sound");
    assert_eq!((media.name.as_str(), media.content_type.as_str()), ("Applause.wav", "audio/wav"));
    assert_eq!(*media.data, applause);
}

#[test]
fn an_untouched_save_writes_the_sound_back() {
    let applause = wav(1);
    let saved = save(&read_file(&with_sound(&fade(3, 7, 0, &audio_sub(7, "Applause.wav")), "sound1.wav", &applause)));
    let sounds = sounds_of(&saved, 1);
    assert_eq!(sounds.len(), 1, "{}", timing_of(&saved, 1));
    assert_eq!(sounds[0].0, "Applause.wav");
    assert_eq!(part_bytes(&saved, &sounds[0].1), applause);
    let timing = timing_of(&saved, 1);
    assert!(timing.contains(r#"<p:subTnLst><p:audio><p:cMediaNode>"#) && timing.contains(r#"filter="fade""#), "{timing}");
    // What is written is read back with the same sound.
    let again = read_file(&saved);
    assert_eq!(sound_of(&again, 0).map(|m| m.name.as_str()), Some("Applause.wav"));
}

#[test]
fn a_sound_survives_an_edit_of_its_own_effect() {
    let saved = save(&read_file(&with_sound(&fade(3, 7, 0, &audio_sub(7, "Applause.wav")), "sound1.wav", &wav(1))));
    let mut p = read_file(&saved);
    Arc::make_mut(&mut p.slides[0]).animations[0].delay_ms = 250;
    let again = save(&p);
    let sounds = sounds_of(&again, 1);
    assert_eq!(sounds.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), vec!["Applause.wav"], "{}", timing_of(&again, 1));
    assert!(timing_of(&again, 1).contains(r#"<p:cond delay="250"/>"#));
}

#[test]
fn a_sound_survives_an_edit_of_another_effect() {
    let effects = [fade(3, 7, 0, ""), fade(8, 8, 0, &audio_sub(13, "Applause.wav"))].concat();
    let mut p = read_file(&with_sound(&effects, "sound1.wav", &wav(1)));
    assert_eq!(p.slides[0].animations.len(), 2);
    Arc::make_mut(&mut p.slides[0]).animations[0].delay_ms = 100;
    let saved = save(&p);
    let sounds = sounds_of(&saved, 1);
    assert_eq!(sounds.len(), 1, "{}", timing_of(&saved, 1));
    assert!(timing_of(&saved, 1).contains(r#"<p:cond delay="100"/>"#));
    // The effect with the sound is the one for the second shape.
    let timing = timing_of(&saved, 1);
    let sound_at = timing.find("<p:subTnLst>").expect("the sound");
    assert!(timing.find(r#"spid="8""#).expect("the second shape") < sound_at, "{timing}");
}

#[test]
fn a_deleted_effect_leaves_no_sound_part_behind() {
    let effects = [fade(3, 7, 0, ""), fade(8, 8, 0, &audio_sub(13, "Applause.wav"))].concat();
    let mut p = read_file(&with_sound(&effects, "sound1.wav", &wav(1)));
    Arc::make_mut(&mut p.slides[0]).animations.remove(1);
    let saved = save(&p);
    assert!(sounds_of(&saved, 1).is_empty(), "{}", timing_of(&saved, 1));
    assert!(sound_parts(&saved).is_empty(), "{:?}", sound_parts(&saved));
    assert!(!timing_of(&saved, 1).contains("<p:audio>"));
}

#[test]
fn an_animation_whose_sound_was_removed_writes_none() {
    let effects = [fade(3, 7, 0, ""), fade(8, 8, 0, &audio_sub(13, "Applause.wav"))].concat();
    let mut p = read_file(&with_sound(&effects, "sound1.wav", &wav(1)));
    Arc::make_mut(&mut p.slides[0]).animations[1].sound = None;
    let saved = save(&p);
    assert!(sounds_of(&saved, 1).is_empty(), "{}", timing_of(&saved, 1));
    assert!(sound_parts(&saved).is_empty());
    // Both effects stay.
    assert_eq!(timing_of(&saved, 1).matches(r#"presetID="10""#).count(), 2);
}

#[test]
fn two_slides_that_play_one_sound_share_one_part() {
    let applause = wav(1);
    let slide = |sub: &str| Slide { timing: timing(&fade(3, 7, 0, sub)), rels: sound_rel("sound1.wav") };
    let bytes = file(&[slide(&audio_sub(7, "Applause.wav")), slide(&audio_sub(7, "Applause.wav"))], &[("ppt/media/sound1.wav", applause.clone())]);
    let p = read_file(&bytes);
    assert_eq!(p.media.iter().filter(|m| *m.data == applause).count(), 1, "one media item for the one sound");
    let saved = save(&p);
    assert_eq!(sound_parts(&saved).len(), 1, "{:?}", sound_parts(&saved));
    let (first, second) = (sounds_of(&saved, 1), sounds_of(&saved, 2));
    assert_eq!(first.len(), 1);
    assert_eq!(first, second);
}

#[test]
fn two_different_sounds_are_two_parts() {
    let slide = |file: &str, sub: &str| Slide { timing: timing(&fade(3, 7, 0, sub)), rels: sound_rel(file) };
    let bytes = file(
        &[slide("sound1.wav", &audio_sub(7, "One.wav")), slide("sound2.wav", &audio_sub(7, "Two.wav"))],
        &[("ppt/media/sound1.wav", wav(1)), ("ppt/media/sound2.wav", wav(2))],
    );
    let saved = save(&read_file(&bytes));
    assert_eq!(sound_parts(&saved).len(), 2, "{:?}", sound_parts(&saved));
    assert_eq!(sounds_of(&saved, 1)[0].0, "One.wav");
    assert_eq!(sounds_of(&saved, 2)[0].0, "Two.wav");
}

#[test]
fn two_effects_of_one_slide_that_play_one_sound_share_one_part() {
    let effects = [fade(3, 7, 0, &audio_sub(7, "Applause.wav")), fade(8, 8, 0, &audio_sub(13, "Applause.wav"))].concat();
    let saved = save(&read_file(&with_sound(&effects, "sound1.wav", &wav(1))));
    let sounds = sounds_of(&saved, 1);
    assert_eq!(sounds.len(), 2, "{}", timing_of(&saved, 1));
    assert_eq!(sounds[0].1, sounds[1].1, "both effects play the one part");
    assert_eq!(sound_parts(&saved).len(), 1, "{:?}", sound_parts(&saved));
}

#[test]
fn a_relationship_that_is_not_media_leaves_its_effect_silent() {
    let effects = fade(3, 7, 0, &audio_sub(7, "Applause.wav"));
    let rels = format!(
        r#"<Relationship Id="{SOUND_REL}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/sound1.wav"/>"#
    );
    let saved = save(&read_file(&file(&[Slide { timing: timing(&effects), rels }], &[("ppt/media/sound1.wav", wav(1))])));
    assert!(sounds_of(&saved, 1).is_empty());
    assert!(sound_parts(&saved).is_empty());
    assert!(timing_of(&saved, 1).contains(r#"filter="fade""#));
}

#[test]
fn an_effect_added_in_the_model_plays_its_sound() {
    let mut p = deck(1);
    let chime = p.add_media("Chime.wav", "audio/wav", wav(9)).expect("media");
    Arc::make_mut(&mut p.slides[0]).animations.push(Animation {
        shape: ShapeId(7),
        class: AnimClass::Entrance,
        effect: "fade".into(),
        sound: Some(chime),
        ..Default::default()
    });
    let saved = save(&p);
    let sounds = sounds_of(&saved, 1);
    assert_eq!(sounds.len(), 1, "{}", timing_of(&saved, 1));
    assert_eq!(sounds[0].0, "Chime.wav");
    assert_eq!(part_bytes(&saved, &sounds[0].1), wav(9));
}

#[test]
fn a_flac_sound_is_written_as_wav_like_a_transition_sound() {
    let mut p = deck(1);
    let samples: Vec<i32> = (0..256).map(|i| (i - 128) * 200).collect();
    let mut enc = craft_audio::flac::Encoder::new(craft_audio::flac::EncoderConfig::new(48_000, 1, 16)).expect("FLAC encoder");
    let mut flac = enc.header(&[]);
    flac.extend_from_slice(&enc.encode(&[samples.as_slice()]).expect("encode frames"));
    flac.extend_from_slice(&enc.finish());
    let at = craft_audio::flac::STREAMINFO_OFFSET as usize;
    flac[at..at + 34].copy_from_slice(&enc.streaminfo());
    let tone = p.add_media("Tone.flac", "audio/flac", flac).expect("media");
    Arc::make_mut(&mut p.slides[0]).animations.push(Animation {
        shape: ShapeId(7),
        class: AnimClass::Entrance,
        effect: "fade".into(),
        sound: Some(tone),
        ..Default::default()
    });
    let saved = save(&p);
    let sounds = sounds_of(&saved, 1);
    assert_eq!(sounds.len(), 1, "{}", timing_of(&saved, 1));
    assert_eq!((sounds[0].0.as_str(), sounds[0].1.as_str()), ("Tone.wav", "ppt/media/media1.wav"));
    assert_eq!(&part_bytes(&saved, &sounds[0].1)[..4], b"RIFF");
}

/// An entrance fade of shape 7 that plays `sound`.
fn plays(sound: deckcraft_model::MediaId) -> Animation {
    Animation { shape: ShapeId(7), class: AnimClass::Entrance, effect: "fade".into(), sound: Some(sound), ..Default::default() }
}

#[test]
fn an_mp3_sound_without_a_file_extension_is_saved_as_mp3() {
    // The name has no extension, so the part takes its extension and its type from the MP3 the sound is.
    let mut p = deck(1);
    let music = p.add_media("Music", "audio/mpeg", mp3(1)).expect("media");
    Arc::make_mut(&mut p.slides[0]).animations.push(plays(music));
    let saved = save(&p);
    let sounds = sounds_of(&saved, 1);
    assert_eq!(sounds.len(), 1, "{}", timing_of(&saved, 1));
    assert_eq!((sounds[0].0.as_str(), sounds[0].1.as_str()), ("Music", "ppt/media/media1.mp3"));
    assert_eq!(content_type_of(&saved, &sounds[0].1).as_deref(), Some("audio/mpeg"));
    assert_eq!(part_bytes(&saved, &sounds[0].1), mp3(1));
}

#[test]
fn an_mp3_sound_read_from_a_file_keeps_its_type_when_its_name_has_no_extension() {
    let slide = Slide { timing: timing(&fade(3, 7, 0, &audio_sub(7, "Music"))), rels: sound_rel("sound1.mp3") };
    let bytes = file_typed(&[slide], &[("ppt/media/sound1.mp3", "audio/mpeg", mp3(2))]);
    let p = read_file(&bytes);
    let media = sound_of(&p, 0).expect("the effect has its sound");
    assert_eq!((media.name.as_str(), media.content_type.as_str()), ("Music", "audio/mpeg"));
    let saved = save(&p);
    let sounds = sounds_of(&saved, 1);
    assert_eq!(sounds.len(), 1, "{}", timing_of(&saved, 1));
    assert_eq!((sounds[0].0.as_str(), sounds[0].1.as_str()), ("Music", "ppt/media/media1.mp3"));
    assert_eq!(content_type_of(&saved, &sounds[0].1).as_deref(), Some("audio/mpeg"));
    assert_eq!(part_bytes(&saved, &sounds[0].1), mp3(2));
}

#[test]
fn a_sound_without_a_declared_type_or_extension_takes_its_type_from_its_bytes() {
    for (bytes, ext, content) in [(mp3(3), "mp3", "audio/mpeg"), (wav(3), "wav", "audio/wav")] {
        let mut p = deck(1);
        let clip = p.add_media("Clip", "", bytes.clone()).expect("media");
        Arc::make_mut(&mut p.slides[0]).animations.push(plays(clip));
        let saved = save(&p);
        let sounds = sounds_of(&saved, 1);
        let part = format!("ppt/media/media1.{ext}");
        assert_eq!(sounds.len(), 1, "{ext}: {}", timing_of(&saved, 1));
        assert_eq!((sounds[0].0.as_str(), sounds[0].1.as_str()), ("Clip", part.as_str()), "{ext}");
        assert_eq!(content_type_of(&saved, &part).as_deref(), Some(content), "{ext}");
        assert_eq!(part_bytes(&saved, &part), bytes, "{ext}");
    }
}

#[test]
fn a_stop_previous_sound_effect_stays_as_it_is() {
    let stop = r#"<p:subTnLst><p:cmd type="evt" cmd="onstopaudio"><p:cBhvr><p:cTn id="14" dur="1" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn><p:tgtEl><p:sldTgt/></p:tgtEl></p:cBhvr></p:cmd></p:subTnLst>"#;
    let effects = [fade(3, 7, 0, stop), fade(8, 8, 0, &audio_sub(13, "Applause.wav"))].concat();
    let saved = save(&read_file(&with_sound(&effects, "sound1.wav", &wav(1))));
    let timing = timing_of(&saved, 1);
    assert_eq!(timing.matches(r#"cmd="onstopaudio""#).count(), 1, "{timing}");
    assert!(timing.contains(stop), "{timing}");
    assert_eq!(sounds_of(&saved, 1).len(), 1);
}

#[test]
fn a_sound_without_a_relationship_leaves_its_effect_silent_and_the_timing_kept() {
    let effects = fade(3, 7, 0, &audio_sub(7, "Applause.wav"));
    let slide = Slide { timing: timing(&effects), rels: String::new() };
    let saved = save(&read_file(&file(&[slide], &[])));
    assert!(sounds_of(&saved, 1).is_empty());
    assert!(sound_parts(&saved).is_empty());
    assert!(timing_of(&saved, 1).contains(r#"filter="fade""#));
}

#[test]
fn a_sound_whose_part_is_missing_leaves_its_effect_silent() {
    let effects = fade(3, 7, 0, &audio_sub(7, "Applause.wav"));
    let slide = Slide { timing: timing(&effects), rels: sound_rel("gone.wav") };
    let saved = save(&read_file(&file(&[slide], &[])));
    assert!(sounds_of(&saved, 1).is_empty());
    assert!(sound_parts(&saved).is_empty());
    assert!(timing_of(&saved, 1).contains(r#"filter="fade""#));
}

#[test]
fn a_sound_that_is_a_link_leaves_its_effect_silent() {
    let effects = fade(3, 7, 0, &audio_sub(7, "Applause.wav"));
    let rels = format!(r#"<Relationship Id="{SOUND_REL}" Type="{AUDIO}" Target="https://example.com/sound.wav" TargetMode="External"/>"#);
    let saved = save(&read_file(&file(&[Slide { timing: timing(&effects), rels }], &[])));
    assert!(sounds_of(&saved, 1).is_empty());
    assert!(sound_parts(&saved).is_empty());
    assert!(timing_of(&saved, 1).contains(r#"filter="fade""#));
}

/// The relationships part of a saved slide.
fn slide_rels(pptx: &[u8], n: usize) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(pptx)).expect("zip");
    let mut xml = String::new();
    z.by_name(&format!("ppt/slides/_rels/slide{n}.xml.rels")).expect("rels").read_to_string(&mut xml).expect("read");
    xml
}

/// A click that moves shape `shape` along `path` with the preset number and subtype the file gives it, from time node
/// `id` on, with `sub` after its children (a `p:subTnLst`, or nothing). It takes the time nodes `id` to `id + 3`.
fn motion_click(id: u32, shape: u32, preset: u32, way: u32, path: &str, sub: &str) -> String {
    format!(
        r#"<p:par><p:cTn id="{id}" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{}" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{}" presetID="{preset}" presetClass="path" presetSubtype="{way}" fill="hold" grpId="0" nodeType="clickEffect"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:animMotion origin="layout" path="{path}" pathEditMode="relative" ptsTypes=""><p:cBhvr><p:cTn id="{}" dur="2000" fill="hold"/><p:tgtEl><p:spTgt spid="{shape}"/></p:tgtEl><p:attrNameLst><p:attrName>ppt_x</p:attrName><p:attrName>ppt_y</p:attrName></p:attrNameLst></p:cBhvr></p:animMotion></p:childTnLst>{sub}</p:cTn></p:par></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#,
        id + 1,
        id + 2,
        id + 3
    )
}

#[test]
fn a_sound_on_a_motion_path_is_kept_with_each_number_a_path_has() {
    // PowerPoint's own numbers, and craft-pptx's legacy ones: one number for lines, arcs and turns, the direction in the
    // subtype. 36 is a custom path, which keeps its number.
    for (preset, way) in [(42, 0), (63, 0), (37, 0), (50, 0), (64, 4), (64, 1), (64, 2), (64, 8), (37, 4), (43, 4), (43, 1), (43, 2), (36, 0)] {
        let effects = motion_click(3, 7, preset, way, "M 0 0 L 0.3 -0.5 E", &audio_sub(7, "Applause.wav"));
        let saved = save(&read_file(&with_sound(&effects, "sound1.wav", &wav(1))));
        let sounds = sounds_of(&saved, 1);
        assert_eq!(sounds.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), vec!["Applause.wav"], "{preset} {way}\n{}", timing_of(&saved, 1));
        assert_eq!(sound_parts(&saved).len(), 1, "{preset} {way}: {:?}", sound_parts(&saved));
        assert_eq!(part_bytes(&saved, &sounds[0].1), wav(1), "{preset} {way}");
    }
}

#[test]
fn a_sound_on_a_legacy_motion_path_survives_an_edit_of_its_effect() {
    // `ptsTypes` is a value the file has and the model does not, so it shows that the kept effect itself is written.
    let effects = motion_click(3, 7, 64, 4, "M 0 0 L 0.3 -0.5 E", &audio_sub(7, "Applause.wav")).replace(r#"ptsTypes="""#, r#"ptsTypes="AA""#);
    let mut p = read_file(&with_sound(&effects, "sound1.wav", &wav(1)));
    Arc::make_mut(&mut p.slides[0]).animations[0].delay_ms = 250;
    let saved = save(&p);
    let timing = timing_of(&saved, 1);
    assert_eq!(sounds_of(&saved, 1).len(), 1, "{timing}");
    assert!(timing.contains(r#"<p:cond delay="250"/>"#), "{timing}");
    assert!(timing.contains(r#"ptsTypes="AA""#), "{timing}");
    assert!(timing.contains(r#"presetClass="path""#), "{timing}");
}

#[test]
fn an_animation_with_a_sound_and_no_effect_writes_no_sound_part() {
    let mut p = deck(1);
    let chime = p.add_media("Chime.wav", "audio/wav", wav(9)).expect("media");
    let slide = Arc::make_mut(&mut p.slides[0]);
    slide.animations.push(Animation { shape: ShapeId(7), class: AnimClass::Entrance, effect: "fade".into(), ..Default::default() });
    // Its shape is not on the slide, so the save writes no effect for it.
    slide.animations.push(Animation {
        shape: ShapeId(99),
        class: AnimClass::Entrance,
        effect: "fade".into(),
        sound: Some(chime),
        ..Default::default()
    });
    let saved = save(&p);
    assert!(sounds_of(&saved, 1).is_empty(), "{}", timing_of(&saved, 1));
    assert!(sound_parts(&saved).is_empty(), "{:?}", sound_parts(&saved));
    assert!(!slide_rels(&saved, 1).contains("/audio"), "{}", slide_rels(&saved, 1));
}

#[test]
fn a_sound_that_many_effects_play_is_read_once_and_kept_by_every_one() {
    // 110 slides of 20 effects each play one 1 MiB sound: 2.2 GB of reads, more than a package may read in all.
    const SLIDES: usize = 110;
    const EFFECTS: u32 = 20;
    let mut data = wav(1);
    data.resize(1 << 20, 0);
    let slides: Vec<Slide> = (0..SLIDES)
        .map(|_| {
            let effects: String = (0..EFFECTS)
                .map(|k| {
                    let start = 3 + 5 * k;
                    fade(start, 7 + k % 2, 0, &audio_sub(start + 4, "Applause.wav"))
                })
                .collect();
            Slide { timing: timing(&effects), rels: sound_rel("sound1.wav") }
        })
        .collect();
    let p = read_file(&file(&slides, &[("ppt/media/sound1.wav", data.clone())]));
    let kept: Vec<usize> = p.slides.iter().map(|s| s.animations.iter().filter(|a| a.sound.is_some()).count()).collect();
    assert_eq!(kept.iter().filter(|n| **n != EFFECTS as usize).count(), 0, "slides keeping their sounds: {kept:?}");
    let saved = save(&p);
    assert_eq!(sound_parts(&saved).len(), 1, "{:?}", sound_parts(&saved));
    for n in 1..=SLIDES {
        assert_eq!(sounds_of(&saved, n).len(), EFFECTS as usize, "slide {n}");
    }
}

#[test]
fn a_sound_on_a_timing_that_uses_the_last_time_node_number_keeps_the_numbers_unique() {
    // The first effect's last time node is the largest number there is; the two sound nodes come after it.
    let last = fade(3, 7, 0, "").replace(r#"<p:cTn id="6" dur="500"/>"#, r#"<p:cTn id="4294967295" dur="500"/>"#);
    let effects = [last, fade(8, 8, 0, &audio_sub(13, "Applause.wav")), fade(14, 7, 0, &audio_sub(19, "Applause.wav"))].concat();
    let saved = save(&read_file(&with_sound(&effects, "sound1.wav", &wav(1))));
    let timing = timing_of(&saved, 1);
    assert_eq!(sounds_of(&saved, 1).len(), 2, "{timing}");
    let ids: Vec<&str> = timing.split("<p:cTn id=\"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
    let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len(), "time node ids repeat: {ids:?}");
}
