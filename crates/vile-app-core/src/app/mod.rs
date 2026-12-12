//! The application model: [`AppModel`], [`Command`] and [`Effect`] (port of the `App.svelte`
//! script, `state.svelte.ts` and `pending.ts`).
//!
//! The model owns the document [`Session`] and every piece of UI state that is not pixels. The view
//! turns user input into [`Command`]s and calls [`AppModel::dispatch`]. The model changes its state
//! and returns [`Effect`]s for the work it cannot do itself (dialogs, device I/O, timers, focus
//! moves, closing the window). The view runs each effect and reports its result as another
//! [`Command`], echoing the effect's `request` id.

mod commands;
mod derived;
mod escape;
mod fields;
mod jobs;
mod keys;
pub mod pending;

use std::collections::BTreeMap;
use std::path::PathBuf;

use vile_core::KeyPartsPatch;
use vile_session::{DeviceDto, KeyRefDto, KeycodeView, OpDto, Session, ViewModel};

use crate::changes::{change_count, change_groups};
use crate::focus::{RegionId, Regions};
use crate::guards::WriteGuard;
use crate::modes::{ChangeJump, Mode, Panel};
use crate::registry::{CommandId, KeyLike, ReasonBoard, ReasonView, command_reason};
use crate::settings::{BoardView, Settings};

pub use escape::EscapeStep;
pub use fields::{encoder_label, projected_macro_total, visible_encoder_paths};
pub use pending::{PENDING_DELAY_MS, PendingEvent, PendingTracker};

/// Where a key event happened, as far as the key rules care (the DOM `target` in the TS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTarget {
    /// A board key, the board, or nothing in particular.
    Board,
    /// A text field (input, textarea, select, contenteditable).
    Text,
    /// An element inside a dialog.
    Dialog,
    /// An item of a roving group (layer tabs, workspace tabs, toolbar).
    Roving,
    /// A button or other control outside the board.
    Control,
}

/// The kind of the open context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    /// The key menu.
    Keys,
    /// The layer menu.
    Layer,
}

/// What the unsaved-changes dialog guards, and what runs after a save from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guarded {
    /// Open a file.
    Open,
    /// Open from the keyboard.
    OpenKeyboard,
    /// Close the window.
    Close,
    /// Restart to update.
    Restart,
}

/// The changes sheet (review before save). `revision` is `None` after a failed save (the TS `-1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    /// The revision the user reviewed.
    pub revision: Option<u64>,
    /// Save to a new path.
    pub save_as: bool,
    /// The error shown in the sheet.
    pub error: String,
    /// Focus the save button when the sheet opens.
    pub focus_save: bool,
}

/// What a keyboard pick does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerMode {
    /// Open the keyboard as a document.
    Open,
    /// Compare the open document with the keyboard.
    Compare,
    /// Write the open document to the keyboard.
    Apply,
}

/// The keyboard picker dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePicker {
    /// What a pick does.
    pub mode: PickerMode,
    /// Unsaved changes were discarded.
    pub discard: bool,
    /// The last read error.
    pub error: String,
    /// The listed devices; `None` while the list is loading, `Err` when listing failed.
    pub devices: Option<Result<Vec<DeviceDto>, String>>,
}

/// The keyboard the open layout is being written to, while the apply sheet is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applying {
    /// Its device path.
    pub path: String,
    /// Its name in messages.
    pub name: String,
}

/// The rename dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rename {
    /// `"layer"`, `"macro"` or `"combo"`.
    pub kind: &'static str,
    /// The index of what is renamed.
    pub index: usize,
    /// The name being edited.
    pub name: String,
}

/// The open sheets, dialogs and menus. At most a few are open at once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sheets {
    /// The context menu.
    pub menu: Option<MenuKind>,
    /// The swap/move layer chooser (`swapLayer` or `moveLayer`).
    pub layer_action: Option<CommandId>,
    /// The changes sheet.
    pub review: Option<Review>,
    /// The unsaved-changes dialog.
    pub unsaved: Option<Guarded>,
    /// What runs after the next completed save.
    pub after_save: Option<Guarded>,
    /// The keyboard picker.
    pub picker: Option<DevicePicker>,
    /// The apply (write) sheet.
    pub applying: Option<Applying>,
    /// The journal clean-up sheet.
    pub cleaning_journals: bool,
    /// The keyboard shortcuts sheet.
    pub showing_shortcuts: bool,
    /// The rename dialog.
    pub rename: Option<Rename>,
    /// The board's popover menu in the canvas (`canvasBoardMenu`).
    pub board_menu: bool,
    /// The floating keycode picker is open; it handles its own Escape.
    pub keycode_picker_open: bool,
}

/// What a toast button runs instead of a jump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastRun {
    /// Restart to install a downloaded update.
    RestartToUpdate,
}

/// A button on a toast. A jump opens what the message names; a run asks the view to act.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    /// Jump to what the message names.
    Jump {
        /// The button label.
        label: String,
        /// The target.
        jump: ChangeJump,
    },
    /// Run an action.
    Run {
        /// The button label.
        label: String,
        /// The action.
        run: ToastRun,
    },
}

impl ToastAction {
    /// The button label.
    pub fn label(&self) -> &str {
        match self {
            ToastAction::Jump { label, .. } | ToastAction::Run { label, .. } => label,
        }
    }
}

/// The status message (`ui.message*` in the TS).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Toast {
    /// The message.
    pub text: String,
    /// A failure: stays until dismissed.
    pub error: bool,
    /// Full text behind a short message, shown on hover.
    pub detail: String,
    /// A sticky toast stays until dismissed or replaced.
    pub sticky: bool,
    /// The toast's button.
    pub action: Option<ToastAction>,
    /// Counts messages, so a timer of an older message does nothing.
    pub seq: u64,
}

/// A one-shot timer the view runs for the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timer {
    /// The pending ("Working…") indicator delay, by tracker token.
    Pending(u64),
    /// The toast fade, by toast sequence number.
    Toast(u64),
}

/// A focus move the view performs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusTarget {
    /// Enter a region at its entry point (remembered element, else the view's default).
    Region(RegionId),
    /// A board key.
    Key(String),
    /// A feature slot cell.
    Slot {
        /// The panel of the slot.
        panel: Panel,
        /// The slot index.
        index: usize,
    },
    /// The changes sheet's primary (save) button.
    ReviewPrimary,
}

/// What a device read is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceReadKind {
    /// Open the keyboard as a document (`Session::open_device_read`).
    Open {
        /// Unsaved changes were discarded.
        discard: bool,
    },
    /// Compare with the keyboard (`Session::compare_device_read`).
    Compare,
}

/// Everything the model asks the view layer to do. Results come back as [`Command`]s.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Show the open-file dialog; answer with [`Command::OpenPicked`].
    PickOpenPath {
        /// Echo in the answer.
        request: u64,
    },
    /// Show the save dialog; answer with [`Command::SavePicked`].
    PickSavePath {
        /// Echo in the answer.
        request: u64,
        /// The suggested file name.
        suggested: String,
    },
    /// Render the layer sheet PNG and ask where to save it; answer with [`Command::Exported`].
    ExportLayers {
        /// Echo in the answer.
        request: u64,
        /// The document revision to render.
        revision: u64,
    },
    /// List the Vial devices; answer with [`Command::DevicesListed`].
    ListDevices {
        /// Echo in the answer.
        request: u64,
    },
    /// Read the keyboard at `path` off-thread, then call [`AppModel::on_device_read`].
    ReadDevice {
        /// Echo in the answer.
        request: u64,
        /// The device path.
        path: String,
        /// Which session call takes the read.
        kind: DeviceReadKind,
    },
    /// Fetch the keyboard definition off-thread, then call [`AppModel::on_definition_refreshed`].
    RefreshDefinition {
        /// Echo in the answer.
        request: u64,
    },
    /// Close the window (and quit when it is the last).
    CloseWindow,
    /// Restart to install an update; `discard` drops unsaved changes.
    RestartToUpdate {
        /// Unsaved changes were discarded.
        discard: bool,
    },
    /// Ask the updater to restart (it may open the unsaved dialog with [`Command::AskRestart`]).
    RequestRestart,
    /// Check for updates.
    CheckForUpdates {
        /// The user asked.
        manual: bool,
    },
    /// Turn automatic update checks on or off.
    SetAutoUpdates(bool),
    /// Start a one-shot timer; answer with [`Command::TimerFired`].
    StartTimer {
        /// The timer.
        timer: Timer,
        /// The delay.
        ms: u64,
    },
    /// Cancel a timer.
    CancelTimer(Timer),
    /// Move keyboard focus.
    Focus(FocusTarget),
    /// Scroll a zoomed board so the cursor key is visible.
    RevealKey(String),
    /// Open the keycode finder.
    FindKeycode,
    /// Open the keycode picker on the "Basic" category without toggling closed.
    OpenBasicPicker,
    /// Persist [`AppModel::settings`].
    SaveSettings,
    /// Refresh the native menu's enabled and checked state.
    RefreshMenu,
}

/// User intents and the results of effects.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Run a registry command (palette, toolbar, context menu).
    Run(CommandId),
    /// Run a command that takes a layer argument (`goToLayer`, `swapLayer`, `moveLayer`).
    RunArg(CommandId, usize),
    /// A native menu item (`menuHost.run`).
    Menu(CommandId),
    /// A key press in the window.
    Key {
        /// The key.
        key: KeyLike,
        /// Where it happened.
        target: KeyTarget,
    },
    /// Click (or Space) on a board key; `toggle` adds or removes it.
    ClickKey {
        /// The key id.
        id: String,
        /// Shift or the toggle modifier was down.
        toggle: bool,
    },
    /// Enter on a board key.
    EditKey(String),
    /// Context menu on a board key.
    MenuKey(String),
    /// A key dragged onto another; `copy` copies its keycode instead of swapping.
    DragKey {
        /// The dragged key id.
        from: String,
        /// The key it landed on.
        to: String,
        /// Copy instead of swap.
        copy: bool,
    },
    /// A picker keycode dropped on a board key.
    DropKeycode {
        /// The key id.
        id: String,
        /// The keycode's wire name.
        wire: String,
    },
    /// The keycode dialog submitted this keycode.
    SubmitKeycode(String),
    /// Choose a layer tab.
    SelectLayer(usize),
    /// Open the layer menu on a layer tab.
    LayerMenu(usize),
    /// A completed click on a blank application area.
    BlankClick,
    /// The picker chose a keycode.
    Assign(KeycodeView),
    /// An inspector edit of the key parts.
    Patch(KeyPartsPatch),
    /// Enter on an active feature field.
    EditField(String),
    /// Delete on an active feature field.
    ClearField(String),
    /// A click on a feature field: it becomes the inspector's target.
    SelectField(String),
    /// Collapsing the knobs panel drops any active encoder target (`encoder_layout`).
    ClearEncoderTarget,
    /// The inspector's base slot: choose the base keycode from the picker.
    ToggleBaseTarget,
    /// The combo editor's "Choose triggers on board" or "Finish" button for this combo.
    ToggleTriggers(usize),
    /// A marquee selection on the board.
    Marquee {
        /// The keys inside the rectangle.
        ids: Vec<String>,
        /// Add to the selection instead of replacing it.
        additive: bool,
        /// The key the marquee ended nearest.
        end: Option<String>,
    },
    /// Close the context menu (an outside click).
    CloseMenu,
    /// Open or close the canvas board popover.
    BoardMenu(bool),
    /// The floating keycode picker opened or closed.
    KeycodePicker(bool),
    /// An editor's unapplied draft started or ended. `macro_index` names a macro draft.
    Draft {
        /// The editor (`"macros"`).
        editor: String,
        /// The draft exists.
        on: bool,
        /// The drafted macro.
        macro_index: Option<usize>,
    },
    /// The view reports focus in a region (`None`: outside every region).
    FocusIn(Option<RegionId>),
    /// The view reports focus on an element of a region; the region remembers it.
    FocusElement {
        /// The region.
        region: RegionId,
        /// The element's key (a board key id, say).
        element: String,
    },
    /// The view reports which regions are visible.
    RegionsVisible(Vec<RegionId>),
    /// The combo editor's "Done" button: stop choosing triggers and return to the combo's slot.
    FinishTriggers,
    /// The inspector's "Edit" button for a macro or tap dance key.
    OpenInspectedSlot,
    /// The view reports the board's fitted scale (for zoom steps).
    BoardScale(f64),
    /// The board's pointer zoom (wheel, pinch) chose this zoom (`onzoom` in `Keyboard.svelte`).
    SetBoardZoom(crate::settings::BoardZoom),
    /// Open the changes sheet from the count.
    OpenChanges,
    /// The changes sheet's primary button.
    ConfirmSave,
    /// The changes sheet's "Save as" choice.
    ReviewSaveAs,
    /// Close the changes sheet.
    CloseReview,
    /// Compare with a base from the changes sheet (`disk`, `git` or `device`).
    CompareWith(String),
    /// Jump to a change, slot or key.
    Jump(ChangeJump),
    /// The unsaved dialog's "Review and save".
    UnsavedSave,
    /// The unsaved dialog's "Discard and …".
    UnsavedDiscard,
    /// The unsaved dialog's "Cancel".
    UnsavedCancel,
    /// The updater asks to confirm a restart with unsaved work.
    AskRestart,
    /// Pick a device in the keyboard picker.
    PickDevice(DeviceDto),
    /// Re-list keyboards inside the open keyboard picker.
    RefreshPicker,
    /// Close the keyboard picker.
    ClosePicker,
    /// Close the apply sheet.
    ApplyCancel,
    /// The apply sheet asks for another keyboard.
    ApplyPickOther,
    /// The write finished; read the keyboard again.
    ApplyDone,
    /// Retry the write at the keyboard's current path.
    ApplyRetry,
    /// Close the journals sheet.
    CloseJournals,
    /// Close the shortcuts sheet.
    CloseShortcuts,
    /// Open the rename dialog.
    OpenRename {
        /// `"layer"`, `"macro"` or `"combo"`.
        kind: &'static str,
        /// The index.
        index: usize,
    },
    /// Submit the rename dialog with this name.
    RenameSubmit(String),
    /// Close the rename dialog.
    RenameCancel,
    /// Dismiss the toast.
    DismissToast,
    /// Press the toast's button.
    ToastAction,
    /// The window asks to close (title bar, Cmd+W, quit).
    RequestClose,
    /// Answer to [`Effect::PickOpenPath`].
    OpenPicked {
        /// From the effect.
        request: u64,
        /// The chosen file, or `None` when canceled.
        path: Option<PathBuf>,
    },
    /// Answer to [`Effect::PickSavePath`].
    SavePicked {
        /// From the effect.
        request: u64,
        /// The chosen file, or `None` when canceled.
        path: Option<PathBuf>,
    },
    /// Answer to [`Effect::ExportLayers`]: the saved path and layer count, `None` when canceled.
    Exported {
        /// From the effect.
        request: u64,
        /// The outcome.
        result: Result<Option<(String, usize)>, String>,
    },
    /// Answer to [`Effect::ListDevices`].
    DevicesListed {
        /// From the effect.
        request: u64,
        /// The devices, or the error text.
        result: Result<Vec<DeviceDto>, String>,
    },
    /// Answer to [`Effect::StartTimer`].
    TimerFired(Timer),
}

/// Pure UI state (`ui` in `state.svelte.ts` plus the App's own `$state`).
#[derive(Debug, Clone, PartialEq)]
pub struct Ui {
    /// Counts document replacements.
    pub generation: u64,
    /// The current layer.
    pub layer: usize,
    /// The cursor key id, or "".
    pub cursor: String,
    /// Counts arrow moves, so a zoomed board reveals the cursor key.
    pub reveal_tick: u64,
    /// The key a Shift+arrow range grows from. `None` means the cursor.
    pub anchor: Option<String>,
    /// The selected key ids.
    pub selection: Vec<String>,
    /// The input mode.
    pub mode: Mode,
    /// The feature panel.
    pub panel: Panel,
    /// A feature workspace is shown instead of the keymap (`canvasPanel`).
    pub canvas_panel: bool,
    /// A slot a feature editor selects once, then clears.
    pub reveal_slot: Option<(Panel, usize)>,
    /// Combo overlays on the board.
    pub show_combos: bool,
    /// Feature field paths the inspector edits.
    pub inspector_paths: Vec<String>,
    /// The picker assigns to the base of the inspected keys.
    pub base_target: bool,
    /// The combo whose triggers are being chosen on the board.
    pub combo_editing: Option<usize>,
    /// Unapplied editor drafts by editor.
    pub drafts: BTreeMap<String, bool>,
    /// The macro with a draft.
    pub draft_macro: Option<usize>,
    /// A macro the Macros editor reveals once.
    pub reveal_macro: Option<usize>,
    /// The side panel shows.
    pub side_visible: bool,
    /// The keys a swap started from.
    pub swap_mark: Option<Vec<KeyRefDto>>,
    /// The board's fitted scale, reported by the view.
    pub board_scale: f64,
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            generation: 0,
            layer: 0,
            cursor: String::new(),
            reveal_tick: 0,
            anchor: None,
            selection: Vec::new(),
            mode: Mode::Normal,
            panel: Panel::Combos,
            canvas_panel: false,
            reveal_slot: None,
            show_combos: false,
            inspector_paths: Vec::new(),
            base_target: false,
            combo_editing: None,
            drafts: BTreeMap::new(),
            draft_macro: None,
            reveal_macro: None,
            side_visible: true,
            swap_mark: None,
            board_scale: 1.0,
        }
    }
}

/// An effect in flight, by request id.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Job {
    Open { discard: bool },
    SaveAs { revision: u64, generation: u64 },
    Export,
    PickerList,
    WriteTo { path: String },
    AfterApplyList { path: String, name: String },
    ReadOpen { name: String, discard: bool },
    ReadCompare { name: String },
    AfterApplyRead { name: String },
    Refresh,
}

/// The headless application model. See the module docs.
#[derive(Debug)]
pub struct AppModel {
    session: Session,
    view: Option<ViewModel>,
    /// UI state.
    pub ui: Ui,
    /// Open sheets, dialogs and menus.
    pub sheets: Sheets,
    /// The latest status message.
    pub toast: Option<Toast>,
    /// The toast shows.
    pub toast_visible: bool,
    /// Viewer settings.
    pub settings: Settings,
    /// Focus regions.
    pub regions: Regions,
    /// Picker and inspector state: placeholder until `picker.rs` and `inspector.rs` land.
    pub picker_state: (),
    platform: String,
    busy: Option<u64>,
    pending: PendingTracker,
    pending_shown: bool,
    next_request: u64,
    jobs: BTreeMap<u64, Job>,
    writes: WriteGuard,
    toast_seq: u64,
}

/// Board-edit commands; they wait while a macro draft is open.
const BOARD_EDITS: &[CommandId] = &[
    CommandId::EditKey,
    CommandId::ClearKeys,
    CommandId::TransparentKeys,
    CommandId::CutKeys,
    CommandId::PasteKeys,
    CommandId::SwapKeys,
    CommandId::ClearLayer,
    CommandId::TransparentLayer,
    CommandId::PasteLayer,
    CommandId::SwapLayer,
    CommandId::MoveLayer,
    CommandId::MirrorLeftToRight,
    CommandId::MirrorRightToLeft,
    CommandId::MirrorSwap,
];

/// The default draft-block message.
pub const DRAFT_FIRST: &str = "Apply or revert the macro draft first";
/// The draft-block message for key assignment.
pub const DRAFT_ASSIGN: &str = "Apply or revert the macro draft before assigning keys";

impl AppModel {
    /// A model with no document. `platform` is the `navigator.platform`-like string.
    pub fn new(platform: impl Into<String>, settings: Settings) -> Self {
        AppModel::with_session(Session::new(), platform, settings)
    }

    /// A model over an existing session (a file opened from the command line, say).
    pub fn with_session(session: Session, platform: impl Into<String>, settings: Settings) -> Self {
        let view = session.view();
        let mut model = AppModel {
            session,
            view: None,
            ui: Ui::default(),
            sheets: Sheets::default(),
            toast: None,
            toast_visible: false,
            settings,
            regions: Regions::new(),
            picker_state: (),
            platform: platform.into(),
            busy: None,
            pending: PendingTracker::default(),
            pending_shown: false,
            next_request: 0,
            jobs: BTreeMap::new(),
            writes: WriteGuard::new(),
            toast_seq: 0,
        };
        model.set_view(view);
        model
    }

    /// Effects to run at start-up: the definition refresh when a document is open.
    pub fn start(&mut self) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.view.is_some() {
            self.refresh_geometry(&mut out);
        }
        out
    }

    /// Applies one command and returns the effects the view must run.
    pub fn dispatch(&mut self, cmd: Command) -> Vec<Effect> {
        let before = self.menu_snapshot();
        let mut out = Vec::new();
        self.handle(cmd, &mut out);
        if self.menu_snapshot() != before {
            out.push(Effect::RefreshMenu);
        }
        out
    }

    /// The latest view model, or `None` with no document open.
    pub fn view(&self) -> Option<&ViewModel> {
        self.view.as_ref()
    }

    /// The document session (read-only).
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Applies one document operation directly from a feature editor (`apply` in `App.svelte`),
    /// returning whether it succeeded and the resulting effects.
    pub fn apply_op(&mut self, op: OpDto, done: &str) -> (bool, Vec<Effect>) {
        let before = self.menu_snapshot();
        let mut out = Vec::new();
        let ok = self.apply(op, done, &mut out);
        if self.menu_snapshot() != before {
            out.push(Effect::RefreshMenu);
        }
        (ok, out)
    }

    /// Consumes a one-shot reveal target for `panel`.
    pub fn take_reveal_slot(&mut self, panel: Panel) -> Option<usize> {
        let (target, index) = self.ui.reveal_slot?;
        if target == panel {
            self.ui.reveal_slot = None;
            Some(index)
        } else {
            None
        }
    }

    /// Consumes the one-shot reveal target for the macros editor.
    pub fn take_reveal_macro(&mut self) -> Option<usize> {
        self.ui.reveal_macro.take()
    }

    /// The write guard; the apply sheet holds a token from it while a write runs.
    pub fn write_guard(&self) -> &WriteGuard {
        &self.writes
    }

    /// Shares an app-wide write guard with the model so all close and quit paths see the same state.
    pub fn set_write_guard(&mut self, guard: WriteGuard) {
        self.writes = guard;
    }

    /// An operation runs (`busy` in the TS).
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }

    /// The "Working…" indicator shows (the operation outlasted [`PENDING_DELAY_MS`]).
    pub fn pending_shown(&self) -> bool {
        self.pending_shown
    }

    /// Any editor holds an unapplied draft.
    pub fn has_drafts(&self) -> bool {
        self.ui.drafts.values().any(|d| *d)
    }

    /// A write to the keyboard runs.
    pub fn writing(&self) -> bool {
        self.writes.busy()
    }

    /// Why a command is unavailable, or "" when it is available.
    pub fn reason(&self, id: CommandId) -> &'static str {
        if self.busy() {
            return "An operation is in progress";
        }
        let view = self.view.as_ref().map(|v| ReasonView {
            can_undo: v.can_undo,
            can_redo: v.can_redo,
            board: v.board.as_ref().map(|b| ReasonBoard {
                can_mirror: b.can_mirror,
            }),
            keyboard: v.keyboard.is_some(),
        });
        command_reason(id, view.as_ref(), !self.ui.selection.is_empty())
    }

    /// A modal sheet, dialog, menu or mode is open (`modalOpen`).
    pub fn modal_open(&self) -> bool {
        let s = &self.sheets;
        s.menu.is_some()
            || s.layer_action.is_some()
            || s.review.is_some()
            || s.unsaved.is_some()
            || s.rename.is_some()
            || s.picker.is_some()
            || s.applying.is_some()
            || s.cleaning_journals
            || s.showing_shortcuts
            || matches!(self.ui.mode, Mode::Insert | Mode::Palette)
    }

    /// Whether a native menu item is enabled (`menuHost.enabled`).
    pub fn menu_enabled(&self, id: CommandId) -> bool {
        use CommandId::*;
        match id {
            Palette => true,
            Workspace1 | Workspace2 | Workspace3 | Workspace4 | Workspace5 | Workspace6
            | NextRegion | PreviousRegion | GoToLayer | FindKeycode => self.view.is_some(),
            _ => self.reason(id).is_empty(),
        }
    }

    /// Whether a native menu item is checked (`menuHost.checked`).
    pub fn menu_checked(&self, id: CommandId) -> bool {
        use crate::settings::ThemeMode;
        match id {
            CommandId::ViewKeyboard => self.settings.board_view == BoardView::Keyboard,
            CommandId::ViewMatrix => self.settings.board_view == BoardView::Matrix,
            CommandId::ThemeSystem => self.settings.theme == ThemeMode::System,
            CommandId::ThemeLight => self.settings.theme == ThemeMode::Light,
            CommandId::ThemeDark => self.settings.theme == ThemeMode::Dark,
            _ => false,
        }
    }

    /// Native menu items are blocked while a modal is open (`menuHost.blocked`).
    pub fn menu_blocked(&self) -> bool {
        self.modal_open()
    }

    fn menu_snapshot(&self) -> (bool, Vec<(bool, bool)>) {
        (
            self.menu_blocked(),
            CommandId::ALL
                .iter()
                .map(|id| (self.menu_enabled(*id), self.menu_checked(*id)))
                .collect(),
        )
    }

    /// The file name in messages (`fileName`).
    pub fn file_name(&self) -> String {
        let Some(v) = &self.view else {
            return "this layout".into();
        };
        if let Some(name) = v
            .path
            .as_deref()
            .and_then(|p| p.rsplit(['/', '\\']).next())
            .filter(|n| !n.is_empty())
        {
            return name.to_string();
        }
        if v.keyboard.is_some() {
            self.keyboard_name()
        } else {
            "this layout".into()
        }
    }

    /// The keyboard name in messages (`keyboardName`).
    pub fn keyboard_name(&self) -> String {
        self.view
            .as_ref()
            .and_then(|v| v.keyboard.as_ref())
            .and_then(|k| k.product.clone())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| "the keyboard".into())
    }

    /// The change count text on the toolbar (`countText`).
    pub fn count_text(&self) -> String {
        let Some(v) = &self.view else {
            return "No changes".into();
        };
        let total = change_count(&change_groups(v));
        match v.diff_base.as_str() {
            "device" if total > 0 => format!("{total} vs keyboard"),
            "device" => "Matches keyboard".into(),
            "git" if total > 0 => format!("{total} since commit"),
            "git" => "Matches commit".into(),
            _ if total == 1 => "1 change".into(),
            _ if total > 0 => format!("{total} changes"),
            _ => "No changes".into(),
        }
    }

    // ----- state helpers shared by the submodules -----

    fn handle(&mut self, cmd: Command, out: &mut Vec<Effect>) {
        match cmd {
            Command::Run(id) => self.command(id, None, out),
            Command::RunArg(id, arg) => self.command(id, Some(arg), out),
            Command::Menu(id) => self.menu_run(id, out),
            Command::Key { key, target } => self.key(&key, target, out),
            Command::ClickKey { id, toggle } => self.on_key_click(&id, toggle, out),
            Command::EditKey(id) => self.edit_key(&id, out),
            Command::MenuKey(id) => {
                if !self.ui.selection.contains(&id) {
                    self.on_key_click(&id, false, out);
                }
                self.sheets.menu = Some(MenuKind::Keys);
            }
            Command::DragKey { from, to, copy } => self.drag_key(&from, to, copy, out),
            Command::DropKeycode { id, wire } => self.drop_keycode(id, wire, out),
            Command::SubmitKeycode(wire) => self.submit_keycode(wire, out),
            Command::SelectLayer(layer) => self.select_layer(layer),
            Command::LayerMenu(layer) => {
                self.select_layer(layer);
                self.sheets.menu = Some(MenuKind::Layer);
            }
            Command::BlankClick => {
                self.dismiss_interaction(true, out);
            }
            Command::Assign(key) => self.assign(&key, out),
            Command::Patch(patch) => self.patch(patch, out),
            Command::EditField(path) => self.edit_field(&path, out),
            Command::ClearField(path) => self.clear_field(&path, out),
            Command::SelectField(path) => {
                self.ui.inspector_paths = vec![path];
                self.ui.base_target = false;
            }
            Command::ClearEncoderTarget => {
                if self
                    .ui
                    .inspector_paths
                    .iter()
                    .any(|p| p.starts_with("encoder_layout"))
                {
                    self.ui.inspector_paths.clear();
                    self.ui.base_target = false;
                }
            }
            Command::ToggleBaseTarget => {
                self.ui.base_target = !self.ui.base_target;
                if self.ui.base_target {
                    out.push(Effect::OpenBasicPicker);
                }
            }
            Command::ToggleTriggers(index) => {
                if self.ui.combo_editing == Some(index) {
                    self.ui.combo_editing = None;
                } else {
                    self.ui.combo_editing = Some(index);
                    self.set_canvas(false);
                    self.ui.side_visible = true;
                    if !self.ui.cursor.is_empty() {
                        out.push(Effect::Focus(FocusTarget::Key(self.ui.cursor.clone())));
                    }
                }
            }
            Command::Marquee { ids, additive, end } => self.marquee(ids, additive, end),
            Command::CloseMenu => self.sheets.menu = None,
            Command::BoardMenu(open) => self.sheets.board_menu = open,
            Command::KeycodePicker(open) => self.sheets.keycode_picker_open = open,
            Command::Draft {
                editor,
                on,
                macro_index,
            } => {
                self.ui.drafts.insert(editor, on);
                if on {
                    self.ui.draft_macro = macro_index;
                } else if !self.has_drafts() {
                    self.ui.draft_macro = None;
                }
            }
            Command::FocusIn(region) => match region {
                Some(r) => self.regions.focus(r),
                None => self.regions.clear_current(),
            },
            Command::FocusElement { region, element } => self.focus_element(region, element),
            Command::RegionsVisible(list) => self.regions.set_visible(&list),
            Command::FinishTriggers => self.done_triggers(out),
            Command::OpenInspectedSlot => self.open_inspected_slot(out),
            Command::BoardScale(scale) => self.ui.board_scale = scale,
            Command::SetBoardZoom(zoom) => {
                self.settings.board_zoom = zoom;
                out.push(Effect::SaveSettings);
            }
            Command::OpenChanges => self.open_changes(),
            Command::ConfirmSave => self.confirm_save(out),
            Command::ReviewSaveAs => {
                if let Some(r) = &mut self.sheets.review {
                    r.save_as = true;
                }
            }
            Command::CloseReview => {
                self.sheets.review = None;
                self.sheets.after_save = None;
            }
            Command::CompareWith(base) => self.compare_with(&base, out),
            Command::Jump(target) => self.jump(&target, out),
            Command::UnsavedSave => {
                self.sheets.after_save = self.sheets.unsaved.take();
                self.begin_save(false, out);
            }
            Command::UnsavedDiscard => {
                if let Some(action) = self.sheets.unsaved.take() {
                    match action {
                        Guarded::Open => self.open(true, out),
                        Guarded::OpenKeyboard => self.open_picker(PickerMode::Open, true, out),
                        Guarded::Restart => out.push(Effect::RestartToUpdate { discard: true }),
                        Guarded::Close => out.push(Effect::CloseWindow),
                    }
                }
            }
            Command::UnsavedCancel => self.sheets.unsaved = None,
            Command::AskRestart => self.sheets.unsaved = Some(Guarded::Restart),
            Command::PickDevice(device) => self.read_keyboard(&device, out),
            Command::RefreshPicker => self.refresh_picker(out),
            Command::ClosePicker => self.sheets.picker = None,
            Command::ApplyCancel => self.sheets.applying = None,
            Command::ApplyPickOther => {
                self.sheets.applying = None;
                self.open_picker(PickerMode::Apply, false, out);
            }
            Command::ApplyDone => self.after_apply(out),
            Command::ApplyRetry => {
                let path = self.sheets.applying.take().map(|a| a.path);
                self.write_to(path, out);
            }
            Command::CloseJournals => self.sheets.cleaning_journals = false,
            Command::CloseShortcuts => self.sheets.showing_shortcuts = false,
            Command::OpenRename { kind, index } => {
                let name = self.name_of(kind, index);
                self.sheets.rename = Some(Rename { kind, index, name });
            }
            Command::RenameSubmit(name) => {
                if let Some(r) = self.sheets.rename.clone() {
                    let op = OpDto::Rename {
                        kind: r.kind.to_string(),
                        index: r.index,
                        name,
                    };
                    if self.apply(op, "Updated", out) {
                        self.sheets.rename = None;
                    }
                }
            }
            Command::RenameCancel => self.sheets.rename = None,
            Command::DismissToast => self.toast_visible = false,
            Command::ToastAction => self.run_toast_action(out),
            Command::RequestClose => self.request_close(out),
            Command::OpenPicked { request, path } => self.on_open_picked(request, path, out),
            Command::SavePicked { request, path } => self.on_save_picked(request, path, out),
            Command::Exported { request, result } => self.on_exported(request, result, out),
            Command::DevicesListed { request, result } => {
                self.on_devices_listed(request, result, out)
            }
            Command::TimerFired(timer) => self.on_timer(timer),
        }
    }

    fn name_of(&self, kind: &str, index: usize) -> String {
        let Some(v) = &self.view else {
            return String::new();
        };
        let names = match kind {
            "layer" => &v.names.layers,
            "macro" => &v.names.macros,
            _ => &v.names.combos,
        };
        names.get(&index).cloned().unwrap_or_default()
    }

    /// Shows a status message (`notify`). Failures pass `error` and stay until dismissed.
    pub fn notify(
        &mut self,
        text: impl Into<String>,
        error: bool,
        action: Option<ToastAction>,
        detail: impl Into<String>,
        sticky: bool,
    ) -> Vec<Effect> {
        let mut out = Vec::new();
        self.notify_into(text.into(), error, action, detail.into(), sticky, &mut out);
        out
    }

    fn say(&mut self, text: impl Into<String>, out: &mut Vec<Effect>) {
        self.notify_into(text.into(), false, None, String::new(), false, out);
    }

    fn fail(&mut self, text: impl Into<String>, out: &mut Vec<Effect>) {
        self.notify_into(text.into(), true, None, String::new(), false, out);
    }

    fn notify_into(
        &mut self,
        text: String,
        error: bool,
        action: Option<ToastAction>,
        detail: String,
        sticky: bool,
        out: &mut Vec<Effect>,
    ) {
        if let Some(old) = &self.toast
            && !old.error
            && !old.sticky
            && self.toast_visible
        {
            out.push(Effect::CancelTimer(Timer::Toast(old.seq)));
        }
        self.toast_seq += 1;
        let seq = self.toast_seq;
        let ms = if action.is_some() { 6000 } else { 3000 };
        self.toast_visible = !text.is_empty();
        if self.toast_visible && !error && !sticky {
            out.push(Effect::StartTimer {
                timer: Timer::Toast(seq),
                ms,
            });
        }
        self.toast = Some(Toast {
            text,
            error,
            detail,
            sticky,
            action,
            seq,
        });
    }

    fn run_toast_action(&mut self, out: &mut Vec<Effect>) {
        let Some(action) = self.toast.as_ref().and_then(|t| t.action.clone()) else {
            return;
        };
        match action {
            ToastAction::Run { run, .. } => match run {
                ToastRun::RestartToUpdate => out.push(Effect::RequestRestart),
            },
            ToastAction::Jump { jump, .. } => self.jump(&jump, out),
        }
        self.toast_visible = false;
    }

    fn on_timer(&mut self, timer: Timer) {
        match timer {
            Timer::Toast(seq) => {
                if self.toast.as_ref().is_some_and(|t| t.seq == seq) {
                    self.toast_visible = false;
                }
            }
            Timer::Pending(token) => {
                let events = self.pending.fire(token);
                self.pending_events(events, &mut Vec::new());
            }
        }
    }

    fn pending_events(&mut self, events: Vec<PendingEvent>, out: &mut Vec<Effect>) {
        for e in events {
            match e {
                PendingEvent::Pending(shown) => self.pending_shown = shown,
                PendingEvent::StartTimer { token, ms } => out.push(Effect::StartTimer {
                    timer: Timer::Pending(token),
                    ms,
                }),
                PendingEvent::CancelTimer { token } => {
                    out.push(Effect::CancelTimer(Timer::Pending(token)))
                }
            }
        }
    }

    /// Marks the model busy and starts the pending indicator delay.
    fn begin_busy(&mut self, out: &mut Vec<Effect>) {
        let (id, events) = self.pending.start();
        self.busy = Some(id);
        self.pending_events(events, out);
    }

    fn end_busy(&mut self, out: &mut Vec<Effect>) {
        if let Some(id) = self.busy.take() {
            let (_, events) = self.pending.finish(id);
            self.pending_events(events, out);
        }
    }

    fn job(&mut self, job: Job) -> u64 {
        self.next_request += 1;
        self.jobs.insert(self.next_request, job);
        self.next_request
    }

    /// Replaces the view model and keeps layer, cursor and selection valid (`setView`).
    fn set_view(&mut self, view: Option<ViewModel>) {
        if let (Some(new), Some(old)) = (&view, &self.view)
            && new.revision < old.revision
        {
            return;
        }
        self.view = view;
        let Some(view) = &self.view else {
            self.ui.layer = 0;
            self.ui.selection.clear();
            self.ui.anchor = None;
            return;
        };
        if self.ui.layer >= view.layer_count {
            self.ui.layer = 0;
        }
        let ids: Vec<&str> = view
            .board
            .as_ref()
            .map(|b| b.keys.iter().map(|k| k.id.as_str()).collect())
            .unwrap_or_default();
        if !ids.contains(&self.ui.cursor.as_str()) {
            self.ui.cursor = ids.first().map(|s| s.to_string()).unwrap_or_default();
        }
        if self.ui.anchor.as_deref().is_some_and(|a| !ids.contains(&a)) {
            self.ui.anchor = None;
        }
        self.ui.selection.retain(|id| ids.contains(&id.as_str()));
        self.ui
            .inspector_paths
            .retain(|p| view.keycodes.contains_key(p));
    }

    fn refresh_view(&mut self) {
        let view = self.session.view();
        self.set_view(view);
    }

    fn reset_document(&mut self) {
        let ui = &mut self.ui;
        ui.generation += 1;
        ui.layer = 0;
        ui.anchor = None;
        ui.selection.clear();
        ui.inspector_paths.clear();
        ui.base_target = false;
        ui.combo_editing = None;
        ui.drafts.clear();
        ui.draft_macro = None;
        ui.reveal_macro = None;
        ui.reveal_slot = None;
        ui.swap_mark = None;
    }

    /// Board edits wait while a macro draft is open (`draftBlocks`).
    fn draft_blocks(&mut self, message: &str, out: &mut Vec<Effect>) -> bool {
        if !self.has_drafts() {
            return false;
        }
        self.say(message, out);
        true
    }

    /// Applies one document operation (`apply`). Returns whether it succeeded.
    fn apply(&mut self, op: OpDto, done: &str, out: &mut Vec<Effect>) -> bool {
        if self.busy() {
            return false;
        }
        match self.session.apply_op(op) {
            Ok(view) => {
                self.set_view(Some(view));
                let text = match self.view.as_ref().map(|v| &v.warnings) {
                    Some(w) if !w.is_empty() => w.join("; "),
                    _ => done.to_string(),
                };
                self.say(text, out);
                true
            }
            Err(e) => {
                self.fail(e, out);
                false
            }
        }
    }

    fn set_canvas(&mut self, canvas: bool) {
        self.ui.canvas_panel = canvas;
        self.regions.set_feature(canvas);
    }

    fn switch_panel(&mut self, panel: Panel) {
        self.set_canvas(true);
        self.ui.panel = panel;
        self.ui.inspector_paths.clear();
        self.ui.base_target = false;
        self.ui.combo_editing = None;
    }

    fn show_keymap(&mut self) {
        self.set_canvas(false);
        self.ui.inspector_paths.clear();
        self.ui.base_target = false;
        self.ui.combo_editing = None;
    }

    fn open_panel(&mut self, panel: Panel) {
        self.switch_panel(panel);
        self.ui.side_visible = true;
    }

    fn select_layer(&mut self, layer: usize) {
        let ui = &mut self.ui;
        ui.layer = layer;
        ui.anchor = None;
        ui.selection.clear();
        ui.inspector_paths.clear();
        ui.base_target = false;
        ui.combo_editing = None;
    }

    fn finish_triggers(&mut self, out: &mut Vec<Effect>) {
        let Some(index) = self.ui.combo_editing.take() else {
            return;
        };
        self.switch_panel(Panel::Combos);
        self.ui.side_visible = true;
        out.push(Effect::Focus(FocusTarget::Slot {
            panel: Panel::Combos,
            index,
        }));
    }

    fn focus_main(&mut self, out: &mut Vec<Effect>) {
        let main = self.regions.main();
        self.regions.focus(main);
        out.push(Effect::Focus(FocusTarget::Region(main)));
    }

    fn jump(&mut self, target: &ChangeJump, out: &mut Vec<Effect>) {
        self.sheets.review = None;
        self.sheets.after_save = None;
        match target {
            ChangeJump::Slot { panel, index } => {
                self.switch_panel(*panel);
                self.ui.side_visible = true;
                if *panel == Panel::Macros {
                    self.ui.reveal_macro = Some(*index);
                } else {
                    self.ui.reveal_slot = Some((*panel, *index));
                }
            }
            ChangeJump::Layer { layer } => {
                self.set_canvas(false);
                self.select_layer(*layer);
            }
            ChangeJump::Keys { layer, key_ids } => {
                self.set_canvas(false);
                self.select_layer(*layer);
                if let Some(first) = key_ids.first() {
                    self.ui.selection = key_ids.clone();
                    self.ui.cursor = first.clone();
                    self.ui.anchor = Some(first.clone());
                    self.ui.reveal_tick += 1;
                    out.push(Effect::Focus(FocusTarget::Key(first.clone())));
                    out.push(Effect::RevealKey(first.clone()));
                }
            }
        }
    }

    /// Escape and blank clicks: closes transient UI, or clears the selection when none was open.
    /// Returns whether transient UI was open (`dismissInteraction`).
    fn dismiss_interaction(&mut self, clear_selection: bool, out: &mut Vec<Effect>) -> bool {
        let s = &mut self.sheets;
        let had_transient = s.picker.is_some()
            || s.menu.is_some()
            || s.layer_action.is_some()
            || s.review.is_some()
            || s.unsaved.is_some()
            || s.rename.is_some()
            || matches!(self.ui.mode, Mode::Insert | Mode::Palette);
        s.menu = None;
        s.layer_action = None;
        s.picker = None;
        if s.review.take().is_some() {
            s.after_save = None;
        }
        s.unsaved = None;
        s.rename = None;
        if matches!(self.ui.mode, Mode::Insert | Mode::Palette) {
            self.ui.mode = Mode::Normal;
        }
        if !had_transient && clear_selection {
            let ui = &mut self.ui;
            ui.cursor.clear();
            ui.anchor = None;
            ui.selection.clear();
            ui.inspector_paths.clear();
            ui.swap_mark = None;
            ui.base_target = false;
            self.finish_triggers(out);
        }
        had_transient
    }

    fn refresh_geometry(&mut self, out: &mut Vec<Effect>) {
        let request = self.job(Job::Refresh);
        out.push(Effect::RefreshDefinition { request });
    }
}
