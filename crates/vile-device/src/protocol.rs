//! Vial protocol 6 and VIA protocol 9 read codecs. Layouts follow the pinned
//! upstream revisions below; docs/vial-protocol-6.md cites the source lines.

/// vial-kb/vial-qmk, branch `vial`, used for firmware request and reply layouts.
pub const VIAL_QMK_REVISION: &str = "dd43959ae5c08d8a28d38a1acf7b04e86b14a344";
/// vial-kb/vial-gui, branch `main`, used for host decoding and `.vil` export shape.
pub const VIAL_GUI_REVISION: &str = "aef8222a2d0429a183b2ed692d5f9efcfd383f08";
