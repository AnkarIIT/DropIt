/* PairDrop native (C/C++/Assembly) ABI.
 * Rust core links against this header via build.rs. Keep this file free of
 * C++ types so it is usable from C, C++ and Rust FFI unchanged. */
#ifndef PAIRDROP_H
#define PAIRDROP_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- Wire framing (implemented in C: native/c/framing.c) ----
 * Wire layout, all integers big-endian:
 *   magic "PD\x01\x00" | type u8 | transfer_id u32 | seq u32 |
 *   payload_len u32 | crc32c(payload) u32 | payload[payload_len]
 */
#define PD_FRAME_HEADER_LEN 21u
#define PD_MAGIC0 'P'
#define PD_MAGIC1 'D'
#define PD_VERSION 1u

enum {
    PD_FRAME_MANIFEST = 1,
    PD_FRAME_FILE_START = 2,
    PD_FRAME_CHUNK = 3,
    PD_FRAME_FILE_END = 4,
    PD_FRAME_END = 5,
    PD_FRAME_RESPONSE = 6
};

typedef struct {
    uint8_t type;
    uint32_t transfer_id;
    uint32_t seq;
    uint32_t payload_len;
    uint32_t crc; /* CRC-32C (Castagnoli) of the payload */
} pd_header_t;

/* Returns 0 on success, negative on error. */
int pd_frame_encode_header(const pd_header_t *header, uint8_t *out,
                           size_t out_cap, size_t *out_len);
int pd_frame_decode_header(const uint8_t *input, size_t input_len,
                           pd_header_t *out);

/* ---- CRC-32C (native/c/crc32c.c dispatching to Assembly kernels) ----
 * zlib-style chaining: pass 0 for the first call, then feed the result back.
 * CRC-32C("123456789") == 0xE3069283.
 */
uint32_t pd_crc32c(const uint8_t *data, size_t len, uint32_t crc);
/* Non-zero when the Assembly kernel (SSE4.2 / ARMv8 crc32) is in use. */
int pd_crc32c_uses_assembly(void);

/* ---- Native WebRTC peer (implemented in C++: native/cpp/webrtc_peer.cpp) ----
 * Phase 1 ships a loopback backend so the Rust<->C++ ABI is proven in tests.
 * Define PD_WITH_LIBDATACHANNEL at build time to link the real libdatachannel
 * (C++ PeerConnection) backend instead; see native/cpp/webrtc_peer.cpp.
 */
typedef struct pd_peer pd_peer_t;
typedef void (*pd_peer_on_message_cb)(void *user, const uint8_t *data,
                                      size_t len);
typedef void (*pd_peer_on_state_cb)(void *user, int state);
enum {
    PD_PEER_NEW = 0,
    PD_PEER_CONNECTING = 1,
    PD_PEER_OPEN = 2,
    PD_PEER_CLOSED = 3
};

/* loopback != 0 selects the loopback backend, 0 selects native WebRTC. */
pd_peer_t *pd_peer_create(int loopback);
void pd_peer_destroy(pd_peer_t *peer);
void pd_peer_set_callbacks(pd_peer_t *peer, pd_peer_on_message_cb on_message,
                           pd_peer_on_state_cb on_state, void *user);
/* Test/loopback only: wire two loopback peers together and mark both OPEN. */
int pd_peer_link_loopback(pd_peer_t *a, pd_peer_t *b);
/* Returns 0 on success, negative when no channel is open. */
int pd_peer_send(pd_peer_t *peer, const uint8_t *data, size_t len);
int pd_peer_state(pd_peer_t *peer);
/* "loopback", "libdatachannel", or "libdatachannel/missing". */
const char *pd_peer_backend_name(pd_peer_t *peer);

#ifdef __cplusplus
}
#endif

#endif /* PAIRDROP_H */
