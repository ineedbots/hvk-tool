#include "hvk.h"
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

static HvkBytes text(const char *s) {
    HvkBytes b = {(const uint8_t *)s, strlen(s)};
    return b;
}
static void require(int condition) { if (!condition) exit(1); }
static HvkResult *execute(HvkRequestV1 *r) {
    HvkResult *result = hvk_run_v1(r);
    if (hvk_result_status(result) != HVK_OK) {
        HvkBytes error = hvk_result_bytes(result);
        fwrite(error.data, 1, error.len, stderr);
        exit(1);
    }
    return result;
}
int main(void) {
    const char *targets[] = {"t6-pc", "t6-xbox360", "t6-ps4", "t6-ps3",
        "t6-wiiu", "t6-pc64", "t6-ps5", "t7-pc", "t7-ps4",
        "t7-ps4-hash2", "t8-pc", "t8-ps4"};
    size_t i;
    for (i = 0; i < sizeof(targets)/sizeof(targets[0]); ++i) {
        HvkRequestV1 r = {0};
        HvkResult *compiled, *decompiled, *rebuilt, *disasm, *assembled;
        HvkBytes original, actual;
        r.target = text(targets[i]);
        r.chunk_path = text("ui/ffi.lua");
        r.operation = HVK_COMPILE;
        r.input = text("local x = 42; return x");
        compiled = execute(&r);
        original = hvk_result_bytes(compiled);
        r.operation = HVK_DECOMPILE;
        r.flags = !strncmp(targets[i], "t8-", 3) ? HVK_NO_HASH_MAP : 0;
        r.input = original;
        decompiled = execute(&r);
        {
            HvkResult *unverified;
            HvkBytes checked, unchecked;
            r.flags |= HVK_NO_VERIFY;
            unverified = execute(&r);
            checked = hvk_result_bytes(decompiled);
            unchecked = hvk_result_bytes(unverified);
            require(checked.len == unchecked.len && !memcmp(checked.data, unchecked.data, checked.len));
            hvk_result_free(unverified);
        }
        r.operation = HVK_COMPILE;
        r.flags = HVK_INTEGER_LITERALS;
        r.input = hvk_result_bytes(decompiled);
        rebuilt = execute(&r);
        actual = hvk_result_bytes(rebuilt);
        require(original.len == actual.len && !memcmp(original.data, actual.data, actual.len));
        r.operation = HVK_DISASSEMBLE;
        r.flags = HVK_EDITABLE;
        r.input = original;
        disasm = execute(&r);
        r.operation = HVK_ASSEMBLE;
        r.flags = HVK_CHECK;
        r.input = hvk_result_bytes(disasm);
        assembled = execute(&r);
        actual = hvk_result_bytes(assembled);
        require(original.len == actual.len && !memcmp(original.data, actual.data, actual.len));
        hvk_result_free(assembled);
        hvk_result_free(disasm);
        hvk_result_free(rebuilt);
        hvk_result_free(decompiled);
        hvk_result_free(compiled);
    }
    {
        HvkRequestV1 r = {0};
        HvkResult *compiled, *mapped, *numeric, *rebuilt, *bad;
        HvkBytes original, actual;
        r.operation = HVK_COMPILE;
        r.target = text("t8-pc");
        r.chunk_path = text("ui/ffi.lua");
        r.input = text("return @\"GetModel\"");
        compiled = execute(&r);
        original = hvk_result_bytes(compiled);
        r.operation = HVK_DECOMPILE;
        r.input = original;
        r.hash_names = text("GetModel\n");
        r.hash_map = text("440e824fe270e174,GetModel\n");
        mapped = execute(&r);
        r.flags = HVK_NO_HASH_MAP;
        bad = hvk_run_v1(&r); /* Explicit dictionary conflicts with numeric mode. */
        require(hvk_result_status(bad) == HVK_ERROR);
        hvk_result_free(bad);
        r.hash_map = text("");
        numeric = execute(&r);
        actual = hvk_result_bytes(numeric);
        require(actual.len != hvk_result_bytes(mapped).len ||
            memcmp(actual.data, hvk_result_bytes(mapped).data, actual.len));
        r.operation = HVK_COMPILE;
        r.flags = 0;
        r.hash_names = text("");
        r.input = hvk_result_bytes(mapped);
        rebuilt = execute(&r);
        actual = hvk_result_bytes(rebuilt);
        require(original.len == actual.len && !memcmp(original.data, actual.data, actual.len));
        hvk_result_free(rebuilt);
        hvk_result_free(numeric);
        hvk_result_free(mapped);
        hvk_result_free(compiled);
    }
    {
        HvkRequestV1 r = {0};
        HvkResult *bad = hvk_run_v1(NULL);
        require(hvk_result_status(bad) == HVK_ERROR);
        require(hvk_result_bytes(bad).len > 0);
        hvk_result_free(bad);
        r.operation = HVK_COMPILE;
        r.target = text("t8-pc");
        r.input.len = 1; /* NULL with nonzero length. */
        bad = hvk_run_v1(&r);
        require(hvk_result_status(bad) == HVK_ERROR);
        hvk_result_free(bad);
        r.input = text("return 1");
        r.chunk_path = text("ui/ffi.lua");
        r.flags = 0x80000000u;
        bad = hvk_run_v1(&r);
        require(hvk_result_status(bad) == HVK_ERROR);
        hvk_result_free(bad);
        r.flags = 0;
        r.target = text("unknown");
        bad = hvk_run_v1(&r);
        require(hvk_result_status(bad) == HVK_ERROR);
        hvk_result_free(bad);
        r.target = text("t8-pc");
        r.input = text("local =");
        bad = hvk_run_v1(&r);
        require(hvk_result_status(bad) == HVK_ERROR);
        hvk_result_free(bad);
        r.input.data = NULL;
        r.input.len = (size_t)64 * 1024 * 1024 + 1;
        bad = hvk_run_v1(&r);
        require(hvk_result_status(bad) == HVK_ERROR);
        hvk_result_free(bad);
        require(hvk_result_status(NULL) == HVK_NULL_RESULT);
        require(hvk_result_bytes(NULL).len == 0);
        hvk_result_free(NULL);
    }
    puts("C ABI: all 12 targets round-trip exactly");
    return 0;
}
