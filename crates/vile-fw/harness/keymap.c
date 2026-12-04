/* Vile-owned stand-in for the keymap file that keymap_introspection.c
 * includes through KEYMAP_C: every layer KC_NO, so dynamic_keymap_reset()
 * on an erased store writes an all-KC_NO keymap, as SimKeyboard::factory
 * models it. Tests seed the real configuration through vile_fw_seed_*. */
#include QMK_KEYBOARD_H

const uint16_t PROGMEM keymaps[DYNAMIC_KEYMAP_LAYER_COUNT][MATRIX_ROWS][MATRIX_COLS] = {{{KC_NO}}};

#if defined(ENCODER_MAP_ENABLE)
const uint16_t PROGMEM encoder_map[DYNAMIC_KEYMAP_LAYER_COUNT][NUM_ENCODERS][NUM_DIRECTIONS] = {{{KC_NO, KC_NO}}};
#endif
