//! Command-line arguments (clap derive). Keep flag names exactly as written:
//! the integration tests depend on them.
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Edit Vial .vil layout files safely. Commands that change a file print a
/// semantic diff and write nothing unless --write or --output is given.
#[derive(Parser)]
#[command(name = "vile", version)]
pub struct Cli {
    /// Use a local Vial definition for geometry, names and explicit mirror pairs.
    #[arg(long, global = true)]
    pub definition: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Parse and validate a .vil file and summarize it
    Check { file: PathBuf },
    /// Print the semantic diff from OLD to NEW, or from git HEAD to OLD with --git
    Diff {
        old: PathBuf,
        #[arg(required_unless_present = "git")]
        new: Option<PathBuf>,
        /// Compare the committed version (git HEAD) of OLD with OLD
        #[arg(long, conflicts_with = "new")]
        git: bool,
    },
    /// Print layers as text
    Show {
        file: PathBuf,
        /// Only this layer
        #[arg(long)]
        layer: Option<usize>,
    },
    /// Search keycodes by name or alias
    Keycodes {
        query: Option<String>,
        /// Maximum number of results; 0 means no limit
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Use the layer, macro and tap dance counts of this file
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Set one key: KEY is a board key id (thumb-left-mid) or a matrix position (r3c4)
    Set {
        file: PathBuf,
        layer: usize,
        key: String,
        keycode: String,
        #[command(flatten)]
        out: OutputArgs,
    },
    /// Layer operations
    Layer {
        #[command(subcommand)]
        op: LayerCommand,
    },
    /// Commands for a connected Vial keyboard; only `write-key`, `apply` and `restore` write
    Device {
        #[command(subcommand)]
        op: DeviceCommand,
    },
}

#[derive(Subcommand)]
pub enum DeviceCommand {
    /// List connected Vial keyboards; sends only the keyboard-id request
    List {
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Read the keyboard twice; write snapshot.json, layout.vil and exchanges.txt to DIR
    Read {
        /// The interface to read, as `vile device list` prints it
        #[arg(long)]
        path: Option<String>,
        /// Directory for snapshot.json, layout.vil and exchanges.txt; existing files are kept
        #[arg(short = 'o', long, value_name = "DIR")]
        output: PathBuf,
    },
    /// Read the keyboard and compare it with FILE, per domain
    Compare {
        file: PathBuf,
        /// The interface to read, as `vile device list` prints it
        #[arg(long)]
        path: Option<String>,
        /// Print JSON
        #[arg(long)]
        json: bool,
    },
    /// Write one keycode to one key on an unreachable, all-KC_TRNS
    /// test layer. Without --approve, prints the plan and its digest and
    /// sends no write
    WriteKey {
        /// The interface to write, as `vile device list` prints it
        #[arg(long)]
        path: Option<String>,
        #[arg(long)]
        layer: u8,
        /// Matrix row
        #[arg(long)]
        row: u8,
        /// Matrix column
        #[arg(long)]
        col: u8,
        /// A keycode as Vial writes it, such as KC_F24, LSFT(KC_A) or 0x7e40
        #[arg(long)]
        code: String,
        /// New directory for the recovery journal; must not exist
        #[arg(long, value_name = "DIR")]
        journal: PathBuf,
        /// The plan digest printed by the run without --approve
        #[arg(long, value_name = "DIGEST")]
        approve: Option<String>,
    },
    /// Write the chosen sections of FILE to the keyboard, one key, entry or
    /// setting at a time, and nothing else from FILE. Without --approve,
    /// prints the plan and its digest and sends no write
    Apply {
        file: PathBuf,
        /// The sections of FILE to write, comma-separated; required
        #[arg(long, value_delimiter = ',', required = true)]
        sections: Vec<Section>,
        /// The interface to write, as `vile device list` prints it
        #[arg(long)]
        path: Option<String>,
        /// New directory for the recovery journal; must not exist
        #[arg(long, value_name = "DIR")]
        journal: PathBuf,
        /// The plan digest printed by the run without --approve
        #[arg(long, value_name = "DIGEST")]
        approve: Option<String>,
        /// Unlock the keyboard for a plan that writes or overwrites a
        /// firmware or reset keycode (QK_BOOT, QK_REBOOT, QK_DEBUG_TOGGLE,
        /// QK_CLEAR_EEPROM) or writes the macro buffer: vile asks you to
        /// hold the unlock keys, writes, then locks the keyboard again
        #[arg(long)]
        unlock: bool,
    },
    /// Write back every field an earlier apply's journal planned, as its
    /// backup holds it, even after a write cut off mid-way. Fields the
    /// journal did not plan keep what the keyboard holds. vile cannot tell
    /// two keyboards with the same firmware apart, so pass the --path of the
    /// keyboard the journal came from. Without --approve, prints the plan and
    /// its digest and sends no write
    Restore {
        /// The journal directory of the apply to undo
        #[arg(long, value_name = "DIR")]
        from: PathBuf,
        /// The interface to write, as `vile device list` prints it
        #[arg(long)]
        path: Option<String>,
        /// New directory for this restore's own journal; must not exist
        #[arg(long, value_name = "DIR")]
        journal: PathBuf,
        /// The plan digest printed by the run without --approve
        #[arg(long, value_name = "DIGEST")]
        approve: Option<String>,
        /// Unlock the keyboard, as for apply; needed to restore the macro
        /// buffer or a firmware or reset keycode
        #[arg(long)]
        unlock: bool,
    },
}

#[derive(Subcommand)]
pub enum LayerCommand {
    /// Set every key of LAYER to KC_NO, or to KC_TRNS with --transparent
    Clear {
        file: PathBuf,
        layer: usize,
        #[arg(long)]
        transparent: bool,
        #[command(flatten)]
        out: OutputArgs,
    },
    /// Overwrite layer DST with a copy of layer SRC
    Copy {
        file: PathBuf,
        src: usize,
        dst: usize,
        #[command(flatten)]
        out: OutputArgs,
    },
    /// Swap layers A and B and renumber every reference to them
    Swap {
        file: PathBuf,
        a: usize,
        b: usize,
        #[command(flatten)]
        out: OutputArgs,
    },
    /// Move layer FROM to index TO, shift the layers in between, renumber references
    Move {
        file: PathBuf,
        from: usize,
        to: usize,
        #[command(flatten)]
        out: OutputArgs,
    },
    /// Mirror LAYER between the left and right halves
    Mirror {
        file: PathBuf,
        layer: usize,
        #[arg(long, value_enum)]
        mode: MirrorArg,
        #[command(flatten)]
        out: OutputArgs,
    },
}

/// A section of a `.vil` file that `vile device apply` can write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
pub enum Section {
    Keymap,
    Combos,
    TapDance,
    KeyOverrides,
    AltRepeatKeys,
    /// QMK settings
    Settings,
    /// Encoder keycodes on every layer
    Encoders,
    /// The layout options value
    LayoutOptions,
    /// Every macro, as one buffer; needs --unlock
    Macros,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum MirrorArg {
    /// Exchange the two halves
    Swap,
    /// Copy the left half onto the right half
    LeftToRight,
    /// Copy the right half onto the left half
    RightToLeft,
}

#[derive(Args)]
pub struct OutputArgs {
    /// Write the result back to FILE (atomic replace)
    #[arg(short = 'w', long, conflicts_with = "output")]
    pub write: bool,
    /// Write the result to PATH and leave FILE unchanged
    #[arg(short = 'o', long, value_name = "PATH")]
    pub output: Option<PathBuf>,
}
