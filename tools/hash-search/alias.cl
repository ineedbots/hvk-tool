#pragma OPENCL EXTENSION cl_khr_int64_base_atomics : enable

ulong slot_for(ulong x, ulong mask) {
    x ^= x >> 33; x *= 0xff51afd7ed558ccdUL;
    x ^= x >> 33; x *= 0xc4ceb9fe1a85ec53UL;
    return (x ^ (x >> 33)) & mask;
}

__kernel void clear_table(__global ulong *keys, ulong start, uint count) {
    ulong i = get_global_id(0);
    if (i < count) keys[start + i] = (ulong)-1;
}

__kernel void build_table(volatile __global ulong *keys, __global uint *values,
    ulong mask, ulong prefix_hash, uint bits, uint start, uint count) {
    uint i = get_global_id(0);
    if (i >= count) return;
    uint index = start + i;
    ulong h = prefix_hash;
    for (int b = (int)bits - 1; b >= 0; --b) {
        ulong c = 97 + (((index >> b) & 1) << 4); // a or q
        h = ((h ^ c) * 0x100000001b3UL) & 0x7fffffffffffffffUL;
    }
    ulong slot = slot_for(h, mask);
    while (atom_cmpxchg(keys + slot, (ulong)-1, h) != (ulong)-1)
        slot = (slot + 1) & mask;
    values[slot] = index;
}

__kernel void query_table(__global const ulong *keys, __global const uint *values,
    ulong mask, ulong target, ulong inverse, uint left_bits, uint right_bits,
    uint fixed_sum, uint needed_sum, ulong start, uint count,
    volatile __global uint *found, __global ulong *answer) {
    ulong i = get_global_id(0);
    if (i >= count) return;
    ulong index = start + i;
    ulong h = target;
    for (uint b = 0; b < right_bits; ++b) {
        ulong c = 97 + (((index >> b) & 1) << 4);
        h = ((h * inverse) & 0x7fffffffffffffffUL) ^ c;
    }
    ulong slot = slot_for(h, mask);
    while (keys[slot] != (ulong)-1) {
        if (keys[slot] == h) {
            uint left = values[slot];
            uint sum = fixed_sum + 97*(left_bits + right_bits)
                + 16*(popcount(left) + popcount(index));
            if ((sum & 31) == needed_sum && atom_cmpxchg(found,0u,1u) == 0u) {
                answer[0] = left; answer[1] = index;
                return;
            }
        }
        slot = (slot + 1) & mask;
    }
}
