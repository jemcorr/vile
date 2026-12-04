/* Vile-owned stand-in for the keymap file that keymap_introspection.c
 * includes through KEYMAP_C. One layer of KC_NO: dynamic_keymap_reset()
 * copies it into layer 0 and fills the other layers with KC_TRNS, as it
 * does for any keymap with fewer layers than DYNAMIC_KEYMAP_LAYER_COUNT.
 * Tests seed the real configuration afterwards through vile_fw_seed_*. */
#include QMK_KEYBOARD_H

const uint16_t PROGMEM keymaps[][MATRIX_ROWS][MATRIX_COLS] = {
    [0] = {{KC_NO}},
};

#if defined(ENCODER_MAP_ENABLE)
const uint16_t PROGMEM encoder_map[][NUM_ENCODERS][NUM_DIRECTIONS] = {
    [0] = {{KC_NO, KC_NO}, {KC_NO, KC_NO}, {KC_NO, KC_NO}, {KC_NO, KC_NO}},
};
#endif
