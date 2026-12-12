//! The editing session behind the desktop app: wraps vile_core::Editor and
//! turns its state into JSON-friendly view models.

use std::path::Path;

use vile_core::geometry::from_vial_definition;
use vile_core::intent::{self, Intent};
use vile_core::ops;
use vile_core::slots::{self, Place, SlotField};
use vile_core::{
    AltRepeatKey, Board, Catalog, CatalogContext, Combo, Editor, FeatureSlotKind, KeyOverride,
    KeyRef, KeycodeKind, Macro, MacroAction, MirrorMode, Pos, Slot, TapDance,
};
use vile_core::{Clipboard, DiffBase, DiffEntry, Document, Keycode};
use vile_device::worker::DeviceRead;
use vile_device::{Capability, Comparison, DomainComparison, Snapshot};

use crate::dto::{
    AltRepeatDto, BaselineDto, BoardDto, BoardKeyDto, ClipboardDto, ComboDto, DiffLineDto,
    IntentDto, KeyAtDto, KeyCellDto, KeyOverrideDto, KeyRefDto, KeyboardDto, MacroActionDto,
    MacroDto, OpDto, PlaceDto, SearchHitDto, SlotUseDto, StoryDto, TapDanceDto, ViewModel,
};

/// At most one open document. Every method returns user-facing error text.
#[derive(Debug, Default)]
pub struct Session {
    editor: Option<Editor>,
    /// Warnings from the last load or operation, shown in the UI.
    warnings: Vec<String>,
    revision: u64,
    macro_capacity: Option<usize>,
    geometry_source: &'static str,
    cache_dir: Option<std::path::PathBuf>,
    /// The last read of the open document's keyboard.
    keyboard: Option<KeyboardDto>,
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    /// The open document's exact filesystem path, if it has one.
    pub fn path(&self) -> Option<&Path> {
        self.editor.as_ref()?.path()
    }

    /// The view of the open file, or None when no file is open.
    pub fn view(&self) -> Option<ViewModel> {
        self.editor.as_ref().map(|editor| {
            build_view(
                editor,
                &self.warnings,
                self.revision,
                self.macro_capacity,
                self.geometry_source,
                self.keyboard.as_ref(),
            )
        })
    }

    pub fn open_path(&mut self, path: &Path) -> Result<ViewModel, String> {
        let (editor, report) = Editor::open(path).map_err(|e| e.to_string())?;
        let mut editor = editor;
        if editor.board().is_none() {
            editor.set_board(Board::matrix(editor.doc()))?;
        }
        self.revision += 1;
        self.macro_capacity = None;
        self.geometry_source = "matrix";
        self.keyboard = None;
        let mut warnings: Vec<String> = report
            .warnings
            .iter()
            .map(|w| format!("{}: {}", w.path, w.message))
            .collect();
        if !report.canonical {
            warnings.push(
                "this file is not in Vial's exact format; saving will rewrite it in Vial's format"
                    .to_string(),
            );
        }
        self.editor = Some(editor);
        self.warnings = warnings;
        self.load_cached_geometry();
        self.view_result()
    }

    pub fn save(&mut self) -> Result<ViewModel, String> {
        self.revision += 1;
        self.editor_mut()?.save().map_err(|e| e.to_string())?;
        self.warnings.clear();
        self.view_result()
    }

    pub fn save_as(&mut self, path: &Path) -> Result<ViewModel, String> {
        self.revision += 1;
        self.editor_mut()?
            .save_as(path)
            .map_err(|e| e.to_string())?;
        self.warnings.clear();
        self.view_result()
    }

    pub fn apply_op(&mut self, op: OpDto) -> Result<ViewModel, String> {
        let catalog = self.catalog();
        let board = self
            .editor()?
            .board()
            .cloned()
            .ok_or_else(|| "unsupported board".to_string())?;
        let warnings = apply_to(self.editor_mut()?, op, &board, &catalog)?;
        self.warnings = warnings;
        self.revision += 1;
        self.view_result()
    }

    pub fn undo(&mut self) -> Result<ViewModel, String> {
        let done = self.editor_mut()?.undo();
        self.revision += 1;
        self.warnings = if done {
            Vec::new()
        } else {
            vec!["nothing to undo".to_string()]
        };
        self.view_result()
    }

    pub fn redo(&mut self) -> Result<ViewModel, String> {
        let done = self.editor_mut()?.redo();
        self.revision += 1;
        self.warnings = if done {
            Vec::new()
        } else {
            vec!["nothing to redo".to_string()]
        };
        self.view_result()
    }

    pub fn search_keycodes(&self, query: &str, limit: usize) -> Vec<SearchHitDto> {
        let catalog = self.catalog();
        let mut hits = catalog.search(query, limit);
        if !query.trim().is_empty() {
            let needle: String = query
                .chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect();
            let mut named = Vec::new();
            for hit in catalog.search("", 4096) {
                if let Ok(kc) = catalog.parse(&hit.name) {
                    let description =
                        describe(self.editor.as_ref().map(|e| e.names()), &catalog, kc);
                    if description == catalog.description(kc) {
                        continue;
                    }
                    let text: String = description
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .flat_map(char::to_lowercase)
                        .collect();
                    if text.contains(&needle) {
                        named.push(hit);
                    }
                }
            }
            // Keys whose user names contain the query follow the catalog's own matches.
            named.retain(|hit| !hits.iter().any(|existing| existing.name == hit.name));
            hits.extend(named);
            hits.truncate(limit);
        }
        hits.into_iter()
            .map(|hit| {
                let code = catalog.parse(&hit.name).ok();
                let picker = code.map(|kc| catalog.picker(kc));
                SearchHitDto {
                    picker_label: picker.as_ref().map(|p| p.label.clone()).unwrap_or_default(),
                    summary: picker
                        .as_ref()
                        .map(|p| p.summary.clone())
                        .unwrap_or_default(),
                    picker_group: picker.map(|p| p.group.into()).unwrap_or_default(),
                    code: code.map(|kc| kc.code()),
                    description: code
                        .map(|kc| tooltip(self.editor.as_ref().map(|e| e.names()), &catalog, kc))
                        .unwrap_or_else(|| {
                            catalog.template_tooltip(&hit.insert).unwrap_or_else(|| {
                                "Choose parameters to finish this keycode builder.".into()
                            })
                        }),
                    category: code
                        .map(|kc| catalog.category(kc).as_str().into())
                        .unwrap_or_else(|| {
                            if hit.group == "layer_tap" {
                                "Layers"
                            } else {
                                "Modifiers"
                            }
                            .into()
                        }),
                    name: hit.name,
                    insert: hit.insert,
                    complete: hit.complete,
                    label: hit.label,
                    group: hit.group.to_string(),
                    matched: hit.matched,
                }
            })
            .collect()
    }

    pub fn resolve_keycode(&self, text: &str) -> Result<String, String> {
        let catalog = self.catalog();
        let kc = catalog.parse_input(text).map_err(|e| e.to_string())?;
        Ok(catalog.wire_name(kc))
    }

    pub fn set_diff_base(&mut self, base: &str) -> Result<ViewModel, String> {
        let editor = self.editor_mut()?;
        match base {
            "disk" => editor.set_diff_base_disk(),
            "git" => editor.set_diff_base_git()?,
            "device" => {
                if !editor.use_device_base() {
                    return Err("Read the keyboard first".into());
                }
            }
            other => return Err(format!("unknown diff base \"{other}\"")),
        }
        self.view_result()
    }

    pub fn check_revision(&self, revision: u64) -> Result<(), String> {
        if revision != self.revision {
            Err("The document changed; review the current values and try again".into())
        } else {
            Ok(())
        }
    }
    pub fn apply_op_at(&mut self, revision: u64, op: OpDto) -> Result<ViewModel, String> {
        self.check_revision(revision)?;
        self.apply_op(op)
    }
    pub fn keycode_view(&self, text: &str) -> Result<crate::KeycodeView, String> {
        let catalog = self.catalog();
        let kc = catalog.parse_input(text).map_err(err)?;
        Ok(keycode_view(
            self.editor.as_ref().map(|e| e.names()),
            &catalog,
            kc,
        ))
    }
    pub fn compose_keycode(
        &self,
        parts: vile_core::KeyParts,
    ) -> Result<crate::KeycodeView, String> {
        let kc = vile_core::keycode::compose(parts)?;
        Ok(keycode_view(
            self.editor.as_ref().map(|e| e.names()),
            &self.catalog(),
            kc,
        ))
    }
    pub fn macro_usage(&self, actions: &[MacroActionDto]) -> Result<crate::MacroUsage, String> {
        let m = macro_from_dto(&self.catalog(), actions)?;
        Ok(crate::MacroUsage {
            bytes: vile_core::validate::macro_slot_bytes(&m),
            action_bytes: m
                .actions
                .iter()
                .map(vile_core::validate::macro_action_bytes)
                .collect(),
        })
    }
    pub fn set_cache_dir(&mut self, directory: std::path::PathBuf) {
        self.cache_dir = Some(directory);
        self.load_cached_geometry();
    }
    fn load_cached_geometry(&mut self) {
        let Some(directory) = &self.cache_dir else {
            return;
        };
        let Some(editor) = &mut self.editor else {
            return;
        };
        match vile_device::DefinitionCache::load(directory, editor.doc()) {
            Ok(Some(cache)) => match cache
                .board(editor.doc())
                .and_then(|board| editor.set_board(board))
            {
                Ok(()) => {
                    self.macro_capacity = cache.macro_capacity;
                    self.geometry_source = "cache";
                }
                Err(e) => self.warnings.push(format!("Using matrix fallback: {e}")),
            },
            Ok(None) => {}
            Err(e) => self.warnings.push(format!(
                "Using matrix fallback; cached definition is invalid: {e}"
            )),
        }
    }
    pub fn cache_dir(&self) -> Option<&Path> {
        self.cache_dir.as_deref()
    }

    pub fn attach_board(
        &mut self,
        board: Board,
        capacity: Option<usize>,
    ) -> Result<ViewModel, String> {
        self.editor_mut()?.set_board(board)?;
        self.macro_capacity = capacity;
        self.geometry_source = "device";
        self.revision += 1;
        self.view_result()
    }
    /// Opens what was read from a keyboard as a document with no file. A
    /// failed, inconsistent or incomplete read changes nothing.
    pub fn open_device_read(&mut self, read: DeviceRead) -> Result<ViewModel, String> {
        let (snapshot, keyboard) = baseline(read)?;
        let doc = snapshot.decoded.document.clone();
        let mut warnings = Vec::new();
        let (board, source) = match from_vial_definition(&snapshot.definition, &doc) {
            Ok(board) => (board, "device"),
            Err(e) => {
                warnings.push(format!("Using matrix fallback: {e}"));
                (Board::matrix(&doc), "matrix")
            }
        };
        let mut editor = Editor::new(doc.clone(), None, Some(board));
        editor.set_diff_base_device(doc);
        self.editor = Some(editor);
        self.revision += 1;
        self.macro_capacity = capability_value(&snapshot.capabilities.macro_buffer_size);
        self.geometry_source = source;
        self.keyboard = Some(keyboard);
        warnings.extend(macro_buffer_warning(&snapshot));
        warnings.extend(self.store_definition(&snapshot));
        self.warnings = warnings;
        self.view_result()
    }

    /// Compares the open document with what was read from its keyboard. The
    /// keyboard must have the document's UID. A failed, inconsistent or
    /// incomplete read changes nothing.
    pub fn compare_device_read(&mut self, read: DeviceRead) -> Result<ViewModel, String> {
        let doc_uid = self.editor()?.doc().uid;
        let (snapshot, keyboard) = baseline(read)?;
        let device = &snapshot.decoded.document;
        if device.uid != doc_uid {
            return Err(format!(
                "This keyboard (UID {}) is not the open layout's keyboard (UID {doc_uid})",
                device.uid
            ));
        }
        let comparison = vile_device::compare(&snapshot, self.editor()?.doc());
        let mut warnings = comparison_warnings(&comparison);
        let editor = self.editor_mut()?;
        editor.set_diff_base_device(device.clone());
        if let Ok(board) = from_vial_definition(&snapshot.definition, editor.doc())
            && editor.set_board(board).is_ok()
        {
            self.geometry_source = "device";
            self.macro_capacity = capability_value(&snapshot.capabilities.macro_buffer_size);
        }
        self.revision += 1;
        self.keyboard = Some(keyboard);
        warnings.extend(macro_buffer_warning(&snapshot));
        warnings.extend(self.store_definition(&snapshot));
        self.warnings = warnings;
        self.view_result()
    }

    /// Caches the read definition under its UID. Returns a warning when the
    /// cached definition for this UID had another digest, or when the cache
    /// cannot be written.
    fn store_definition(&self, snapshot: &Snapshot) -> Option<String> {
        let directory = self.cache_dir.as_deref()?;
        let doc = &snapshot.decoded.document;
        let cache = vile_device::DefinitionCache {
            version: 1,
            uid: doc.uid.to_string(),
            protocol: 6,
            digest: snapshot.definition_digest.clone(),
            definition: snapshot.definition.clone(),
            macro_capacity: capability_value(&snapshot.capabilities.macro_buffer_size),
        };
        let changed = matches!(
            vile_device::DefinitionCache::load(directory, doc),
            Ok(Some(old)) if old.digest != cache.digest
        );
        if let Err(e) = cache.save(directory, doc) {
            return Some(format!("The keyboard definition was not cached: {e}"));
        }
        changed.then(|| {
            "The keyboard's definition changed since it was cached; the cache now holds the new one"
                .to_string()
        })
    }

    pub fn document(&self) -> Result<&Document, String> {
        Ok(self.editor()?.doc())
    }

    /// The open document's catalog, or Catalog::new(CatalogContext::default()).
    fn catalog(&self) -> Catalog {
        match &self.editor {
            Some(editor) => editor.doc().catalog(),
            None => Catalog::new(CatalogContext::default()),
        }
    }

    fn editor(&self) -> Result<&Editor, String> {
        self.editor
            .as_ref()
            .ok_or_else(|| "no file is open".to_string())
    }

    fn editor_mut(&mut self) -> Result<&mut Editor, String> {
        self.editor
            .as_mut()
            .ok_or_else(|| "no file is open".to_string())
    }

    fn view_result(&self) -> Result<ViewModel, String> {
        Ok(build_view(
            self.editor()?,
            &self.warnings,
            self.revision,
            self.macro_capacity,
            self.geometry_source,
            self.keyboard.as_ref(),
        ))
    }
}

/// The read's snapshot when it can be opened, with what to show about it.
fn baseline(read: DeviceRead) -> Result<(Snapshot, KeyboardDto), String> {
    if !read.only_reads {
        return Err("internal error: a request outside the read set was sent".into());
    }
    let name = read
        .device
        .product
        .clone()
        .unwrap_or_else(|| "The keyboard".into());
    let snapshot = read
        .snapshot
        .map_err(|e| format!("Reading {name} failed: {e}"))?;
    if let Err(reason) = snapshot.export() {
        return Err(format!("{name} was read but cannot be opened: {reason}"));
    }
    let keyboard = KeyboardDto {
        product: read.device.product.clone(),
        path: read.device.path.clone(),
        uid: snapshot.decoded.document.uid.to_string(),
        read_at_ms: snapshot.ended_unix_ms,
        duration_ms: snapshot
            .ended_unix_ms
            .saturating_sub(snapshot.started_unix_ms),
        requests: read.requests,
        definition_digest: snapshot.definition_digest.clone(),
    };
    Ok((snapshot, keyboard))
}

fn capability_value<T: Copy + Into<u64>>(capability: &Capability<T>) -> Option<usize> {
    match capability {
        Capability::Present(value) => usize::try_from((*value).into()).ok(),
        _ => None,
    }
}

/// A warning when the keyboard's macro buffer ends in a nonzero validity
/// byte: the firmware then plays no macro.
fn macro_buffer_warning(snapshot: &Snapshot) -> Option<String> {
    match snapshot.domains.get(&vile_device::Domain::Macros) {
        Some(vile_device::DomainRead::Read { raw })
            if raw.last().is_some_and(|flag| *flag != 0) =>
        {
            Some("The keyboard plays no macro: its macro buffer is marked as unfinished. Write the layout to the keyboard again to clear it".into())
        }
        _ => None,
    }
}

/// What a keyboard comparison found beyond the diff: header differences,
/// sections one side lacks, and capacity mismatches.
fn comparison_warnings(comparison: &Comparison) -> Vec<String> {
    let mut out: Vec<String> = comparison
        .meta
        .iter()
        .map(|line| format!("Keyboard differs: {line}"))
        .collect();
    for (domain, result) in &comparison.domains {
        match result {
            DomainComparison::UnsupportedByDevice { file_entries } if *file_entries > 0 => {
                out.push(format!(
                    "The keyboard has no {}; the file has {file_entries}",
                    domain_label(*domain)
                ));
            }
            DomainComparison::AbsentInFile => {
                out.push(format!(
                    "The file has no {domain:?} section; the keyboard does"
                ));
            }
            _ => {}
        }
    }
    for m in &comparison.capacity {
        out.push(format!(
            "{}: the file has {}, the keyboard {}",
            m.what, m.file, m.device
        ));
    }
    out
}

fn domain_label(domain: vile_device::Domain) -> &'static str {
    use vile_device::Domain as D;
    match domain {
        D::Keymap => "keymap",
        D::Encoders => "knobs",
        D::LayoutOptions => "layout options",
        D::Macros => "macros",
        D::TapDance => "tap dances",
        D::Combo => "combos",
        D::KeyOverride => "key overrides",
        D::AltRepeatKey => "alt repeat keys",
        D::Settings => "QMK settings",
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn board_dto(board: &Board) -> BoardDto {
    BoardDto {
        id: board.id.clone(),
        can_mirror: board.can_mirror(),
        encoder_indices: board.encoder_indices.clone(),
        name: board.name.clone(),
        keys: board
            .keys
            .iter()
            .map(|key| BoardKeyDto {
                id: key.id.clone(),
                row: key.row,
                col: key.col,
                x: key.x,
                y: key.y,
                w: key.w,
                h: key.h,
                r: key.r,
                rx: key.rx,
                ry: key.ry,
                secondary: key.secondary.clone(),
                name: key.name.clone(),
            })
            .collect(),
    }
}

fn kind_name(kind: KeycodeKind, code: u16) -> &'static str {
    match kind {
        KeycodeKind::Basic { .. } => match code {
            0 => "no",
            1 => "trns",
            0xe0..=0xe7 => "modifier",
            _ => "basic",
        },
        KeycodeKind::Mods { .. } => "mods",
        KeycodeKind::ModTap { .. } => "modTap",
        KeycodeKind::LayerTap { .. } => "layerTap",
        KeycodeKind::LayerMod { .. } => "layerMod",
        KeycodeKind::Layer { .. } => "layer",
        KeycodeKind::OneShotMod { .. } => "oneShotMod",
        KeycodeKind::TapDance { .. } => "tapDance",
        KeycodeKind::Macro { .. } => "macro",
        KeycodeKind::User { .. } => "user",
        KeycodeKind::Other => "other",
    }
}

fn key_cell(
    doc: &Document,
    base: &Document,
    catalog: &Catalog,
    layer: usize,
    key: &vile_core::BoardKey,
) -> KeyCellDto {
    let slot = doc.get(layer, key.row, key.col);
    let (wire, label, kind) = match slot {
        Some(Slot::Key(kc)) => (
            catalog.wire_name(kc),
            catalog.label(kc),
            match catalog.category(kc) {
                vile_core::keycode::PickerCategory::Mouse => "mouse".into(),
                vile_core::keycode::PickerCategory::Media => "media".into(),
                _ => kind_name(kc.kind(), kc.code()).to_string(),
            },
        ),
        _ => ("-1".to_string(), String::new(), "other".to_string()),
    };
    KeyCellDto {
        id: key.id.clone(),
        wire,
        label,
        kind,
        changed: base.get(layer, key.row, key.col) != slot,
        path: format!("layout[{layer}][{}][{}]", key.row, key.col),
        code: match slot {
            Some(Slot::Key(kc)) => kc.code(),
            _ => 0,
        },
        description: match slot {
            Some(Slot::Key(kc)) => catalog.description(kc),
            _ => "Absent position".into(),
        },
        tooltip: match slot {
            Some(Slot::Key(kc)) => catalog.tooltip(kc),
            _ => "Absent position".into(),
        },
        previous: match base.get(layer, key.row, key.col) {
            Some(Slot::Key(kc)) => catalog.wire_name(kc),
            _ => "Absent".into(),
        },
    }
}

fn build_view(
    editor: &Editor,
    warnings: &[String],
    revision: u64,
    macro_capacity: Option<usize>,
    geometry_source: &str,
    keyboard: Option<&KeyboardDto>,
) -> ViewModel {
    let doc = editor.doc();
    let base = editor.base_doc();
    let catalog = doc.catalog();
    let board = editor.board();
    let layers = match board {
        Some(board) => (0..doc.layer_count())
            .map(|layer| {
                board
                    .keys
                    .iter()
                    .map(|key| {
                        let mut cell = key_cell(doc, base, &catalog, layer, key);
                        if let Some(Slot::Key(kc)) = doc.get(layer, key.row, key.col) {
                            cell.description = describe(Some(editor.names()), &catalog, kc);
                            cell.tooltip = tooltip(Some(editor.names()), &catalog, kc);
                        }
                        cell
                    })
                    .collect()
            })
            .collect(),
        None => Vec::new(),
    };
    ViewModel {
        revision,
        names: editor.names().clone(),
        keycodes: doc
            .keycodes()
            .into_iter()
            .map(|(path, kc)| (path, keycode_view(Some(editor.names()), &catalog, kc)))
            .collect(),
        pending_diff: diff_lines(editor, true),
        macro_bytes: vile_core::validate::macro_buffer_bytes(doc),
        macro_capacity,
        geometry_source: geometry_source.to_string(),
        path: editor.path().map(|p| p.display().to_string()),
        uid: doc.uid.to_string(),
        dirty: editor.is_dirty(),
        can_undo: editor.can_undo(),
        can_redo: editor.can_redo(),
        layer_count: doc.layer_count(),
        board: board.map(board_dto),
        layers,
        diff: diff_lines(editor, false),
        diff_base: match editor.diff_base() {
            DiffBase::Disk => "disk".to_string(),
            DiffBase::GitHead => "git".to_string(),
            DiffBase::Device => "device".to_string(),
        },
        baseline: baseline_dto(editor.base_doc(), editor.disk_names(), doc, editor.names()),
        story: story_dto(editor),
        warnings: warnings
            .iter()
            .chain(editor.metadata_warnings())
            .cloned()
            .collect(),
        combos: combo_dtos(doc, &catalog),
        macros: macro_dtos(doc, &catalog),
        tap_dances: tap_dance_dtos(doc, &catalog),
        key_overrides: key_override_dtos(doc, &catalog),
        alt_repeat_keys: alt_repeat_dtos(doc, &catalog),
        slot_uses: slot_use_dtos(doc, board),
        clipboard: clipboard_dto(editor.clipboard()),
        keyboard: keyboard.cloned(),
    }
}

fn combo_dtos(doc: &Document, catalog: &Catalog) -> Vec<ComboDto> {
    doc.combo
        .as_ref()
        .map(|list| {
            list.iter()
                .enumerate()
                .map(|(index, combo)| ComboDto {
                    index,
                    keys: combo.keys.iter().map(|k| catalog.wire_name(*k)).collect(),
                    output: catalog.wire_name(combo.output),
                    output_label: catalog.label(combo.output),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn macro_dtos(doc: &Document, catalog: &Catalog) -> Vec<MacroDto> {
    doc.macros
        .iter()
        .enumerate()
        .map(|(index, m)| macro_to_dto(catalog, index, m))
        .collect()
}

fn tap_dance_dtos(doc: &Document, catalog: &Catalog) -> Vec<TapDanceDto> {
    doc.tap_dance
        .as_ref()
        .map(|list| {
            list.iter()
                .enumerate()
                .map(|(index, td)| TapDanceDto {
                    index,
                    on_tap: catalog.wire_name(td.on_tap),
                    on_hold: catalog.wire_name(td.on_hold),
                    on_double_tap: catalog.wire_name(td.on_double_tap),
                    on_tap_hold: catalog.wire_name(td.on_tap_hold),
                    tapping_term: td.tapping_term,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn key_override_dtos(doc: &Document, catalog: &Catalog) -> Vec<KeyOverrideDto> {
    doc.key_override
        .as_ref()
        .map(|list| {
            list.iter()
                .enumerate()
                .map(|(index, ko)| KeyOverrideDto {
                    index,
                    trigger: catalog.wire_name(ko.trigger),
                    replacement: catalog.wire_name(ko.replacement),
                    layers: ko.layers,
                    trigger_mods: ko.trigger_mods,
                    negative_mod_mask: ko.negative_mod_mask,
                    suppressed_mods: ko.suppressed_mods,
                    options: ko.options,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn alt_repeat_dtos(doc: &Document, catalog: &Catalog) -> Vec<AltRepeatDto> {
    doc.alt_repeat_key
        .as_ref()
        .map(|list| {
            list.iter()
                .enumerate()
                .map(|(index, ar)| AltRepeatDto {
                    index,
                    keycode: catalog.wire_name(ar.keycode),
                    alt_keycode: catalog.wire_name(ar.alt_keycode),
                    allowed_mods: ar.allowed_mods,
                    options: ar.options,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Baseline values for the view. `base_names` is the names baseline (always the last save);
/// `names` only feeds the descriptions, which use the current layer and macro names.
fn baseline_dto(
    base: &Document,
    base_names: &vile_core::metadata::Names,
    current: &Document,
    names: &vile_core::metadata::Names,
) -> BaselineDto {
    let catalog = base.catalog();
    let now: std::collections::BTreeMap<String, Keycode> = current.keycodes().into_iter().collect();
    BaselineDto {
        keycodes: base
            .keycodes()
            .into_iter()
            .filter(|(path, kc)| now.get(path) != Some(kc))
            .map(|(path, kc)| (path, keycode_view(Some(names), &catalog, kc)))
            .collect(),
        combos: combo_dtos(base, &catalog),
        macros: macro_dtos(base, &catalog),
        tap_dances: tap_dance_dtos(base, &catalog),
        key_overrides: key_override_dtos(base, &catalog),
        alt_repeat_keys: alt_repeat_dtos(base, &catalog),
        names: base_names.clone(),
    }
}

fn describe(names: Option<&vile_core::metadata::Names>, catalog: &Catalog, kc: Keycode) -> String {
    let mut text = catalog.description(kc);
    if let Some(names) = names {
        if let Some(layer) = kc.layer_ref()
            && let Some(name) = names.layers.get(&(layer as usize))
        {
            text = text.replace(&format!("layer {layer}"), name);
        }
        if let KeycodeKind::Macro { index } = kc.kind()
            && let Some(name) = names.macros.get(&(index as usize))
        {
            text = format!("Macro {name}");
        }
    }
    text
}
fn tooltip(names: Option<&vile_core::metadata::Names>, catalog: &Catalog, kc: Keycode) -> String {
    let mut text = catalog.tooltip(kc);
    if let Some(names) = names {
        if let Some(layer) = kc.layer_ref()
            && let Some(name) = names.layers.get(&(layer as usize))
        {
            text = text.replace(
                &format!("layer {layer}"),
                &format!("layer {layer} ({name})"),
            );
        }
        if let KeycodeKind::Macro { index } = kc.kind()
            && let Some(name) = names.macros.get(&(index as usize))
        {
            text = text.replace(&format!("slot {index}"), &format!("slot {index} ({name})"));
        }
    }
    text
}
fn keycode_view(
    names: Option<&vile_core::metadata::Names>,
    catalog: &Catalog,
    kc: Keycode,
) -> crate::KeycodeView {
    crate::KeycodeView {
        code: kc.code(),
        wire: catalog.wire_name(kc),
        label: catalog.label(kc),
        description: describe(names, catalog, kc),
        tooltip: tooltip(names, catalog, kc),
        category: catalog.category(kc).as_str().into(),
        parts: vile_core::keycode::decompose(kc),
    }
}
fn describe_diff_value(
    doc: &Document,
    names: Option<&vile_core::metadata::Names>,
    entry: &vile_core::DiffEntry,
    value: &str,
) -> String {
    let catalog = doc.catalog();
    if let Some(index) = entry.index {
        match entry.section {
            vile_core::DiffSection::Macro => {
                if let Some(slot) = doc.macros.get(index) {
                    if slot.actions.is_empty() {
                        return "Empty macro".into();
                    }
                    return slot
                        .actions
                        .iter()
                        .map(|action| match action {
                            MacroAction::Text(text) => format!("Text {text:?}"),
                            MacroAction::Delay(ms) => format!("Delay {ms} ms"),
                            MacroAction::Tap(keys)
                            | MacroAction::Down(keys)
                            | MacroAction::Up(keys) => {
                                let kind = match action {
                                    MacroAction::Tap(_) => "Tap",
                                    MacroAction::Down(_) => "Press",
                                    _ => "Release",
                                };
                                format!(
                                    "{kind} {}",
                                    keys.iter()
                                        .map(|key| describe(names, &catalog, *key))
                                        .collect::<Vec<_>>()
                                        .join(" + ")
                                )
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("; ");
                }
            }
            vile_core::DiffSection::Combo => {
                if let Some(combo) = doc.combo.as_ref().and_then(|combos| combos.get(index)) {
                    let keys = combo
                        .keys
                        .iter()
                        .filter(|key| **key != Keycode::NO)
                        .map(|key| describe(names, &catalog, *key))
                        .collect::<Vec<_>>();
                    return format!(
                        "{} → {}",
                        if keys.is_empty() {
                            "No triggers".into()
                        } else {
                            keys.join(" + ")
                        },
                        describe(names, &catalog, combo.output)
                    );
                }
            }
            _ => {}
        }
    }
    catalog
        .parse(value)
        .map(|key| describe(names, &catalog, key))
        .unwrap_or_else(|_| value.into())
}

fn diff_lines(editor: &Editor, pending: bool) -> Vec<DiffLineDto> {
    let entries = if pending {
        vile_core::diff::diff(editor.disk_doc(), editor.doc(), editor.board())
    } else {
        editor.diff()
    };
    let old_doc = if pending {
        editor.disk_doc()
    } else {
        editor.base_doc()
    };
    // Names live beside the file; a commit or a keyboard read has none.
    let old_names = if !pending && editor.diff_base() != DiffBase::Disk {
        None
    } else {
        Some(editor.disk_names())
    };
    let mut lines: Vec<_> = entries
        .into_iter()
        .map(|d| line_dto(d, old_doc, old_names, editor))
        .collect();
    lines.extend(name_lines(editor.disk_names(), editor.names()));
    if pending && editor.names_pending() && lines.iter().all(|line| line.section != "names") {
        lines.push(DiffLineDto {
            section: "names".into(),
            line: "Names sidecar still needs saving".into(),
            layer: None,
            key_id: None,
            index: None,
            field: None,
            old: "unsaved".into(),
            new: "retry save".into(),
            old_description: "Names sidecar not saved".into(),
            new_description: "Retry saving names".into(),
        });
    }
    lines
}

/// One diff entry, with its old side read from `old_doc` and `old_names`.
fn line_dto(
    d: DiffEntry,
    old_doc: &Document,
    old_names: Option<&vile_core::metadata::Names>,
    editor: &Editor,
) -> DiffLineDto {
    let old_description = describe_diff_value(old_doc, old_names, &d, &d.old);
    let new_description = describe_diff_value(editor.doc(), Some(editor.names()), &d, &d.new);
    DiffLineDto {
        section: d.section.as_str().into(),
        line: d.line,
        layer: d.layer,
        key_id: d.key_id,
        index: d.index,
        field: d.field,
        old: d.old,
        new: d.new,
        old_description,
        new_description,
    }
}

/// One line per layer, macro or combo name that differs between `old` and `new`.
fn name_lines(
    old: &vile_core::metadata::Names,
    new: &vile_core::metadata::Names,
) -> Vec<DiffLineDto> {
    let mut lines = Vec::new();
    for (kind, old, new) in [
        ("layer", &old.layers, &new.layers),
        ("macro", &old.macros, &new.macros),
        ("combo", &old.combos, &new.combos),
    ] {
        let indices: std::collections::BTreeSet<_> =
            old.keys().chain(new.keys()).copied().collect();
        for index in indices {
            if old.get(&index) != new.get(&index) {
                let a = old.get(&index).cloned().unwrap_or_default();
                let b = new.get(&index).cloned().unwrap_or_default();
                lines.push(DiffLineDto {
                    section: "names".into(),
                    line: format!("{kind} {index} name: {a} → {b}"),
                    layer: (kind == "layer").then_some(index),
                    key_id: None,
                    index: Some(index),
                    field: Some(kind.into()),
                    old: a.clone(),
                    new: b.clone(),
                    old_description: a,
                    new_description: b,
                });
            }
        }
    }
    lines
}

/// The changes as intents, when the board matches both documents and every intent names keys
/// the board has. `None` when there is no intent to show.
fn story_dto(editor: &Editor) -> Option<StoryDto> {
    let base = editor.base_doc();
    let doc = editor.doc();
    let board = editor
        .board()
        .filter(|board| board.matches(base) && board.matches(doc))?;
    let story = intent::explain(base, editor.disk_names(), doc, editor.names(), Some(board));
    if story.intents.is_empty() {
        return None;
    }
    let catalog = doc.catalog();
    let intents = story
        .intents
        .iter()
        .map(|item| intent_dto(item, board, &catalog))
        .collect::<Option<Vec<_>>>()?;
    let mut rest: Vec<DiffLineDto> = story
        .rest
        .into_iter()
        .map(|d| line_dto(d, &story.applied, Some(&story.applied_names), editor))
        .collect();
    rest.extend(name_lines(&story.applied_names, editor.names()));
    let reference = baseline_dto(&story.applied, &story.applied_names, doc, editor.names());
    Some(StoryDto {
        intents,
        rest,
        reference,
    })
}

fn intent_dto(item: &Intent, board: &Board, catalog: &Catalog) -> Option<IntentDto> {
    let at = |key: &KeyRef| {
        Some(KeyAtDto {
            layer: key.layer,
            key_id: board.key_at(key.pos.row, key.pos.col)?.id.clone(),
        })
    };
    let key_id = |pos: &Pos| Some(board.key_at(pos.row, pos.col)?.id.clone());
    Some(match item {
        Intent::LayersReordered {
            order, renumbered, ..
        } => IntentDto::LayersReordered {
            order: order.clone(),
            renumbered: *renumbered,
        },
        Intent::LayerFilled { layer, value, keys } => IntentDto::LayerFilled {
            layer: *layer,
            value: catalog.wire_name(*value),
            keys: *keys,
        },
        Intent::LayerCopied { from, to, keys } => IntentDto::LayerCopied {
            from: *from,
            to: *to,
            keys: *keys,
        },
        Intent::KeysSwapped { a, b } => IntentDto::KeysSwapped {
            a: at(a)?,
            b: at(b)?,
        },
        Intent::KeyMoved { from, to } => IntentDto::KeyMoved {
            from: at(from)?,
            to: at(to)?,
        },
        Intent::KeysFilled {
            layer,
            value,
            positions,
        } => IntentDto::KeysFilled {
            layer: *layer,
            value: catalog.wire_name(*value),
            keys: positions.iter().map(key_id).collect::<Option<Vec<_>>>()?,
        },
        Intent::SlotsSwapped {
            kind,
            a,
            b,
            renumbered,
            ..
        } => IntentDto::SlotsSwapped {
            feature: feature_kind_name(*kind).into(),
            a: *a,
            b: *b,
            renumbered: *renumbered,
        },
        Intent::SlotCopied { kind, from, to } => IntentDto::SlotCopied {
            feature: feature_kind_name(*kind).into(),
            from: *from,
            to: *to,
        },
    })
}

fn macro_to_dto(catalog: &Catalog, index: usize, m: &Macro) -> MacroDto {
    let actions = m
        .actions
        .iter()
        .map(|action| match action {
            MacroAction::Tap(keys) => MacroActionDto {
                kind: "tap".to_string(),
                keys: keys.iter().map(|k| catalog.wire_name(*k)).collect(),
                text: String::new(),
                delay: 0,
            },
            MacroAction::Down(keys) => MacroActionDto {
                kind: "down".to_string(),
                keys: keys.iter().map(|k| catalog.wire_name(*k)).collect(),
                text: String::new(),
                delay: 0,
            },
            MacroAction::Up(keys) => MacroActionDto {
                kind: "up".to_string(),
                keys: keys.iter().map(|k| catalog.wire_name(*k)).collect(),
                text: String::new(),
                delay: 0,
            },
            MacroAction::Text(text) => MacroActionDto {
                kind: "text".to_string(),
                keys: Vec::new(),
                text: text.clone(),
                delay: 0,
            },
            MacroAction::Delay(ms) => MacroActionDto {
                kind: "delay".to_string(),
                keys: Vec::new(),
                text: String::new(),
                delay: *ms,
            },
        })
        .collect();
    MacroDto { index, actions }
}

fn macro_from_dto(catalog: &Catalog, actions: &[MacroActionDto]) -> Result<Macro, String> {
    let mut out = Vec::new();
    for action in actions {
        let parsed = match action.kind.as_str() {
            "tap" | "down" | "up" => {
                let keys = action
                    .keys
                    .iter()
                    .map(|k| catalog.parse_input(k).map_err(err))
                    .collect::<Result<Vec<_>, String>>()?;
                match action.kind.as_str() {
                    "tap" => MacroAction::Tap(keys),
                    "down" => MacroAction::Down(keys),
                    _ => MacroAction::Up(keys),
                }
            }
            "text" => MacroAction::Text(action.text.clone()),
            "delay" => MacroAction::Delay(action.delay),
            other => return Err(format!("unknown macro action \"{other}\"")),
        };
        out.push(parsed);
    }
    Ok(Macro { actions: out })
}

fn positions(board: &Board, ids: &[String]) -> Result<Vec<Pos>, String> {
    ids.iter()
        .map(|id| {
            board
                .key_by_id(id)
                .map(|key| Pos {
                    row: key.row,
                    col: key.col,
                })
                .ok_or_else(|| format!("unknown key id \"{id}\""))
        })
        .collect()
}

fn key_refs(board: &Board, refs: &[KeyRefDto]) -> Result<Vec<KeyRef>, String> {
    refs.iter()
        .map(|r| -> Result<KeyRef, String> {
            let key = board
                .key_by_id(&r.key)
                .ok_or_else(|| format!("unknown key id \"{}\"", r.key))?;
            Ok(KeyRef {
                layer: r.layer,
                pos: Pos {
                    row: key.row,
                    col: key.col,
                },
            })
        })
        .collect()
}

fn key_code(catalog: &Catalog, text: &str) -> Result<Keycode, String> {
    catalog.parse_input(text).map_err(err)
}

/// Applies one operation to the editor and returns the warnings it produced.
fn apply_to(
    editor: &mut Editor,
    op: OpDto,
    board: &Board,
    catalog: &Catalog,
) -> Result<Vec<String>, String> {
    match op {
        OpDto::PatchFields { paths, patch } => {
            let existing: std::collections::BTreeMap<_, _> =
                editor.doc().keycodes().into_iter().collect();
            let mut replacements = std::collections::BTreeMap::new();
            for path in paths {
                let current = existing
                    .get(&path)
                    .ok_or_else(|| format!("Keycode field no longer exists: {path}"))?;
                replacements.insert(
                    path.clone(),
                    patch.apply(*current).map_err(|e| format!("{path}: {e}"))?,
                );
            }
            editor
                .apply(|doc| doc.replace_keycodes(&replacements))
                .map_err(err)
        }
        OpDto::ReplaceFields { paths, keycode } => {
            let kc = key_code(catalog, &keycode)?;
            let replacements = paths.into_iter().map(|p| (p, kc)).collect();
            editor
                .apply(|doc| doc.replace_keycodes(&replacements))
                .map_err(err)
        }
        OpDto::Rename { kind, index, name } => {
            let name = name.trim().to_string();
            if name.chars().count() > 100 || name.chars().any(char::is_control) {
                return Err(
                    "Names must be at most 100 characters without control characters".into(),
                );
            }
            editor
                .apply_named(|doc, names| {
                    let (map, count) = match kind.as_str() {
                        "layer" => (&mut names.layers, doc.layer_count()),
                        "macro" => (&mut names.macros, doc.macros.len()),
                        "combo" => (&mut names.combos, doc.combo.as_ref().map_or(0, Vec::len)),
                        _ => return Err(ops::OpError::Invalid("Unknown name kind".into())),
                    };
                    if index >= count {
                        return Err(ops::OpError::Invalid("Named item does not exist".into()));
                    }
                    if name.is_empty() {
                        map.remove(&index);
                    } else {
                        map.insert(index, name);
                    }
                    Ok(Vec::new())
                })
                .map_err(err)
        }
        OpDto::SetKeys {
            layer,
            keys,
            keycode,
        } => {
            let targets = positions(board, &keys)?;
            let kc = key_code(catalog, &keycode)?;
            editor
                .apply(|doc| ops::set_keys(doc, layer, &targets, kc))
                .map_err(err)
        }
        OpDto::ClearKeys { layer, keys } => {
            let targets = positions(board, &keys)?;
            editor
                .apply(|doc| ops::clear_keys(doc, layer, &targets))
                .map_err(err)
        }
        OpDto::TransparentKeys { layer, keys } => {
            let targets = positions(board, &keys)?;
            editor
                .apply(|doc| ops::transparent_keys(doc, layer, &targets))
                .map_err(err)
        }
        OpDto::CopyKeys { layer, keys } => {
            let targets = positions(board, &keys)?;
            editor.copy_keys(layer, &targets).map_err(err)?;
            Ok(Vec::new())
        }
        OpDto::PasteKeys { layer, keys } => {
            let selection = positions(board, &keys)?;
            editor.paste_keys(layer, &selection).map_err(err)
        }
        OpDto::SwapKeys { a, b } => {
            let a = key_refs(board, &a)?;
            let b = key_refs(board, &b)?;
            editor.apply(|doc| ops::swap_keys(doc, &a, &b)).map_err(err)
        }
        OpDto::ClearLayer { layer, transparent } => {
            let kc = if transparent {
                Keycode::TRNS
            } else {
                Keycode::NO
            };
            editor
                .apply(|doc| ops::fill_layer(doc, layer, kc))
                .map_err(err)
        }
        OpDto::CopyLayer { layer } => {
            editor.copy_layer(layer).map_err(err)?;
            Ok(Vec::new())
        }
        OpDto::PasteLayer { layer } => editor.paste_layer(layer).map_err(err),
        OpDto::CopyFeatureSlots { kind, indices } => {
            editor
                .copy_feature_slots(feature_kind(&kind)?, &indices)
                .map_err(err)?;
            Ok(Vec::new())
        }
        OpDto::CutFeatureSlots { kind, indices } => editor
            .cut_feature_slots(feature_kind(&kind)?, &indices)
            .map_err(err),
        OpDto::PasteFeatureSlots { kind, indices } => editor
            .paste_feature_slots(feature_kind(&kind)?, &indices)
            .map_err(err),
        OpDto::CopyFeatureSlotsTo { kind, from, to } => editor
            .copy_feature_slots_to(feature_kind(&kind)?, &from, &to)
            .map_err(err),
        OpDto::ClearFeatureSlots { kind, indices } => editor
            .clear_feature_slots(feature_kind(&kind)?, &indices)
            .map_err(err),
        OpDto::SetFeatureSlotsEnabled {
            kind,
            indices,
            enabled,
        } => editor
            .set_feature_slots_enabled(feature_kind(&kind)?, &indices, enabled)
            .map_err(err),
        OpDto::SwapFeatureSlots { kind, a, b } => editor
            .swap_feature_slots(feature_kind(&kind)?, a, b)
            .map_err(err),
        OpDto::SwapLayers { a, b } => editor
            .apply_named(|doc, names| {
                let result = ops::swap_layers(doc, a, b)?;
                let mut perm: Vec<_> = (0..doc.layer_count()).collect();
                perm.swap(a, b);
                names.remap_layers(&perm);
                Ok(result)
            })
            .map_err(err),
        OpDto::MoveLayer { from, to } => editor
            .apply_named(|doc, names| {
                let result = ops::move_layer(doc, from, to)?;
                let mut order: Vec<_> = (0..doc.layer_count()).collect();
                let old = order.remove(from);
                order.insert(to, old);
                let mut perm = vec![0; order.len()];
                for (new, old) in order.into_iter().enumerate() {
                    perm[old] = new;
                }
                names.remap_layers(&perm);
                Ok(result)
            })
            .map_err(err),
        OpDto::MirrorLayer { layer, mode } => {
            let mode = match mode.as_str() {
                "swap" => MirrorMode::Swap,
                "leftToRight" => MirrorMode::LeftToRight,
                "rightToLeft" => MirrorMode::RightToLeft,
                other => return Err(format!("unknown mirror mode \"{other}\"")),
            };
            editor
                .apply(|doc| ops::mirror_layer(doc, board, layer, mode))
                .map_err(err)
        }
        OpDto::SetCombo {
            index,
            keys,
            output,
        } => {
            if keys.len() != 4 {
                return Err(
                    "a combo needs exactly 4 input keys (use KC_NO for unused ones)".to_string(),
                );
            }
            let combo = Combo {
                keys: [
                    key_code(catalog, &keys[0])?,
                    key_code(catalog, &keys[1])?,
                    key_code(catalog, &keys[2])?,
                    key_code(catalog, &keys[3])?,
                ],
                output: key_code(catalog, &output)?,
            };
            editor
                .apply(|doc| ops::set_combo(doc, index, combo))
                .map_err(err)
        }
        OpDto::SetMacro { index, actions } => {
            let m = macro_from_dto(catalog, &actions)?;
            editor
                .apply(|doc| ops::set_macro(doc, index, m))
                .map_err(err)
        }
        OpDto::SetTapDance {
            index,
            on_tap,
            on_hold,
            on_double_tap,
            on_tap_hold,
            tapping_term,
        } => {
            let td = TapDance {
                on_tap: key_code(catalog, &on_tap)?,
                on_hold: key_code(catalog, &on_hold)?,
                on_double_tap: key_code(catalog, &on_double_tap)?,
                on_tap_hold: key_code(catalog, &on_tap_hold)?,
                tapping_term,
            };
            editor
                .apply(|doc| ops::set_tap_dance(doc, index, td))
                .map_err(err)
        }
        OpDto::SetKeyOverride {
            index,
            trigger,
            replacement,
            layers,
            trigger_mods,
            negative_mod_mask,
            suppressed_mods,
            options,
        } => {
            let ko = KeyOverride {
                trigger: key_code(catalog, &trigger)?,
                replacement: key_code(catalog, &replacement)?,
                layers,
                trigger_mods,
                negative_mod_mask,
                suppressed_mods,
                options,
            };
            editor
                .apply(|doc| ops::set_key_override(doc, index, ko))
                .map_err(err)
        }
        OpDto::SetAltRepeat {
            index,
            keycode,
            alt_keycode,
            allowed_mods,
            options,
        } => {
            let ar = AltRepeatKey {
                keycode: key_code(catalog, &keycode)?,
                alt_keycode: key_code(catalog, &alt_keycode)?,
                allowed_mods,
                options,
            };
            editor
                .apply(|doc| ops::set_alt_repeat_key(doc, index, ar))
                .map_err(err)
        }
    }
}

/// The wire name of a slot family, as `feature_kind` reads it.
fn feature_kind_name(kind: FeatureSlotKind) -> &'static str {
    match kind {
        FeatureSlotKind::Combo => "combo",
        FeatureSlotKind::Macro => "macro",
        FeatureSlotKind::TapDance => "tapDance",
        FeatureSlotKind::KeyOverride => "keyOverride",
        FeatureSlotKind::AltRepeat => "altRepeat",
    }
}

fn feature_kind(value: &str) -> Result<FeatureSlotKind, String> {
    match value {
        "combo" => Ok(FeatureSlotKind::Combo),
        "macro" => Ok(FeatureSlotKind::Macro),
        "tapDance" => Ok(FeatureSlotKind::TapDance),
        "keyOverride" => Ok(FeatureSlotKind::KeyOverride),
        "altRepeat" => Ok(FeatureSlotKind::AltRepeat),
        other => Err(format!("unknown feature slot kind \"{other}\"")),
    }
}

fn slot_use_dtos(doc: &Document, board: Option<&Board>) -> Vec<SlotUseDto> {
    slots::uses(doc)
        .into_iter()
        .map(|slot_use| SlotUseDto {
            feature: feature_kind_name(slot_use.kind).into(),
            index: slot_use.index,
            path: slot_use.path,
            place: place_dto(&slot_use.place, board),
        })
        .collect()
}

fn place_dto(place: &Place, board: Option<&Board>) -> PlaceDto {
    match *place {
        Place::Key { layer, row, col } => PlaceDto::Key {
            layer,
            key_id: board
                .and_then(|board| board.key_at(row, col))
                .map(|key| key.id.clone())
                .unwrap_or_else(|| format!("r{row}c{col}")),
        },
        Place::Knob {
            layer,
            knob,
            clockwise,
        } => PlaceDto::Knob {
            layer,
            knob,
            clockwise,
        },
        Place::Slot { kind, index, field } => PlaceDto::Slot {
            feature: feature_kind_name(kind).into(),
            index,
            field: slot_field_name(field),
        },
    }
}

fn slot_field_name(field: SlotField) -> String {
    match field {
        SlotField::ComboKey(key) => format!("trigger{}", key + 1),
        SlotField::ComboOutput => "output".into(),
        SlotField::MacroKey { action, .. } => format!("action{}", action + 1),
        SlotField::TapDance(0) => "tap".into(),
        SlotField::TapDance(1) => "hold".into(),
        SlotField::TapDance(2) => "doubleTap".into(),
        SlotField::TapDance(_) => "tapHold".into(),
        SlotField::OverrideTrigger => "trigger".into(),
        SlotField::OverrideReplacement => "replacement".into(),
        SlotField::AltKey => "key".into(),
        SlotField::AltAlternate => "alternate".into(),
    }
}

fn clipboard_dto(clipboard: Option<&Clipboard>) -> Option<ClipboardDto> {
    Some(match clipboard? {
        Clipboard::Keys { values, .. } => ClipboardDto {
            kind: "keys".into(),
            feature: None,
            count: values.len(),
        },
        Clipboard::Layer { .. } => ClipboardDto {
            kind: "layer".into(),
            feature: None,
            count: 1,
        },
        Clipboard::Features { kind, entries } => ClipboardDto {
            kind: "feature".into(),
            feature: Some(feature_kind_name(*kind).into()),
            count: entries.len(),
        },
    })
}
