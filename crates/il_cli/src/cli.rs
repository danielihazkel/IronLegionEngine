//! The command line of `il_cli` (T4-010): the clap types, and the one exit
//! path every subcommand goes through. `main` is a single call to
//! [`main_from`], which lets a test drive whole command lines in-process and
//! walk the subcommands.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};
use serde_json::json;

use crate::RunOptions;
use crate::codes;
use crate::output::{
    CliError, DiagnosticOut, Envelope, ExitClass, Outcome, classify, display_path, hash_text,
    mod_roots,
};

#[derive(Parser)]
#[command(name = "il_cli", version, about = "Iron Legion headless tools")]
struct Cli {
    /// Print one JSON document on standard output, the envelope of the
    /// output contract (docs/10-agent-interface-spec.md §5.1); the text a
    /// person reads goes to standard error instead.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a scenario for N ticks and print `tick,hash` lines.
    Run(RunArgs),
    /// Time every schedule stage on a generated move/reform battle (T1-080).
    Bench(BenchArgs),
    /// Regenerate the placeholder sprite sheets and frame tables (T1-051).
    Genart(GenartArgs),
    /// Regenerate the Phase 1 test map and its heightmap (T1-030).
    Genmap(GenmapArgs),
    /// Generate a test campaign as a mod over a game: powers copied from
    /// its factions, a campaign map script and the map it makes (T5-012).
    Gencampaign(GencampaignArgs),
    /// Regenerate a game's battle sounds from its sound recipes (T2-100;
    /// since T4-042 what `assets gen` does for the recipes under
    /// `assets_src/sounds/`, every file written).
    Gensound(GensoundArgs),
    /// Load the given mod roots and print every diagnostic; exit 1 on errors.
    Validate(ValidateArgs),
    /// Run the scenario outcome bands over many seeds and print the table (T2-110).
    Bands(BandsArgs),
    /// Run a scenario headless to its end and print the BattleResult as JSON (T2-071).
    Autoresolve(AutoresolveArgs),
    /// Print a replay's header, or re-simulate it and compare every hash (T2-101).
    Replay(ReplayArgs),
    /// Print what a diagnostic code means and how to fix it (T4-010).
    Explain(ExplainArgs),
    /// Play a battle over JSON Lines: a request per line on standard input,
    /// a response per line on standard output (T4-020).
    Play(PlayArgs),
    /// Write what is inside a battle at chosen ticks: the debug observation
    /// of the play protocol, the events, a regiment's time series (T4-013).
    Inspect(InspectArgs),
    /// Draw a schematic picture of a battle from above, without a GPU: a
    /// PNG and a sidecar that says where each regiment is (T4-013).
    Plot(PlotArgs),
    /// Run a scenario over many seeds and every combination of content and
    /// rules overrides; one row of outcome statistics per combination
    /// (T4-023).
    Sweep(SweepArgs),
    /// Say what the engine has: content kinds, loaded items, rule tunables,
    /// Commands, AI inputs, diagnostics (T4-011).
    Describe(DescribeArgs),
    /// Print a JSON Schema of `docs/schemas/` (T4-011).
    Schema(SchemaArgs),
    /// Make, check and draw battle maps without the editor's window: a map
    /// script applied, the editor's diagnostics, a picture (T4-043).
    Map(MapArgs),
    /// The campaign's tools. `campaign map` makes, checks and draws a
    /// campaign map from a script of the land and a site for each
    /// province (T5-013).
    Campaign(CampaignArgs),
    /// Bring in, pack, check and show what a game is seen and heard
    /// through: frames and samples into `assets_src/`, sheets and sprite
    /// sets out of it, the lints, contact sheets (T4-040).
    Assets(AssetsArgs),
    /// Make something new from the engine's templates: `new game <id>`
    /// scaffolds a game folder that validates, fights and draws at once
    /// (T4-012).
    New(NewArgs),
    /// Hold a game to its `accept.json5`: validation, the asset lints,
    /// every scenario's determinism, the outcome bands, the result
    /// reconciliation, the strings, the captures and the manifest's
    /// minimums; a report with one row a check (T4-050).
    Accept(AcceptArgs),
    /// Is the engine still whole? The formatter, clippy with warnings
    /// denied, the dependency rules, the docs rule, the tests, the
    /// flagship's hash goldens, a smoke run of its bands, its quick
    /// acceptance and the bench comparison, each step to its end; what
    /// every CI job runs (T4-051). Run it from the workspace root.
    Guard(GuardArgs),
}

#[derive(Args)]
struct GuardArgs {
    /// The run between edits: the formatter, clippy on the crates whose
    /// files changed, the dependency and docs rules, and the idle battle's
    /// first thousand ticks against its golden.
    #[arg(long)]
    quick: bool,
    /// Run only this step (may repeat): fmt, clippy, dep_rules, docs_rule,
    /// tests, hash_goldens, bands_smoke, accept_quick, bench.
    #[arg(long, value_name = "STEP")]
    only: Vec<String>,
    /// Leave this step out (may repeat).
    #[arg(long, value_name = "STEP")]
    skip: Vec<String>,
    /// The packages looked at: full (the workspace), headless (what builds
    /// with no GPU, window, UI or audio crate) or graphics (the rest, on
    /// the software adapter).
    #[arg(long, value_name = "NAME", default_value = "full")]
    profile: String,
    /// Record the hash goldens instead of comparing with them;
    /// the value is the reason the simulation's results changed.
    #[arg(long, value_name = "REASON")]
    bless_hashes: Option<String>,
    /// The commit the docs rule compares with, instead of the merge base
    /// with `origin/main`.
    #[arg(long, value_name = "COMMIT")]
    base: Option<String>,
}

#[derive(Args)]
struct AcceptArgs {
    /// The game folder: `mod.json5`, `accept.json5` and the content.
    game: PathBuf,
    /// The run between edits: every scenario for 200 ticks, one seed a
    /// band file with no assertion evaluated, the first capture and the
    /// first application script only.
    #[arg(long)]
    quick: bool,
    /// A brief's manifest: the game's own minimums must reach its (may
    /// repeat: a game with two briefs is held to both).
    #[arg(long, value_name = "FILE")]
    brief_manifest: Vec<PathBuf>,
    /// Where the machine has no graphics adapter, record the checks that
    /// draw (captures, app_scripts) as skipped instead of exiting 3.
    #[arg(long)]
    allow_no_adapter: bool,
    /// Run only this check (may repeat); the report is marked partial.
    #[arg(long, value_name = "CHECK")]
    only: Vec<String>,
    /// Leave this check out (may repeat); the report is marked partial.
    #[arg(long, value_name = "CHECK")]
    skip: Vec<String>,
    /// The report folder instead of `target/accept/<game id>`.
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    /// The `il_app` that draws the captures, instead of the one beside
    /// this program (which is built when it is not there).
    #[arg(long, value_name = "FILE")]
    app: Option<PathBuf>,
    /// The adapter the captures are drawn on: auto, gpu or software.
    #[arg(long, value_name = "KIND")]
    adapter: Option<String>,
    /// Files and seeds run side by side; every core when left out.
    #[arg(long)]
    jobs: Option<usize>,
}

#[derive(Args)]
struct NewArgs {
    #[command(subcommand)]
    what: NewWhat,
}

#[derive(Subcommand)]
enum NewWhat {
    /// Scaffold `games/<id>/`: a manifest, two factions with a spearman, an
    /// archer and a captain each, the rules, zones and formations a battle
    /// needs, sprite and sound recipes with what they make, a map from a
    /// map script, a scenario, an outcome band, the capture list, the
    /// acceptance manifest and the documents.
    Game(NewGameArgs),
    /// Add a campaign to a game that has none, between two of its
    /// factions: the campaign, diplomacy and weather rules, a faction for
    /// the provinces nobody starts with, an AI profile that plays a
    /// campaign for each power, technologies and buildings, a map of six
    /// provinces from a campaign map script, a piece of music, a campaign
    /// band, a play session, an application script, a capture and the
    /// manifest's `campaigns`.
    Campaign(NewCampaignArgs),
}

#[derive(Args)]
struct NewCampaignArgs {
    /// The game's folder, as `new game` wrote it: `games/<id>`.
    game: PathBuf,
    /// The two powers of the campaign, by Content ID or by the part after
    /// the namespace; not needed for a game with exactly two factions.
    #[arg(long, value_name = "A,B", value_delimiter = ',')]
    factions: Vec<String>,
}

#[derive(Args)]
struct NewGameArgs {
    /// The game's id: lower-case letters, digits and underscores.
    id: String,
    /// The namespace of the game's content ids; the id when left out.
    #[arg(long, value_name = "N")]
    namespace: Option<String>,
    /// The folder to write instead of `games/<id>`; it must not exist.
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    /// Leave out the two placeholder factions and what names them (their
    /// units and sprites, the map, the scenario, the band, the play
    /// session, the application script): the rules, the terrain, the
    /// formations, the sounds and the manifest only.
    #[arg(long)]
    bare: bool,
}

#[derive(Args)]
struct AssetsArgs {
    #[command(subcommand)]
    what: AssetsWhat,
}

#[derive(Subcommand)]
enum AssetsWhat {
    /// Render the recipes that describe what to synthesise: a sound
    /// recipe into its samples, a music recipe into its loop, a drawn
    /// sprite recipe into its sheet.
    Gen(AssetsGenArgs),
    /// Bring frames, a sample or a piece of music made in another tool
    /// into the game's `assets_src/`, in the layout `assets pack` reads.
    Import(AssetsImportArgs),
    /// Pack the `frames` recipes into sheets and sprite sets and copy the
    /// imported samples and music into `assets/`.
    Pack(AssetsPackArgs),
    /// Check every sheet and sample the game's content names; each
    /// finding is a diagnostic, and an error exits 1.
    Lint(AssetsLintArgs),
    /// Write contact sheets to look at: a unit's states and facings, a
    /// faction's roster on every ground, each with a sidecar.
    Sheet(AssetsSheetArgs),
}

/// `WxH` or `X,Y`: two whole numbers.
fn pair(text: &str) -> Result<[u32; 2], String> {
    let parts: Vec<&str> = text.split(['x', ',']).collect();
    match parts.as_slice() {
        [a, b] => match (a.trim().parse(), b.trim().parse()) {
            (Ok(a), Ok(b)) => Ok([a, b]),
            _ => Err(format!("`{text}` is not two whole numbers")),
        },
        _ => Err(format!(
            "`{text}` is not two whole numbers, as in `64x64` or `32,52`"
        )),
    }
}

#[derive(Args)]
struct AssetsImportArgs {
    /// What to bring in: one PNG laid out as the sheet is, a folder of
    /// frame files (`<state>_<facing>_<n>.png`), or a WAV file.
    source: PathBuf,
    /// The game folder; the files go under its `assets_src/`.
    #[arg(long, value_name = "DIR")]
    game: PathBuf,
    /// Import frames for the sprite set with this Content ID.
    #[arg(
        long,
        value_name = "SET ID",
        conflicts_with_all = ["sound", "music"],
        required_unless_present_any = ["sound", "music"]
    )]
    sprites: Option<String>,
    /// Import a sample under this name (`assets_src/sounds/<name>.wav`).
    #[arg(long, value_name = "NAME", conflicts_with = "music")]
    sound: Option<String>,
    /// Import a piece of music under this name
    /// (`assets_src/music/<name>.wav`), for a music set to name.
    #[arg(long, value_name = "NAME")]
    music: Option<String>,
    /// The size of one frame in pixels, `WxH`.
    #[arg(long, value_name = "WxH", value_parser = pair, required_unless_present_any = ["sound", "music"])]
    frame: Option<[u32; 2]>,
    /// The pixel of a frame that sits on the soldier's ground position.
    #[arg(long, value_name = "X,Y", value_parser = pair, required_unless_present_any = ["sound", "music"])]
    origin: Option<[u32; 2]>,
    /// The states and their frames, with the frames per second after `@`
    /// (1 when left out): `idle:1,walk:4@8`.
    #[arg(long, value_name = "STATES", required_unless_present_any = ["sound", "music"])]
    anims: Option<String>,
    /// Rows of the sheet: 8 for anything that turns, 1 for a block or an emblem.
    #[arg(long, default_value_t = 8)]
    facings: u32,
    /// The recipe's file name; the set id's item without `sprites_` when
    /// left out.
    #[arg(long)]
    name: Option<String>,
    /// Where the sheet is written under `assets/`; `sprites/<name>.png`
    /// when left out.
    #[arg(long, value_name = "PNG PATH")]
    atlas: Option<String>,
    /// Import over a recipe that is already there.
    #[arg(long)]
    replace: bool,
}

#[derive(Args)]
struct AssetsGenArgs {
    /// The game folder.
    game: PathBuf,
    /// Generate this recipe only, by its file name without `.json5` (may
    /// repeat).
    #[arg(long, value_name = "NAME")]
    only: Vec<String>,
    /// Delete the files a recipe that is gone, or changed, had made: those
    /// on the record `assets_src/made.json`, and no other.
    #[arg(long)]
    prune: bool,
}

#[derive(Args)]
struct AssetsPackArgs {
    /// The game folder.
    game: PathBuf,
}

#[derive(Args)]
struct AssetsLintArgs {
    /// The game folder: its content is loaded and its `assets/` checked.
    game: PathBuf,
    /// Extra mod roots whose content is loaded after the game's, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
    /// Exit 1 on warnings too.
    #[arg(long)]
    deny_warnings: bool,
}

#[derive(Args)]
struct AssetsSheetArgs {
    /// The game folder.
    game: PathBuf,
    /// A unit to draw the sheet of, one cell per state and facing (may repeat).
    #[arg(long = "unit", value_name = "UNIT ID")]
    units: Vec<String>,
    /// A faction to draw the roster of, on every ground of the game (may repeat).
    #[arg(long = "faction", value_name = "FACTION ID")]
    factions: Vec<String>,
    /// The ground a unit's sheet is drawn over: a zone id, or `water`.
    /// The game's open ground when left out.
    #[arg(long, value_name = "ZONE ID")]
    ground: Option<String>,
    /// The folder the pictures and their sidecars are written into.
    #[arg(long, value_name = "DIR")]
    out: PathBuf,
    /// Extra mod roots whose content is loaded after the game's, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
}

#[derive(Args)]
struct MapArgs {
    #[command(subcommand)]
    what: MapWhat,
}

#[derive(Args)]
struct CampaignArgs {
    #[command(subcommand)]
    what: CampaignWhat,
}

#[derive(Subcommand)]
enum CampaignWhat {
    /// Make, check and draw a campaign map without a window: provinces
    /// cut from the land by their sites, the loader's checks, a picture.
    Map(CampaignMapArgs),
    /// Play a campaign with the engine as every faction and print a
    /// `turn,hash` line after each turn: the campaign's determinism
    /// harness, as `run` is a battle's.
    Run(CampaignRunArgs),
    /// Run a game's campaign bands: campaigns the engine plays alone over
    /// many seeds, and what must hold in them (the campaign's `bands`).
    Bands(CampaignBandsArgs),
}

#[derive(Args)]
struct CampaignBandsArgs {
    /// Folder of campaign band files or one file. Left out: the content
    /// root's `campaign_bands`.
    dir: Option<PathBuf>,
    /// Override every file's seed count.
    #[arg(long)]
    seeds: Option<u32>,
    /// Stop every seed at this turn at the latest (smoke runs); a clause
    /// about a later turn is skipped.
    #[arg(long)]
    turns: Option<u32>,
    /// Seeds run in parallel on this many threads.
    #[arg(long, default_value_t = 4)]
    jobs: usize,
    /// Write the report as JSON to this file.
    #[arg(long, value_name = "PATH")]
    report: Option<PathBuf>,
    #[command(flatten)]
    content: ContentArgs,
}

impl CampaignBandsArgs {
    /// The folder of campaign band files: the one named, else the content
    /// root's own.
    fn dir(&self) -> PathBuf {
        self.dir.clone().unwrap_or_else(|| {
            self.content
                .content_root
                .join(crate::campaign_bands::FOLDER)
        })
    }
}

#[derive(Args)]
struct CampaignRunArgs {
    /// The Content ID of a campaign map of the content (`rome:mediterranean`).
    map: String,
    /// The turn to play to.
    #[arg(long)]
    turns: u32,
    /// Print a hash line every K turns (0 = never).
    #[arg(long, default_value_t = 1)]
    hash_every: u32,
    /// The campaign's seed.
    #[arg(long, default_value_t = 1, conflicts_with = "restore_from")]
    seed: u64,
    /// Write a snapshot when the campaign stands at this turn, and go on.
    #[arg(long)]
    snapshot_at: Option<u32>,
    /// Where `--snapshot-at` writes [default: target/campaign/snapshot.bin].
    #[arg(long, requires = "snapshot_at")]
    snapshot_out: Option<PathBuf>,
    /// Start from a snapshot written by --snapshot-at, with its seed.
    #[arg(long)]
    restore_from: Option<PathBuf>,
    /// Write the hash lines to this file instead of stdout.
    #[arg(long)]
    hash_log: Option<PathBuf>,
    /// Write what each faction has at each turn to this file as JSON
    /// Lines: a row a faction a turn.
    #[arg(long)]
    table: Option<PathBuf>,
    /// Play a campaign recording (what `play`'s `record { campaign }`
    /// wrote): its seed, its played factions, and its commands each in
    /// its turn; the engine ends a turn the recording says no more of.
    #[arg(long, conflicts_with_all = ["restore_from", "seed"])]
    commands: Option<PathBuf>,
    /// Measure each turn: a `# turn_ms turn=T ms=M` line a turn on
    /// standard error, and the mean, the 95th percentile and the longest
    /// after the hash lines. The times are this machine's and this
    /// run's; the hashes are not touched by them.
    #[arg(long)]
    time: bool,
    /// A threshold the turns' times must hold (repeatable):
    /// `turn_ms.max <= 5000`, `turn_ms.p95 < 200`, `turn_ms.mean <= 50`.
    /// One that fails ends the command with exit code 1.
    #[arg(long = "assert", value_name = "EXPR")]
    asserts: Vec<String>,
    #[command(flatten)]
    content: ContentArgs,
}

#[derive(Args)]
struct CampaignMapArgs {
    #[command(subcommand)]
    what: CampaignMapWhat,
}

#[derive(Subcommand)]
enum CampaignMapWhat {
    /// Build the map a campaign map script describes and write it into a
    /// game folder as `content/campaign/<item>.json5`.
    Apply(CampaignMapApplyArgs),
    /// Print what the geometry and the loader's checks find in the map a
    /// script makes, or in a campaign map of the content; nothing is
    /// written.
    Check(CampaignMapCheckArgs),
    /// Draw a campaign map from above without a GPU: the provinces in
    /// their starting owners' colours, the edges by kind, the settlements,
    /// with a sidecar that lists each province.
    Plot(CampaignMapPlotArgs),
}

#[derive(Args)]
struct CampaignMapApplyArgs {
    /// The campaign map script (`maps_src/campaign/<name>.json5`).
    script: PathBuf,
    /// The game folder the map is written into:
    /// `content/campaign/<item>.json5` under it.
    #[arg(long, value_name = "GAME DIR")]
    out: PathBuf,
    /// Delete the map a script that is gone, or that now makes another
    /// map, had made: those on the record `maps_src/campaign/made.json`,
    /// and no other.
    #[arg(long)]
    prune: bool,
    #[command(flatten)]
    content: ContentArgs,
}

#[derive(Args)]
struct CampaignMapCheckArgs {
    /// A campaign map script file, or the Content ID of a campaign map of
    /// the content.
    map: String,
    /// Exit 1 on warnings too.
    #[arg(long)]
    deny_warnings: bool,
    #[command(flatten)]
    content: ContentArgs,
}

#[derive(Args)]
struct CampaignMapPlotArgs {
    /// A campaign map script file, or the Content ID of a campaign map of
    /// the content.
    map: String,
    /// The PNG to write; the sidecar is the same path ending `.json`.
    #[arg(long, value_name = "FILE")]
    out: PathBuf,
    /// The picture's width in pixels (64 to 4096); its height follows the map.
    #[arg(long, default_value_t = 1024)]
    width: u32,
    #[command(flatten)]
    content: ContentArgs,
}

#[derive(Subcommand)]
enum MapWhat {
    /// Apply a map script and save the map it makes into a mod folder, as
    /// the editor's Save does.
    Apply(MapApplyArgs),
    /// Print the editor's diagnostics for the map a script makes, or for a
    /// map of the content; nothing is saved.
    Check(MapCheckArgs),
    /// Draw a map from above without a GPU: the ground, the deployment
    /// zones, the reinforcement edges and the nav preview, with a sidecar
    /// that says where each is.
    Plot(MapPlotArgs),
}

#[derive(Args)]
struct MapApplyArgs {
    /// The map script (`maps_src/<name>.json5`).
    script: PathBuf,
    /// The mod folder the map is saved into: `content/maps/<item>.json5`
    /// and `assets/maps/<item>.hgt` under it.
    #[arg(long, value_name = "MOD DIR")]
    out: PathBuf,
    /// Delete the files a script that is gone, or that now makes another
    /// map, had made: those on the record `maps_src/made.json`, and no
    /// other.
    #[arg(long)]
    prune: bool,
    #[command(flatten)]
    content: ContentArgs,
}

#[derive(Args)]
struct MapCheckArgs {
    /// A map script file, or the Content ID of a map of the content.
    map: String,
    /// The mod folder the map would be saved into: adds the check of the
    /// map's namespace against that mod's.
    #[arg(long, value_name = "MOD DIR")]
    target: Option<PathBuf>,
    /// Exit 1 on warnings too.
    #[arg(long)]
    deny_warnings: bool,
    #[command(flatten)]
    content: ContentArgs,
}

#[derive(Args)]
struct MapPlotArgs {
    /// A map script file, or the Content ID of a map of the content.
    map: String,
    /// The PNG to write; the sidecar is the same path ending `.json`.
    #[arg(long, value_name = "FILE")]
    out: PathBuf,
    /// The picture's width in pixels (64 to 4096); its height follows the map.
    #[arg(long, default_value_t = 1024)]
    width: u32,
    #[command(flatten)]
    content: ContentArgs,
}

#[derive(Args)]
struct DescribeArgs {
    #[command(subcommand)]
    what: DescribeWhat,
}

#[derive(Subcommand)]
enum DescribeWhat {
    /// Every content kind: where its files go, its schema, its section of
    /// the Modding SDK Spec.
    Kinds,
    /// The loaded items of one kind, each merged over every mod.
    Registry(DescribeRegistryArgs),
    /// Every tunable of the rules files: its value, the game's own value,
    /// its unit and the simulation rules that read it.
    Rules(ContentArgs),
    /// Every Command: its fields, the phases that take it, why it is
    /// rejected, an example.
    Commands,
    /// Every input an AI consideration can read.
    AiInputs,
    /// Every diagnostic code with its explanation and fix.
    Diagnostics,
    /// What every game inherits from the engine: the interface's strings
    /// (`il.*`) and the default key bindings.
    Interface,
}

#[derive(Args)]
struct DescribeRegistryArgs {
    /// The kind's folder under `content/`: units, formations, maps,
    /// ai/profiles, … (`describe kinds` lists them).
    #[arg(long)]
    kind: String,
    /// One item only, by its Content ID.
    #[arg(long)]
    id: Option<String>,
    #[command(flatten)]
    content: ContentArgs,
}

#[derive(Args)]
struct ContentArgs {
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod roots loaded after the game, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
}

#[derive(Args)]
struct SchemaArgs {
    /// The schema's name (`unit-type`, `scenario`, `cli-output`), or the
    /// kind it describes (`units`, `rules/combat`).
    #[arg(required_unless_present = "list")]
    name: Option<String>,
    /// Print every schema's name and title instead.
    #[arg(long, conflicts_with = "name")]
    list: bool,
}

#[derive(Args)]
struct SweepArgs {
    /// A scenario file, or a band file (its seeds, tick limit, mods and
    /// harness are used; its assertions are not evaluated), or a campaign
    /// band file (its campaign, seeds, turns and mods; a row says how many
    /// of its clauses held).
    scenario: PathBuf,
    /// Seeds per combination (default: the band file's count, or 10).
    #[arg(long)]
    seeds: Option<u32>,
    /// The first seed (default: the band file's, or the scenario's own).
    #[arg(long, value_name = "SEED")]
    seed_base: Option<u64>,
    /// A field and the values to try: `rome:hastati.speed_walk=1.4,1.6` for
    /// a content item, `rules.combat.projectile_cap=0,100` for a rules
    /// file. Repeatable; every combination is run.
    #[arg(long = "set", value_name = "FIELD=V1,V2")]
    sets: Vec<String>,
    /// Seeds run in parallel on this many OS threads.
    #[arg(long, default_value_t = 1)]
    jobs: usize,
    /// Stop every seed here at the latest.
    #[arg(long)]
    max_ticks: Option<u32>,
    /// Stop every seed of a campaign band file at this turn at the latest.
    #[arg(long)]
    turns: Option<u32>,
    /// Keep the generated overlay mods in this folder.
    #[arg(long, value_name = "DIR")]
    keep: Option<PathBuf>,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod roots loaded after the game, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
}

#[derive(Args)]
struct InspectArgs {
    /// Scenario file: a BattleSetup plus optional scripted commands.
    scenario: PathBuf,
    /// The last tick looked at; a battle that ends first is observed where
    /// it ended.
    #[arg(long, value_name = "TICK")]
    at_tick: u32,
    /// Also observe every multiple of this many ticks on the way.
    #[arg(long, value_name = "TICKS")]
    every: Option<u32>,
    /// Players the engine AI takes at tick 1: `none` (default: the scenario
    /// as written, its scripted commands fed), `all` or `1,2`.
    #[arg(long, default_value = "none")]
    ai: String,
    /// How much of each observation: `summary`, `regiments` or `soldiers`.
    #[arg(long, default_value = "regiments")]
    detail: String,
    /// The most soldiers listed at detail `soldiers` (beyond it, every k-th).
    #[arg(long, default_value_t = 2000)]
    max_soldiers: u32,
    /// Write every event of every tick to `events.jsonl`.
    #[arg(long)]
    events: bool,
    /// Follow a regiment tick by tick: `--trace regiment 3` (repeatable).
    #[arg(long, num_args = 2, value_names = ["KIND", "ID"], action = clap::ArgAction::Append)]
    trace: Vec<String>,
    /// Print a row per regiment per observation (place, strength, morale,
    /// fatigue, order, engaged) and write the rows to `summary.jsonl`.
    #[arg(long)]
    summary: bool,
    /// The folder written into (default `target/inspect/<scenario stem>`).
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    /// Worker threads; 1 runs the single-threaded executor.
    #[arg(long, default_value_t = 1)]
    threads: usize,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod roots loaded after the game, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
}

#[derive(Args)]
struct PlotArgs {
    /// Scenario file: a BattleSetup plus optional scripted commands.
    scenario: PathBuf,
    /// The tick of the picture (of a strip's last frame); a battle that
    /// ends first is drawn where it ended.
    #[arg(long, value_name = "TICK")]
    at_tick: u32,
    /// The PNG to write; the sidecar is the same path ending `.json`.
    #[arg(long, value_name = "FILE")]
    out: PathBuf,
    /// A frame's width in pixels (64 to 4096); its height follows the map.
    #[arg(long, default_value_t = 1024)]
    width: u32,
    /// Lay this many frames side by side, at equal steps up to the tick.
    #[arg(long, default_value_t = 1, value_name = "FRAMES")]
    strip: u32,
    /// Draw this regiment's path (repeatable).
    #[arg(long = "path", value_name = "REGIMENT")]
    paths: Vec<u32>,
    /// Draw what this player's sides see, and shade what they do not.
    #[arg(long, value_name = "PLAYER")]
    fog: Option<u8>,
    /// Players the engine AI takes at tick 1: `none` (default: the scenario
    /// as written, its scripted commands fed), `all` or `1,2`.
    #[arg(long, default_value = "none")]
    ai: String,
    /// Worker threads; 1 runs the single-threaded executor.
    #[arg(long, default_value_t = 1)]
    threads: usize,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod roots loaded after the game, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
}

#[derive(Args)]
struct PlayArgs {
    /// Read the requests from this file (JSON Lines) instead of standard
    /// input: a session run as a batch (T4-022).
    #[arg(long, value_name = "FILE")]
    script: Option<PathBuf>,
    /// Write the responses to this file instead of standard output.
    #[arg(long, value_name = "FILE", requires = "script")]
    out: Option<PathBuf>,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod roots loaded after the game, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
}

#[derive(Args)]
struct ReplayArgs {
    /// A replay file (`.ilrp`) written by il_app or `autoresolve --record-replay`.
    file: PathBuf,
    /// Re-simulate with the loaded content and report the first divergent
    /// tick (exit 1); without it only the header prints.
    #[arg(long)]
    verify: bool,
    /// Worker threads for the re-simulation; 1 runs the single-threaded executor.
    #[arg(long, default_value_t = 1)]
    threads: usize,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod roots loaded after the game, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
    /// Verify even when the loaded content's hash differs from the replay's.
    #[arg(long)]
    force: bool,
}

#[derive(Args)]
struct AutoresolveArgs {
    /// Scenario file: a BattleSetup plus optional scripted commands.
    scenario: PathBuf,
    /// Stop after this many ticks even if the battle has not ended (exit 2);
    /// default: the time limit plus the deployment timeout and the pursuit.
    #[arg(long)]
    max_ticks: Option<u32>,
    /// Worker threads; 1 runs the single-threaded executor.
    #[arg(long, default_value_t = 1)]
    threads: usize,
    /// Write the result's JSON to this file instead of standard output.
    #[arg(long, value_name = "PATH")]
    report: Option<PathBuf>,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod roots loaded after the game, in order.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
    /// Players the engine AI takes at tick 1: `all` (default; the scenario's
    /// scripted commands are dropped), `none` (scripted run) or `1,2`.
    #[arg(long, default_value = "all")]
    ai: String,
    /// Write the battle's replay (`.ilrp`) here (T2-101).
    #[arg(long)]
    record_replay: Option<PathBuf>,
}

#[derive(Args)]
struct BenchArgs {
    /// Soldier count: a multiple of 200 (2000, 10000, 20000).
    #[arg(long, default_value_t = 2000, conflicts_with = "scenario")]
    soldiers: u32,
    /// Time this scenario file instead of the generated setup (T2-111);
    /// the baseline keys it by the file's stem (`perf_10k`).
    #[arg(long)]
    scenario: Option<PathBuf>,
    /// Ticks to step; the generated command stream spans 600 (the
    /// default), a scenario file gets 1,200.
    #[arg(long)]
    ticks: Option<u32>,
    /// Worker threads; 1 runs the single-threaded executor.
    #[arg(long, default_value_t = 8)]
    threads: usize,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Write the report as JSON to this file.
    #[arg(long, value_name = "PATH")]
    report: Option<PathBuf>,
    /// Compare stage means against this baseline (benches/baseline.json).
    #[arg(long)]
    baseline: Option<PathBuf>,
    /// With --baseline: exit 1 when any stage is more than 20 % slower.
    #[arg(long)]
    strict: bool,
    /// Insert this run into a baseline file (created if missing).
    #[arg(long)]
    record_baseline: Option<PathBuf>,
    /// Machine description stored with --record-baseline.
    #[arg(long)]
    machine: Option<String>,
    /// Date stored with --record-baseline.
    #[arg(long)]
    recorded: Option<String>,
    /// Print the process's peak working set at the end of the run (T3-025).
    #[arg(long)]
    memory: bool,
}

#[derive(Args)]
struct BandsArgs {
    /// Folder of band files or one file. Left out: the content root's
    /// `scenarios/bands` when it has one (a game's own), else
    /// `tests/scenarios/bands` (the flagship's).
    dir: Option<PathBuf>,
    /// Override every file's seed count.
    #[arg(long)]
    seeds: Option<u32>,
    /// Cap every file's tick limit (smoke runs).
    #[arg(long)]
    max_ticks: Option<u32>,
    /// Seeds run in parallel on this many threads (each world single-threaded).
    #[arg(long, default_value_t = 4)]
    jobs: usize,
    /// Write the report as JSON to this file.
    #[arg(long, value_name = "PATH")]
    report: Option<PathBuf>,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod folder to load after the game; repeatable.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
}

#[derive(Args)]
struct ValidateArgs {
    /// Mod roots; the first is the game.
    #[arg(default_value = "game")]
    roots: Vec<PathBuf>,
    /// Fail on warnings too.
    #[arg(long)]
    deny_warnings: bool,
    /// Print the load order, hashes and registry counts.
    #[arg(long)]
    verbose: bool,
}

#[derive(Args)]
struct GenartArgs {
    /// Mod root; what its sprite recipes (`<root>/assets_src/sprites/`)
    /// describe goes to `<root>/assets/sprites/`, the sprite sets to
    /// `<root>/content/sprites/`. `--content-root` names the same folder.
    #[arg(long, default_value = "game", visible_alias = "content-root")]
    mod_root: PathBuf,
}

#[derive(Args)]
struct GensoundArgs {
    /// Mod root; the recipes under `<root>/assets_src/sounds/` are
    /// rendered to `<root>/assets/sounds/`. `--content-root` names the
    /// same folder.
    #[arg(long, default_value = "game", visible_alias = "content-root")]
    mod_root: PathBuf,
}

#[derive(Args)]
struct GenmapArgs {
    /// Mod root; the map goes to `<root>/content/maps/`, the heightmap to
    /// `<root>/assets/maps/`. `--content-root` names the same folder.
    #[arg(long, default_value = "game", visible_alias = "content-root")]
    mod_root: PathBuf,
    /// ContentId of the map.
    #[arg(long, default_value = "rome:test_field")]
    id: String,
    #[arg(long, default_value_t = 7)]
    seed: u64,
    /// `test_field` (the Phase 1 map, fixed at 800 x 600 m) or `plains`
    /// (flat with gentle rises, any size; T3-024).
    #[arg(long, default_value = "test_field")]
    preset: String,
    /// Map size in metres, `W H`; default per preset (plains 1600 x 1200).
    #[arg(long, num_args = 2, value_names = ["W", "H"])]
    size: Option<Vec<f32>>,
}

#[derive(Args)]
struct GencampaignArgs {
    /// The game the mod is made over.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// The mod's folder; made when it is not there.
    #[arg(long)]
    out: PathBuf,
    /// The mod's id: the namespace of its powers and of its map,
    /// `<id>:generated`.
    #[arg(long, default_value = "gen")]
    id: String,
    /// Provinces of the map, 2 to 500, on a hex grid moved by the seed.
    #[arg(long, default_value_t = 90)]
    provinces: u32,
    /// Powers, 2 to 200, each with a capital; the other provinces are the
    /// rebels'.
    #[arg(long, default_value_t = 30)]
    factions: u32,
    #[arg(long, default_value_t = 30)]
    seed: u64,
    /// A faction of the game the powers are copies of (`$from`), in turn;
    /// may be given more than once. Default: the flagship's three.
    #[arg(long = "base")]
    bases: Vec<String>,
    /// The faction that holds every province no power starts with.
    #[arg(long, default_value = "rome:rebels")]
    rebels: String,
}

#[derive(Args)]
struct RunArgs {
    /// Scenario file: a BattleSetup in JSON5.
    scenario: PathBuf,
    /// Number of ticks to simulate.
    #[arg(long)]
    ticks: u32,
    /// Print a hash line every K ticks (0 = never).
    #[arg(long, default_value_t = 1)]
    hash_every: u32,
    /// Worker threads; 1 runs the single-threaded executor.
    #[arg(long, default_value_t = 1)]
    threads: usize,
    /// Write snapshot.bin beside the scenario after this tick and continue.
    #[arg(long)]
    snapshot_at: Option<u32>,
    /// Start from a snapshot written by --snapshot-at.
    #[arg(long)]
    restore_from: Option<PathBuf>,
    /// Write hash lines to this file instead of stdout.
    #[arg(long)]
    hash_log: Option<PathBuf>,
    /// Mod root with mod.json5 and content/.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod folder to load after the game; repeatable.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
}

#[derive(Args)]
struct ExplainArgs {
    /// A diagnostic code such as `content.unknown_reference`.
    #[arg(required_unless_present = "list")]
    code: Option<String>,
    /// Print every code with its title instead.
    #[arg(long, conflicts_with = "code")]
    list: bool,
}

impl Command {
    /// The subcommand's name as the envelope's `command`.
    fn name(&self) -> &'static str {
        match self {
            Command::Run(_) => "run",
            Command::Bench(_) => "bench",
            Command::Genart(_) => "genart",
            Command::Genmap(_) => "genmap",
            Command::Gencampaign(_) => "gencampaign",
            Command::Gensound(_) => "gensound",
            Command::Validate(_) => "validate",
            Command::Bands(_) => "bands",
            Command::Autoresolve(_) => "autoresolve",
            Command::Replay(_) => "replay",
            Command::Explain(_) => "explain",
            Command::Play(_) => "play",
            Command::Inspect(_) => "inspect",
            Command::Plot(_) => "plot",
            Command::Sweep(_) => "sweep",
            Command::Describe(a) => match a.what {
                DescribeWhat::Kinds => "describe kinds",
                DescribeWhat::Registry(_) => "describe registry",
                DescribeWhat::Rules(_) => "describe rules",
                DescribeWhat::Commands => "describe commands",
                DescribeWhat::AiInputs => "describe ai-inputs",
                DescribeWhat::Diagnostics => "describe diagnostics",
                DescribeWhat::Interface => "describe interface",
            },
            Command::Schema(_) => "schema",
            Command::Map(a) => match a.what {
                MapWhat::Apply(_) => "map apply",
                MapWhat::Check(_) => "map check",
                MapWhat::Plot(_) => "map plot",
            },
            Command::Campaign(a) => match &a.what {
                CampaignWhat::Map(m) => match m.what {
                    CampaignMapWhat::Apply(_) => "campaign map apply",
                    CampaignMapWhat::Check(_) => "campaign map check",
                    CampaignMapWhat::Plot(_) => "campaign map plot",
                },
                CampaignWhat::Run(_) => "campaign run",
                CampaignWhat::Bands(_) => "campaign bands",
            },
            Command::Assets(a) => match a.what {
                AssetsWhat::Gen(_) => "assets gen",
                AssetsWhat::Import(_) => "assets import",
                AssetsWhat::Pack(_) => "assets pack",
                AssetsWhat::Lint(_) => "assets lint",
                AssetsWhat::Sheet(_) => "assets sheet",
            },
            Command::New(a) => match a.what {
                NewWhat::Game(_) => "new game",
                NewWhat::Campaign(_) => "new campaign",
            },
            Command::Accept(_) => "accept",
            Command::Guard(_) => "guard",
        }
    }

    /// The paths the command reads, the one most likely mistyped first: when
    /// a file is not found, the first of these that does not exist is named.
    fn inputs(&self) -> Vec<PathBuf> {
        let with_content = |first: &[&PathBuf], root: &PathBuf, mods: &[PathBuf]| {
            let mut all: Vec<PathBuf> = first.iter().map(|p| (*p).clone()).collect();
            all.push(root.clone());
            all.extend(mods.iter().cloned());
            all
        };
        match self {
            Command::Run(a) => {
                let mut first = vec![&a.scenario];
                first.extend(a.restore_from.as_ref());
                with_content(&first, &a.content_root, &a.mods)
            }
            Command::Bench(a) => {
                let mut first: Vec<&PathBuf> = a.scenario.iter().collect();
                first.extend(a.baseline.as_ref());
                with_content(&first, &a.content_root, &[])
            }
            Command::Bands(a) => {
                let dir = a.dir();
                with_content(&[&dir], &a.content_root, &a.mods)
            }
            Command::Autoresolve(a) => with_content(&[&a.scenario], &a.content_root, &a.mods),
            Command::Replay(a) => with_content(&[&a.file], &a.content_root, &a.mods),
            Command::Validate(a) => a.roots.clone(),
            Command::Gencampaign(a) => vec![a.content_root.clone()],
            Command::Play(a) => {
                let script: Vec<&PathBuf> = a.script.iter().collect();
                with_content(&script, &a.content_root, &a.mods)
            }
            Command::Inspect(a) => with_content(&[&a.scenario], &a.content_root, &a.mods),
            Command::Plot(a) => with_content(&[&a.scenario], &a.content_root, &a.mods),
            Command::Sweep(a) => with_content(&[&a.scenario], &a.content_root, &a.mods),
            Command::Describe(a) => match &a.what {
                DescribeWhat::Registry(r) => {
                    with_content(&[], &r.content.content_root, &r.content.mods)
                }
                DescribeWhat::Rules(c) => with_content(&[], &c.content_root, &c.mods),
                DescribeWhat::Kinds
                | DescribeWhat::Commands
                | DescribeWhat::AiInputs
                | DescribeWhat::Diagnostics
                | DescribeWhat::Interface => Vec::new(),
            },
            Command::Map(a) => {
                let (what, content) = match &a.what {
                    MapWhat::Apply(m) => (m.script.clone(), &m.content),
                    MapWhat::Check(m) => (PathBuf::from(&m.map), &m.content),
                    MapWhat::Plot(m) => (PathBuf::from(&m.map), &m.content),
                };
                with_content(&[&what], &content.content_root, &content.mods)
            }
            Command::Campaign(a) => match &a.what {
                CampaignWhat::Map(m) => {
                    let (what, content) = match &m.what {
                        CampaignMapWhat::Apply(m) => (m.script.clone(), &m.content),
                        CampaignMapWhat::Check(m) => (PathBuf::from(&m.map), &m.content),
                        CampaignMapWhat::Plot(m) => (PathBuf::from(&m.map), &m.content),
                    };
                    with_content(&[&what], &content.content_root, &content.mods)
                }
                CampaignWhat::Run(r) => {
                    let files: Vec<&PathBuf> = r.restore_from.iter().chain(&r.commands).collect();
                    with_content(&files, &r.content.content_root, &r.content.mods)
                }
                CampaignWhat::Bands(b) => {
                    with_content(&[&b.dir()], &b.content.content_root, &b.content.mods)
                }
            },
            Command::Assets(a) => match &a.what {
                AssetsWhat::Import(i) => vec![i.source.clone(), i.game.clone()],
                AssetsWhat::Gen(g) => vec![g.game.clone()],
                AssetsWhat::Pack(p) => vec![p.game.clone()],
                AssetsWhat::Lint(l) => with_content(&[], &l.game, &l.mods),
                AssetsWhat::Sheet(s) => with_content(&[], &s.game, &s.mods),
            },
            Command::Accept(a) => {
                let mut all = vec![a.game.clone()];
                all.extend(a.brief_manifest.iter().cloned());
                all.extend(a.app.iter().cloned());
                all
            }
            Command::Genart(_)
            | Command::Genmap(_)
            | Command::Gensound(_)
            | Command::Explain(_)
            | Command::Schema(_)
            | Command::Guard(_) => Vec::new(),
            Command::New(a) => match &a.what {
                NewWhat::Game(_) => Vec::new(),
                NewWhat::Campaign(c) => vec![c.game.clone()],
            },
        }
    }
}

impl GuardArgs {
    fn options(&self) -> anyhow::Result<crate::guard::GuardOptions> {
        let mut opts = crate::guard::GuardOptions::new(std::env::current_dir()?);
        opts.quick = self.quick;
        opts.only.clone_from(&self.only);
        opts.skip.clone_from(&self.skip);
        opts.profile = crate::guard::Profile::parse(&self.profile)?;
        opts.bless.clone_from(&self.bless_hashes);
        opts.base.clone_from(&self.base);
        Ok(opts)
    }
}

/// For the program's `main`, before it runs a line: when the line is a
/// `guard` whose steps make cargo link `il_cli` again, the program moves
/// its own file out of cargo's way (`guard::step_aside`, Windows only) and
/// `main` puts it back afterwards (`guard::step_back`). `None` for every
/// other line.
pub fn guard_steps_aside(args: &[OsString]) -> Option<crate::guard::Aside> {
    let cli = Cli::try_parse_from(args).ok()?;
    let Command::Guard(a) = cli.command else {
        return None;
    };
    let opts = a.options().ok()?;
    crate::guard::builds_il_cli(&opts)
        .then(|| crate::guard::step_aside(&opts.root))
        .flatten()
}

impl BandsArgs {
    /// The folder of band files: the one named, else the content root's
    /// own, else the flagship's.
    fn dir(&self) -> PathBuf {
        if let Some(dir) = &self.dir {
            return dir.clone();
        }
        let own = self.content_root.join("scenarios").join("bands");
        if own.is_dir() {
            own
        } else {
            PathBuf::from("tests/scenarios/bands")
        }
    }
}

/// The whole command tree, for the tests that hold a document to it
/// (T4-060): the agent guide names every subcommand, and every command line
/// it shows parses.
pub fn command() -> clap::Command {
    use clap::CommandFactory;
    Cli::command()
}

/// The names of the subcommands, for tests and tools that must cover each.
pub fn subcommand_names() -> Vec<String> {
    use clap::CommandFactory;
    Cli::command()
        .get_subcommands()
        .map(|c| c.get_name().to_string())
        .collect()
}

/// Runs the tool on a command line (the first item is the program name) and
/// returns the process exit code (Agent Interface Spec §5.1). Without
/// `--json` the standard output is each command's text, as it always was;
/// with it, that text goes to standard error and standard output carries
/// exactly one envelope.
pub fn main_from<I, T>(args: I) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let cli = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        // The flag is looked for by hand: the line it stands on did not parse.
        Err(e) => return usage_error(&e, args.iter().skip(1).any(|a| a == "--json")),
    };
    let json = cli.json;
    let name = cli.command.name();
    let inputs = cli.command.inputs();
    let result = if json {
        dispatch(cli.command, json, &mut std::io::stderr().lock())
    } else {
        dispatch(cli.command, json, &mut std::io::stdout().lock())
    };
    let outcome = result.unwrap_or_else(|e| {
        // The words `main` returning the error used to print.
        eprintln!("Error: {e:?}");
        classify(&e, &inputs)
    });
    let class = outcome.class;
    if json {
        print!("{}", Envelope::new(name, outcome).to_text());
    }
    class.code()
}

/// A command line clap refused. Help and version are not errors; anything
/// else exits 2, with an envelope when `--json` was on the line.
fn usage_error(e: &clap::Error, json: bool) -> u8 {
    use clap::error::ErrorKind;
    let _ = e.print();
    if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) {
        return 0;
    }
    if json {
        let text = e.to_string();
        let first = text
            .lines()
            .next()
            .unwrap_or("the command line does not parse");
        let message = first.strip_prefix("error: ").unwrap_or(first);
        let outcome = Outcome::failed(
            ExitClass::Stopped,
            serde_json::Value::Null,
            DiagnosticOut::error(codes::USAGE, message),
        );
        print!("{}", Envelope::new("il_cli", outcome).to_text());
    }
    ExitClass::Stopped.code()
}

/// A folder named on the command line must exist (exit code 2 otherwise):
/// the loader skips a missing mods folder by design, which would turn a
/// mistyped root into a list of content errors.
fn require_dirs<'a>(dirs: impl IntoIterator<Item = &'a PathBuf>) -> anyhow::Result<()> {
    for dir in dirs {
        if !dir.is_dir() {
            return Err(CliError::new(
                ExitClass::Stopped,
                codes::NOT_FOUND,
                format!("no such folder: {}", dir.display()),
            )
            .file(dir)
            .into());
        }
    }
    Ok(())
}

/// Files a generator wrote, read back from the lines it printed
/// (`wrote <path> (<n> bytes)` or a bare path).
fn written(text: &str) -> serde_json::Value {
    let files: Vec<serde_json::Value> = text
        .lines()
        .map(|line| {
            let line = line.strip_prefix("wrote ").unwrap_or(line);
            let path = line.rfind(" (").map_or(line, |i| &line[..i]);
            let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
            json!({ "path": display_path(Path::new(path)), "bytes": bytes })
        })
        .collect();
    json!({ "written": files })
}

/// Runs a generator into a buffer, passes its lines on to `out` and reports
/// the files they name.
fn generated(
    out: &mut dyn Write,
    run: impl FnOnce(&mut dyn Write) -> anyhow::Result<()>,
) -> anyhow::Result<Outcome> {
    let mut text = Vec::new();
    let result = run(&mut text);
    out.write_all(&text)?;
    result?;
    Ok(Outcome::ok(written(&String::from_utf8_lossy(&text))))
}

/// Runs one subcommand, writing its text to `out`. `json` says that the
/// caller prints an envelope on standard output afterwards, which a command
/// whose standard output is its own stream has to know.
/// `campaign bands`: the table goes to `out`, the report into the envelope.
fn campaign_bands(a: CampaignBandsArgs, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    require_dirs(std::iter::once(&a.content.content_root).chain(&a.content.mods))?;
    let opts = crate::campaign_bands::CampaignBandOptions {
        dir: a.dir(),
        seeds: a.seeds,
        turns: a.turns,
        jobs: a.jobs,
        report: a.report,
        content_root: a.content.content_root,
        mods: a.content.mods,
    };
    let report = crate::campaign_bands::run_bands(&opts, out)?;
    let data = serde_json::to_value(&report)?;
    if report.failed > 0 {
        let message = format!(
            "{} of {} assertions did not hold",
            report.failed,
            report.failed + report.passed
        );
        return Ok(Outcome::failed(
            ExitClass::GameFault,
            data,
            DiagnosticOut::error(codes::BAND_NOT_HELD, message).file(&opts.dir),
        ));
    }
    Ok(Outcome::ok(data))
}

/// `campaign run`: the hash lines go to `out`, the rest into the envelope.
fn campaign_run(a: CampaignRunArgs, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    require_dirs(std::iter::once(&a.content.content_root).chain(&a.content.mods))?;
    let asserts = a
        .asserts
        .iter()
        .map(|text| crate::campaign::parse_turn_assert(text))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let opts = crate::campaign::CampaignRunOptions {
        time: a.time,
        asserts,
        map: a.map,
        turns: a.turns,
        hash_every: a.hash_every,
        seed: a.seed,
        snapshot_at: a.snapshot_at,
        snapshot_out: a.snapshot_out,
        restore_from: a.restore_from,
        hash_log: a.hash_log,
        table: a.table,
        commands: a.commands,
        content_root: a.content.content_root,
        mods: a.content.mods,
    };
    let report = crate::campaign::run(&opts, out)?;
    let hashes: Vec<serde_json::Value> = report
        .hashes
        .iter()
        .map(|(turn, hash)| json!({ "turn": turn.0, "hash": hash.to_string() }))
        .collect();
    let met = |(turn, faction): &(u32, il_data::ContentId)| json!({ "turn": turn, "faction": faction.as_str() });
    let data = json!({
        "map": report.map.as_str(),
        "seed": report.seed,
        "from_turn": report.from_turn,
        "turn": report.turn,
        "hashes": hashes,
        "winner": report.winner.as_ref().map(met),
        "destroyed": report.destroyed.iter().map(met).collect::<Vec<_>>(),
        "events": report.events,
        "ai_rejected": report
            .ai_rejected
            .iter()
            .map(|(turn, faction, reason)| json!({ "turn": turn, "faction": faction.as_str(), "reason": reason }))
            .collect::<Vec<_>>(),
        "snapshot": report.snapshot.as_deref().map(display_path),
        "table": report.table.as_deref().map(display_path),
        "rows": report.rows,
        "turn_ms": report.turn_ms.as_ref().map(|t| json!({
            "mean": t.mean,
            "p95": t.p95,
            "max": t.max,
            "turns": t.ms,
        })),
        "asserts": report
            .asserts
            .iter()
            .map(|a| json!({ "expr": a.expr, "measured": a.measured, "passed": a.passed }))
            .collect::<Vec<_>>(),
    });
    let mut failed = report.asserts.iter().filter(|a| !a.passed).map(|a| {
        DiagnosticOut::error(
            codes::PERF_THRESHOLD,
            format!("{} did not hold: measured {:.2}", a.expr, a.measured),
        )
    });
    Ok(match failed.next() {
        Some(first) => Outcome::failed(ExitClass::GameFault, data, first).with(failed),
        None => Outcome::ok(data),
    })
}

fn dispatch(command: Command, json: bool, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    match command {
        Command::Run(a) => {
            require_dirs(std::iter::once(&a.content_root).chain(&a.mods))?;
            let opts = RunOptions {
                scenario: a.scenario,
                ticks: a.ticks,
                hash_every: a.hash_every,
                threads: a.threads,
                snapshot_at: a.snapshot_at,
                restore_from: a.restore_from,
                hash_log: a.hash_log,
                content_root: a.content_root,
                mods: a.mods,
            };
            let report = crate::run_report(&opts, out)?;
            let hashes: Vec<serde_json::Value> = report
                .hashes
                .iter()
                .map(|(tick, hash)| json!({ "tick": tick.0, "hash": hash.to_string() }))
                .collect();
            let data = json!({
                "scenario": display_path(&opts.scenario),
                "threads": opts.threads,
                "hashes": hashes,
                "ended": report.ended.map(|(tick, winner)| json!({ "tick": tick, "winner": winner })),
                "rejected": report.rejected,
                "snapshot": report.snapshot.as_deref().map(display_path),
            });
            Ok(Outcome::ok(data).with(
                report
                    .warnings
                    .iter()
                    .map(|w| DiagnosticOut::warning(w.code(), w.to_string()).file(&opts.scenario)),
            ))
        }
        Command::Bench(a) => {
            require_dirs([&a.content_root])?;
            let ticks = a
                .ticks
                .unwrap_or(if a.scenario.is_some() { 1200 } else { 600 });
            let opts = crate::bench::BenchOptions {
                soldiers: a.soldiers,
                scenario: a.scenario,
                ticks,
                threads: a.threads,
                content_root: a.content_root,
                report: a.report,
                baseline: a.baseline,
                strict: a.strict,
                record_baseline: a.record_baseline,
                memory: a.memory,
                machine: a.machine,
                recorded: a.recorded,
            };
            let (report, regressions) = crate::bench::bench(&opts, out)?;
            let data = json!({ "report": report, "regressions": regressions });
            if opts.strict && !regressions.is_empty() {
                let error = crate::bench::strict_error(&regressions);
                eprintln!("Error: {error:?}");
                return Ok(Outcome::failed(
                    ExitClass::GameFault,
                    data,
                    DiagnosticOut::error(codes::BENCH_REGRESSION, error.to_string()),
                ));
            }
            Ok(Outcome::ok(data))
        }
        Command::Genart(a) => generated(out, |w| crate::genart::generate(&a.mod_root, w)),
        Command::Gensound(a) => generated(out, |w| crate::gensound::generate(&a.mod_root, w)),
        Command::Genmap(a) => {
            let opts = crate::genmap::GenmapOptions {
                mod_root: a.mod_root,
                id: a.id,
                seed: a.seed,
                preset: crate::genmap::Preset::parse(&a.preset)?,
                size: a.size.map(|v| [v[0], v[1]]),
            };
            generated(out, |w| crate::genmap::generate(&opts, w))
        }
        Command::Gencampaign(a) => {
            require_dirs([&a.content_root])?;
            let bases = if a.bases.is_empty() {
                ["rome:rome", "greece:greece", "persia:persia"]
                    .map(String::from)
                    .to_vec()
            } else {
                a.bases
            };
            let opts = crate::gencampaign::GencampaignOptions {
                content_root: a.content_root,
                out: a.out,
                id: a.id,
                provinces: a.provinces,
                factions: a.factions,
                seed: a.seed,
                bases,
                rebels: a.rebels,
            };
            crate::gencampaign::generate(&opts, out)
        }
        Command::Bands(a) => {
            require_dirs(std::iter::once(&a.content_root).chain(&a.mods))?;
            let opts = crate::bands::BandOptions {
                dir: a.dir(),
                seeds: a.seeds,
                max_ticks: a.max_ticks,
                jobs: a.jobs,
                report: a.report,
                content_root: a.content_root,
                mods: a.mods,
            };
            let report = crate::bands::run_bands(&opts, out)?;
            let data = serde_json::to_value(&report)?;
            if report.failed > 0 {
                let message = format!(
                    "{} of {} assertions did not hold",
                    report.failed,
                    report.failed + report.passed
                );
                return Ok(Outcome::failed(
                    ExitClass::GameFault,
                    data,
                    DiagnosticOut::error(codes::BAND_NOT_HELD, message).file(&opts.dir),
                ));
            }
            Ok(Outcome::ok(data))
        }
        Command::Autoresolve(a) => {
            require_dirs(std::iter::once(&a.content_root).chain(&a.mods))?;
            let opts = crate::autoresolve::AutoresolveOptions {
                scenario: a.scenario,
                max_ticks: a.max_ticks,
                threads: a.threads,
                report: a.report,
                content_root: a.content_root,
                mods: a.mods,
                ai: crate::autoresolve::AiPlayers::parse(&a.ai)?,
                record_replay: a.record_replay,
            };
            let (result, ended) = crate::autoresolve::autoresolve(&opts, out)?;
            let data = json!({
                "ended": ended,
                "result": if ended { serde_json::to_value(&result)? } else { serde_json::Value::Null },
                "replay": opts.record_replay.as_deref().map(display_path),
            });
            if !ended {
                let message = "the battle did not end within the tick cap";
                eprintln!("{message}");
                return Ok(Outcome::failed(
                    ExitClass::Stopped,
                    data,
                    DiagnosticOut::error(codes::TICK_CAP_REACHED, message).file(&opts.scenario),
                ));
            }
            Ok(Outcome::ok(data))
        }
        Command::Replay(a) => {
            if a.verify {
                require_dirs(std::iter::once(&a.content_root).chain(&a.mods))?;
            }
            let opts = crate::replay::ReplayOptions {
                file: a.file,
                verify: a.verify,
                threads: a.threads,
                content_root: a.content_root,
                mods: a.mods,
                force: a.force,
            };
            let outcome = crate::replay::replay(&opts, out)?;
            let verify = outcome.report.map(|r| {
                json!({
                    "ticks": r.ticks,
                    "final_hash": outcome.final_hash.map(|h| h.to_string()),
                    "divergence": r.divergence.map(|d| json!({
                        "tick": d.tick.0,
                        "expected": d.expected.to_string(),
                        "got": d.got.to_string(),
                    })),
                })
            });
            let data = json!({ "header": outcome.header, "verify": verify });
            if let Some(d) = outcome.report.and_then(|r| r.divergence) {
                let message = format!(
                    "divergence at tick {}: expected {} got {}",
                    d.tick.0, d.expected, d.got
                );
                return Ok(Outcome::failed(
                    ExitClass::GameFault,
                    data,
                    DiagnosticOut::error(codes::REPLAY_DIVERGED, message).file(&opts.file),
                ));
            }
            Ok(Outcome::ok(data))
        }
        Command::Validate(a) => {
            require_dirs(&a.roots)?;
            let opts = crate::validate::ValidateOptions {
                roots: a.roots,
                deny_warnings: a.deny_warnings,
                verbose: a.verbose,
            };
            let report = crate::validate::validate(&opts, out)?;
            let mods = mod_roots(&opts.roots);
            let mut diagnostics: Vec<DiagnosticOut> = report
                .mod_warnings
                .iter()
                .map(|w| DiagnosticOut::warning(w.code, w.text.clone()))
                .collect();
            let mut sorted: Vec<&il_data::Diagnostic> = report.diagnostics.0.iter().collect();
            // Warnings first, then errors, as the text prints them.
            sorted.sort_by_key(|d| d.is_error());
            diagnostics.extend(
                sorted
                    .into_iter()
                    .map(|d| DiagnosticOut::from_data(d, &mods)),
            );
            // What a scenario's own `lint_allow` excuses, after the rest.
            diagnostics.extend(report.notes.iter().map(|d| {
                let mut note = DiagnosticOut::from_data(d, &mods);
                note.severity = "note";
                note
            }));
            let data = json!({
                "roots": opts.roots.iter().map(|r| display_path(r)).collect::<Vec<_>>(),
                "mods": report.mods,
                "errors": report.errors,
                "warnings": report.warnings,
                "scenarios": report.scenarios,
                "notes": report.notes.len(),
                "content_hash": report.content_hash.map(hash_text),
                "mod_list_hash": report.mod_list_hash.map(hash_text),
                "counts": report.counts,
            });
            if report.ok(opts.deny_warnings) {
                return Ok(Outcome::ok(data).with(diagnostics));
            }
            if report.errors == 0 {
                diagnostics.push(DiagnosticOut::error(
                    codes::WARNINGS_DENIED,
                    format!("{} warnings with --deny-warnings", report.warnings),
                ));
            }
            Ok(Outcome {
                class: ExitClass::GameFault,
                data,
                diagnostics,
            })
        }
        Command::Explain(a) => {
            let entries = crate::explain::explain(a.code.as_deref(), a.list, out)?;
            Ok(Outcome::ok(crate::explain::data(&entries)))
        }
        Command::Play(a) => {
            // Without a script, standard output is the session itself, one
            // response per line, and there is no place for an envelope
            // beside it (Agent Interface Spec §6.1).
            if json && a.script.is_none() {
                return Err(crate::output::bad_argument(
                    "play: `--json` goes with `--script` (and `--out` for the responses); in a live session standard output is the responses themselves",
                ));
            }
            require_dirs(std::iter::once(&a.content_root).chain(&a.mods))?;
            let opts = crate::play::PlayOptions {
                content_root: a.content_root,
                mods: a.mods,
                script: a.script,
                out: a.out,
            };
            let report = crate::play::play_as_asked(&opts, out)?;
            Ok(Outcome::ok(crate::play::data(&opts, &report)))
        }
        Command::Inspect(a) => {
            require_dirs(std::iter::once(&a.content_root).chain(&a.mods))?;
            let detail = crate::observe::Detail::parse(&a.detail).ok_or_else(|| {
                crate::output::bad_argument(format!(
                    "--detail {}: the levels are summary, regiments and soldiers",
                    a.detail
                ))
            })?;
            let mut trace = Vec::new();
            for pair in a.trace.chunks(2) {
                let id = pair.get(1).and_then(|id| id.parse::<u32>().ok());
                match (pair[0].as_str(), id) {
                    ("regiment", Some(id)) => trace.push(id),
                    _ => {
                        return Err(crate::output::bad_argument(format!(
                            "--trace {}: write `--trace regiment <id>`",
                            pair.join(" ")
                        )));
                    }
                }
            }
            let opts = crate::inspect::InspectOptions {
                scenario: a.scenario,
                at_tick: a.at_tick,
                every: a.every,
                ai: crate::autoresolve::AiPlayers::parse(&a.ai)?,
                detail,
                max_soldiers: a.max_soldiers,
                events: a.events,
                trace,
                out: a.out,
                threads: a.threads,
                content_root: a.content_root,
                mods: a.mods,
            };
            let report = crate::inspect::inspect_with(&opts, a.summary, out)?;
            Ok(Outcome::ok(crate::inspect::data(&opts, &report)))
        }
        Command::Plot(a) => {
            require_dirs(std::iter::once(&a.content_root).chain(&a.mods))?;
            let opts = crate::plot::PlotOptions {
                scenario: a.scenario,
                at_tick: a.at_tick,
                out: a.out,
                width: a.width,
                strip: a.strip,
                paths: a.paths,
                fog: a.fog,
                ai: crate::autoresolve::AiPlayers::parse(&a.ai)?,
                threads: a.threads,
                content_root: a.content_root,
                mods: a.mods,
            };
            let report = crate::plot::plot(&opts, out)?;
            Ok(Outcome::ok(crate::plot::data(&opts, &report)))
        }
        Command::Sweep(a) => {
            require_dirs(std::iter::once(&a.content_root).chain(&a.mods))?;
            let opts = crate::sweep::SweepOptions {
                scenario: a.scenario,
                seeds: a.seeds,
                seed_base: a.seed_base,
                sets: a.sets,
                jobs: a.jobs,
                max_ticks: a.max_ticks,
                turns: a.turns,
                keep: a.keep,
                content_root: a.content_root,
                mods: a.mods,
            };
            let report = crate::sweep::sweep(&opts, out)?;
            Ok(Outcome::ok(report.data))
        }
        Command::Describe(a) => {
            use crate::describe::{DescribeOptions, What};
            let (what, content) = match a.what {
                DescribeWhat::Kinds => (What::Kinds, None),
                DescribeWhat::Registry(r) => (
                    What::Registry {
                        kind: r.kind,
                        id: r.id,
                    },
                    Some(r.content),
                ),
                DescribeWhat::Rules(c) => (What::Rules, Some(c)),
                DescribeWhat::Commands => (What::Commands, None),
                DescribeWhat::AiInputs => (What::AiInputs, None),
                DescribeWhat::Diagnostics => (What::Diagnostics, None),
                DescribeWhat::Interface => (What::Interface, None),
            };
            let (content_root, mods) = match content {
                Some(c) => {
                    require_dirs(std::iter::once(&c.content_root).chain(&c.mods))?;
                    (c.content_root, c.mods)
                }
                None => (PathBuf::from("game"), Vec::new()),
            };
            let opts = DescribeOptions {
                what,
                content_root,
                mods,
            };
            Ok(Outcome::ok(crate::describe::describe(&opts, out)?))
        }
        Command::Schema(a) => Ok(Outcome::ok(crate::schemas::schema(
            a.name.as_deref(),
            a.list,
            out,
        )?)),
        Command::Map(a) => {
            let source =
                |what: String, content: ContentArgs| -> anyhow::Result<crate::map::Source> {
                    require_dirs(std::iter::once(&content.content_root).chain(&content.mods))?;
                    Ok(crate::map::Source {
                        what,
                        content_root: content.content_root,
                        mods: content.mods,
                    })
                };
            match a.what {
                MapWhat::Apply(m) => {
                    require_dirs([&m.out])?;
                    let opts = crate::map::ApplyOptions {
                        source: source(m.script.to_string_lossy().into_owned(), m.content)?,
                        out: m.out,
                    };
                    crate::map::apply_with(&opts, m.prune, out)
                }
                MapWhat::Check(m) => {
                    require_dirs(&m.target)?;
                    let opts = crate::map::CheckOptions {
                        source: source(m.map, m.content)?,
                        target: m.target,
                        deny_warnings: m.deny_warnings,
                    };
                    crate::map::check(&opts, out)
                }
                MapWhat::Plot(m) => {
                    let opts = crate::map::PlotOptions {
                        source: source(m.map, m.content)?,
                        out: m.out,
                        width: m.width,
                    };
                    crate::map::plot(&opts, out)
                }
            }
        }
        Command::Campaign(a) => {
            let m = match a.what {
                CampaignWhat::Map(m) => m,
                CampaignWhat::Run(r) => return campaign_run(r, out),
                CampaignWhat::Bands(b) => return campaign_bands(b, out),
            };
            let source =
                |what: String, content: ContentArgs| -> anyhow::Result<crate::map::Source> {
                    require_dirs(std::iter::once(&content.content_root).chain(&content.mods))?;
                    Ok(crate::map::Source {
                        what,
                        content_root: content.content_root,
                        mods: content.mods,
                    })
                };
            match m.what {
                CampaignMapWhat::Apply(m) => {
                    require_dirs([&m.out])?;
                    let opts = crate::campaign_map::ApplyOptions {
                        source: source(m.script.to_string_lossy().into_owned(), m.content)?,
                        out: m.out,
                        prune: m.prune,
                    };
                    crate::campaign_map::apply(&opts, out)
                }
                CampaignMapWhat::Check(m) => {
                    let opts = crate::campaign_map::CheckOptions {
                        source: source(m.map, m.content)?,
                        deny_warnings: m.deny_warnings,
                    };
                    crate::campaign_map::check(&opts, out)
                }
                CampaignMapWhat::Plot(m) => {
                    let opts = crate::campaign_map::PlotOptions {
                        source: source(m.map, m.content)?,
                        out: m.out,
                        width: m.width,
                    };
                    crate::campaign_map::plot(&opts, out)
                }
            }
        }
        Command::Assets(a) => match a.what {
            AssetsWhat::Import(i) => {
                require_dirs([&i.game])?;
                let what = match (i.sprites, i.sound, i.music) {
                    (_, Some(name), _) => crate::assets::ImportWhat::Sound { name },
                    (_, None, Some(name)) => crate::assets::ImportWhat::Music { name },
                    (Some(id), None, None) => crate::assets::ImportWhat::Sprites {
                        id,
                        name: i.name,
                        frame: i.frame.unwrap_or([64, 64]),
                        origin: i.origin.unwrap_or([0, 0]),
                        anims: i.anims.unwrap_or_default(),
                        facings: i.facings,
                        atlas: i.atlas,
                        replace: i.replace,
                    },
                    (None, None, None) => {
                        return Err(crate::output::bad_argument(
                            "give `--sprites <set id>`, `--sound <name>` or `--music <name>`",
                        ));
                    }
                };
                let opts = crate::assets::ImportOptions {
                    source: i.source,
                    game: i.game,
                    what,
                };
                crate::assets::import(&opts, out)
            }
            AssetsWhat::Gen(g) => {
                require_dirs([&g.game])?;
                let opts = crate::assets::GenOptions {
                    game: g.game,
                    only: g.only,
                    prune: g.prune,
                };
                crate::assets::generate_with(&opts, out)
            }
            AssetsWhat::Pack(p) => {
                require_dirs([&p.game])?;
                crate::assets::pack(&p.game, out)
            }
            AssetsWhat::Lint(l) => {
                require_dirs(std::iter::once(&l.game).chain(&l.mods))?;
                let opts = crate::assets::LintOptions {
                    game: l.game,
                    mods: l.mods,
                    deny_warnings: l.deny_warnings,
                };
                crate::assets::lint(&opts, out)
            }
            AssetsWhat::Sheet(s) => {
                require_dirs(std::iter::once(&s.game).chain(&s.mods))?;
                let opts = crate::assets::SheetOptions {
                    game: s.game,
                    mods: s.mods,
                    units: s.units,
                    factions: s.factions,
                    ground: s.ground,
                    out: s.out,
                };
                crate::assets::sheet(&opts, out)
            }
        },
        Command::New(a) => match a.what {
            NewWhat::Game(g) => {
                let opts = crate::newgame::NewGameOptions {
                    id: g.id,
                    namespace: g.namespace,
                    out: g.out,
                };
                if g.bare {
                    crate::newgame::new_bare_game(&opts, out)
                } else {
                    crate::newgame::new_game(&opts, out)
                }
            }
            NewWhat::Campaign(c) => {
                require_dirs([&c.game])?;
                let opts = crate::newcampaign::NewCampaignOptions {
                    game: c.game,
                    factions: c.factions,
                };
                crate::newcampaign::new_campaign(&opts, out)
            }
        },
        Command::Accept(a) => {
            require_dirs([&a.game])?;
            if let Some(adapter) = &a.adapter
                && !["auto", "gpu", "software"].contains(&adapter.as_str())
            {
                return Err(crate::output::bad_argument(format!(
                    "--adapter {adapter}: auto, gpu or software"
                )));
            }
            let mut opts = crate::accept::AcceptOptions::new(a.game);
            opts.quick = a.quick;
            let mut briefs = a.brief_manifest.into_iter();
            opts.brief_manifest = briefs.next();
            opts.more_briefs = briefs.collect();
            opts.allow_no_adapter = a.allow_no_adapter;
            opts.only = a.only;
            opts.skip = a.skip;
            opts.out = a.out;
            opts.app = a.app;
            opts.adapter = a.adapter;
            if let Some(jobs) = a.jobs {
                opts.jobs = jobs.max(1);
            }
            crate::accept::accept(&opts, out)
        }
        Command::Guard(a) => crate::guard::guard(&a.options()?, out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_well_formed_and_every_subcommand_takes_json() {
        Cli::command().debug_assert();
        for sub in Cli::command().get_subcommands() {
            let line = ["il_cli", sub.get_name(), "--json", "--help"];
            let err = Cli::try_parse_from(line)
                .err()
                .expect("help is reported as an error");
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::DisplayHelp,
                "{}",
                sub.get_name()
            );
        }
        // The flag is global: before or after the subcommand.
        assert!(
            Cli::try_parse_from(["il_cli", "--json", "explain", "--list"])
                .unwrap()
                .json
        );
        assert!(
            Cli::try_parse_from(["il_cli", "explain", "--list", "--json"])
                .unwrap()
                .json
        );
        assert!(
            !Cli::try_parse_from(["il_cli", "explain", "--list"])
                .unwrap()
                .json
        );
    }

    /// T4-012: a command that loads a game says which one. Every leaf
    /// subcommand takes `--content-root`, or the game's folder as an
    /// argument of its own, or is listed here as reading none.
    #[test]
    fn every_subcommand_that_loads_content_names_its_root() {
        fn leaves(cmd: &clap::Command, prefix: &str, into: &mut Vec<(String, clap::Command)>) {
            for sub in cmd.get_subcommands() {
                let name = format!("{prefix}{}", sub.get_name());
                if sub.get_subcommands().next().is_some() {
                    leaves(sub, &format!("{name} "), into);
                } else {
                    into.push((name, sub.clone()));
                }
            }
        }
        let reads_no_game = [
            "explain",
            "schema",
            "new game",
            "describe kinds",
            "describe commands",
            "describe ai-inputs",
            "describe diagnostics",
            "describe interface",
            // The engine's own check: always the flagship, from the
            // workspace root.
            "guard",
        ];
        // The game's folder under another name: `validate`'s roots, the
        // asset commands' game.
        let folder_arguments = ["roots", "game"];
        let mut all = Vec::new();
        leaves(&Cli::command(), "", &mut all);
        assert!(all.len() >= 30, "{} leaf subcommands", all.len());
        for (name, cmd) in &all {
            let by_flag = cmd.get_arguments().any(|a| {
                a.get_long() == Some("content-root")
                    || a.get_all_aliases()
                        .is_some_and(|v| v.contains(&"content-root"))
            });
            let by_folder = cmd
                .get_arguments()
                .any(|a| folder_arguments.contains(&a.get_id().as_str()));
            assert!(
                by_flag || by_folder || reads_no_game.contains(&name.as_str()),
                "`{name}` loads content from a place the caller cannot name"
            );
        }
        // And the names that read no game are real subcommands.
        for name in reads_no_game {
            assert!(all.iter().any(|(n, _)| n == name), "{name}");
        }
    }

    #[test]
    fn the_band_folder_follows_the_content_root() {
        let parse = |line: &[&str]| {
            let Command::Bands(a) = Cli::try_parse_from(line).unwrap().command else {
                panic!("bands")
            };
            a
        };
        // The flagship keeps its bands under tests/.
        assert_eq!(
            parse(&["il_cli", "bands"]).dir(),
            PathBuf::from("tests/scenarios/bands")
        );
        // A folder named wins.
        assert_eq!(
            parse(&["il_cli", "bands", "some/where", "--content-root", "x"]).dir(),
            PathBuf::from("some/where")
        );
        // A game with its own bands is read from there.
        let game = std::env::temp_dir().join(format!("il_cli_bands_{}", std::process::id()));
        let own = game.join("scenarios").join("bands");
        std::fs::create_dir_all(&own).unwrap();
        let line = ["il_cli", "bands", "--content-root", game.to_str().unwrap()];
        assert_eq!(parse(&line).dir(), own);
        std::fs::remove_dir_all(&game).unwrap();
    }

    #[test]
    fn the_report_flags_took_over_from_json_with_a_path() {
        let cli = Cli::try_parse_from(["il_cli", "bands", "--report", "r.json"]).unwrap();
        let Command::Bands(a) = cli.command else {
            panic!("bands")
        };
        assert_eq!(a.report, Some(PathBuf::from("r.json")));
        assert!(!cli.json);
    }

    #[test]
    fn generator_lines_name_the_files_written() {
        let data = written("wrote a/b.png (12 bytes)\nc\\d.hgt\n");
        assert_eq!(data["written"][0]["path"], "a/b.png");
        assert_eq!(data["written"][1]["path"], "c/d.hgt");
    }
}
