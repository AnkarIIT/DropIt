#include "pairdrop.h"

#include <stddef.h>
#if defined(__aarch64__) && (defined(__linux__) || defined(__ANDROID__))
#include <sys/auxv.h>
#endif

/*
 * CRC-32C with runtime dispatch:
 *  - x86_64 / i386 : Assembly kernel using the SSE4.2 crc32 instruction
 *                    (native/asm/crc32c_x86_64.s), when the CPU supports it
 *  - aarch64       : Assembly kernel using the ARMv8 crc32b instruction
 *                    (native/asm/crc32c_aarch64.s), when HWCAP_CRC32 is set
 *  - otherwise     : portable bitwise fallback below
 *
 * The Assembly kernels take and return the *raw* (pre-xor-out) state, so
 * this file owns the zlib-style ~crc / xoring convention and chaining.
 */

#if defined(__x86_64__) || defined(__i386__)
uint32_t pd_crc32c_kernel(const uint8_t *data, size_t len, uint32_t state);
static int kernel_available(void) {
    __builtin_cpu_init();
    return __builtin_cpu_supports("sse4.2");
}
#define KERNEL pd_crc32c_kernel
#elif defined(__aarch64__)
uint32_t pd_crc32c_kernel(const uint8_t *data, size_t len, uint32_t state);
static int kernel_available(void) {
#if defined(__linux__) || defined(__ANDROID__)
    /* HWCAP_CRC32 == (1 << 7) on Linux/Android aarch64. */
    return (getauxval(AT_HWCAP) & (1UL << 7)) != 0;
#else
    return 1; /* assume a modern ARMv8 core; portable build otherwise */
#endif
}
#define KERNEL pd_crc32c_kernel
#else
static int kernel_available(void) { return 0; }
#endif

static uint32_t crc32c_portable(const uint8_t *data, size_t len,
                                uint32_t state) {
    /* Reflected Castagnoli polynomial 0x82F63B78, bitwise implementation. */
    for (size_t i = 0; i < len; i++) {
        state ^= data[i];
        for (int bit = 0; bit < 8; bit++) {
            uint32_t mask = (uint32_t)(-(int32_t)(state & 1u));
            state = (state >> 1) ^ (0x82F63B78u & mask);
        }
    }
    return state;
}

uint32_t pd_crc32c(const uint8_t *data, size_t len, uint32_t crc) {
    uint32_t state = ~crc;
    if (len == 0) {
        return crc;
    }
#if defined(KERNEL)
    if (kernel_available()) {
        return ~KERNEL(data, len, state);
    }
#endif
    return ~crc32c_portable(data, len, state);
}

int pd_crc32c_uses_assembly(void) {
#if defined(KERNEL)
    return kernel_available();
#else
    return 0;
#endif
}
