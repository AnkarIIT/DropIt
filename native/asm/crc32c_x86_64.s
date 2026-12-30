# CRC-32C kernel for x86_64 using the SSE4.2 crc32 instruction.
# Signature (System V AMD64): uint32_t pd_crc32c_kernel(const uint8_t *data,
#                                                       size_t len,
#                                                       uint32_t state)
# rdi = data, rsi = len, edx = state (raw, pre-xor-out). Returns final state in eax.
# Callers must check SSE4.2 support first (see native/c/crc32c.c); the
# portable fallback produces identical results.

	.text
	.globl	pd_crc32c_kernel
	.type	pd_crc32c_kernel, @function
pd_crc32c_kernel:
	movl	%edx, %eax		# eax = working state
	testq	%rsi, %rsi
	jz	.Lx86_done
.Lx86_loop:
	crc32b	(%rdi), %eax		# state = crc32c(state, *data++)
	incq	%rdi
	decq	%rsi
	jnz	.Lx86_loop
.Lx86_done:
	ret
	.size	pd_crc32c_kernel, .-pd_crc32c_kernel

	.section	.note.GNU-stack,"",@progbits
