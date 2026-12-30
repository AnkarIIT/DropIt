# CRC-32C kernel for AArch64 using the ARMv8 crc32b instruction.
# Signature (AAPCS64): uint32_t pd_crc32c_kernel(const uint8_t *data,
#                                               size_t len,
#                                               uint32_t state)
# x0 = data, x1 = len, w2 = state (raw, pre-xor-out). Returns final state in w0.
# Callers must check HWCAP_CRC32 on Linux/Android (see native/c/crc32c.c).

	.text
	.globl	pd_crc32c_kernel
	.type	pd_crc32c_kernel, @function
pd_crc32c_kernel:
	cbz	x1, .La64_done
.La64_loop:
	crc32cb	w2, w2, [x0], #1	# state = crc32c(state, *data++)
	subs	x1, x1, #1
	b.ne	.La64_loop
.La64_done:
	mov	w0, w2
	ret
	.size	pd_crc32c_kernel, .-pd_crc32c_kernel
