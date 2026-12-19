//! Diagnostic codes of the area `asset` (T4-040, Agent Interface Spec
//! §8.6): what `il_cli assets` reports about a sheet, a frame, a sample or
//! a recipe. `il_cli explain` knows them through `il_cli::codes::all`, and
//! the table of Modding SDK §3.6 lists them.
//!
//! [`STRUCTURAL`] are errors nothing waives: the engine would draw or play
//! the wrong thing. [`PERCEPTUAL`] are errors a source may waive with a
//! written reason (`lint_allow`), after which they are reported as notes.

use il_data::codes::Code;

il_data::codes! {
    // ------------------------------------------------------------ structural
    SHEET_MISSING = "asset.sheet_missing", "A sprite set whose sheet is not there",
        "The sprite set's `atlas` names a PNG under the game's `assets/` folder that does not exist or cannot be read as a PNG. The renderer would draw nothing for every unit that uses the set.",
        "Run `il_cli assets pack` (or `assets gen`) for the recipe that makes the sheet, or correct `atlas`. A made file is committed with its source.";
    SHEET_SIZE = "asset.sheet_size", "A sheet whose size does not fit its sprite set",
        "A sheet must be `columns × frame_w` pixels wide and `facings × frame_h` high, and a mask the size of its sheet. A grid given to `assets import` or `assets pack` must have that size too, and a single frame file must be exactly one frame.",
        "Correct `frame`, `anims` (the columns are the sum of the states' frames) or `frames.facings` in the recipe, or export the picture at the size the message names.";
    FACING_COUNT = "asset.facing_count", "A unit's sprite set that does not have eight facings",
        "A soldier turns through eight facings, one row of the sheet each, counter-clockwise from east: `e`, `ne`, `n`, `nw`, `w`, `sw`, `s`, `se`. A set a unit uses has another number of rows, so the renderer would pick the wrong picture for some headings.",
        "Give the sheet eight rows and the set `facings: 8`. One row is right only for the block sheet and for an emblem.";
    ANIM_MISSING = "asset.anim_missing", "A state that is absent or does not fit",
        "A set a unit uses must have `idle` and `walk`; every state's columns must lie inside the sheet; and a `frames` recipe must find exactly the frame files its `anims` name, no fewer and no more.",
        "Add the state to the recipe's `anims` and its frames to the folder, or remove the extra files. A frame file is `<state>_<facing>_<n>.png` with `n` counted from 0.";
    FRAME_EMPTY = "asset.frame_empty", "A frame with nothing in it",
        "A frame of a named state has no opaque pixel, so the soldier would vanish while that frame shows.",
        "Draw the frame, or lower the state's frame count in the recipe.";
    SAMPLE_FORMAT = "asset.sample_format", "A sample that is not in the engine's format",
        "The engine plays WAV files of 16-bit integer PCM, one channel, 22,050 Hz. The file is another format, or not a WAV at all. `assets import` converts 8, 24 and 32-bit integer PCM, any number of channels, and 44,100 Hz; it refuses float, compressed formats and other rates.",
        "Convert the file in the tool that made it (mono, 16-bit PCM, 22,050 Hz), or bring it in with `il_cli assets import <wav> --game <dir> --sound <name>`.";
    SAMPLE_MISSING = "asset.sample_missing", "A sample that content names and that is not there",
        "A sound set, a unit or a music set names a sample that is not under the game's `assets/` folder. The event, or the state of the music, would play nothing.",
        "Make the sample (`assets gen` for a recipe, `assets pack` for an imported file), or correct the path in the sound set, the unit or the music set.";
    RECIPE_INVALID = "asset.recipe_invalid", "A recipe the schema refuses",
        "A file under `assets_src/` is JSON5 but not a recipe: a required field is missing, a field is unknown, or a value is of the wrong type or outside its range (docs/schemas/sprite-recipe.schema.json, sound-recipe.schema.json).",
        "Correct the field the message names; `il_cli schema sprite-recipe` prints the schema.";

    // ------------------------------------------------------------ perceptual
    LOW_CONTRAST = "asset.low_contrast", "A soldier that is hard to see on a ground he can stand on",
        "Under one of the colours his side can take, fewer than half of the idle frame's opaque pixels stand apart from one of the game's ground colours (a zone's or the water's) by a colour distance of 100 or more. The distance of two colours is the sum of the differences of their red, green and blue.",
        "Give the figure a dark outline and lighter or darker clothing. Every pairing of a side colour and a ground that fails is a finding of its own, each naming its pairing, so one run lists all there is to correct. A faction's colours are content the simulation hashes, so change the sprite, not the colour.";
    SILHOUETTE_SMALL = "asset.silhouette_small", "A soldier too small to make out",
        "The idle frame's opaque box, scaled from the sheet's 30 pixels a metre to the zoom, is under 16 pixels tall or 6 wide at zoom 24, or under 6 tall or 2 wide at zoom 8; or the block sheet's frame is less than half opaque.",
        "Draw the figure larger in its frame. A standing man of 170 cm is 51 pixels tall at the sheet's scale.";
    FACINGS_ALIKE = "asset.facings_alike", "Two facings that look the same",
        "Two rows of the idle column differ in fewer than 5 % of the pixels either covers, so a soldier who turns does not seem to turn. A pixel differs when one frame is opaque there and the other is not, or when their colours are 48 or more apart.",
        "Draw each facing as seen from its side: the shield arm, the weapon and the face change place from row to row.";
    UNITS_ALIKE = "asset.units_alike", "Two units of one faction that look the same",
        "The south-east idle frames of two units of one faction's roster differ in fewer than 12 % of the pixels either covers (two units that share one sprite set differ in none), so a player cannot tell them apart on the field.",
        "Give each unit its own sprite set with a shape of its own: another shield, helmet or weapon reads at a distance, a colour alone does not.";
    FRAME_OVERFLOW = "asset.frame_overflow", "A figure cut by the edge of its frame",
        "An opaque pixel lies on the outermost row or column of a frame: the figure reaches the edge and was probably cut there.",
        "Make the frame larger, or the figure smaller, so that a clear pixel surrounds it. For a set a sprite recipe draws, the message gives the `frame` and the `origin` to write into the recipe: the recipe's own, grown just far enough to hold every frame. It also names the side of the frame that cuts the first such frame: a figure cut at the top or a side carries a weapon too long for its frame, one cut at the top and the bottom is too tall.";
    SAMPLE_CLIPPED = "asset.sample_clipped", "A sample flattened against the rail",
        "Three or more samples in a row are at full scale: the wave was louder than the format holds and its top was cut, which is heard as a crackle.",
        "Lower the level before the export, or the recipe's `peak`.";
    SAMPLE_QUIET = "asset.sample_quiet", "A sample lost beside the others",
        "The sample's peak is under 8,192, a quarter of full scale. Beside samples that use the range it would not be heard.",
        "Normalise the sample so that its peak is near 26,000 (the generators' default).";
    SAMPLE_LOUDNESS = "asset.sample_loudness", "A sample much quieter or louder than the others",
        "The root mean square over the 20 ms windows that are not silent is outside 1,000 to 16,384 of 32,768. Two samples with the same peak can still differ this much in how loud they are heard.",
        "Shorten the silence inside the sound or raise its body for a quiet one; lower a dense one.";
    SAMPLE_LENGTH = "asset.sample_length", "A sample too short to hear or too long to hold a voice",
        "The sample is under 30 ms, or over 4 s for a sound played once, or over 20 s for a loop, or over 120 s for a track of music. A long one-shot holds one of the mixer's voices for its whole length.",
        "Cut the sample, or make a long bed a loop (the sound set's `roar`).";
    SAMPLE_SILENCE = "asset.sample_silence", "A sample that starts late or ends in nothing",
        "A sound played once starts with more than 20 ms of silence, so it comes after the event it belongs to, or ends with more than 250 ms of it, holding a voice for nothing. Silence is under 1 % of full scale.",
        "Trim the start and the tail.";
    SAMPLE_DC = "asset.sample_dc", "A wave that does not rest on zero",
        "The mean of the samples is over 328 in magnitude, 1 % of full scale, which thumps where the sound starts and ends.",
        "Remove the DC offset in the tool that made the sample (a high-pass filter at a few hertz).";
    LOOP_CLICK = "asset.loop_click", "A loop that clicks each time it wraps",
        "The jump from the loop's last sample to its first is over eight times the mean jump between neighbouring samples, plus 64.",
        "Crossfade the loop's end into its start (a sound recipe's `loop_fade_ms`), or cut it at a zero crossing.";

    // --------------------------------------------------------------- waivers
    WAIVER_REFUSED = "asset.waiver_refused", "A waiver of something that cannot be waived",
        "`lint_allow` names a structural lint, which is never waived because the engine would draw or play the wrong thing, or a code that is no lint of `il_cli assets lint`.",
        "Remove the entry and fix what the lint reports. The perceptual lints are the ones a reason can waive.";
    WAIVER_UNUSED = "asset.waiver_unused", "A waiver nothing needed",
        "`lint_allow` names a lint that did not fail for what this source makes.",
        "Remove the entry, so that the waivers that remain are the ones that matter.";
    SAMPLE_UNUSED = "asset.sample_unused", "A sample nothing plays",
        "A file under `assets/sounds/` that no sound set and no unit names, or a file under `assets/music/` that no music set names.",
        "Name it in a sound set or a music set, or delete it and its source.";
}

/// The lints nothing waives.
pub const STRUCTURAL: [Code; 8] = [
    SHEET_MISSING,
    SHEET_SIZE,
    FACING_COUNT,
    ANIM_MISSING,
    FRAME_EMPTY,
    SAMPLE_FORMAT,
    SAMPLE_MISSING,
    RECIPE_INVALID,
];

/// The lints a source may waive with a written reason.
pub const PERCEPTUAL: [Code; 12] = [
    LOW_CONTRAST,
    SILHOUETTE_SMALL,
    FACINGS_ALIKE,
    UNITS_ALIKE,
    FRAME_OVERFLOW,
    SAMPLE_CLIPPED,
    SAMPLE_QUIET,
    SAMPLE_LOUDNESS,
    SAMPLE_LENGTH,
    SAMPLE_SILENCE,
    SAMPLE_DC,
    LOOP_CLICK,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_structural_perceptual_or_about_the_lints_themselves() {
        let mut listed: Vec<&str> = STRUCTURAL
            .iter()
            .chain(PERCEPTUAL.iter())
            .map(|c| c.as_str())
            .collect();
        listed.extend([WAIVER_REFUSED, WAIVER_UNUSED, SAMPLE_UNUSED].map(|c| c.as_str()));
        listed.sort_unstable();
        let mut all: Vec<&str> = ALL.iter().map(|i| i.code.as_str()).collect();
        all.sort_unstable();
        assert_eq!(listed, all);
        assert!(all.iter().all(|c| il_data::codes::is_well_formed(c)));
    }
}
