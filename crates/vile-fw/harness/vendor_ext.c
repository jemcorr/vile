/* EXPERIMENTAL, test-only: a candidate vile vendor extension for M2's
 * experiment (docs/vial-replacement-roadmap.md, "Decision: no protocol fork;
 * optional vendor extension"). It is linked only into the corne-owner-ext
 * and corne-owner-ext-chained harness profiles. Nothing in vile sends these
 * packets; only the harness tests do, through Firmware::exchange_experimental.
 *
 * Seam: vial-qmk's weak raw_hid_receive_kb, reached by an unknown top-level
 * command ID (via.c `default:`) and by unknown sub-IDs of
 * id_get_keyboard_value / id_set_keyboard_value.
 *
 * Packet: byte 0 = 0x76 ('v'), bytes 1-3 = "ile", byte 4 = sub-command,
 * byte 5 = status (the host sends 0xFF; a handled reply rewrites it, so a
 * packet the firmware skipped, as during an unlock, is told apart).
 *
 *   0x00 hello     -> byte 6 = extension version, byte 7 = feature bits
 *   0x01 revision  -> bytes 6-9 revision (LE), bytes 10-13 store digest (LE)
 *   0x02 begin     bytes 6-9 transaction ID -> status 0, or 1 when one is open
 *   0x03 commit    bytes 6-9 transaction ID -> status 0, or 2 on a mismatch
 *   0x04 status    -> byte 6 open flag, bytes 7-10 transaction ID
 *
 * The revision is a RAM counter that steps whenever the store's digest
 * (FNV-1a over every byte after eeconfig: VIA, dynamic keymap, encoders,
 * settings, dynamic entries, macros) differs from the digest it last
 * reported. It therefore sees writes from any client without hooking the
 * write paths, but only when asked, and it restarts at 0 on power-up; the
 * digest is the durable comparator. The commit flag is advisory: it marks a
 * multi-step apply as open so a reconnecting host, or a second host, can see
 * it. It does not make writes atomic. */
#include <string.h>

#include "quantum.h"
#include "via.h"
#include "eeprom.h"
#include "nvm_eeprom_eeconfig_internal.h"

#define VILE_EXT_ID 0x76
#define VILE_EXT_VERSION 1

static uint32_t ext_revision;
static uint32_t ext_last_digest;
static bool     ext_have_digest;
static bool     ext_open;
static uint32_t ext_txid;
static int      ext_hook_calls;

static uint32_t store_digest(void) {
    uint32_t h = 2166136261u;
    for (uint32_t a = EECONFIG_SIZE; a < TOTAL_EEPROM_BYTE_COUNT; a++) {
        h ^= eeprom_read_byte((const uint8_t *)(uintptr_t)a);
        h *= 16777619u;
    }
    return h;
}

static void put32(uint8_t *p, uint32_t v) {
    p[0] = v & 0xFF;
    p[1] = (v >> 8) & 0xFF;
    p[2] = (v >> 16) & 0xFF;
    p[3] = (v >> 24) & 0xFF;
}

static uint32_t get32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

/* Handles a vile packet. Returns false for anything else, which the caller
 * answers as unhandled. A keyboard that already overrides
 * raw_hid_receive_kb calls this first, then its own code. */
bool vile_ext_receive(uint8_t *data, uint8_t length) {
    if (length < 32 || data[0] != VILE_EXT_ID || memcmp(&data[1], "ile", 3) != 0) {
        return false;
    }
    uint8_t *status = &data[5];
    switch (data[4]) {
        case 0x00:
            *status = 0;
            data[6] = VILE_EXT_VERSION;
            data[7] = 0x03; /* bit 0 revision, bit 1 commit flag */
            break;
        case 0x01: {
            uint32_t d = store_digest();
            if (ext_have_digest && d != ext_last_digest) {
                ext_revision++;
            }
            ext_last_digest = d;
            ext_have_digest = true;
            *status = 0;
            put32(&data[6], ext_revision);
            put32(&data[10], d);
            break;
        }
        case 0x02:
            if (ext_open) {
                *status = 1;
            } else {
                ext_open = true;
                ext_txid = get32(&data[6]);
                *status  = 0;
            }
            break;
        case 0x03:
            if (ext_open && get32(&data[6]) == ext_txid) {
                ext_open = false;
                *status  = 0;
            } else {
                *status = 2;
            }
            break;
        case 0x04:
            *status = 0;
            data[6] = ext_open;
            put32(&data[7], ext_txid);
            break;
        default:
            return false;
    }
    return true;
}

#ifndef VILE_EXT_NO_HOOK
void raw_hid_receive_kb(uint8_t *data, uint8_t length) {
    ext_hook_calls++;
    if (!vile_ext_receive(data, length)) {
        data[0] = id_unhandled; /* the weak default's answer (via.c 199-202) */
    }
}
#endif

/* Test instrumentation: how often the hook ran. */
void vile_ext_count_hook_call(void) {
    ext_hook_calls++;
}
int vile_fw_ext_hook_calls(void) {
    return ext_hook_calls;
}
