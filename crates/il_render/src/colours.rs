//! The colour each side of a battle is drawn in (T4-044, TDD §10.1).
//!
//! A side takes its faction's `colour_primary`. Two sides that would be
//! hard to tell apart (two armies of one faction, or two factions of
//! nearly one colour) are separated: the later side takes its faction's
//! `colour_secondary`, and when that is taken too, the first colour of the
//! fixed palette, from its own index on, that stands apart from every
//! earlier side. Render-only:
//! nothing here is read by the simulation or counted in a hash.

use il_data::Registries;
use il_sim_battle::{BattleFrame, Weather};

/// The weather's tint over the field (SIM-WTH-003, T5-030): the terrain
/// and the sprites are mixed toward `colour` by `strength`; the ground
/// outside the map, the lines and the panels are not. Render-only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldTint {
    /// An sRGB colour, as `weather.json5` writes it.
    pub colour: [u8; 3],
    /// 0 none, 1 all.
    pub strength: f32,
}

impl Default for FieldTint {
    fn default() -> Self {
        Self::NONE
    }
}

impl FieldTint {
    /// No tint: every picture as it is without weather.
    pub const NONE: FieldTint = FieldTint {
        colour: [255, 255, 255],
        strength: 0.0,
    };

    /// The tint `regs` gives `weather`; none for a game without weather
    /// rules (it fights in clear weather only).
    pub fn of(weather: Weather, regs: &Registries) -> Self {
        let Some(rules) = regs.rules.weather.as_ref() else {
            return Self::NONE;
        };
        let tint = match weather {
            Weather::Clear => rules.clear.tint,
            Weather::Rain => rules.rain.tint,
            Weather::Fog => rules.fog.tint,
        };
        Self {
            colour: tint.color.0,
            strength: tint.strength.clamp(0.0, 1.0),
        }
    }

    /// The tint of the battle `view` shows: its setup's weather.
    pub fn of_battle(view: &BattleFrame, regs: &Registries) -> Self {
        view.setup()
            .map_or(Self::NONE, |setup| Self::of(setup.weather, regs))
    }

    /// What the shaders read: the colour as linear light, and the strength.
    pub fn uniform(&self) -> [f32; 4] {
        let linear = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let [r, g, b] = self.colour;
        [linear(r), linear(g), linear(b), self.strength]
    }
}

/// Two side colours stand apart from this distance (the sum of the
/// differences of red, green and blue, the measure of the asset lints).
pub const SIDES_APART: u32 = 100;

/// The fixed palette by side index: what a side without a faction is
/// drawn in, what the map editor outlines deployment zones in, and where a
/// side whose faction's two colours are both taken finds one.
pub fn side_tint(side: u8) -> [u8; 4] {
    match side {
        0 => [214, 66, 52, 255],
        1 => [64, 96, 214, 255],
        2 => [222, 190, 70, 255],
        3 => [80, 190, 120, 255],
        _ => [200, 200, 200, 255],
    }
}

fn distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).sum()
}

/// The colours of a battle's sides, by side index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SideColours {
    colours: Vec<[u8; 3]>,
}

impl SideColours {
    /// The fixed palette for every side: no battle, or one whose factions
    /// are unknown.
    pub fn palette() -> Self {
        Self::default()
    }

    /// From each side's faction colours, `[primary, secondary]`, in side
    /// order; `None` for a side whose faction the content does not hold.
    pub fn from_factions(sides: &[Option<[[u8; 3]; 2]>]) -> Self {
        let mut colours: Vec<[u8; 3]> = Vec::with_capacity(sides.len());
        for (i, side) in sides.iter().enumerate() {
            let apart = |c: &[u8; 3]| {
                colours
                    .iter()
                    .all(|taken| distance(*c, *taken) >= SIDES_APART)
            };
            let from_palette = || {
                let own = rgb(side_tint(i as u8));
                (0..=4u8)
                    .map(|k| rgb(side_tint((i as u8).wrapping_add(k) % 5)))
                    .find(|c| apart(c))
                    .unwrap_or(own)
            };
            let colour = match side {
                Some([primary, _]) if apart(primary) => *primary,
                Some([_, secondary]) if apart(secondary) => *secondary,
                _ => from_palette(),
            };
            colours.push(colour);
        }
        Self { colours }
    }

    /// The colours of the sides of `view`, from their factions in `regs`.
    pub fn of_battle(view: &BattleFrame, regs: &Registries) -> Self {
        let sides: Vec<Option<[[u8; 3]; 2]>> = view
            .sides()
            .iter()
            .map(|s| {
                regs.factions.lookup(&s.faction).map(|h| {
                    let f = regs.factions.get(h);
                    [f.colour_primary.0, f.colour_secondary.0]
                })
            })
            .collect();
        Self::from_factions(&sides)
    }

    /// The colour of `side`, opaque; a side this battle does not have
    /// takes the fixed palette's.
    pub fn of(&self, side: u8) -> [u8; 4] {
        match self.colours.get(usize::from(side)) {
            Some([r, g, b]) => [*r, *g, *b, 255],
            None => side_tint(side),
        }
    }

    /// How many sides have a colour of their own here.
    pub fn len(&self) -> usize {
        self.colours.len()
    }

    pub fn is_empty(&self) -> bool {
        self.colours.is_empty()
    }
}

fn rgb(c: [u8; 4]) -> [u8; 3] {
    [c[0], c[1], c[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROME: [[u8; 3]; 2] = [[0xb0, 0x3a, 0x2e], [0xe0, 0xc0, 0x60]];
    const PERSIA: [[u8; 3]; 2] = [[0xc9, 0xa2, 0x27], [0x5a, 0x2d, 0x82]];

    #[test]
    fn two_factions_take_their_primaries() {
        let c = SideColours::from_factions(&[Some(ROME), Some(PERSIA)]);
        assert_eq!(c.of(0), [0xb0, 0x3a, 0x2e, 255]);
        assert_eq!(c.of(1), [0xc9, 0xa2, 0x27, 255]);
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn two_armies_of_one_faction_are_told_apart() {
        let c = SideColours::from_factions(&[Some(ROME), Some(ROME)]);
        assert_eq!(c.of(0), [0xb0, 0x3a, 0x2e, 255]);
        assert_eq!(
            c.of(1),
            [0xe0, 0xc0, 0x60, 255],
            "the later takes the secondary"
        );
        // A third army of the same faction finds a colour in the palette
        // that stands apart from both.
        let c = SideColours::from_factions(&[Some(ROME), Some(ROME), Some(ROME)]);
        let third = rgb(c.of(2));
        assert!(distance(third, ROME[0]) >= SIDES_APART);
        assert!(distance(third, ROME[1]) >= SIDES_APART);
        // Its own palette colour is a gold too near the secondary: the
        // next that stands apart is the green.
        assert_eq!(c.of(2), side_tint(3));
    }

    #[test]
    fn a_near_identical_primary_gives_way() {
        // A faction a shade off Rome's red, with Persia's gold as its
        // secondary, after Rome and Persia: neither is free.
        let rival = [[0xb4, 0x40, 0x30], [0xc9, 0xa2, 0x27]];
        let c = SideColours::from_factions(&[Some(ROME), Some(PERSIA), Some(rival)]);
        let third = rgb(c.of(2));
        for taken in [ROME[0], PERSIA[0]] {
            assert!(distance(third, taken) >= SIDES_APART, "{third:?}");
        }
    }

    #[test]
    fn a_side_without_a_faction_takes_the_palette() {
        let c = SideColours::from_factions(&[None, Some(PERSIA)]);
        assert_eq!(c.of(0), side_tint(0));
        assert_eq!(c.of(1), [0xc9, 0xa2, 0x27, 255]);
        // Beyond the battle's sides, and with no battle at all.
        assert_eq!(c.of(7), side_tint(7));
        assert_eq!(SideColours::palette().of(1), side_tint(1));
        assert!(SideColours::palette().is_empty());
    }
}
