// T8 ASCII identifier search. Candidate bytes never leave the device unless matched.
// The Rust side reconstructs every hit and independently checks the canonical hash.
ulong append(ulong h, __global const uchar *data, uint offset, uint length) {
    for (uint i = 0; i < length; ++i) {
        uchar c = data[offset + i];
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
        h = ((h ^ (ulong)c) * 0x100000001b3UL) & 0x7fffffffffffffffUL;
    }
    return h;
}

__kernel void search_names(
    __global const uchar *data, __global const uint *offsets,
    uint words, uint parts, uint prefix_offset, uint prefix_length,
    uint suffix_offset, uint suffix_length, uint separator_offset, uint separator_length,
    ulong start, uint count, __global const ulong *targets, uint target_count,
    volatile __global uint *found, __global ulong *indices, uint capacity
) {
    ulong local_index = get_global_id(0);
    if (local_index >= count) return;
    ulong index = start + local_index;
    ulong remaining = index;
    uint selected[8];
    for (int i = (int)parts - 1; i >= 0; --i) {
        selected[i] = (uint)(remaining % words);
        remaining /= words;
    }
    ulong h = append(0xcbf29ce484222325UL, data, prefix_offset, prefix_length);
    for (uint i = 0; i < parts; ++i) {
        if (i) h = append(h, data, separator_offset, separator_length);
        uint word = selected[i];
        h = append(h, data, offsets[word], offsets[word + 1] - offsets[word]);
    }
    h = append(h, data, suffix_offset, suffix_length);
    uint lo = 0, hi = target_count;
    while (lo < hi) {
        uint mid = lo + (hi-lo)/2;
        if (targets[mid] < h) lo = mid+1;
        else hi = mid;
    }
    if (lo < target_count && targets[lo] == h) {
        uint slot = atomic_inc(found);
        if (slot < capacity) indices[slot] = index;
    }
}
