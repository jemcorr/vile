/* EXPERIMENTAL, test-only: stands in for a keyboard that already overrides
 * raw_hid_receive_kb for its own command (here 0x55, answering 0x42 in
 * byte 1). Linked with vendor_ext.c built with VILE_EXT_NO_HOOK, so the
 * keyboard's override chains to vile_ext_receive. Two strong definitions of
 * raw_hid_receive_kb would not link; this is the shape the extension must
 * take on such boards. */
#include "quantum.h"
#include "via.h"

bool vile_ext_receive(uint8_t *data, uint8_t length);
void vile_ext_count_hook_call(void);

void raw_hid_receive_kb(uint8_t *data, uint8_t length) {
    vile_ext_count_hook_call();
    if (data[0] == 0x55) {
        data[1] = 0x42;
        return;
    }
    if (!vile_ext_receive(data, length)) {
        data[0] = id_unhandled;
    }
}
