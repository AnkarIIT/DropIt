#include "pairdrop.h"

#include <string.h>

/* Big-endian helpers: the wire format must not depend on host endianness. */
static void put_u32(uint8_t *out, uint32_t value) {
    out[0] = (uint8_t)(value >> 24);
    out[1] = (uint8_t)(value >> 16);
    out[2] = (uint8_t)(value >> 8);
    out[3] = (uint8_t)value;
}

static uint32_t get_u32(const uint8_t *in) {
    return ((uint32_t)in[0] << 24) | ((uint32_t)in[1] << 16) |
           ((uint32_t)in[2] << 8) | (uint32_t)in[3];
}

int pd_frame_encode_header(const pd_header_t *header, uint8_t *out,
                           size_t out_cap, size_t *out_len) {
    if (!header || !out || !out_len || out_cap < PD_FRAME_HEADER_LEN) {
        return -1;
    }
    out[0] = (uint8_t)PD_MAGIC0;
    out[1] = (uint8_t)PD_MAGIC1;
    out[2] = (uint8_t)PD_VERSION;
    out[3] = 0;
    out[4] = header->type;
    put_u32(out + 5, header->transfer_id);
    put_u32(out + 9, header->seq);
    put_u32(out + 13, header->payload_len);
    put_u32(out + 17, header->crc);
    *out_len = PD_FRAME_HEADER_LEN;
    return 0;
}

int pd_frame_decode_header(const uint8_t *input, size_t input_len,
                           pd_header_t *out) {
    if (!input || !out || input_len < PD_FRAME_HEADER_LEN) {
        return -1;
    }
    if (input[0] != (uint8_t)PD_MAGIC0 || input[1] != (uint8_t)PD_MAGIC1 ||
        input[2] != (uint8_t)PD_VERSION) {
        return -2;
    }
    out->type = input[4];
    out->transfer_id = get_u32(input + 5);
    out->seq = get_u32(input + 9);
    out->payload_len = get_u32(input + 13);
    out->crc = get_u32(input + 17);
    return 0;
}
