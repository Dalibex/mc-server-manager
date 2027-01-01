//! The pictures of the items and the blocks of Minecraft, for the icon of a server.
//!
//! They belong to Mojang, so the app does not contain them. It reads them from the game that is
//! installed on the computer.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::{self, BufReader, Read},
    path::Path,
};

use serde::{Deserialize, Serialize, de::IgnoredAny};
use zip::ZipArchive;

use crate::game_assets::{self, game_folder};

/// The `.jar` file of a version, which a program from anywhere can have left there.
struct Jar {
    files: ZipArchive<BufReader<File>>,
    /// How many bytes the app still wants to read of it.
    left: u64,
}

const MODELS: &str = "assets/minecraft/models/";
/// A chain of models in the game has three or four.
const LONGEST_CHAIN: usize = 10;
/// The pictures have 16 pixels, and the largest file of the game with one has some kilobytes.
const LARGEST_FILE: u64 = 4 << 20;
/// Minecraft 1.21.11 needs 3 MB. A compressed file of some kilobytes can become very large.
const LARGEST_JAR: u64 = 16 << 20;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameItem {
    /// The name of the game, such as `diamond_sword`.
    pub id: String,
    pub name: String,
    /// The positions in `GameItems::pictures` of its flat picture, or of the three sides of a
    /// block that the inventory shows: the top, the front and the right.
    pub sides: Vec<usize>,
}

/// The items by name, and the PNG files that they use. Many blocks share one.
#[derive(Debug, Default, PartialEq)]
pub struct GameItems {
    pub items: Vec<GameItem>,
    pub pictures: Vec<Vec<u8>>,
}

/// Reads the newest version of the game that is installed, or nothing if there is none.
/// `language` is a code of the game, such as `es_es`.
pub fn game_items(language: &str) -> io::Result<Option<GameItems>> {
    let Some(game) = game_folder() else {
        return Ok(None);
    };
    items_of(&game, language)
}

/// What the interface shows next to each one of its main colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GameStone {
    Amethyst,
    Emerald,
    Diamond,
    Lapis,
    Redstone,
    Gold,
    Copper,
    Iron,
    Netherite,
    Cherry,
}

impl GameStone {
    fn texture(self) -> &'static str {
        match self {
            Self::Amethyst => "item/amethyst_shard",
            Self::Emerald => "item/emerald",
            Self::Diamond => "item/diamond",
            Self::Lapis => "item/lapis_lazuli",
            Self::Redstone => "item/redstone",
            Self::Gold => "item/gold_ingot",
            Self::Iron => "item/iron_ingot",
            Self::Netherite => "item/netherite_ingot",
            Self::Cherry => "block/cherry_sapling",
            Self::Copper => "item/copper_ingot",
        }
    }
}

/// Reads one picture of the newest version that has it, or nothing if there is none.
pub fn game_stone(stone: GameStone) -> io::Result<Option<Vec<u8>>> {
    game_folder().map_or(Ok(None), |game| stone_of(&game, stone))
}

fn stone_of(game: &Path, stone: GameStone) -> io::Result<Option<Vec<u8>>> {
    let name = format!("assets/minecraft/textures/{}.png", stone.texture());
    let found = versions(game)?.into_iter().find_map(|version| {
        let mut jar = open_version(game, &version).ok()?;
        read(&mut jar, &name).ok()?
    });
    Ok(found)
}

/// Some folders have no `.jar` file, and a mod can leave a strange one. The first version with items
/// is good enough.
fn items_of(game: &Path, language: &str) -> io::Result<Option<GameItems>> {
    let mut problem = None;
    for version in versions(game)? {
        match items_of_version(game, &version, language) {
            Ok(found) if !found.items.is_empty() => return Ok(Some(found)),
            Ok(_) => {}
            Err(error) => problem = problem.or(Some(error)),
        }
    }
    problem.map_or(Ok(None), Err)
}

fn items_of_version(game: &Path, version: &str, language: &str) -> io::Result<GameItems> {
    let mut jar = open_version(game, version)?;
    let mut names: HashMap<String, String> =
        read_json(&mut jar, "assets/minecraft/lang/en_us.json")?.unwrap_or_default();
    // The other languages are not in the `.jar` file, and the English names are good enough
    names.extend(translated_names(game, version, language).unwrap_or_default());
    read_items(&mut jar, &names)
}

/// The versions that are installed, the newest one first.
fn versions(game: &Path) -> io::Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Version {
        world_version: u32,
    }
    let folders = match fs::read_dir(game.join("versions")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        folders => folders?,
    };
    let mut versions = Vec::new();
    for folder in folders {
        let Ok(name) = folder?.file_name().into_string() else {
            continue;
        };
        let version =
            open_version(game, &name).and_then(|mut jar| read_json(&mut jar, "version.json"));
        if let Ok(Some(Version { world_version })) = version {
            // A version with mods has a longer name than the original
            versions.push((Reverse(world_version), name.len(), name));
        }
    }
    versions.sort_unstable();
    Ok(versions.into_iter().map(|(.., name)| name).collect())
}

fn open_version(game: &Path, version: &str) -> io::Result<Jar> {
    open(&game.join(format!("versions/{version}/{version}.jar")))
}

fn open(file: &Path) -> io::Result<Jar> {
    Ok(Jar {
        files: ZipArchive::new(BufReader::new(File::open(file)?))?,
        left: LARGEST_JAR,
    })
}

/// A file that is too large is an error, because half of it is of no use.
fn read(jar: &mut Jar, name: &str) -> io::Result<Option<Vec<u8>>> {
    let Some(index) = jar.files.index_for_name(name) else {
        return Ok(None);
    };
    let limit = jar.left.min(LARGEST_FILE);
    let mut bytes = Vec::new();
    let file = jar.files.by_index(index)?;
    let result = file.take(limit + 1).read_to_end(&mut bytes);
    // A damaged file gives an error after some bytes
    jar.left -= limit.min(bytes.len() as u64);
    result?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(Some(bytes))
}

fn read_json<T: for<'a> Deserialize<'a>>(jar: &mut Jar, name: &str) -> io::Result<Option<T>> {
    let bytes = read(jar, name)?;
    Ok(bytes
        .map(|bytes| serde_json::from_slice(&bytes))
        .transpose()?)
}

/// What the app needs of the file of a version.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    asset_index: AssetIndex,
}

#[derive(Deserialize)]
struct AssetIndex {
    id: String,
}

fn translated_names(game: &Path, version: &str, language: &str) -> Option<HashMap<String, String>> {
    let version: Version =
        game_assets::read_json(&game.join(format!("versions/{version}/{version}.json")))?;
    let index = game_assets::read_index(game, &version.asset_index.id)?;
    let hash = index.hash_of(&format!("minecraft/lang/{language}.json"))?;
    game_assets::read_json(&game_assets::file_of(game, hash)?)
}

fn read_items(jar: &mut Jar, names: &HashMap<String, String>) -> io::Result<GameItems> {
    let models = read_models(jar)?;
    let mut found = BTreeMap::new();
    for id in models
        .keys()
        .filter_map(|model| model.strip_prefix("item/"))
    {
        if let Some(texture) = flat_texture(&models, id) {
            // Each moment of a clock has a model, and the clock itself can have none
            let id = id.strip_suffix("_00").unwrap_or(id);
            found.entry(id.to_owned()).or_insert(vec![texture]);
        }
    }
    for id in models
        .keys()
        .filter_map(|model| model.strip_prefix("block/"))
    {
        if let Some(textures) = cube_textures(&models, id) {
            found.insert(id.to_owned(), textures);
        }
    }

    let mut items = GameItems::default();
    let mut positions = HashMap::new();
    for (id, textures) in found {
        // The game has more models than items, such as each moment of a clock
        let name = ["item", "block"]
            .iter()
            .find_map(|kind| names.get(&format!("{kind}.minecraft.{id}")));
        let Some(name) = name else { continue };
        let mut sides = Vec::new();
        for texture in textures {
            let position = match positions.get(&texture) {
                Some(position) => *position,
                None => {
                    let file = format!("assets/minecraft/textures/{texture}.png");
                    // A damaged picture is not worth the other ones
                    let Ok(Some(picture)) = read(jar, &file) else {
                        break;
                    };
                    items.pictures.push(picture);
                    positions.insert(texture, items.pictures.len() - 1);
                    items.pictures.len() - 1
                }
            };
            sides.push(position);
        }
        if matches!(sides.len(), 1 | 3) {
            let name = name.clone();
            items.items.push(GameItem { id, name, sides });
        }
    }
    items.items.sort_by_key(|item| item.name.to_lowercase());
    Ok(items)
}

/// What the app needs of a model. It takes the rest from its parent.
#[derive(Deserialize)]
struct Model {
    parent: Option<String>,
    /// The value is a texture, or the name of another one after `#`.
    #[serde(default)]
    textures: HashMap<String, Texture>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Texture {
    Name(String),
    /// New versions also have objects.
    Other(IgnoredAny),
}

type Models = BTreeMap<String, Model>;

/// The models by name, such as `block/stone`.
fn read_models(jar: &mut Jar) -> io::Result<Models> {
    let files: Vec<_> = (0..jar.files.len())
        .filter_map(|index| {
            let name = jar.files.name_for_index(index)?.ok()?;
            let model = name.strip_prefix(MODELS)?.strip_suffix(".json")?;
            Some((model.to_owned(), name.clone().into_owned()))
        })
        .collect();
    let mut models = Models::new();
    for (model, file) in files {
        // One that the app does not understand is not worth an error
        if let Ok(Some(read)) = read_json(jar, &file) {
            models.insert(model, read);
        }
    }
    Ok(models)
}

fn without_namespace(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// The textures of a model and of its parents, and the name of the first one of the chain.
fn resolve<'a>(models: &'a Models, model: &'a str) -> (HashMap<&'a str, &'a str>, Vec<&'a str>) {
    let mut textures = HashMap::new();
    let mut chain = vec![model];
    let mut current = models.get(model);
    while let Some(model) = current
        && chain.len() < LONGEST_CHAIN
    {
        for (key, value) in &model.textures {
            if let Texture::Name(value) = value {
                textures.entry(key.as_str()).or_insert(value.as_str());
            }
        }
        let Some(parent) = &model.parent else { break };
        let parent = without_namespace(parent);
        chain.push(parent);
        current = models.get(parent);
    }
    (textures, chain)
}

fn texture_of(textures: &HashMap<&str, &str>, key: &str) -> Option<String> {
    let mut value = *textures.get(key)?;
    for _ in 0..LONGEST_CHAIN {
        match value.strip_prefix('#') {
            Some(other) => value = textures.get(other)?,
            None => return Some(without_namespace(value).to_owned()),
        }
    }
    None
}

fn flat_texture(models: &Models, id: &str) -> Option<String> {
    let model = format!("item/{id}");
    let (model, _) = models.get_key_value(&model)?;
    let (textures, chain) = resolve(models, model);
    chain
        .contains(&"item/generated")
        .then(|| texture_of(&textures, "layer0"))?
}

fn cube_textures(models: &Models, id: &str) -> Option<Vec<String>> {
    let model = format!("block/{id}");
    let (model, _) = models.get_key_value(&model)?;
    let (textures, chain) = resolve(models, model);
    let sides = if chain.contains(&"block/cube") {
        ["up", "north", "east"]
    } else if chain.contains(&"block/leaves") {
        // These two are not plain cubes, because their color changes with the place
        ["all"; 3]
    } else if id == "grass_block" {
        ["top", "side", "side"]
    } else {
        return None;
    };
    sides
        .iter()
        .map(|side| texture_of(&textures, side))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;

    #[test]
    fn a_stone_comes_from_the_newest_version_that_has_it() {
        let game = tempfile::tempdir().unwrap();
        assert_eq!(stone_of(game.path(), GameStone::Diamond).unwrap(), None);
        install(game.path(), "1.16.5", 2586, "stone");
        install(game.path(), "1.20.1", 3465, "stone");
        let diamond = stone_of(game.path(), GameStone::Diamond).unwrap();
        assert_eq!(diamond.unwrap(), b"diamond of 1.20.1");
        // From before the amethyst, or a program that is not the game
        assert_eq!(stone_of(game.path(), GameStone::Amethyst).unwrap(), None);
        let broken = game.path().join("versions/broken");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("broken.jar"), "no").unwrap();
        assert!(stone_of(game.path(), GameStone::Diamond).unwrap().is_some());
    }

    /// Writes a version of the game with a stone, an apple and a furnace.
    fn install(game: &Path, version: &str, world: u32, stone: &str) {
        let folder = game.join("versions").join(version);
        fs::create_dir_all(&folder).unwrap();
        let index = r#"{ "assetIndex": { "id": "29" } }"#;
        fs::write(folder.join(format!("{version}.json")), index).unwrap();
        let mut zip = ZipWriter::new(File::create(folder.join(format!("{version}.jar"))).unwrap());
        let models = "assets/minecraft/models";
        let textures = "assets/minecraft/textures";
        for (name, text) in [
            ("version.json", format!(r#"{{ "world_version": {world} }}"#)),
            (
                "assets/minecraft/lang/en_us.json",
                r#"{ "block.minecraft.stone": "Stone", "block.minecraft.furnace": "Furnace",
                     "item.minecraft.apple": "Apple", "item.minecraft.lost": "Lost" }"#
                    .into(),
            ),
            (&format!("{models}/item/generated.json"), r#"{ "parent": "builtin/generated" }"#.into()),
            (
                &format!("{models}/item/apple.json"),
                r#"{ "parent": "minecraft:item/generated", "textures": { "layer0": "minecraft:item/apple" } }"#
                    .into(),
            ),
            (
                &format!("{models}/item/lost.json"),
                r#"{ "parent": "item/generated", "textures": { "layer0": "item/lost" } }"#.into(),
            ),
            (&format!("{models}/item/broken.json"), "{".into()),
            (&format!("{models}/block/cube.json"), r#"{ "parent": "block/block" }"#.into()),
            (
                &format!("{models}/block/cube_all.json"),
                r##"{ "parent": "block/cube", "textures": { "up": "#all", "north": "#all", "east": "#all" } }"##
                    .into(),
            ),
            (
                &format!("{models}/block/stone.json"),
                r#"{ "parent": "minecraft:block/cube_all", "textures": { "all": "minecraft:block/stone" } }"#
                    .into(),
            ),
            (
                &format!("{models}/block/furnace.json"),
                r#"{ "parent": "block/cube", "textures": { "up": "block/stone", "north": "block/front", "east": "block/stone" } }"#
                    .into(),
            ),
            (&format!("{textures}/item/apple.png"), "apple".into()),
            (&format!("{textures}/block/stone.png"), stone.into()),
            (&format!("{textures}/block/front.png"), "front".into()),
            (&format!("{textures}/item/diamond.png"), format!("diamond of {version}")),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn item(id: &str, name: &str, sides: &[usize]) -> GameItem {
        GameItem {
            id: id.into(),
            name: name.into(),
            sides: sides.into(),
        }
    }

    #[test]
    fn reads_the_items_and_the_blocks_of_the_newest_version() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        install(game, "1.9", 100, "old");
        install(game, "1.21", 4671, "stone");
        install(game, "1.21-OptiFine", 4671, "mod");
        fs::create_dir_all(game.join("versions/empty")).unwrap();
        fs::create_dir_all(game.join("versions/bad")).unwrap();
        fs::write(game.join("versions/bad/bad.jar"), "not a zip").unwrap();

        let found = items_of(game, "es_es").unwrap().unwrap();
        assert_eq!(found.pictures, [&b"apple"[..], b"stone", b"front"]);
        assert_eq!(
            found.items,
            [
                item("apple", "Apple", &[0]),
                item("furnace", "Furnace", &[1, 2, 1]),
                item("stone", "Stone", &[1, 1, 1]),
            ]
        );
    }

    #[test]
    fn uses_the_names_of_the_language_that_the_launcher_has() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        install(game, "1.21", 4671, "stone");
        let assets = game.join("assets");
        fs::create_dir_all(assets.join("indexes")).unwrap();
        fs::create_dir_all(assets.join("objects/ab")).unwrap();
        let index = r#"{ "objects": { "minecraft/lang/es_es.json": { "hash": "abcd" } } }"#;
        fs::write(assets.join("indexes/29.json"), index).unwrap();
        let names = r#"{ "item.minecraft.apple": "Manzana" }"#;
        fs::write(assets.join("objects/ab/abcd"), names).unwrap();

        let names = |language| {
            let found = items_of(game, language).unwrap().unwrap();
            found
                .items
                .into_iter()
                .map(|item| item.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names("es_es"), ["Furnace", "Manzana", "Stone"]);
        assert_eq!(names("fr_fr"), ["Apple", "Furnace", "Stone"]);
    }

    #[test]
    fn a_strange_index_does_not_lead_to_another_folder() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        install(game, "1.21", 4671, "stone");
        let assets = game.join("assets");
        fs::create_dir_all(assets.join("indexes")).unwrap();
        fs::create_dir_all(assets.join("objects/..")).unwrap();
        let names = r#"{ "item.minecraft.apple": "Private" }"#;
        fs::write(game.join("private"), names).unwrap();
        let index = r#"{ "objects": { "minecraft/lang/es_es.json": { "hash": "../private" } } }"#;
        fs::write(assets.join("indexes/29.json"), index).unwrap();
        let found = items_of(game, "es_es").unwrap().unwrap();
        assert_eq!(found.items[0].name, "Apple");
    }

    #[test]
    fn a_small_file_that_becomes_very_large_does_not_fill_the_memory() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("bomb.jar");
        let mut zip = ZipWriter::new(File::create(&file).unwrap());
        let block = vec![b' '; usize::try_from(LARGEST_FILE).unwrap()];
        for number in 0..8 {
            zip.start_file(format!("{number}"), SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&block).unwrap();
        }
        zip.start_file("large", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&block).unwrap();
        zip.write_all(b"1").unwrap();
        zip.finish().unwrap();
        let mut jar = open(&file).unwrap();
        assert!(read(&mut jar, "large").is_err(), "one file is too large");
        let mut jar = open(&file).unwrap();
        let sizes = (0..8).filter_map(|number| read(&mut jar, &number.to_string()).ok()?);
        let total: usize = sizes.map(|bytes| bytes.len()).sum();
        assert_eq!(total as u64, LARGEST_JAR);
    }

    #[test]
    fn a_strange_version_does_not_hide_the_good_ones() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        install(game, "1.9", 100, "old");
        install(game, "1.21", 4671, "stone");
        for (version, names) in [("empty", "{}"), ("broken", "{")] {
            let folder = game.join("versions").join(version);
            fs::create_dir_all(&folder).unwrap();
            let file = File::create(folder.join(format!("{version}.jar"))).unwrap();
            let mut zip = ZipWriter::new(file);
            for (name, text) in [
                ("version.json", r#"{ "world_version": 9999 }"#),
                ("assets/minecraft/lang/en_us.json", names),
            ] {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        let found = items_of(game, "es_es").unwrap().unwrap();
        assert_eq!(found.pictures[1], b"stone");
    }

    #[test]
    fn a_damaged_file_counts_only_its_own_bytes() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("damaged.jar");
        let mut zip = ZipWriter::new(File::create(&file).unwrap());
        let plain = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for number in 0..8 {
            zip.start_file(format!("{number}"), plain).unwrap();
            zip.write_all(b"damaged").unwrap();
        }
        zip.start_file("good", plain).unwrap();
        zip.write_all(b"good").unwrap();
        zip.finish().unwrap();
        let mut bytes = fs::read(&file).unwrap();
        while let Some(place) = bytes.windows(7).position(|text| text == b"damaged") {
            bytes[place] = b'D';
        }
        fs::write(&file, bytes).unwrap();
        let mut jar = open(&file).unwrap();
        for number in 0..8 {
            assert!(read(&mut jar, &number.to_string()).is_err());
        }
        assert_eq!(read(&mut jar, "good").unwrap().unwrap(), b"good");
    }

    #[test]
    fn without_the_game_there_is_nothing() {
        let game = tempfile::tempdir().unwrap();
        assert_eq!(items_of(game.path(), "es_es").unwrap(), None);
        assert_eq!(
            items_of(&game.path().join("missing"), "es_es").unwrap(),
            None
        );
    }

    /// `cargo test -p mcsm-core real_game -- --ignored --nocapture`
    #[test]
    #[ignore = "it needs Minecraft on this computer"]
    fn reads_the_real_game() {
        let start = std::time::Instant::now();
        let found = game_items("es_es").unwrap().unwrap();
        let flat = found
            .items
            .iter()
            .filter(|item| item.sides.len() == 1)
            .count();
        let bytes: usize = found.pictures.iter().map(Vec::len).sum();
        println!(
            "{} items, {flat} flat, {} pictures, {bytes} bytes, {:?}",
            found.items.len(),
            found.pictures.len(),
            start.elapsed()
        );
        let name = |id: &str| found.items.iter().find(|item| item.id == id);
        for id in [
            "oak_leaves",
            "diamond_sword",
            "grass_block",
            "crafting_table",
            "clock",
            "torch",
            "tnt",
        ] {
            println!("{id}: {:?}", name(id));
        }
    }
}
