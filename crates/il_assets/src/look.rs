//! What a drawn sprite recipe describes (T4-041, Agent Interface Spec
//! §8.2, `sprite-recipe.schema.json`): a figure's layers, a mount, a
//! vehicle, the block, an emblem, the icon, and the colours they name.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::paint::Paint;
use crate::raster::Rgb;

/// The line around a figure when a recipe names none.
pub const OUTLINE: Rgb = [0x1a, 0x14, 0x10];
/// A shaft, a grip or a wheel whose colour is left out.
pub const DARK_WOOD: Rgb = [0x5a, 0x3e, 0x24];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Build {
    Slim,
    #[default]
    Medium,
    Heavy,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Body {
    pub skin: String,
    pub hair: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Clothing {
    pub tunic: String,
    pub legs: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArmourKind {
    Linen,
    Mail,
    Scale,
    Plate,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Armour {
    pub kind: ArmourKind,
    pub colour: String,
    pub greaves: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelmetShape {
    Cap,
    Conical,
    Crested,
    Plumed,
    Hood,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Helmet {
    pub shape: HelmetShape,
    pub colour: String,
    pub crest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShieldShape {
    Round,
    Oval,
    Scutum,
    Crescent,
    Kite,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Shield {
    pub shape: ShieldShape,
    pub colour: String,
    pub rim: Option<String>,
    pub boss: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeaponKind {
    Sword,
    Spear,
    Pike,
    Javelin,
    Axe,
    Club,
    Bow,
    Sling,
    Lance,
}

impl WeaponKind {
    /// The length in centimetres of a weapon whose recipe gives none.
    pub fn length_cm(self) -> u32 {
        match self {
            Self::Sword | Self::Club => 70,
            Self::Spear => 220,
            Self::Pike => 500,
            Self::Javelin => 140,
            Self::Axe => 80,
            Self::Bow => 120,
            Self::Sling => 60,
            Self::Lance => 300,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Weapon {
    pub kind: WeaponKind,
    pub length_cm: Option<u32>,
    pub colour: String,
    pub shaft: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Cloak {
    pub colour: String,
}

fn height() -> u32 {
    170
}

/// A person, drawn from layers; every layer but the body may be absent.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Figure {
    #[serde(default = "height")]
    pub height_cm: u32,
    #[serde(default)]
    pub build: Build,
    pub body: Body,
    pub clothing: Option<Clothing>,
    pub armour: Option<Armour>,
    pub helmet: Option<Helmet>,
    pub shield: Option<Shield>,
    pub weapon: Option<Weapon>,
    pub cloak: Option<Cloak>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountKind {
    Horse,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Mount {
    pub kind: MountKind,
    pub coat: String,
    pub mane: Option<String>,
    pub trappings: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Team {
    pub count: u32,
    pub mount: Mount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleKind {
    Chariot,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Vehicle {
    pub kind: VehicleKind,
    pub body: String,
    pub trim: Option<String>,
    pub wheels: Option<String>,
    pub team: Team,
    pub crew: Vec<Figure>,
}

fn block_body() -> String {
    "#c8c8c8".to_string()
}
fn block_band() -> String {
    "#f0f0f0".to_string()
}
fn block_edge() -> String {
    "#1c1c1c".to_string()
}

/// The far tier's block: an edge, a flat body and a lighter band along the
/// rows the renderer maps to the regiment's front.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Blocks {
    #[serde(default = "block_body")]
    pub body: String,
    #[serde(default = "block_band")]
    pub band: String,
    #[serde(default = "block_edge")]
    pub edge: String,
}

impl Default for Blocks {
    fn default() -> Self {
        Self {
            body: block_body(),
            band: block_band(),
            edge: block_edge(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldShape {
    Disc,
    Shield,
    Banner,
    Square,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Field {
    pub shape: FieldShape,
    pub colour: String,
    pub rim: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    Disc,
    Ring,
    Star,
    Cross,
    Chevron,
    Bars,
    Crescent,
    Wreath,
    Sun,
    Tower,
}

fn sixty() -> u32 {
    60
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Charge {
    pub device: Device,
    pub colour: String,
    #[serde(default = "sixty")]
    pub size_pct: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Emblem {
    pub field: Field,
    pub charges: Vec<Charge>,
}

fn icon_size() -> u32 {
    48
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Icon {
    #[serde(default = "icon_size")]
    pub size: u32,
}

/// `outline`: a colour, or `false` for none.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Outline {
    Off(bool),
    Colour(String),
}

/// `#rrggbb` as a colour.
pub fn hex(text: &str) -> Option<Rgb> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// The named colours of a recipe.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Palette(pub BTreeMap<String, Rgb>);

impl Palette {
    /// A recipe's `palette`: `None` when a value is no `#rrggbb` (the
    /// schema refuses that first).
    pub fn of(named: &BTreeMap<String, String>) -> Option<Self> {
        named
            .iter()
            .map(|(name, colour)| Some((name.clone(), hex(colour)?)))
            .collect::<Option<_>>()
            .map(Self)
    }

    /// What a colour of the recipe is: the side's (`team`), a hex value
    /// or a name of the palette. `None` for a name the palette lacks.
    pub fn find(&self, colour: &str) -> Option<Paint> {
        if colour == "team" {
            return Some(Paint::TEAM);
        }
        hex(colour)
            .or_else(|| self.0.get(colour).copied())
            .map(Paint::of)
    }

    /// As [`find`](Self::find), for a recipe that was read (its colours
    /// are known then); a loud magenta otherwise.
    pub fn paint(&self, colour: &str) -> Paint {
        self.find(colour).unwrap_or(Paint::of([255, 0, 255]))
    }

    /// An optional colour, or `default`.
    pub fn or(&self, colour: &Option<String>, default: Paint) -> Paint {
        colour.as_ref().map_or(default, |c| self.paint(c))
    }
}

/// The keys under which a recipe holds a colour.
const COLOUR_KEYS: [&str; 17] = [
    "skin",
    "hair",
    "tunic",
    "legs",
    "colour",
    "greaves",
    "crest",
    "rim",
    "boss",
    "shaft",
    "coat",
    "mane",
    "trappings",
    "trim",
    "wheels",
    "outline",
    "body",
];

/// Every colour a recipe names that is neither `team`, a hex value nor a
/// name of its palette, with where it stands.
pub fn unknown_colours(value: &Value, palette: &Palette) -> Vec<String> {
    fn walk(value: &Value, path: &str, palette: &Palette, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, v) in map {
                    let at = format!("{path}/{key}");
                    match v {
                        Value::String(s)
                            if COLOUR_KEYS.contains(&key.as_str()) && palette.find(s).is_none() =>
                        {
                            out.push(format!("{at}: no colour `{s}` in the palette"));
                        }
                        _ => walk(v, &at, palette, out),
                    }
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter().enumerate() {
                    walk(v, &format!("{path}/{i}"), palette, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for key in ["figure", "rider", "mount", "vehicle", "blocks", "emblem"] {
        if let Some(v) = value.get(key) {
            walk(v, &format!("/{key}"), palette, &mut out);
        }
    }
    if let Some(Value::String(s)) = value.get("outline")
        && palette.find(s).is_none()
    {
        out.push(format!("/outline: no colour `{s}` in the palette"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_the_sides_a_hex_or_a_name() {
        let palette = Palette::of(&BTreeMap::from([(
            "bronze".to_string(),
            "#b08d3e".to_string(),
        )]))
        .unwrap();
        assert_eq!(palette.find("team"), Some(Paint::TEAM));
        assert_eq!(palette.find("#102030"), Some(Paint::of([16, 32, 48])));
        assert_eq!(palette.find("bronze"), Some(Paint::of([0xb0, 0x8d, 0x3e])));
        assert_eq!(palette.find("gold"), None);
        assert_eq!(hex("#12345"), None);
        assert_eq!(hex("123456"), None);
        let recipe = serde_json::json!({
            "outline": "ink",
            "figure": { "body": { "skin": "bronze" }, "helmet": { "shape": "cap", "colour": "gold" } },
            "vehicle": { "body": "team", "crew": [{ "body": { "skin": "pink" } }] },
        });
        assert_eq!(
            unknown_colours(&recipe, &palette),
            [
                "/figure/helmet/colour: no colour `gold` in the palette",
                "/vehicle/crew/0/body/skin: no colour `pink` in the palette",
                "/outline: no colour `ink` in the palette",
            ]
        );
    }
}
