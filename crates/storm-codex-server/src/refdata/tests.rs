//! Tests of the reference dataset adapter (spec 2026-11-15, acceptance criteria 1–8).
//!
//! - The committed fixture `tests/fixtures/refdata/dataset/` is cut from release
//!   `data-c8d8ff8f5357d9e8b644d416376bb541c3dd31ec3406f60c9f41f44037483bab` (9 heroes, 3 maps, 5 patches,
//!   placeholder image bytes; the manifest lists the hashes of the cut files). Its
//!   `locales/frfr.json` is the same release's French file cut to those heroes, talents and maps,
//!   with two gaps to exercise the fallback: Gul'dan's `name.text` is empty and the talent
//!   `ThrallAlphaWolf|ThrallAlphaWolf|W|Level16` is deleted.
//! - `REFDATA_DATASET_DIR` = a folder holding that whole release's `manifest.json`, `game.json`,
//!   `enus.json`, `patches.json`, `assets.json` and `frfr.json` (CI downloads them): full counts,
//!   French label counts and the corpus diff.
//! - `DATABASE_URL`: ingest, alias and endpoint-shape tests, each on its own throwaway database
//!   (a full refresh of `dim_*` must not race the other tests' reference data).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::load::{self, Source};
use super::*;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/refdata/dataset")
}

/// Release-like source over a folder laid out as the tarball (`locales/<code>.json`), recording requests.
pub(super) struct DirSource {
    dir: PathBuf,
    asked: Mutex<Vec<String>>,
    tamper: Option<&'static str>,
    limits: load::Limits,
}

impl DirSource {
    pub(super) fn new(dir: PathBuf) -> DirSource {
        DirSource {
            dir,
            asked: Mutex::new(Vec::new()),
            tamper: None,
            limits: load::Limits::DEFAULT,
        }
    }
    /// The same folder held to a smaller archive budget.
    pub(crate) fn with_limits(mut self, limits: load::Limits) -> DirSource {
        self.limits = limits;
        self
    }
    pub(super) fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Source for DirSource {
    fn get(&self, name: &str) -> Result<Vec<u8>, RefdataError> {
        self.asked.lock().unwrap().push(name.into());
        // A locale asset (`<code>.json`) lives under `locales/` in the tarball layout.
        let nested = format!("locales/{name}");
        let rel = if !self.dir.join(name).is_file() && self.dir.join(&nested).is_file() {
            nested.as_str()
        } else {
            name
        };
        let mut bytes =
            std::fs::read(self.dir.join(rel)).map_err(|e| RefdataError::Io(e.to_string()))?;
        if self.tamper == Some(name) {
            bytes.extend_from_slice(b" ");
        }
        Ok(bytes)
    }
    fn download(&self, name: &str, file: &Path) -> Result<(), RefdataError> {
        self.asked.lock().unwrap().push(name.into());
        std::fs::copy(self.dir.join(name), file).map_err(|e| RefdataError::Io(e.to_string()))?;
        Ok(())
    }
    fn limits(&self) -> load::Limits {
        self.limits
    }
}

fn fixture() -> Dataset {
    fixture_with(&[])
}

/// The fixture with the `wanted` locales other than `enus` (the fixture lists `enus` and `frfr`).
fn fixture_with(wanted: &[&str]) -> Dataset {
    let src = DirSource::new(fixture_dir());
    load::prepare(&src, None, &[], wanted).unwrap().unwrap()
}

/// Reads a whole release laid out as published (`enus.json` at the top level).
fn full_release() -> Option<Dataset> {
    full_release_with(&[])
}

/// [`full_release`] with the `wanted` locales other than `enus` (CI downloads `frfr.json` too).
fn full_release_with(wanted: &[&str]) -> Option<Dataset> {
    let dir = PathBuf::from(std::env::var_os("REFDATA_DATASET_DIR")?);
    let get =
        |name: &str| std::fs::read(dir.join(name)).map_err(|e| RefdataError::Io(e.to_string()));
    let manifest = parse_manifest(&get("manifest.json").unwrap()).unwrap();
    Some(
        Dataset::from_files(manifest, wanted, |path| {
            get(path.strip_prefix("locales/").unwrap_or(path))
        })
        .unwrap(),
    )
}

const UNIVERSES: [&str; 5] = ["Warcraft", "StarCraft", "Diablo", "Overwatch", "Nexus"];

#[test]
fn fixture_heroes_use_the_parser_name_the_front_universes_and_the_old_icon_slugs() {
    let rows = build(&fixture()).unwrap();
    assert_eq!(rows.heroes.len(), 9);
    for h in &rows.heroes {
        assert!(UNIVERSES.contains(&h.universe.as_deref().unwrap()), "{h:?}");
        assert!(h.role.is_some(), "{}", h.id);
    }
    let hero = |id: &str| rows.heroes.iter().find(|h| h.id == id).unwrap();
    // attributeId → parser name, not the dataset key (Amazon) nor the English name (Lúcio).
    assert_eq!(hero("Cassia").data["key"], "Amazon");
    assert_eq!(hero("Lucio").data["icon"], "/images/heroes/lucio.png");
    assert_eq!(
        hero("The Lost Vikings").data["icon"],
        "/images/heroes/thelostvikings.png"
    );
    assert_eq!(hero("Abathur").universe.as_deref(), Some("StarCraft"));
    assert_eq!(hero("Abathur").role.as_deref(), Some("Specialist"));
}

#[test]
fn fixture_talents_keep_every_talent_id_with_tier_and_english_name() {
    let ds = fixture();
    let rows = build(&ds).unwrap();
    let mut ids: Vec<&str> = ds.game["heroes"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|h| h["structure"]["talents"].as_object().unwrap().values())
        .flat_map(|l| l.as_array().unwrap())
        .map(|t| t["talentId"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut got: Vec<&str> = rows.talents.iter().map(|t| t.tree_id.as_str()).collect();
    got.sort_unstable();
    got.dedup();
    assert_eq!(got, ids);
    let t = rows
        .talents
        .iter()
        .find(|t| t.tree_id == "AbathurMasteryPressurizedGlands")
        .unwrap();
    assert_eq!(
        (t.hero_id.as_str(), t.tier, t.name.as_str()),
        ("Abathur", 1, "Pressurized Glands")
    );
    assert_eq!(t.data["icon"], "storm_ui_icon_abathur_spikeburst.png");
    assert_eq!(t.data["type"], "W");
    assert!(t.data["description"]
        .as_str()
        .unwrap()
        .starts_with("Increases the range"));
}

#[test]
fn fixture_patches_keep_aliases_types_availability_and_sources() {
    let rows = build(&fixture()).unwrap();
    assert_eq!(rows.patches.len(), 5);
    let p = |id: &str| rows.patches.iter().find(|p| p.internal_id == id).unwrap();

    let old = p("live:29562");
    assert_eq!(old.aliases, ["hotfix-patch-notes-march-25-2014"]);
    assert_eq!(old.patch_type, "Hotfix Patch");
    assert_eq!(old.live_date.as_deref(), Some("2014-03-25"));
    assert_eq!(
        old.data["officialLink"],
        "https://us.battle.net/forums/en/heroes/topic/12250465022#post-1"
    );
    assert_eq!(old.data["hasContent"], true);

    let meta = p("live:30019");
    assert_eq!(meta.data["hasContent"], false);
    assert_eq!(meta.data["communityOnly"], true);
    assert_eq!(meta.data["officialLink"], J::Null);
    assert_eq!(
        meta.data["detail"]["reason"],
        "No validated article content acquired"
    );
    assert_eq!(meta.data["detail"]["content"], "");

    let ptr = p("source:bluetracker:us-en:24317084");
    assert_eq!(ptr.patch_type, "PTR");
    assert_eq!(ptr.data["channel"], "ptr");
    assert!(rows
        .sections
        .iter()
        .filter(|s| s.patch_internal_id == ptr.internal_id)
        .all(|s| s.channel == "ptr"));
}

#[test]
fn fixture_hero_sections_one_per_hero_section_of_available_content() {
    let ds = fixture();
    let rows = build(&ds).unwrap();
    let expected = ds
        .patches
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["availability"] == "available")
        .flat_map(|p| p["contents"]["enus"]["sections"].as_array().unwrap())
        .filter(|s| s["heroId"].is_string())
        .count();
    assert_eq!(rows.sections.len(), expected);
    assert!(expected > 0);
    let p = rows
        .patches
        .iter()
        .find(|p| p.internal_id == "source:bluetracker:us-en:24252009")
        .unwrap();
    assert_eq!(
        usize::try_from(p.hero_count).unwrap(),
        rows.sections
            .iter()
            .filter(|s| s.patch_internal_id == p.internal_id)
            .count()
    );
    for s in &rows.sections {
        assert_eq!(s.hero_key, hero_key(&s.hero_name));
        assert!(
            ["BUFF", "NERF", "MIXED", "REWORK", "BUGFIX", ""].contains(&s.classification.as_str())
        );
    }
}

#[test]
fn fixture_detail_is_rebuilt_in_the_old_shape_with_scrollable_anchors() {
    let rows = build(&fixture()).unwrap();
    let heading = regex::Regex::new(r"<h[1-6][\s>]").unwrap();
    for p in &rows.patches {
        let d = &p.data["detail"];
        let content = d["content"].as_str().unwrap();
        for s in d["sections"].as_array().unwrap() {
            assert!(
                ["Hero", "Battleground", "General"].contains(&s["sectionType"].as_str().unwrap())
            );
        }
        let toc = d["tableOfContents"].as_array().unwrap();
        // every heading of the content carries the anchor of its TOC entry (counted from the end)
        let headings = heading.find_iter(content).count();
        for t in toc.iter().skip(toc.len().saturating_sub(headings)) {
            let anchor = t["anchor"].as_str().unwrap();
            assert!(
                content.contains(&format!("id=\"{anchor}\"")),
                "{} {anchor}",
                p.internal_id
            );
        }
    }
    let p = rows
        .patches
        .iter()
        .find(|p| p.internal_id == "source:bluetracker:us-en:24145596")
        .unwrap();
    let hero = p.data["detail"]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["sectionType"] == "Hero")
        .unwrap();
    assert!(p.data["detail"]["content"]
        .as_str()
        .unwrap()
        .contains(&format!("id=\"{}\"", hero["anchor"].as_str().unwrap())));
}

#[test]
fn fixture_images_map_portraits_and_map_art_to_the_slugs_the_front_requests() {
    let rows = build(&fixture()).unwrap();
    let dest = |d: &str| rows.images.iter().find(|i| i.dest == d);
    assert_eq!(
        dest("heroes/abathur.png").unwrap().source,
        "images/heroportraits/storm_ui_ingame_hero_loadingscreen_abathur.png"
    );
    // D3: a bundled square heroSelect icon wins over the loading portrait.
    assert!(dest("heroes/thelostvikings.png")
        .unwrap()
        .source
        .contains("heroselect"));
    assert!(dest("battlegrounds/alterac-pass.png").is_some());
    assert!(dest("battlegrounds/garden-of-terror.png").is_some());
    assert!(dest("battlegrounds/silver-city.png").is_some());
    assert!(rows.images.iter().all(|i| i.sha256.len() == 64));
    assert!(rows
        .images
        .iter()
        .filter(|i| i.dest.starts_with("heroes/") || i.dest.starts_with("battlegrounds/"))
        .all(|i| !i.optional));
    assert!(rows
        .images
        .iter()
        .filter(|i| i.dest.starts_with("talents/"))
        .all(|i| i.optional));
    // hyperlinkId is propagated on hero rows for HotS [T...,Hero] clipboard codes.
    let cassia = rows.heroes.iter().find(|h| h.id == "Cassia").unwrap();
    assert_eq!(cassia.data["hyperlinkId"], "Cassia");
}

#[test]
fn a_tampered_file_is_refused() {
    let mut src = DirSource::new(fixture_dir());
    src.tamper = Some("patches.json");
    let err = load::prepare(&src, None, &[], &[]).err().unwrap();
    assert!(
        matches!(err, RefdataError::Hash { ref path, .. } if path == "patches.json"),
        "{err}"
    );
}

#[test]
fn a_schema_v2_manifest_is_refused_before_any_data_file() {
    let mut m: J =
        serde_json::from_slice(&std::fs::read(fixture_dir().join("manifest.json")).unwrap())
            .unwrap();
    m["schemaVersion"] = J::from(2);
    let err = parse_manifest(&serde_json::to_vec(&m).unwrap())
        .err()
        .unwrap();
    assert!(matches!(err, RefdataError::Schema(2)), "{err}");
}

#[test]
fn an_unchanged_dataset_version_downloads_only_the_manifest() {
    let src = DirSource::new(fixture_dir());
    let version = parse_manifest(&std::fs::read(fixture_dir().join("manifest.json")).unwrap())
        .unwrap()
        .dataset_version;
    let stored = ["enus".to_string()];
    assert!(load::prepare(&src, Some(&version), &stored, &[])
        .unwrap()
        .is_none());
    assert_eq!(src.asked(), ["manifest.json"]);

    let src = DirSource::new(fixture_dir());
    assert!(load::prepare(&src, Some("older"), &stored, &[])
        .unwrap()
        .is_some());
    assert_eq!(
        src.asked(),
        [
            "manifest.json",
            "game.json",
            "enus.json",
            "patches.json",
            "assets.json"
        ]
    );
}

/// Box skip rule: same `datasetVersion` **and** the same locales as the round would ingest
/// (`enus` + the wanted locales the release lists).
#[test]
fn unchanged_requires_same_locales() {
    let m = parse_manifest(&std::fs::read(fixture_dir().join("manifest.json")).unwrap()).unwrap();
    let v = m.dataset_version.clone();
    let s = |l: &[&str]| l.iter().map(|c| c.to_string()).collect::<Vec<_>>();
    // the release lists frfr, the last round stored only enus: ingest again
    assert!(!load::unchanged(&m, Some(&v), &s(&["enus"]), &["frfr"]));
    assert!(load::unchanged(
        &m,
        Some(&v),
        &s(&["enus", "frfr"]),
        &["frfr"]
    ));
    // a wanted locale the release does not list changes nothing
    assert!(load::unchanged(&m, Some(&v), &s(&["enus"]), &["dede"]));
    // order and an explicit enus do not matter
    assert!(load::unchanged(
        &m,
        Some(&v),
        &s(&["frfr", "enus"]),
        &["enus", "frfr", "dede"]
    ));
    // a locale no longer wanted: ingest again (its labels go)
    assert!(!load::unchanged(&m, Some(&v), &s(&["enus", "frfr"]), &[]));
    // an install upgraded at the same version has no stored list yet: ingest again
    assert!(!load::unchanged(&m, Some(&v), &[], &[]));
    // a new version or the first round always ingests
    assert!(!load::unchanged(
        &m,
        Some("older"),
        &s(&["enus", "frfr"]),
        &["frfr"]
    ));
    assert!(!load::unchanged(&m, None, &s(&["enus"]), &[]));
    // the box wants every UI locale; the fixture lists enus and frfr
    let box_wanted = load::box_wanted();
    assert_eq!(box_wanted.len(), 12);
    assert!(load::unchanged(
        &m,
        Some(&v),
        &s(&["enus", "frfr"]),
        &box_wanted
    ));
}

#[test]
fn locale_table_maps_every_ui_code() {
    use super::locale::{dataset_code, locale_path, ENUS, LOCALES};
    assert_eq!(LOCALES.len(), 12);
    assert_eq!(LOCALES[0], ("en", "enus"));
    assert_eq!(dataset_code("en"), Some("enus"));
    assert_eq!(dataset_code("fr"), Some("frfr"));
    assert_eq!(dataset_code("es-MX"), Some("esmx"));
    assert_eq!(dataset_code("zh-Hans"), Some("zhcn"));
    assert_eq!(dataset_code("zh-Hant"), Some("zhtw"));
    // exact, case-sensitive match on the UI code
    assert_eq!(dataset_code("EN"), None);
    assert_eq!(dataset_code("es-mx"), None);
    assert_eq!(dataset_code("zh"), None);
    assert_eq!(ENUS, "enus");
    assert_eq!(locale_path("frfr"), "locales/frfr.json");
    // every dataset code is distinct
    let mut codes: Vec<&str> = LOCALES.iter().map(|(_, d)| *d).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), 12);
}

#[test]
fn manifest_reads_locales_and_missing_counts() {
    let bytes = std::fs::read(fixture_dir().join("manifest.json")).unwrap();
    let m = parse_manifest(&bytes).unwrap();
    assert_eq!(m.locales, ["enus", "frfr"]);
    assert_eq!(m.missing.get("frfr"), Some(&0));
    assert_eq!(m.missing.get("enus"), Some(&0));

    // an older manifest without `locales` / `missingTranslations`
    let mut v: J = serde_json::from_slice(&bytes).unwrap();
    v.as_object_mut().unwrap().remove("locales");
    v.as_object_mut().unwrap().remove("missingTranslations");
    let m = parse_manifest(&serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(m.locales, ["enus"]);
    assert!(m.missing.is_empty());
}

#[test]
fn build_emits_french_labels_with_gaps() {
    let ds = fixture_with(&["frfr"]);
    let fr = &ds.others["frfr"];
    let rows = build(&ds).unwrap();
    assert_eq!(rows.locales, ["enus", "frfr"]);
    assert_eq!(
        rows.missing,
        BTreeMap::from([("enus".to_string(), 0), ("frfr".to_string(), 0)])
    );

    // heroes: the fixture's Gul'dan has an empty French name, so it gets no label
    assert_eq!(rows.heroes.len(), 9);
    assert_eq!(rows.hero_labels.len(), 8);
    assert!(rows.hero_labels.iter().all(|l| l.locale == "frfr"));
    let guldan = rows
        .heroes
        .iter()
        .find(|h| h.data["key"] == "Guldan")
        .unwrap();
    assert!(rows.hero_labels.iter().all(|l| l.id != guldan.id));
    let vikings = rows
        .hero_labels
        .iter()
        .find(|l| l.id == "The Lost Vikings")
        .unwrap();
    assert_eq!(vikings.name, "Les Vikings perdus");
    // a label is keyed by the parser name of the enus row, never by the dataset key
    let ids: BTreeSet<&str> = rows.heroes.iter().map(|h| h.id.as_str()).collect();
    assert!(rows.hero_labels.iter().all(|l| ids.contains(l.id.as_str())));

    // talents: one entry deleted from the fixture's frfr.json, so one talent has no label
    assert_eq!(rows.talent_labels.len(), rows.talents.len() - 1);
    let key = |hero: &str, tier: i32, tree: &str| (hero.to_string(), tier, tree.to_string());
    let labelled: BTreeSet<_> = rows
        .talent_labels
        .iter()
        .map(|l| key(&l.hero_id, l.tier, &l.tree_id))
        .collect();
    let unlabelled: Vec<&TalentRow> = rows
        .talents
        .iter()
        .filter(|t| !labelled.contains(&key(&t.hero_id, t.tier, &t.tree_id)))
        .collect();
    assert_eq!(unlabelled.len(), 1);
    assert_eq!(
        unlabelled[0].data["linkId"],
        "ThrallAlphaWolf|ThrallAlphaWolf|W|Level16"
    );
    for l in &rows.talent_labels {
        assert_eq!(l.locale, "frfr");
        let t = rows
            .talents
            .iter()
            .find(|t| key(&t.hero_id, t.tier, &t.tree_id) == key(&l.hero_id, l.tier, &l.tree_id))
            .unwrap();
        let link = t.data["linkId"].as_str().unwrap();
        assert_eq!(fr["talents"][link]["name"]["text"], l.name.as_str());
    }

    // maps: keyed by the English name
    assert_eq!(rows.map_labels.len(), 3);
    let alterac = rows
        .map_labels
        .iter()
        .find(|l| l.id == "Alterac Pass")
        .unwrap();
    assert_eq!(
        (alterac.locale.as_str(), alterac.name.as_str()),
        ("frfr", "La passe d\u{2019}Alterac")
    );
}

#[test]
fn build_without_wanted_locales_matches_today() {
    let plain = build(&fixture()).unwrap();
    let french = build(&fixture_with(&["frfr"])).unwrap();
    // the enus rows do not depend on the other locales read
    assert_eq!(plain.heroes, french.heroes);
    assert_eq!(plain.talents, french.talents);
    assert_eq!(plain.patches, french.patches);
    assert_eq!(plain.sections, french.sections);
    assert_eq!(plain.images, french.images);
    assert_eq!(plain.maps, french.maps);
    assert!(plain.hero_labels.is_empty());
    assert!(plain.talent_labels.is_empty());
    assert!(plain.map_labels.is_empty());
    assert_eq!(plain.locales, ["enus"]);
    assert_eq!(plain.missing, BTreeMap::from([("enus".to_string(), 0)]));
    // talent rows carry the dataset link id
    assert!(plain.talents.iter().all(|t| t.data["linkId"].is_string()));

    // only the wanted locale files are downloaded
    let src = DirSource::new(fixture_dir());
    load::prepare(&src, None, &[], &[]).unwrap().unwrap();
    assert!(!src.asked().contains(&"frfr.json".to_string()));
    let src = DirSource::new(fixture_dir());
    load::prepare(&src, None, &[], &["frfr"]).unwrap().unwrap();
    assert!(src.asked().contains(&"frfr.json".to_string()));
}

#[test]
fn unlisted_wanted_locale_is_skipped() {
    let src = DirSource::new(fixture_dir());
    let ds = load::prepare(&src, None, &[], &["dede", "enus"])
        .unwrap()
        .unwrap();
    assert!(ds.others.is_empty());
    assert!(!src.asked().contains(&"dede.json".to_string()));
    let rows = build(&ds).unwrap();
    assert_eq!(rows.locales, ["enus"]);
    assert!(rows.hero_labels.is_empty());
}

#[test]
fn a_tampered_locale_file_is_refused() {
    let mut src = DirSource::new(fixture_dir());
    src.tamper = Some("frfr.json");
    let err = load::prepare(&src, None, &[], &["frfr"]).err().unwrap();
    assert!(
        matches!(err, RefdataError::Hash { ref path, .. } if path == "locales/frfr.json"),
        "{err}"
    );
}

#[test]
fn map_rows_cover_every_battleground() {
    let ds = fixture();
    let rows = build(&ds).unwrap();
    assert_eq!(rows.maps.len(), 3);
    let names: Vec<&str> = rows.maps.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(names, ["Alterac Pass", "Garden of Terror", "Silver City"]);
    for m in &rows.maps {
        assert_eq!(m.slug, map_slug(&m.id));
        let key = m.data["key"].as_str().unwrap();
        assert_eq!(ds.enus["battlegrounds"][key]["name"]["text"], m.id.as_str());
    }
    let alterac = &rows.maps[0];
    assert_eq!(alterac.data["key"], "alterac_pass");
    assert_eq!(alterac.data["mapId"], "AlteracPass");
}

#[test]
fn headings_get_their_section_ids_counted_from_the_end() {
    let sec = |id: &str, level: i64, heading: &str| json!({"id": id, "level": level, "heading": heading, "html": "<p>x</p>"});
    let (a, b, c) = (
        sec("section-0", 1, "Intro"),
        sec("section-1", 3, "General"),
        sec("section-2", 4, "Abathur"),
    );
    // one leading section without a heading in the article
    assert_eq!(
        anchored_html("<p>intro</p><h3>General</h3><h4 class=\"x\">Abathur</h4>", &[&a, &b, &c]),
        "<p>intro</p><h3 id=\"section-1\">General</h3><h4 id=\"section-2\" class=\"x\">Abathur</h4>"
    );
    // no heading, one section: the article as published
    assert_eq!(anchored_html("<p>only</p>", &[&a]), "<p>only</p>");
    // headings that do not line up: rebuilt from the sections
    let rebuilt = anchored_html("<h2>Other</h2>", &[&b, &c]);
    assert!(
        rebuilt.starts_with("<h3 id=\"section-1\">General</h3>"),
        "{rebuilt}"
    );
    assert!(rebuilt.contains("<h4 id=\"section-2\">Abathur</h4>"));
}

#[test]
fn slugs_and_keys() {
    assert_eq!(hero_slug("Lt. Morales"), "ltmorales");
    assert_eq!(hero_slug("Lúcio"), "lucio");
    assert_eq!(hero_slug("Kel'Thuzad"), "kelthuzad");
    assert_eq!(hero_key("The Lost Vikings"), "lostvikings");
    assert_eq!(map_slug("Blackheart's Bay"), "blackhearts-bay");
    assert_eq!(map_slug("Checkpoint: Hanamura"), "checkpoint-hanamura");
    assert_eq!(
        map_slug("Sandbox (Cursed Hollow)"),
        "sandbox-(cursed-hollow)"
    );
    assert_eq!(universe("Starcraft"), "StarCraft");
    assert_eq!(universe("Classic"), "Nexus");
}

/// Image destinations come from dataset names and from the dataset's raw `slug`: a crafted value cannot
/// escape the images folder.
#[test]
fn unsafe_image_destinations_are_refused() {
    assert!(safe_image_dest("heroes/abathur.png"));
    assert!(safe_image_dest("battlegrounds/blackhearts-bay.png"));
    // a derived slug keeps only file-name characters, whatever the map name
    for name in [
        "Sandbox (Cursed Hollow)",
        "../../etc/passwd",
        "C:\\Windows\\x",
    ] {
        let dest = format!("battlegrounds/{}.png", map_slug(name));
        assert!(safe_image_dest(&dest), "{dest}");
    }
    // a release's `slug` is used as is, so the check refuses a crafted one
    for bad in [
        "battlegrounds/../../etc/passwd.png",
        "battlegrounds/../x.png",
        "battlegrounds/c:\\windows\\x.png",
        "battlegrounds/checkpoint:-hanamura.png",
        "/abs.png",
        "heroes//x.png",
    ] {
        assert!(!safe_image_dest(bad), "{bad}");
    }
}

/// Criterion 1 on the whole release (`REFDATA_DATASET_DIR`).
#[test]
fn full_release_counts() {
    let Some(ds) = full_release() else {
        eprintln!("REFDATA_DATASET_DIR missing → full-release counts skipped");
        return;
    };
    let rows = build(&ds).unwrap();
    assert_eq!(rows.heroes.len(), 91);
    assert!(rows
        .heroes
        .iter()
        .all(|h| UNIVERSES.contains(&h.universe.as_deref().unwrap_or(""))));
    let mut ids: Vec<&str> = ds.game["heroes"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|h| h["structure"]["talents"].as_object().unwrap().values())
        .flat_map(|l| l.as_array().unwrap())
        .map(|t| t["talentId"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let mut got: Vec<&str> = rows.talents.iter().map(|t| t.tree_id.as_str()).collect();
    got.sort_unstable();
    got.dedup();
    assert_eq!(got, ids);
    assert_eq!(rows.patches.len(), 260);
    let hero_sections = ds
        .patches
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["availability"] == "available")
        .flat_map(|p| p["contents"]["enus"]["sections"].as_array().unwrap())
        .filter(|s| s["heroId"].is_string())
        .count();
    assert_eq!(rows.sections.len(), hero_sections);
    // every hero gets its square heroSelect icon (D3) and every map its art, named by the release `slug`
    let heroes: Vec<_> = rows
        .images
        .iter()
        .filter(|i| i.dest.starts_with("heroes/"))
        .collect();
    assert_eq!(heroes.len(), 91);
    assert!(heroes.iter().all(|i| i.source.contains("heroselect")));
    assert_eq!(
        rows.images
            .iter()
            .filter(|i| i.dest.starts_with("battlegrounds/"))
            .count(),
        35
    );
    assert!(rows
        .images
        .iter()
        .any(|i| i.dest == "battlegrounds/checkpoint-hanamura.png"));
    // every battleground with an English name gets a map row, keyed by that name
    assert_eq!(rows.maps.len(), 35);
    let alias = rows
        .patches
        .iter()
        .find(|p| {
            p.aliases
                .iter()
                .any(|a| a == "hotfix-patch-notes-march-25-2014")
        })
        .unwrap();
    assert_eq!(alias.internal_id, "live:29562");

    // French labels: at least 90 of the 91 heroes have a French name; the enus rows do not change
    let fr = build(&full_release_with(&["frfr"]).unwrap()).unwrap();
    assert_eq!(fr.locales, ["enus", "frfr"]);
    assert_eq!(fr.heroes, rows.heroes);
    assert_eq!(fr.talents, rows.talents);
    let ids: BTreeSet<&str> = rows.heroes.iter().map(|h| h.id.as_str()).collect();
    let labelled: BTreeSet<&str> = fr
        .hero_labels
        .iter()
        .filter(|l| l.locale == "frfr")
        .map(|l| l.id.as_str())
        .collect();
    assert!(labelled.is_subset(&ids));
    assert!(labelled.len() >= 90, "{} French hero names", labelled.len());
    assert!(!fr.talent_labels.is_empty());
    assert_eq!(fr.map_labels.len(), fr.maps.len());
    eprintln!(
        "full release: {} heroes, {} talents, {} patches, {} hero sections, {} images",
        rows.heroes.len(),
        rows.talents.len(),
        rows.patches.len(),
        rows.sections.len(),
        rows.images.len()
    );
}

/// Criterion 2: the played-hero correction gives the same result with the dataset talents as with the
/// old API's (`tests/fixtures/refdata/old-talent-lut.json`, captured from the old service before it was
/// retired), on every player of the committed mini-corpus.
#[test]
fn talent_hero_corrections_match_the_old_reference_data_on_the_mini_corpus() {
    let Some(ds) = full_release() else {
        eprintln!("REFDATA_DATASET_DIR missing → corpus talent-hero diff skipped");
        return;
    };
    let rows = build(&ds).unwrap();
    let new_lut: std::collections::HashMap<String, String> = rows
        .talents
        .iter()
        .map(|t| (t.tree_id.clone(), t.hero_id.clone()))
        .collect();
    let old_lut: std::collections::HashMap<String, String> = serde_json::from_slice(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/refdata/old-talent-lut.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let replays: Vec<PathBuf> = ["storm-replay/tests/data", "storm-stats/tests/data"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "StormReplay"))
        .collect();
    assert!(replays.len() >= 4, "{replays:?}");
    let mut players = 0;
    for path in &replays {
        let out = storm_stats::process_replay(path, &path.to_string_lossy());
        let Some(ps) = out.players.as_ref() else {
            continue;
        };
        let mut old = crate::project::hero_corrections(ps, &old_lut)
            .into_iter()
            .collect::<Vec<_>>();
        let mut new = crate::project::hero_corrections(ps, &new_lut)
            .into_iter()
            .collect::<Vec<_>>();
        old.sort();
        new.sort();
        assert_eq!(new, old, "{}", path.display());
        // every talent the old data resolved still resolves, to the same hero
        for p in ps.values() {
            for tid in p["talents"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(_, v)| v.as_str())
            {
                if let Some(h) = old_lut.get(tid) {
                    assert_eq!(new_lut.get(tid), Some(h), "{tid}");
                }
            }
            players += 1;
        }
    }
    assert!(players >= 40, "{players} players");
    eprintln!(
        "talent-hero diff: {} replays, {players} players, no difference",
        replays.len()
    );
}

// ---- Postgres ----

/// A fresh database (migrated) on the `DATABASE_URL` server, dropped by [`drop_db`].
pub(crate) async fn isolated_db() -> Option<(sqlx::PgPool, String)> {
    let url = std::env::var("DATABASE_URL").ok()?;
    let admin = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .expect("connexion");
    let name = format!("refdata_{}", uuid::Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .expect("create database");
    admin.close().await;
    let opts: sqlx::postgres::PgConnectOptions = url.parse().expect("DATABASE_URL");
    let db = sqlx::postgres::PgPoolOptions::new()
        .connect_with(opts.database(&name))
        .await
        .expect("connexion");
    sqlx::migrate!("./migrations")
        .run(&db)
        .await
        .expect("migrations");
    Some((db, name))
}

pub(crate) async fn drop_db(db: sqlx::PgPool, name: &str) {
    db.close().await;
    if let Ok(url) = std::env::var("DATABASE_URL") {
        if let Ok(admin) = sqlx::PgPool::connect(&url).await {
            let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
            )))
            .execute(&admin)
            .await;
        }
    }
}

/// Packs the fixture as a release `dataset.tar.gz` (+ its `.sha256`) in `dir`.
pub(crate) fn fixture_tarball(dir: &Path) -> PathBuf {
    let file = dir.join("dataset.tar.gz");
    let gz = flate2::write::GzEncoder::new(
        std::fs::File::create(&file).unwrap(),
        flate2::Compression::fast(),
    );
    let mut tar = tar::Builder::new(gz);
    tar.append_dir_all(".", fixture_dir()).unwrap();
    tar.into_inner().unwrap().finish().unwrap();
    let sha = sha256_hex(&std::fs::read(&file).unwrap());
    std::fs::write(
        dir.join("dataset.tar.gz.sha256"),
        format!("{sha}  dataset.tar.gz\n"),
    )
    .unwrap();
    file
}

/// A bundle laid out like the trimmed snapshot (the fixture, whole) whose manifest says `version`:
/// two versions give two files with different hashes, both valid.
pub(crate) fn bundle_with_version(file: &Path, version: &str) {
    let gz = flate2::write::GzEncoder::new(
        std::fs::File::create(file).unwrap(),
        flate2::Compression::fast(),
    );
    let mut tar = tar::Builder::new(gz);
    let dir = tempfile::tempdir().unwrap();
    let copy = fixture_dir_copy(dir.path());
    let mut m: J =
        serde_json::from_slice(&std::fs::read(copy.join("manifest.json")).unwrap()).unwrap();
    m["datasetVersion"] = J::from(version);
    std::fs::write(copy.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
    std::fs::remove_file(copy.join("dataset.tar.gz")).unwrap();
    std::fs::remove_file(copy.join("dataset.tar.gz.sha256")).unwrap();
    tar.append_dir_all(".", &copy).unwrap();
    tar.into_inner().unwrap().finish().unwrap();
}

/// The `enus` hero rows (the label rows of other locales are counted apart).
const ENUS_HEROES: &str = "dim_heroes WHERE locale = 'enus'";

async fn count(db: &sqlx::PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(db)
        .await
        .unwrap()
}

#[test]
fn trim_keeps_only_what_the_app_reads_and_checks_the_release_hash() {
    let tmp = tempfile::tempdir().unwrap();
    let from = fixture_tarball(tmp.path());
    let out = tmp.path().join("out/referential.tar.gz");
    let t = load::trim(&from, &out).unwrap();
    // manifest + 4 data files + 12 images (9 portraits, 3 map arts); the talent icon is dropped
    assert_eq!(t.files, 17);
    let names: Vec<String> = tar::Archive::new(flate2::read::GzDecoder::new(
        std::fs::File::open(&out).unwrap(),
    ))
    .entries()
    .unwrap()
    .map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned())
    .collect();
    assert!(names.contains(&"locales/enus.json".to_string()));
    assert!(!names
        .iter()
        .any(|n| n.contains("hud_btn_bg_ability_cancel")));

    // a dataset that does not match its .sha256 is refused
    std::fs::write(
        tmp.path().join("dataset.tar.gz.sha256"),
        format!("{}  dataset.tar.gz\n", "0".repeat(64)),
    )
    .unwrap();
    assert!(matches!(
        load::trim(&from, &out),
        Err(RefdataError::Hash { .. })
    ));
}

#[tokio::test]
async fn store_fills_the_tables_and_notifies_only_patches_added_after_the_first_seed() {
    let Some((db, name)) = isolated_db().await else {
        eprintln!("DATABASE_URL missing → refdata store test skipped");
        return;
    };
    let rows = build(&fixture()).unwrap();
    assert!(
        load::store(&db, &rows).await.unwrap().is_empty(),
        "first seed: no notification"
    );
    assert_eq!(count(&db, "dim_heroes").await, 9);
    assert_eq!(count(&db, "dim_patches").await, 5);
    assert_eq!(
        count(&db, "patch_hero_sections").await,
        i64::try_from(rows.sections.len()).unwrap()
    );
    assert!(count(&db, "dim_talents").await > 0);
    assert_eq!(
        load::last_version(&db).await.as_deref(),
        Some(rows.dataset_version.as_str())
    );

    let mut next = rows.clone();
    let mut extra = next.patches[0].clone();
    extra.internal_id = "live:99999".into();
    extra.name = "Next Patch".into();
    next.patches.push(extra);
    next.patches.remove(1);
    assert_eq!(
        load::store(&db, &next).await.unwrap(),
        [("live:99999".to_string(), "Next Patch".to_string())]
    );
    assert_eq!(
        count(&db, "dim_patches").await,
        5,
        "a patch the dataset dropped is removed"
    );
    drop_db(db, &name).await;
}

#[tokio::test]
async fn a_refused_round_keeps_the_previous_data() {
    let Some((db, name)) = isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let images = tmp.path().join("images");
    let dir = fixture_dir_copy(tmp.path());

    // a tampered release is refused: nothing written
    let mut bad = DirSource::new(dir.clone());
    bad.tamper = Some("game.json");
    assert!(load::refresh(
        &db,
        &images,
        Arc::new(bad),
        8 * 1024 * 1024,
        200 * 1024 * 1024
    )
    .await
    .is_empty());
    assert_eq!(count(&db, ENUS_HEROES).await, 0);

    // a good release is ingested, images come from the verified tarball
    let src = Arc::new(DirSource::new(dir.clone()));
    load::refresh(
        &db,
        &images,
        src.clone(),
        8 * 1024 * 1024,
        200 * 1024 * 1024,
    )
    .await;
    assert_eq!(count(&db, ENUS_HEROES).await, 9);
    assert!(images.join("heroes/abathur.png").is_file());
    assert!(images.join("battlegrounds/silver-city.png").is_file());
    assert!(src.asked().contains(&"dataset.tar.gz".to_string()));

    // the next round with the same datasetVersion asks only for the manifest
    let again = Arc::new(DirSource::new(dir.clone()));
    load::refresh(
        &db,
        &images,
        again.clone(),
        8 * 1024 * 1024,
        200 * 1024 * 1024,
    )
    .await;
    assert_eq!(again.asked(), ["manifest.json"]);

    // a schema v2 manifest is refused: the data stays
    let mut m: J =
        serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    m["schemaVersion"] = J::from(2);
    m["datasetVersion"] = J::from("next");
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
    let v2 = Arc::new(DirSource::new(dir));
    load::refresh(&db, &images, v2.clone(), 8 * 1024 * 1024, 200 * 1024 * 1024).await;
    assert_eq!(v2.asked(), ["manifest.json"]);
    assert_eq!(count(&db, ENUS_HEROES).await, 9);
    assert_eq!(count(&db, "dim_patches").await, 5);
    drop_db(db, &name).await;
}

/// An `app_settings` value (`null` when the key is absent).
async fn setting(db: &sqlx::PgPool, key: &str) -> J {
    sqlx::query_scalar::<_, J>("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(db)
        .await
        .unwrap()
        .unwrap_or(J::Null)
}

/// What a second locale must not change: every reader of `dim_heroes`/`dim_talents` sees the
/// `enus` rows only.
async fn reader_snapshot(state: &crate::AppState, toon: &str, query: &str) -> Vec<J> {
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::util::ServiceExt;
    let mut out = Vec::new();
    for uri in [
        "/api/dim/heroes",
        "/api/dim/talents",
        "/api/hero-changes/heroes",
    ] {
        let resp = crate::api_tests::app(state)
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        out.push(serde_json::from_slice::<J>(&bytes).unwrap());
    }
    let hits = crate::players::search::search(&state.db, query, 20)
        .await
        .unwrap();
    let hit = hits.iter().find(|h| h.toon == toon).unwrap();
    out.push(json!(hit.roles));
    let mut tx = state.db.begin().await.unwrap();
    let lut: BTreeMap<String, String> = crate::project::reference_lut(&mut tx)
        .await
        .unwrap()
        .into_iter()
        .collect();
    tx.rollback().await.unwrap();
    out.push(json!(lut));
    let players = json!({ toon: { "talents": {
        "Tier1Choice": "AbathurMasteryPressurizedGlands",
        "Tier4Choice": "ThrallAlphaWolf"
    }}});
    let mut conn = state.db.acquire().await.unwrap();
    let lookup: BTreeMap<String, String> =
        crate::project::talent_lookup(&mut conn, players.as_object().unwrap())
            .await
            .into_iter()
            .collect();
    out.push(json!(lookup));
    out
}

/// Review focus 1: ingesting a second locale changes no count and no key any reader sees.
#[tokio::test]
async fn two_locale_ingest_keeps_every_count() {
    use crate::players::testutil::{insert_match, row, uid};
    let Some(state) = crate::api_tests::test_state(None).await else {
        return;
    };
    let Some((db, name)) = isolated_db().await else {
        return;
    };
    let mut state = state;
    state.db = db.clone();
    load::store(&db, &build(&fixture()).unwrap()).await.unwrap();
    let u = uid();
    let toon = format!("t-loc{u}");
    let nick = format!("Zed{u}");
    for hero in ["Abathur", "Thrall", "Thrall"] {
        insert_match(&db, None, &[row(&toon, &nick, 0, hero)]).await;
    }
    let query = nick.to_lowercase();
    let before = reader_snapshot(&state, &toon, &query).await;
    assert_eq!(before[3], json!([["Assassin", 2], ["Specialist", 1]]));
    assert_eq!(setting(&db, "refdata_locales").await, json!(["enus"]));
    assert_eq!(count(&db, "dim_maps WHERE locale = 'enus'").await, 3);

    load::store(&db, &build(&fixture_with(&["frfr"])).unwrap())
        .await
        .unwrap();
    let after = reader_snapshot(&state, &toon, &query).await;
    assert_eq!(after, before);
    assert_eq!(count(&db, ENUS_HEROES).await, 9);
    assert_eq!(count(&db, "dim_heroes WHERE locale = 'frfr'").await, 8);
    assert!(count(&db, "dim_talents WHERE locale = 'frfr'").await > 0);
    assert_eq!(count(&db, "dim_maps WHERE locale = 'enus'").await, 3);
    assert_eq!(count(&db, "dim_maps WHERE locale = 'frfr'").await, 3);
    let vikings: String = sqlx::query_scalar(
        "SELECT name FROM dim_heroes WHERE id = 'The Lost Vikings' AND locale = 'frfr'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(vikings, "Les Vikings perdus");
    let silver: (String, Option<String>) = sqlx::query_as(
        "SELECT name, slug FROM dim_maps WHERE id = 'Silver City' AND locale = 'enus'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(silver, ("Silver City".into(), Some("silver-city".into())));
    assert_eq!(
        setting(&db, "refdata_locales").await,
        json!(["enus", "frfr"])
    );
    assert_eq!(
        setting(&db, "refdata_missing").await,
        json!({"enus": 0, "frfr": 0})
    );

    // a repeated English map name (or label) does not fail the transaction
    let mut rows = build(&fixture_with(&["frfr"])).unwrap();
    rows.maps.push(rows.maps[0].clone());
    rows.map_labels.push(rows.map_labels[0].clone());
    load::store(&db, &rows).await.unwrap();
    assert_eq!(count(&db, "dim_maps").await, 6);

    // back to enus only: the labels go
    load::store(&db, &build(&fixture()).unwrap()).await.unwrap();
    assert_eq!(count(&db, "dim_heroes WHERE locale <> 'enus'").await, 0);
    assert_eq!(count(&db, "dim_talents WHERE locale <> 'enus'").await, 0);
    assert_eq!(count(&db, "dim_maps").await, 3);
    assert_eq!(reader_snapshot(&state, &toon, &query).await, before);
    drop_db(db, &name).await;
}

/// Review focus 2: a box already on the current `datasetVersion` picks up a newly wanted locale
/// without waiting for a new release.
#[tokio::test]
async fn refresh_at_same_version_picks_up_new_locale() {
    let Some((db, name)) = isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let images = tmp.path().join("images");
    let dir = fixture_dir_copy(tmp.path());
    let round = |wanted: &'static [&'static str]| {
        let src = Arc::new(DirSource::new(dir.clone()));
        let (db, images) = (db.clone(), images.clone());
        async move {
            load::refresh_with(
                &db,
                &images,
                src.clone(),
                wanted,
                8 * 1024 * 1024,
                200 * 1024 * 1024,
            )
            .await;
            src.asked()
        }
    };

    round(&[]).await;
    assert_eq!(count(&db, ENUS_HEROES).await, 9);
    assert_eq!(count(&db, "dim_heroes WHERE locale = 'frfr'").await, 0);
    assert_eq!(setting(&db, "refdata_locales").await, json!(["enus"]));

    // same datasetVersion, a new locale wanted: the data files are read again
    let asked = round(&["frfr"]).await;
    assert!(asked.contains(&"game.json".to_string()), "{asked:?}");
    assert!(asked.contains(&"frfr.json".to_string()), "{asked:?}");
    assert_eq!(count(&db, "dim_heroes WHERE locale = 'frfr'").await, 8);
    assert_eq!(count(&db, ENUS_HEROES).await, 9);
    assert_eq!(
        setting(&db, "refdata_locales").await,
        json!(["enus", "frfr"])
    );

    // nothing new: only the manifest
    assert_eq!(round(&["frfr"]).await, ["manifest.json"]);
    // the box default (every UI locale) needs nothing more from a release listing enus and frfr
    let src = Arc::new(DirSource::new(dir.clone()));
    load::refresh(
        &db,
        &images,
        src.clone(),
        8 * 1024 * 1024,
        200 * 1024 * 1024,
    )
    .await;
    assert_eq!(src.asked(), ["manifest.json"]);
    drop_db(db, &name).await;
}

/// Copies the fixture to `<tmp>/dataset` so a test can alter it; returns that folder.
pub(super) fn fixture_dir_copy(tmp: &Path) -> PathBuf {
    fn copy(src: &Path, dst: &Path) {
        std::fs::create_dir_all(dst).unwrap();
        for e in std::fs::read_dir(src).unwrap() {
            let p = e.unwrap().path();
            let t = dst.join(p.file_name().unwrap());
            if p.is_dir() {
                copy(&p, &t);
            } else {
                std::fs::copy(&p, &t).unwrap();
            }
        }
    }
    let dst = tmp.join("dataset");
    copy(&fixture_dir(), &dst);
    // the release also publishes dataset.tar.gz(.sha256) next to the files
    let packed = tmp.join("pack");
    std::fs::create_dir_all(&packed).unwrap();
    fixture_tarball(&packed);
    std::fs::copy(packed.join("dataset.tar.gz"), dst.join("dataset.tar.gz")).unwrap();
    std::fs::copy(
        packed.join("dataset.tar.gz.sha256"),
        dst.join("dataset.tar.gz.sha256"),
    )
    .unwrap();
    dst
}

/// Key sets of a JSON value (recursively: objects by key, arrays by their first element).
fn shape(v: &J) -> J {
    match v {
        J::Object(m) => J::Object(m.iter().map(|(k, v)| (k.clone(), shape(v))).collect()),
        J::Array(a) => J::Array(a.first().map(shape).into_iter().collect()),
        _ => J::Null,
    }
}

fn keys(v: &J) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    k.sort_unstable();
    k
}

/// Criteria 3 and 4: the public endpoints keep the old JSON shape (the keys the old API / the front
/// read; additions listed explicitly), and an old internalId resolves to its patch.
#[tokio::test]
async fn endpoints_keep_their_shape_and_old_ids_resolve() {
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::util::ServiceExt;
    let Some(state) = crate::api_tests::test_state(None).await else {
        return;
    };
    let Some((db, name)) = isolated_db().await else {
        return;
    };
    let mut state = state;
    state.db = db.clone();
    load::store(&db, &build(&fixture()).unwrap()).await.unwrap();
    let get = |uri: &'static str| {
        let app = crate::api_tests::app(&state);
        async move {
            let resp = app
                .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            serde_json::from_slice::<J>(&bytes).unwrap()
        }
    };

    let heroes = get("/api/dim/heroes").await;
    assert_eq!(
        keys(&heroes["Abathur"]),
        ["displayName", "hyperlinkId", "icon", "role", "universe"]
    );
    assert_eq!(heroes["Abathur"]["icon"], "/images/heroes/abathur.png");
    assert_eq!(heroes["Abathur"]["displayName"], "Abathur");
    let talents = get("/api/dim/talents").await;
    assert_eq!(
        keys(&talents["AbathurMasteryPressurizedGlands"]),
        [
            "abilityType",
            "displayName",
            "hero",
            "icon",
            "isQuest",
            "name",
            "sort",
            "tier",
        ]
    );
    let maps = get("/api/dim/maps").await;
    assert_eq!(keys(&maps["Silver City"]), ["displayName", "slug"]);
    assert_eq!(maps["Silver City"]["slug"], "silver-city");
    assert_eq!(maps["Silver City"]["displayName"], "Silver City");

    let list = get("/api/patches").await;
    let item = shape(&list)["items"][0].clone();
    assert_eq!(
        keys(&item),
        [
            "channel",
            "communityOnly", // added (spec 2026-11-15)
            "hasContent",
            "heroCount",
            "internalId",
            "liveDate",
            "mapCount",
            "officialLink",
            "patchName",
            "patchType",
        ]
    );

    // criterion 4: the old id answers with the canonical patch
    let d = get("/api/patches/hotfix-patch-notes-march-25-2014").await;
    assert_eq!(d["internalId"], "live:29562");
    assert_eq!(d["patchName"], "Tech Alpha Balance Update");
    let d = get("/api/patches/source:bluetracker:us-en:24252009").await;
    let s = shape(&d);
    for k in [
        "internalId",
        "patchName",
        "patchType",
        "liveDate",
        "officialLink",
        "content",
        "tableOfContents",
        "sections",
    ] {
        assert!(s.get(k).is_some(), "detail lost {k}");
    }
    assert_eq!(
        keys(&s["tableOfContents"][0]),
        [
            "anchor",
            "headingLevel",
            "heroName",
            "order",
            "sectionType",
            "title",
        ]
    );
    assert_eq!(
        keys(&s["sections"][0]),
        [
            "anchor",
            "classification",
            "content",
            "entityName",
            "headingLevel",
            "heroShortName",
            "order",
            "sectionType",
            "shortSummary"
        ]
    );
    assert_eq!(get("/api/patches/no-such-patch").await, J::Null);

    let changes = get("/api/hero-changes").await;
    assert_eq!(
        keys(&shape(&changes)[0]),
        [
            "anchor",
            "classification",
            "content",
            "heroName",
            "liveDate",
            "patchInternalId",
            "patchName",
            "patchType",
            "shortSummary"
        ]
    );
    // PTR candidates are not live changes
    assert!(changes
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["patchInternalId"] != "source:bluetracker:us-en:24317084"));
    let heroes_changed = get("/api/hero-changes/heroes").await;
    assert_eq!(
        keys(&shape(&heroes_changed)[0]),
        [
            "count",
            "heroName",
            "latestClass",
            "latestDate",
            "latestPatch"
        ]
    );
    let hero_patches = get("/api/hero/Thrall/patches").await;
    assert!(!hero_patches.as_array().unwrap().is_empty());
    drop_db(db, &name).await;
}

/// Fetches a JSON endpoint on `state` and asserts HTTP 200.
async fn get_json_ok(state: &crate::AppState, uri: &str) -> J {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::util::ServiceExt;
    let resp = crate::api_tests::app(state)
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "GET {uri}");
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice::<J>(&bytes).unwrap()
}

#[tokio::test]
async fn dim_heroes_display_name_follows_lang() {
    let Some(mut state) = crate::api_tests::test_state(None).await else {
        return;
    };
    let Some((db, name)) = isolated_db().await else {
        return;
    };
    state.db = db.clone();
    load::store(&db, &build(&fixture_with(&["frfr"])).unwrap())
        .await
        .unwrap();

    let fr = get_json_ok(&state, "/api/dim/heroes?lang=fr").await;
    assert_eq!(fr["The Lost Vikings"]["displayName"], "Les Vikings perdus");
    // Gul'dan's French name is blanked in the fixture: falls back to English, never empty.
    assert_eq!(fr["Gul'dan"]["displayName"], "Gul'dan");

    for uri in [
        "/api/dim/heroes",
        "/api/dim/heroes?lang=en",
        "/api/dim/heroes?lang=xx",
        "/api/dim/heroes?lang=FR",
    ] {
        let body = get_json_ok(&state, uri).await;
        for (k, v) in body.as_object().unwrap() {
            assert_eq!(v["displayName"], k.as_str(), "{uri} key {k}");
        }
    }
    drop_db(db, &name).await;
}

#[tokio::test]
async fn dim_talents_display_name_falls_back() {
    let Some(mut state) = crate::api_tests::test_state(None).await else {
        return;
    };
    let Some((db, name)) = isolated_db().await else {
        return;
    };
    state.db = db.clone();
    load::store(&db, &build(&fixture_with(&["frfr"])).unwrap())
        .await
        .unwrap();

    let fr = get_json_ok(&state, "/api/dim/talents?lang=fr").await;
    assert_eq!(
        fr["AbathurMasteryPressurizedGlands"]["name"],
        "Pressurized Glands"
    );
    assert_eq!(
        fr["AbathurMasteryPressurizedGlands"]["displayName"],
        "Glandes pressurisées"
    );
    // Deleted from the French fixture: falls back to its English `name`.
    assert_eq!(fr["ThrallAlphaWolf"]["name"], "Alpha Wolf");
    assert_eq!(fr["ThrallAlphaWolf"]["displayName"], "Alpha Wolf");

    let en = get_json_ok(&state, "/api/dim/talents?lang=xx").await;
    assert_eq!(
        en["AbathurMasteryPressurizedGlands"]["displayName"],
        "Pressurized Glands"
    );
    drop_db(db, &name).await;
}

#[tokio::test]
async fn dim_maps_lists_every_battleground() {
    let Some(mut state) = crate::api_tests::test_state(None).await else {
        return;
    };
    let Some((db, name)) = isolated_db().await else {
        return;
    };
    state.db = db.clone();
    load::store(&db, &build(&fixture_with(&["frfr"])).unwrap())
        .await
        .unwrap();

    let fr = get_json_ok(&state, "/api/dim/maps?lang=fr").await;
    assert_eq!(fr.as_object().unwrap().len(), 3);
    assert_eq!(fr["Alterac Pass"]["slug"], map_slug("Alterac Pass"));
    assert_eq!(fr["Alterac Pass"]["displayName"], "La passe d’Alterac");
    assert_eq!(fr["Garden of Terror"]["slug"], map_slug("Garden of Terror"));
    assert_eq!(
        fr["Garden of Terror"]["displayName"],
        "Les jardins de terreur"
    );
    assert_eq!(fr["Silver City"]["slug"], map_slug("Silver City"));
    assert_eq!(fr["Silver City"]["displayName"], "La cité d’argent");

    for uri in [
        "/api/dim/maps",
        "/api/dim/maps?lang=en",
        "/api/dim/maps?lang=xx",
    ] {
        let body = get_json_ok(&state, uri).await;
        assert_eq!(body.as_object().unwrap().len(), 3, "{uri}");
        for (k, v) in body.as_object().unwrap() {
            assert_eq!(v["displayName"], k.as_str(), "{uri} key {k}");
        }
    }
    drop_db(db, &name).await;
}

/// Replaces `file` (path in the fixture folder) and its manifest digest, so the release stays
/// checksum-consistent while its content changes.
pub(crate) fn rewrite_listed(dir: &Path, file: &str, bytes: &[u8]) {
    std::fs::write(dir.join(file), bytes).unwrap();
    let manifest = dir.join("manifest.json");
    let mut m: J = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    m["files"][file] = J::from(sha256_hex(bytes));
    std::fs::write(manifest, serde_json::to_vec(&m).unwrap()).unwrap();
}

fn shape_err(ds: &Dataset) -> String {
    match build(ds) {
        Err(RefdataError::Shape(msg)) => msg,
        Err(e) => panic!("expected a shape error, got {e}"),
        Ok(_) => panic!("an incomplete release was accepted"),
    }
}

#[test]
fn a_release_with_an_empty_required_catalog_is_refused() {
    let mut ds = fixture();
    ds.patches = json!([]);
    assert!(shape_err(&ds).contains("patches.json"));
    let mut ds = fixture();
    ds.game["heroes"] = json!({});
    assert!(shape_err(&ds).contains("heroes"));
    let mut ds = fixture();
    ds.game["battlegrounds"] = json!({});
    assert!(shape_err(&ds).contains("battlegrounds"));
    let mut ds = fixture();
    ds.enus["talents"] = json!({});
    assert!(shape_err(&ds).contains("talents"));
    let mut ds = fixture();
    ds.assets = json!({});
    assert!(shape_err(&ds).contains("assets.json"));
    let mut ds = fixture();
    for h in ds.game["heroes"].as_object_mut().unwrap().values_mut() {
        h["structure"]["talents"] = json!({});
    }
    assert!(shape_err(&ds).contains("talents"));
}

#[test]
fn artwork_references_must_resolve_except_the_documented_fallbacks() {
    let loading = "heroportraits/storm_ui_ingame_hero_loadingscreen_abathur.png";
    let map = "loadingscreens/ui_ingame_mapmechanic_loadscreen_gardenofterror.png";
    // A dropped record: Abathur declares a heroSelect icon the fixture lacks and a loading portrait.
    let mut ds = fixture();
    ds.assets.as_object_mut().unwrap().remove(loading);
    assert!(shape_err(&ds).contains("heroes/abathur.png"));
    let mut ds = fixture();
    ds.assets.as_object_mut().unwrap().remove(map);
    assert!(shape_err(&ds).contains("battlegrounds/garden-of-terror.png"));
    // A malformed record is refused, not skipped.
    let mut ds = fixture();
    ds.assets[loading]["sha256"] = J::Null;
    assert!(shape_err(&ds).contains(loading));

    // Exceptions: a missing heroSelect icon falls back to the loading portrait (D3), and a hero or
    // map that declares no artwork gets none.
    let mut ds = fixture();
    ds.assets
        .as_object_mut()
        .unwrap()
        .remove("abilitytalents/storm_ui_ingame_heroselect_btn_lostvikings.png");
    ds.game["heroes"]["Thrall"]["structure"]
        .as_object_mut()
        .unwrap()
        .remove("portraits");
    ds.game["battlegrounds"]["garden_of_terror"]["structure"]
        .as_object_mut()
        .unwrap()
        .remove("loadingScreenImage");
    let rows = build(&ds).unwrap();
    let dest = |d: &str| rows.images.iter().find(|i| i.dest == d);
    assert!(dest("heroes/thelostvikings.png")
        .unwrap()
        .source
        .contains("loadingscreen"));
    assert!(dest("heroes/thrall.png").is_none());
    assert!(dest("battlegrounds/garden-of-terror.png").is_none());
    assert_eq!(rows.images.len(), 10);
}

const UNLIMITED: load::Limits = load::Limits {
    archive_bytes: u64::MAX,
    expanded_bytes: u64::MAX,
    image_bytes: u64::MAX,
};

/// Stages the fixture's images from its archive under `limits`; returns the error and whether
/// anything was left behind (the downloaded archive or a copied image).
fn stage_images_under(limits: load::Limits) -> (Result<u32, RefdataError>, bool) {
    let tmp = tempfile::tempdir().unwrap();
    let src = DirSource::new(fixture_dir_copy(tmp.path())).with_limits(limits);
    let rows = build(&fixture()).unwrap();
    let out = tmp.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let file = out.join("dataset.tar.gz");
    let got = load::fetch_images_via(&src, &rows.images, &out.join("images"), &file);
    (got, file.exists())
}

#[test]
fn the_archive_download_is_capped() {
    let (got, left) = stage_images_under(load::Limits {
        archive_bytes: 64,
        ..UNLIMITED
    });
    assert!(
        matches!(got, Err(RefdataError::Budget { ref what, limit: 64 }) if what == "dataset.tar.gz"),
        "{got:?}"
    );
    assert!(!left, "the oversized download is removed");
}

#[test]
fn the_decompressed_archive_is_capped() {
    let (got, _) = stage_images_under(load::Limits {
        expanded_bytes: 2048,
        ..UNLIMITED
    });
    assert!(
        matches!(got, Err(RefdataError::Budget { limit: 2048, .. })),
        "{got:?}"
    );
}

#[test]
fn each_image_is_capped_before_it_is_buffered() {
    let (got, _) = stage_images_under(load::Limits {
        image_bytes: 8,
        ..UNLIMITED
    });
    assert!(
        matches!(got, Err(RefdataError::Budget { ref what, limit: 8 }) if what.starts_with("images/")),
        "{got:?}"
    );
    // The defaults fit the fixture (and, per their documentation, the pinned release).
    assert_eq!(stage_images_under(load::Limits::DEFAULT).0.unwrap(), 12);
}

#[test]
fn an_image_missing_from_a_checksum_valid_archive_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = fixture_dir_copy(tmp.path());
    let mut rows = build(&fixture()).unwrap();
    rows.images[0].source = "images/heroportraits/absent.png".into();
    let out = tmp.path().join("out");
    let got = load::fetch_images_via(
        &DirSource::new(dir),
        &rows.images,
        &out,
        &tmp.path().join("dataset.tar.gz"),
    );
    assert!(
        matches!(got, Err(RefdataError::Io(ref m)) if m.contains("absent.png")),
        "{got:?}"
    );
}

/// The HTTP source stops reading one byte past the compressed budget.
#[test]
fn the_http_download_stops_at_the_archive_budget() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = conn.read(&mut buf);
        let body = vec![b'x'; 64 * 1024];
        let _ = write!(
            conn,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = conn.write_all(&body);
    });
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("dataset.tar.gz");
    let http = load::Http::new(&format!("http://{addr}/")).with_limits(load::Limits {
        archive_bytes: 1000,
        ..UNLIMITED
    });
    let got = http.download("dataset.tar.gz", &file);
    assert!(
        matches!(got, Err(RefdataError::Budget { limit: 1000, .. })),
        "{got:?}"
    );
    assert!(std::fs::metadata(&file).unwrap().len() <= 1001);
    server.join().unwrap();
}

/// A patch whose section HTML and article both embed a `bnetcmsus-a.akamaihd.net` image ends up
/// stored with only local `patch-images/…` paths — the P1 fix (spec 2026-11-19-patch-image-proxy):
/// nothing in `patch_hero_sections.content` nor `dim_patches.data.detail.content` ever embeds the
/// original Blizzard CDN URL, and the image is queued once for `load::refresh` to fetch.
#[test]
fn patch_image_proxy_rewrites_blizzard_cdn_images_in_both_the_article_and_its_sections() {
    let img = "https://bnetcmsus-a.akamaihd.net/cms/gallery/x/foo.jpg";
    let patch = json!({
        "id": "patch-with-image",
        "name": "Patch With Image",
        "channel": "live",
        "availability": "available",
        "contents": {
            "enus": {
                "html": format!("<h2>Abathur</h2><p><img src=\"{img}\"></p>"),
                "sections": [{
                    "id": "abathur",
                    "heading": "Abathur",
                    "level": 2,
                    "heroId": "Abathur",
                    "text": "Fixed a bug.",
                    "html": format!("<p>Fixed a bug. <img src=\"{img}\"></p>"),
                }],
            },
        },
    });
    let canonical: HashMap<&str, String> = [("Abathur", "Abathur".to_string())].into();
    let (row, sections, images) = build_patch(&patch, &canonical).unwrap();

    // Same URL appears once in the section HTML and once in the article; `build_patch` does not
    // dedupe within one patch (that happens in `build()`'s BTreeSet across the whole dataset) —
    // both occurrences agree on the same local `dest`.
    assert_eq!(images.len(), 2, "{images:?}");
    assert!(images.iter().all(|i| i.url == img));
    assert_eq!(images[0].dest, images[1].dest);
    assert!(images[0].dest.starts_with("patch-images/"));

    let article = row.data["detail"]["content"].as_str().unwrap();
    assert!(!article.contains("bnetcmsus-a.akamaihd.net"), "{article}");
    assert!(article.contains("/images/patch-images/"), "{article}");

    assert_eq!(sections.len(), 1);
    assert!(!sections[0].content.contains("bnetcmsus-a.akamaihd.net"));
    assert!(sections[0].content.contains("/images/patch-images/"));
}
