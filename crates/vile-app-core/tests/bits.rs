use vile_app_core::bits::{MOD_BITS, MOD_LABELS, has_bit, lookup, mod_names, toggle_bit};

/// vitest: lib/bits.test.ts "bits > tests and toggles bits"
#[test]
fn tests_and_toggles_bits() {
    assert!(has_bit(0b101, 0));
    assert!(!has_bit(0b101, 1));
    assert_eq!(toggle_bit(0b101, 1), 0b111);
    assert_eq!(toggle_bit(0b111, 0), 0b110);
    assert_eq!(toggle_bit(0xffff, 15), 0x7fff);
}

/// vitest: lib/bits.test.ts "bits > names modifier masks in bit order"
#[test]
fn names_modifier_masks_in_bit_order() {
    let names: Vec<&str> = MOD_BITS.iter().map(|m| m.name).collect();
    assert_eq!(
        names,
        [
            "LCTL", "LSFT", "LALT", "LGUI", "RCTL", "RSFT", "RALT", "RGUI"
        ]
    );
    assert_eq!(mod_names(0), "none");
    assert_eq!(mod_names(0x02), "LSFT");
    assert_eq!(mod_names(0x22), "LSFT+RSFT");
}

/// vitest: lib/bits.test.ts "bits > labels every modifier with a short name"
#[test]
fn labels_every_modifier_with_a_short_name() {
    assert_eq!(lookup(MOD_LABELS, "LCTL"), Some("L Ctrl"));
    assert!(
        MOD_BITS
            .iter()
            .all(|m| lookup(MOD_LABELS, m.name).is_some())
    );
}
