/* Vile-owned host shim for the vial-qmk firmware harness.
 *
 * Two parts:
 *  1. Stubs for the symbols the protocol sources reference but that belong
 *     to the USB stack, the matrix scanner, key processing or other board
 *     code. None of them decodes or answers a protocol command.
 *  2. The vile_fw_* entry points the Rust crate calls through FFI.
 *
 * The firmware keeps its state in C globals. Each profile is linked into its
 * own shared library, and the Rust side serialises every call per library.
 */
#include <string.h>

#include "quantum.h"
#include "raw_hid.h"
#include "via.h"
#include "vial.h"
#include "dynamic_keymap.h"
#include "eeconfig.h"
#include "eeprom.h"
#ifdef QMK_SETTINGS
#    include "qmk_settings.h"
#endif

/* ---------------------------------------------------------------------- */
/* Reply capture: via.c answers by calling raw_hid_send once per request. */

static uint8_t reply[32];
static int     reply_count;
static uint8_t reply_length;

void raw_hid_send(uint8_t *data, uint8_t length) {
    reply_count++;
    reply_length = length;
    memset(reply, 0, sizeof(reply));
    memcpy(reply, data, length < sizeof(reply) ? length : sizeof(reply));
}

/* ---------------------------------------------------------------------- */
/* Matrix: an injectable switch state, read by the unlock combo. */

static matrix_row_t matrix_state[MATRIX_ROWS];

bool matrix_is_on(uint8_t row, uint8_t col) {
    return row < MATRIX_ROWS && (matrix_state[row] & ((matrix_row_t)1 << col));
}

matrix_row_t matrix_get_row(uint8_t row) {
    return row < MATRIX_ROWS ? matrix_state[row] : 0;
}

/* ---------------------------------------------------------------------- */
/* Key processing and host output: recorded or ignored. They run only when
 * a macro or keycode is played, which no read command does. */

static int bootloader_jumps;
static int key_events;

void bootloader_jump(void) {
    bootloader_jumps++;
}
void action_exec(keyevent_t event) {
    (void)event;
    key_events++;
}
void register_code16(uint16_t code) {
    (void)code;
    key_events++;
}
void unregister_code16(uint16_t code) {
    (void)code;
    key_events++;
}
void clear_keyboard(void) {}
void send_string(const char *string) {
    (void)string;
    key_events++;
}
void send_string_with_delay(const char *string, uint8_t interval) {
    (void)string;
    (void)interval;
    key_events++;
}
#ifdef TAP_DANCE_ENABLE
void process_tap_dance_action_on_dance_finished(tap_dance_action_t *action) {
    (void)action;
}
#endif
bool get_chordal_hold_default(keyrecord_t *tap_hold_record, keyrecord_t *other_record) {
    (void)tap_hold_record;
    (void)other_record;
    return true;
}
bool is_flow_tap_key(uint16_t keycode) {
    (void)keycode;
    return false;
}
void set_autoshift_timeout(uint16_t timeout) {
    (void)timeout;
}

/* Layer state and mouse-key tunables live in action_layer.c and mousekey.c,
 * which pull in the HID report path. qmk_settings.c only assigns them. */
layer_state_t default_layer_state;
#ifdef QMK_SETTINGS
uint8_t mk_delay, mk_interval, mk_max_speed, mk_time_to_max;
uint8_t mk_wheel_delay, mk_wheel_interval, mk_wheel_max_speed, mk_wheel_time_to_max;
#endif

/* ---------------------------------------------------------------------- */
/* FFI entry points. */

/* Fill the whole EEPROM with one byte, as a fresh or erased store. */
void vile_fw_erase(uint8_t fill) {
    for (uint32_t i = 0; i < TOTAL_EEPROM_BYTE_COUNT; i++) {
        eeprom_write_byte((uint8_t *)(uintptr_t)i, fill);
    }
}

uint32_t vile_fw_eeprom_size(void) {
    return TOTAL_EEPROM_BYTE_COUNT;
}

void vile_fw_eeprom_read(uint8_t *out, uint32_t len) {
    if (len > TOTAL_EEPROM_BYTE_COUNT) len = TOTAL_EEPROM_BYTE_COUNT;
    eeprom_read_block(out, (const void *)0, len);
}

/* The firmware's start-up sequence, restricted to the protocol layer:
 * keyboard_setup() (vial_init, qmk_settings_init), quantum_init() (eeconfig
 * check), keyboard_init() (via_init), in that order. A boot on an erased
 * store runs the firmware's own defaults. */
void vile_fw_boot(void) {
    vial_unlocked           = 0;
    vial_unlock_in_progress = 0;
    memset(matrix_state, 0, sizeof(matrix_state));
    vial_init();
#ifdef QMK_SETTINGS
    qmk_settings_init();
#endif
    if (!eeconfig_is_enabled()) {
        eeconfig_init();
    }
    eeconfig_read_keymap(&keymap_config);
    timer_init();
    via_init();
}

/* One request through the real dispatcher. Returns the number of
 * raw_hid_send calls it made (1 for every handled or unhandled command). */
int vile_fw_exchange(const uint8_t *request, uint8_t *out) {
    uint8_t buffer[32];
    memcpy(buffer, request, sizeof(buffer));
    reply_count = 0;
    raw_hid_receive(buffer, sizeof(buffer));
    memcpy(out, reply, sizeof(reply));
    return reply_length == 32 ? reply_count : -reply_count;
}

int vile_fw_bootloader_jumps(void) {
    return bootloader_jumps;
}

int vile_fw_key_events(void) {
    return key_events;
}

void vile_fw_set_matrix_row(uint8_t row, uint32_t value) {
    if (row < MATRIX_ROWS) matrix_state[row] = (matrix_row_t)value;
}

int vile_fw_unlocked(void) {
    return vial_unlocked;
}

int vile_fw_unlock_in_progress(void) {
    return vial_unlock_in_progress;
}

/* Test injection, like SimKeyboard's Change::UnlockInProgress: another
 * client started an unlock. Vile's own unlock goes through
 * vial_unlock_start. */
void vile_fw_set_unlock_in_progress(int value) {
    vial_unlock_in_progress = value;
}

/* Seeding uses the firmware's own storage functions, never a HID request.
 * Values reach EEPROM exactly as the firmware's set paths store them. The
 * feature seeders return VILE_FW_FEATURE_OFF when the build lacks the
 * feature. */
#define VILE_FW_FEATURE_OFF -100

void vile_fw_seed_keycode(uint8_t layer, uint8_t row, uint8_t col, uint16_t keycode) {
    dynamic_keymap_set_keycode(layer, row, col, keycode);
}

int vile_fw_seed_encoder(uint8_t layer, uint8_t index, uint8_t clockwise, uint16_t keycode) {
#ifdef ENCODER_MAP_ENABLE
    dynamic_keymap_set_encoder(layer, index, clockwise != 0, keycode);
    return 0;
#else
    (void)layer;
    (void)index;
    (void)clockwise;
    (void)keycode;
    return VILE_FW_FEATURE_OFF;
#endif
}

void vile_fw_seed_layout_options(uint32_t value) {
    via_set_layout_options(value);
}

void vile_fw_seed_macro_buffer(uint16_t offset, uint16_t size, uint8_t *data) {
    dynamic_keymap_macro_set_buffer(offset, size, data);
}

int vile_fw_seed_tap_dance(uint8_t index, const uint8_t *entry) {
#ifdef VIAL_TAP_DANCE_ENABLE
    vial_tap_dance_entry_t td;
    memcpy(&td, entry, sizeof(td));
    return dynamic_keymap_set_tap_dance(index, &td);
#else
    (void)index;
    (void)entry;
    return VILE_FW_FEATURE_OFF;
#endif
}

int vile_fw_seed_combo(uint8_t index, const uint8_t *entry) {
#ifdef VIAL_COMBO_ENABLE
    vial_combo_entry_t combo;
    memcpy(&combo, entry, sizeof(combo));
    return dynamic_keymap_set_combo(index, &combo);
#else
    (void)index;
    (void)entry;
    return VILE_FW_FEATURE_OFF;
#endif
}

int vile_fw_seed_key_override(uint8_t index, const uint8_t *entry) {
#ifdef VIAL_KEY_OVERRIDE_ENABLE
    vial_key_override_entry_t ko;
    memcpy(&ko, entry, sizeof(ko));
    return dynamic_keymap_set_key_override(index, &ko);
#else
    (void)index;
    (void)entry;
    return VILE_FW_FEATURE_OFF;
#endif
}

int vile_fw_seed_alt_repeat_key(uint8_t index, const uint8_t *entry) {
#ifdef VIAL_ALT_REPEAT_KEY_ENABLE
    vial_alt_repeat_key_entry_t ar;
    memcpy(&ar, entry, sizeof(ar));
    return dynamic_keymap_set_alt_repeat_key(index, &ar);
#else
    (void)index;
    (void)entry;
    return VILE_FW_FEATURE_OFF;
#endif
}

int vile_fw_seed_setting(uint16_t qsid, const uint8_t *value, uint8_t len) {
#ifdef QMK_SETTINGS
    return qmk_settings_set(qsid, value, len);
#else
    (void)qsid;
    (void)value;
    (void)len;
    return VILE_FW_FEATURE_OFF;
#endif
}
