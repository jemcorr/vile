//! Builds vial-qmk's protocol sources for the host, once per harness
//! profile, from the git-ignored cache that `tools/fetch-vial-qmk.sh` fills.
//! Each profile becomes its own shared library, so the firmware's C globals
//! of two profiles never meet; the crate loads them at run time.
//!
//! Without the sources, python3 or a supported OS the crate still builds,
//! with `vile_fw_unavailable` set and the reason in `VILE_FW_UNAVAILABLE`;
//! the tests report that reason and skip. A compile or link error in present
//! sources fails the build.
use std::path::{Path, PathBuf};
use std::process::Command;

/// Must match COMMIT in tools/fetch-vial-qmk.sh.
const COMMIT: &str = "dd43959ae5c08d8a28d38a1acf7b04e86b14a344";

/// Sources every profile needs, relative to the vial-qmk root.
const SOURCES: &[&str] = &[
    "quantum/via.c",
    "quantum/dynamic_keymap.c",
    "quantum/eeconfig.c",
    "quantum/keycode_config.c",
    "quantum/bitwise.c",
    "quantum/nvm/eeprom/nvm_dynamic_keymap.c",
    "quantum/nvm/eeprom/nvm_via.c",
    "quantum/nvm/eeprom/nvm_eeconfig.c",
    // QMK's own in-memory EEPROM and virtual timer for host tests.
    "platforms/test/eeprom.c",
    "platforms/test/timer.c",
    "platforms/timer.c",
];

const INCLUDES: &[&str] = &[
    "",
    "quantum",
    "quantum/keymap_extras",
    "quantum/process_keycode",
    "quantum/logging",
    "quantum/nvm",
    "quantum/nvm/eeprom",
    "quantum/rgblight",
    "quantum/send_string",
    "quantum/bootmagic",
    "quantum/sequencer",
    "quantum/keycodes",
    "tmk_core",
    "tmk_core/protocol",
    "drivers",
    "drivers/eeprom",
    "platforms",
    "platforms/test",
];

/// Flags every Vial build has (build_vial.mk, via/raw/dynamic keymap) plus
/// the harness store.
const COMMON_DEFINES: &[&str] = &[
    "VIA_ENABLE",
    "VIAL_ENABLE",
    "NO_DEBUG",
    "NO_PRINT",
    "DYNAMIC_KEYMAP_ENABLE",
    "RAW_ENABLE",
    "EEPROM_ENABLE",
    "EEPROM_CUSTOM",
];

struct HarnessProfile {
    /// Name of the vile-sim profile it matches, and of its directory in
    /// `harness/` with its config.h.
    name: &'static str,
    /// vile-sim profile directory whose vial.json the firmware embeds.
    definition: &'static str,
    /// Directory in `harness/` with the profile's config.h.
    config: &'static str,
    /// Extra Vile-owned sources in `harness/`, for test-only experiments.
    extra_sources: &'static [&'static str],
    /// Feature flags from the keymap's rules.mk and build_vial.mk.
    defines: &'static [&'static str],
    /// Set for vial.c only: `vialrgb.c` needs the RGB Matrix stack.
    vialrgb: bool,
    qmk_settings: bool,
}

/// Feature flags of the owner's crkbd vial keymap rules.mk.
const CORNE_OWNER_DEFINES: &[&str] = &[
    "EXTRAKEY_ENABLE",
    "ENCODER_ENABLE",
    "ENCODER_MAP_ENABLE",
    "TAP_DANCE_ENABLE",
    "TAPPING_TERM_PER_KEY",
    "COMBO_ENABLE",
    "KEY_OVERRIDE_ENABLE",
    "REPEAT_KEY_ENABLE",
    "CAPS_WORD_ENABLE",
    "LAYER_LOCK_ENABLE",
    "MOUSEKEY_ENABLE",
    "AUTO_SHIFT_ENABLE",
    "QMK_SETTINGS",
];

/// Feature flags of a stock vial keymap that keeps build_vial.mk's
/// defaults (QMK settings, tap dance, combos, key overrides, alt repeat,
/// Caps Word, Layer Lock) on a board with extra keys and mouse keys.
const VIAL_DEFAULT_DEFINES: &[&str] = &[
    "EXTRAKEY_ENABLE",
    "MOUSEKEY_ENABLE",
    "TAP_DANCE_ENABLE",
    "COMBO_ENABLE",
    "KEY_OVERRIDE_ENABLE",
    "REPEAT_KEY_ENABLE",
    "CAPS_WORD_ENABLE",
    "LAYER_LOCK_ENABLE",
    "AUTO_SHIFT_ENABLE",
    "QMK_SETTINGS",
];

/// [`VIAL_DEFAULT_DEFINES`] with an encoder map.
const VIAL_DEFAULT_ENCODER_DEFINES: &[&str] = &[
    "EXTRAKEY_ENABLE",
    "MOUSEKEY_ENABLE",
    "ENCODER_ENABLE",
    "ENCODER_MAP_ENABLE",
    "TAP_DANCE_ENABLE",
    "COMBO_ENABLE",
    "KEY_OVERRIDE_ENABLE",
    "REPEAT_KEY_ENABLE",
    "CAPS_WORD_ENABLE",
    "LAYER_LOCK_ENABLE",
    "AUTO_SHIFT_ENABLE",
    "QMK_SETTINGS",
];

const PROFILES: &[HarnessProfile] = &[
    HarnessProfile {
        name: "corne-owner",
        definition: "corne-owner",
        config: "corne-owner",
        extra_sources: &[],
        defines: CORNE_OWNER_DEFINES,
        vialrgb: true,
        qmk_settings: true,
    },
    // Stock crkbd/keymaps/vial rules.mk with TAP_DANCE_ENABLE and
    // KEY_OVERRIDE_ENABLE also off. RGBLIGHT_ENABLE is left out, so lighting
    // commands answer id_unhandled; Vile reads no lighting.
    HarnessProfile {
        name: "crkbd-vial-reduced",
        definition: "crkbd-vial",
        config: "crkbd-vial-reduced",
        extra_sources: &[],
        defines: &[],
        vialrgb: false,
        qmk_settings: false,
    },
    // M2 vendor-extension experiment: corne-owner plus a keyboard-level
    // raw_hid_receive_kb (harness/vendor_ext.c). Test-only.
    HarnessProfile {
        name: "corne-owner-ext",
        definition: "corne-owner",
        config: "corne-owner",
        extra_sources: &["vendor_ext.c"],
        defines: CORNE_OWNER_DEFINES,
        vialrgb: true,
        qmk_settings: true,
    },
    // The same, on a keyboard that already overrides raw_hid_receive_kb
    // and chains to the extension (harness/keyboard_override.c).
    HarnessProfile {
        name: "corne-owner-ext-chained",
        definition: "corne-owner",
        config: "corne-owner",
        extra_sources: &["vendor_ext.c", "keyboard_override.c"],
        defines: CORNE_OWNER_DEFINES,
        vialrgb: true,
        qmk_settings: true,
    },
    // Other vial-qmk keyboards, each built from its keymaps/vial
    // config.h and rules.mk plus its keyboard.json features; see
    // harness/<name>/config.h and docs/vial-replacement-roadmap.md
    // ("Keyboard coverage") for why each was chosen. Lighting drivers
    // (RGB Matrix, backlight) are left out as for corne-owner.
    // keebio/bdn9/rev2: rules.mk sets VIALRGB, TAP_DANCE, ENCODER and
    // ENCODER_MAP; keyboard.json features mousekey and extrakey.
    HarnessProfile {
        name: "bdn9-rev2",
        definition: "bdn9-rev2",
        config: "bdn9-rev2",
        extra_sources: &[],
        defines: VIAL_DEFAULT_ENCODER_DEFINES,
        vialrgb: true,
        qmk_settings: true,
    },
    // switchplate/southpaw_fullsize: rules.mk sets only VIA and VIAL;
    // keyboard.json features backlight, mousekey and extrakey.
    HarnessProfile {
        name: "southpaw-fullsize",
        definition: "southpaw-fullsize",
        config: "southpaw-fullsize",
        extra_sources: &[],
        defines: VIAL_DEFAULT_DEFINES,
        vialrgb: false,
        qmk_settings: true,
    },
    // splitkb/elora: rules.mk sets VIALRGB and ENCODER_MAP; rev1
    // keyboard.json features encoder, mousekey and extrakey.
    HarnessProfile {
        name: "elora",
        definition: "elora",
        config: "elora",
        extra_sources: &[],
        defines: VIAL_DEFAULT_ENCODER_DEFINES,
        vialrgb: true,
        qmk_settings: true,
    },
    // kiserdesigns/bigbae: rules.mk sets ENCODER_MAP; info.json features
    // mousekey and extrakey and enables its encoder.
    HarnessProfile {
        name: "bigbae",
        definition: "bigbae",
        config: "bigbae",
        extra_sources: &[],
        defines: VIAL_DEFAULT_ENCODER_DEFINES,
        vialrgb: false,
        qmk_settings: true,
    },
    // winry/winry315: rules.mk sets QMK_SETTINGS, MOUSEKEY, LAYER_LOCK and
    // REPEAT_KEY off, VIALRGB and ENCODER_MAP on; keyboard.json features
    // encoder and extrakey.
    HarnessProfile {
        name: "winry315",
        definition: "winry315",
        config: "winry315",
        extra_sources: &[],
        defines: &[
            "EXTRAKEY_ENABLE",
            "ENCODER_ENABLE",
            "ENCODER_MAP_ENABLE",
            "TAP_DANCE_ENABLE",
            "COMBO_ENABLE",
            "KEY_OVERRIDE_ENABLE",
            "CAPS_WORD_ENABLE",
        ],
        vialrgb: true,
        qmk_settings: false,
    },
];

fn unavailable(reason: &str) {
    println!("cargo:warning=vile-fw harness unavailable: {reason}");
    println!("cargo:rustc-cfg=vile_fw_unavailable");
    println!("cargo:rustc-env=VILE_FW_UNAVAILABLE={reason}");
}

fn main() {
    println!("cargo::rustc-check-cfg=cfg(vile_fw_unavailable)");
    println!("cargo:rerun-if-env-changed=VILE_VIAL_QMK_DIR");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=harness");

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.join("../..");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    if os != "macos" && os != "linux" {
        unavailable(&format!("the harness builds on macOS and Linux, not {os}"));
        return;
    }
    let qmk = std::env::var_os("VILE_VIAL_QMK_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(".cache/vial-qmk").join(COMMIT));
    let stamp = qmk.join(".fetched");
    println!("cargo:rerun-if-changed={}", stamp.display());
    if !stamp.is_file() {
        unavailable(&format!(
            "vial-qmk {COMMIT} is not at {}; run tools/fetch-vial-qmk.sh",
            qmk.display()
        ));
        return;
    }
    println!("cargo:rustc-env=VILE_FW_COMMIT={COMMIT}");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut libraries = Vec::new();
    for profile in PROFILES {
        match build_profile(profile, &qmk, &root, &manifest, &out, &os) {
            Ok(library) => libraries.push(format!("{}={}", profile.name, library.display())),
            Err(reason) => {
                unavailable(&reason);
                return;
            }
        }
    }
    println!("cargo:rustc-env=VILE_FW_LIBRARIES={}", libraries.join(";"));
}

/// Compiles one profile and links it into a shared library. Err only for a
/// missing tool; a failing compile or link panics.
fn build_profile(
    profile: &HarnessProfile,
    qmk: &Path,
    root: &Path,
    manifest: &Path,
    out: &Path,
    os: &str,
) -> Result<PathBuf, String> {
    let dir = out.join(profile.name);
    let generated = dir.join("generated");
    std::fs::create_dir_all(&generated).unwrap();
    let definition = root
        .join("crates/vile-sim/profiles")
        .join(profile.definition)
        .join("vial.json");
    println!("cargo:rerun-if-changed={}", definition.display());
    // vial-qmk's own generator, as build_vial.mk runs it.
    let status = Command::new("python3")
        .arg(qmk.join("util/vial_generate_definition.py"))
        .arg(&definition)
        .arg(generated.join("vial_generated_keyboard_definition.h"))
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => panic!("vial_generate_definition.py failed: {s}"),
        Err(e) => return Err(format!("python3 is needed to embed vial.json: {e}")),
    }

    let harness = manifest.join("harness");
    let config = harness.join(profile.config).join("config.h");
    let base = |part: &str| {
        let mut b = cc::Build::new();
        b.std("gnu11")
            .pic(true)
            .out_dir(dir.join(part))
            .cargo_metadata(false)
            .flag("-funsigned-char")
            // Upstream code; its warnings are not ours to fix.
            .warnings(false)
            .flag_if_supported("-w")
            .flag("-include")
            .flag(config.to_str().unwrap())
            .define("QMK_KEYBOARD_H", "\"harness_keyboard.h\"")
            .include(&generated)
            .include(&harness);
        for include in INCLUDES {
            b.include(qmk.join(include));
        }
        for def in COMMON_DEFINES.iter().chain(profile.defines) {
            b.define(def, None);
        }
        b
    };

    let mut objects = Vec::new();
    let mut vial = base("vial");
    if profile.vialrgb {
        vial.define("VIALRGB_ENABLE", None);
    }
    objects.extend(
        vial.file(qmk.join("quantum/vial.c"))
            .compile_intermediates(),
    );
    let keymap = harness.join("keymap.c");
    objects.extend(
        base("keymap")
            .define(
                "KEYMAP_C",
                Some(format!("\"{}\"", keymap.display()).as_str()),
            )
            .file(qmk.join("quantum/keymap_introspection.c"))
            .compile_intermediates(),
    );
    let mut main = base("main");
    for source in SOURCES {
        main.file(qmk.join(source));
    }
    if profile.qmk_settings {
        main.file(qmk.join("quantum/qmk_settings.c"));
    }
    main.file(harness.join("shim.c"));
    for source in profile.extra_sources {
        main.file(harness.join(source));
    }
    let chained = profile.extra_sources.contains(&"keyboard_override.c");
    if chained {
        main.define("VILE_EXT_NO_HOOK", None);
    }
    objects.extend(main.compile_intermediates());

    let extension = if os == "macos" { "dylib" } else { "so" };
    let library = dir.join(format!("libvilefw-{}.{extension}", profile.name));
    let compiler = base("link").get_compiler();
    let mut link = compiler.to_command();
    if os == "macos" {
        // -dynamiclib fails on undefined symbols by default.
        link.arg("-dynamiclib");
    } else {
        link.args(["-shared", "-Wl,--no-undefined", "-Wl,-Bsymbolic"]);
    }
    let status = link
        .args(&objects)
        .arg("-o")
        .arg(&library)
        .status()
        .map_err(|e| format!("cannot run the C compiler to link: {e}"))?;
    assert!(
        status.success(),
        "linking {} failed: {status}",
        library.display()
    );
    Ok(library)
}
