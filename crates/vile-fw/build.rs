//! Builds vial-qmk's protocol sources for the host from the git-ignored cache
//! that `tools/fetch-vial-qmk.sh` fills. Without the sources or python3 the
//! crate still builds, with `vile_fw_unavailable` set and the reason in
//! `VILE_FW_UNAVAILABLE`; the tests report that reason and skip. A compile
//! error in present sources fails the build.
use std::path::PathBuf;
use std::process::Command;

/// Must match COMMIT in tools/fetch-vial-qmk.sh.
const COMMIT: &str = "dd43959ae5c08d8a28d38a1acf7b04e86b14a344";

/// Protocol sources and what they pull in, relative to the vial-qmk root.
const SOURCES: &[&str] = &[
    "quantum/via.c",
    "quantum/dynamic_keymap.c",
    "quantum/qmk_settings.c",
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

/// The owner's build flags: build_vial.mk, the keymap's rules.mk features,
/// and the generated feature defines. VIALRGB_ENABLE is set for vial.c only;
/// see the crate documentation in src/lib.rs.
const DEFINES: &[&str] = &[
    "VIA_ENABLE",
    "VIAL_ENABLE",
    "NO_DEBUG",
    "NO_PRINT",
    "DYNAMIC_KEYMAP_ENABLE",
    "RAW_ENABLE",
    "EXTRAKEY_ENABLE",
    "ENCODER_ENABLE",
    "ENCODER_MAP_ENABLE",
    "TAP_DANCE_ENABLE",
    "COMBO_ENABLE",
    "KEY_OVERRIDE_ENABLE",
    "REPEAT_KEY_ENABLE",
    "CAPS_WORD_ENABLE",
    "LAYER_LOCK_ENABLE",
    "MOUSEKEY_ENABLE",
    "AUTO_SHIFT_ENABLE",
    "QMK_SETTINGS",
    "EEPROM_ENABLE",
    "EEPROM_CUSTOM",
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
    println!("cargo:rustc-env=VILE_FW_SOURCE={}", qmk.display());
    println!("cargo:rustc-env=VILE_FW_COMMIT={COMMIT}");

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let generated = out.join("generated");
    std::fs::create_dir_all(&generated).unwrap();
    let definition = root.join("crates/vile-sim/profiles/corne-owner/vial.json");
    println!("cargo:rerun-if-changed={}", definition.display());
    // vial-qmk's own generator, as build_vial.mk runs it.
    let header = generated.join("vial_generated_keyboard_definition.h");
    let status = Command::new("python3")
        .arg(qmk.join("util/vial_generate_definition.py"))
        .arg(&definition)
        .arg(&header)
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => panic!("vial_generate_definition.py failed: {s}"),
        Err(e) => {
            unavailable(&format!("python3 is needed to embed vial.json: {e}"));
            return;
        }
    }

    let harness = manifest.join("harness");
    let base = || {
        let mut b = cc::Build::new();
        b.std("gnu11")
            .flag("-funsigned-char")
            // Upstream code; its warnings are not ours to fix.
            .warnings(false)
            .flag_if_supported("-w")
            .flag("-include")
            .flag(harness.join("config.h").to_str().unwrap())
            .define("QMK_KEYBOARD_H", "\"harness_keyboard.h\"")
            .include(&generated)
            .include(&harness);
        for dir in INCLUDES {
            b.include(qmk.join(dir));
        }
        for def in DEFINES {
            b.define(def, None);
        }
        b
    };
    let objects = |b: &mut cc::Build, files: &[PathBuf]| -> Vec<PathBuf> {
        for f in files {
            b.file(f);
        }
        b.compile_intermediates()
    };

    let mut all = Vec::new();
    all.extend(objects(
        base().define("VIALRGB_ENABLE", None),
        &[qmk.join("quantum/vial.c")],
    ));
    let keymap = harness.join("keymap.c");
    all.extend(objects(
        base().define(
            "KEYMAP_C",
            Some(format!("\"{}\"", keymap.display()).as_str()),
        ),
        &[qmk.join("quantum/keymap_introspection.c")],
    ));
    let mut main = base();
    for f in SOURCES {
        main.file(qmk.join(f));
    }
    main.file(harness.join("shim.c"));
    main.objects(&all);
    main.compile("vilefw");
}
