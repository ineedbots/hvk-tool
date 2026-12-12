//! Structured a/q preimages. These letters differ only in bit four: all
//! candidates share four low FNV bits, and a calibrated prefix makes the
//! function-name byte sum follow the fifth FNV bit. Search the remaining 59
//! bits with a GPU table; the normal decompiler still verifies the full chunk.
use super::{Result, identifier};
use opencl3::{
    command_queue::CommandQueue,
    context::Context,
    device::{CL_DEVICE_TYPE_GPU, Device, get_all_devices},
    kernel::{ExecuteKernel, Kernel},
    memory::{Buffer, CL_MEM_READ_WRITE},
    program::Program,
    types::CL_BLOCKING,
};
use std::{
    ptr,
    time::{Duration, Instant},
};

/// A fixed target, function-name residue and reproducible binary suffix space.
pub struct Plan {
    hash: u64,
    sum: u32,
    prefix: String,
    left: u32,
    right: u32,
}

fn sum(bytes: &[u8]) -> u32 {
    bytes.iter().map(|&b| u32::from(b)).sum::<u32>() & 31
}

impl Plan {
    /// Choose a short salt so a/q substitutions preserve the required name sum
    /// whenever they reproduce the target's low five FNV bits.
    pub fn calibrate(
        hash: u64,
        needed: u32,
        prefix: String,
        left: u32,
        right: u32,
    ) -> Result<Self> {
        if hash >> 63 != 0 || needed > 31 || needed & 1 != (1 ^ hash as u32) & 1 {
            return Err("target hash and function-name byte sum are inconsistent".into());
        }
        if !(1..=28).contains(&left)
            || !(1..=50).contains(&right)
            || !identifier(prefix.as_bytes())
            || prefix.len() + left as usize + right as usize + 4 > 511
        {
            return Err("invalid alias prefix or bit counts".into());
        }
        for salt in 0..26u32.pow(3) {
            let mut prefix = prefix.clone();
            prefix.push((b'a' + (salt / 676) as u8) as char);
            prefix.push((b'a' + ((salt / 26) % 26) as u8) as char);
            prefix.push((b'a' + (salt % 26) as u8) as char);
            let base = format!("{prefix}{}", "a".repeat((left + right) as usize));
            let base_hash = hvk_tool::hash::xhash(base.as_bytes());
            if base_hash & 15 == hash & 15
                && (sum(base.as_bytes()) ^ ((base_hash ^ hash) as u32 & 16)) == needed
            {
                return Ok(Self {
                    hash,
                    sum: needed,
                    prefix,
                    left,
                    right,
                });
            }
        }
        Err("could not calibrate a structured alias prefix".into())
    }

    fn candidate(&self, left: u64, right: u64) -> String {
        let mut name = self.prefix.clone();
        for (index, bits) in [(left, self.left), (right, self.right)] {
            for b in (0..bits).rev() {
                name.push(if index >> b & 1 == 0 { 'a' } else { 'q' });
            }
        }
        name
    }
}

/// Search with a half-full GPU table and bounded suffix batches. Returns only
/// independently CPU-verified aliases; a bounded miss is a successful empty run.
pub fn search(
    plan: &Plan,
    start: u64,
    limit: u64,
    seconds: u32,
    filter: &str,
) -> Result<Option<String>> {
    let end = start
        .checked_add(limit)
        .ok_or("alias search range overflow")?
        .min(1u64 << plan.right);
    if start > end {
        return Err("start exceeds alias suffix space".into());
    }
    if start == end {
        return Ok(None);
    }
    let mut chosen = None;
    for id in get_all_devices(CL_DEVICE_TYPE_GPU)? {
        let d = Device::new(id);
        if d.name()?
            .to_ascii_lowercase()
            .contains(&filter.to_ascii_lowercase())
        {
            chosen = Some(d);
            break;
        }
    }
    let device = chosen.ok_or("no matching OpenCL GPU")?;
    if device.endian_little()? != cfg!(target_endian = "little") {
        return Err("GPU/host byte order differs".into());
    }
    if !device
        .extensions()?
        .split_whitespace()
        .any(|s| s == "cl_khr_int64_base_atomics")
    {
        return Err("alias search needs OpenCL 64-bit atomic compare/exchange".into());
    }
    let slots = 1usize << (plan.left + 1);
    let memory = slots as u64 * 12;
    if memory > device.global_mem_size()? / 4 * 3
        || slots as u64 * 8 > device.max_mem_alloc_size()?
    {
        return Err("alias table exceeds GPU memory budget; reduce --left-bits".into());
    }
    eprintln!(
        "Alias GPU: {}; table {:.2} GiB; prefix {}; suffix range [{start}, {end})",
        device.name()?,
        memory as f64 / 1073741824.0,
        plan.prefix
    );
    let context = Context::from_device(&device)?;
    let queue = CommandQueue::create_default(&context, 0)?;
    let program =
        Program::create_and_build_from_source(&context, include_str!("alias.cl"), "-cl-std=CL1.2")
            .map_err(|e| format!("OpenCL alias kernel build failed: {e}"))?;
    let clear = Kernel::create(&program, "clear_table")?;
    let build = Kernel::create(&program, "build_table")?;
    let query = Kernel::create(&program, "query_table")?;
    let mask = slots as u64 - 1;
    let prefix_hash = hvk_tool::hash::xhash(plan.prefix.as_bytes());
    let fixed_sum = sum(plan.prefix.as_bytes());
    let mut inverse = 0x100000001b3u64;
    for _ in 0..6 {
        inverse = inverse.wrapping_mul(2u64.wrapping_sub(0x100000001b3u64.wrapping_mul(inverse)));
    }
    inverse &= 0x7fffffffffffffff;
    let begin = Instant::now();
    // SAFETY: All buffers match alias.cl's element types and argument order.
    // Initialization and table builds complete before queries. The table is
    // half full; insertion never drops duplicate states. Query batches finish
    // before host reads, and reconstructed hits are independently verified.
    unsafe {
        let keys = Buffer::<u64>::create(&context, CL_MEM_READ_WRITE, slots, ptr::null_mut())?;
        let values = Buffer::<u32>::create(&context, CL_MEM_READ_WRITE, slots, ptr::null_mut())?;
        let mut found = Buffer::<u32>::create(&context, CL_MEM_READ_WRITE, 1, ptr::null_mut())?;
        let answer = Buffer::<u64>::create(&context, CL_MEM_READ_WRITE, 2, ptr::null_mut())?;
        queue.enqueue_write_buffer(&mut found, CL_BLOCKING, 0, &[0u32], &[])?;
        let mut offset = 0u64;
        while offset < slots as u64 {
            let count = (slots as u64 - offset).min(4_194_304) as u32;
            ExecuteKernel::new(&clear)
                .set_arg(&keys)
                .set_arg(&offset)
                .set_arg(&count)
                .set_global_work_size(count as usize)
                .enqueue_nd_range(&queue)?
                .wait()?;
            offset += u64::from(count);
        }
        let prefix_count = 1u32 << plan.left;
        let mut offset = 0u32;
        let mut update = Instant::now();
        while offset < prefix_count {
            let count = (prefix_count - offset).min(1_048_576);
            ExecuteKernel::new(&build)
                .set_arg(&keys)
                .set_arg(&values)
                .set_arg(&mask)
                .set_arg(&prefix_hash)
                .set_arg(&plan.left)
                .set_arg(&offset)
                .set_arg(&count)
                .set_global_work_size(count as usize)
                .enqueue_nd_range(&queue)?
                .wait()?;
            offset += count;
            if update.elapsed().as_secs() >= 10 {
                eprintln!("Alias prefix table: {offset}/{prefix_count}");
                update = Instant::now();
            }
        }
        eprintln!(
            "Alias prefix table built in {:.2}s",
            begin.elapsed().as_secs_f64()
        );
        let query_begin = Instant::now();
        let mut next = start;
        while next < end && query_begin.elapsed() < Duration::from_secs(u64::from(seconds)) {
            let count = (end - next).min(262_144) as u32;
            ExecuteKernel::new(&query)
                .set_arg(&keys)
                .set_arg(&values)
                .set_arg(&mask)
                .set_arg(&plan.hash)
                .set_arg(&inverse)
                .set_arg(&plan.left)
                .set_arg(&plan.right)
                .set_arg(&fixed_sum)
                .set_arg(&plan.sum)
                .set_arg(&next)
                .set_arg(&count)
                .set_arg(&found)
                .set_arg(&answer)
                .set_global_work_size(count as usize)
                .enqueue_nd_range(&queue)?
                .wait()?;
            let mut flag = [0u32];
            queue.enqueue_read_buffer(&found, CL_BLOCKING, 0, &mut flag, &[])?;
            if flag[0] != 0 {
                let mut hit = [0u64; 2];
                queue.enqueue_read_buffer(&answer, CL_BLOCKING, 0, &mut hit, &[])?;
                if hit[0] >= u64::from(prefix_count)
                    || !(next..next + u64::from(count)).contains(&hit[1])
                {
                    return Err("alias GPU returned an out-of-range index".into());
                }
                let name = plan.candidate(hit[0], hit[1]);
                if hvk_tool::hash::xhash(name.as_bytes()) != plan.hash
                    || sum(name.as_bytes()) != plan.sum
                {
                    return Err("alias failed independent CPU verification".into());
                }
                eprintln!(
                    "Alias verified after {} suffixes in {:.2}s",
                    hit[1] - start + 1,
                    query_begin.elapsed().as_secs_f64()
                );
                return Ok(Some(name));
            }
            next += u64::from(count);
            if update.elapsed().as_secs() >= 10 {
                eprintln!("Alias completed through suffix {next}");
                update = Instant::now();
            }
        }
        eprintln!("Alias bounded search finished; next suffix index {next}; no match");
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibration_preserves_hash_and_name_sum_low_bits() -> Result<()> {
        for hash in [0x3e213b828e44ebe4, 0x25ddb72d0172a035] {
            let needed = if hash & 1 == 0 { 31 } else { 8 };
            let plan = Plan::calibrate(hash, needed, "hvk_alias_".into(), 6, 6)?;
            for i in 0..4096 {
                let name = plan.candidate(i >> 6, i & 63);
                let h = hvk_tool::hash::xhash(name.as_bytes());
                assert_eq!(h & 15, hash & 15);
                if h & 31 == hash & 31 {
                    assert_eq!(sum(name.as_bytes()), needed);
                }
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires an OpenCL GPU"]
    fn gpu_alias_table_finds_known_preimages() -> Result<()> {
        for (right, index) in [(4, 9), (35, (1u64 << 32) + 7)] {
            let mut plan = Plan {
                hash: 0,
                sum: 0,
                prefix: "hvk_test_".into(),
                left: 3,
                right,
            };
            let name = plan.candidate(5, index);
            plan.hash = hvk_tool::hash::xhash(name.as_bytes());
            plan.sum = sum(name.as_bytes());
            let found = search(&plan, index, 1, 10, "")?.ok_or("known alias not found")?;
            assert_eq!(hvk_tool::hash::xhash(found.as_bytes()), plan.hash);
            assert_eq!(sum(found.as_bytes()), plan.sum);
        }
        Ok(())
    }
}
