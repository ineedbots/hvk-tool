#ifndef HVK_H
#define HVK_H
#include <stddef.h>
#include <stdint.h>

/* Define HVK_STATIC when linking a static library on Windows. */
#if defined(_WIN32) && !defined(HVK_STATIC)
#define HVK_API __declspec(dllimport)
#else
#define HVK_API
#endif
#if defined(_WIN32)
#define HVK_CALL __cdecl
#else
#define HVK_CALL
#endif
#ifdef __cplusplus
extern "C" {
#endif

typedef struct { const uint8_t *data; size_t len; } HvkBytes;
typedef struct HvkResult HvkResult;

#define HVK_COMPILE 1u
#define HVK_DECOMPILE 2u
#define HVK_DISASSEMBLE 3u
#define HVK_ASSEMBLE 4u
#define HVK_INTEGER_LITERALS 1u /* Compile only. */
#define HVK_EDITABLE 1u         /* Disassemble only. */
#define HVK_CHECK 1u            /* Assemble only. */
#define HVK_NO_HASH_MAP 2u      /* Decompile only. */
#define HVK_NO_VERIFY 4u        /* Decompile only: skip final byte-parity check. */
#define HVK_OK 0u
#define HVK_ERROR 1u
#define HVK_PANIC 2u
#define HVK_NULL_RESULT 3u

/* All spans are borrowed for the duration of hvk_run_v1. No terminating NUL.
 * NULL data is valid only with len == 0. Each span is limited to 64 MiB.
 * Nonempty spans must be readable and must not be modified during the call.
 * Zero-initialize the request; unknown operations/flags/targets are errors.
 * target: canonical UTF-8 CLI target, e.g. "t7-pc" (required).
 * input: Lua source, bytecode or UTF-8 assembly according to operation.
 * chunk_path: original logical UTF-8 Lua path, required for compile/decompile.
 * hash_names: optional UTF-8 identifier lines, decompile only.
 * hash_map: optional UTF-8 hexadecimal-hash,name CSV, decompile only.
 * Empty hash_map uses built-in names unless HVK_NO_HASH_MAP is set.
 * hash dictionaries and HVK_NO_HASH_MAP require a T8 target.
 * HVK_NO_HASH_MAP conflicts with nonempty hash_map.
 * Verification is on by default. HVK_NO_VERIFY skips final recompilation and
 * comparison only; source is then unverified. Input/recovery checks still apply.
 * Layout is frozen for v1; future request layouts use a new entry point.
 */
typedef struct {
    uint32_t operation;
    uint32_t flags;
    HvkBytes target;
    HvkBytes input;
    HvkBytes chunk_path;
    HvkBytes hash_names;
    HvkBytes hash_map;
} HvkRequestV1;

/* Synchronous, independent calls may run concurrently. No global last-error.
 * Unwinding Rust panics become HVK_PANIC; abort/OOM/invalid pointers cannot be
 * recovered. NULL request returns an error result. */
HVK_API HvkResult *HVK_CALL hvk_run_v1(const HvkRequestV1 *request);
HVK_API uint32_t HVK_CALL hvk_result_status(const HvkResult *result);
/* Success: output bytes. Failure: UTF-8 diagnostic. Neither is NUL-terminated.
 * Borrowed bytes remain valid until result is freed. NULL returns {NULL,0}. */
HVK_API HvkBytes HVK_CALL hvk_result_bytes(const HvkResult *result);
/* Free exactly once, through the same loaded library; NULL is a no-op.
 * Do not use free(), modify the buffer, or access it after this call. */
HVK_API void HVK_CALL hvk_result_free(HvkResult *result);

#ifdef __cplusplus
}
#endif
#endif
