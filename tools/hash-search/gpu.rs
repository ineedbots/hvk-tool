//! OpenCL 1.2 backend loaded dynamically: no CUDA toolkit or link-time OpenCL SDK.
use super::{Result, search::Plan};
use opencl3::{
    command_queue::CommandQueue,
    context::Context,
    device::{CL_DEVICE_TYPE_GPU, Device, get_all_devices},
    kernel::{ExecuteKernel, Kernel},
    memory::{Buffer, CL_MEM_READ_ONLY, CL_MEM_READ_WRITE, CL_MEM_WRITE_ONLY},
    program::Program,
    types::CL_BLOCKING,
};
use std::{collections::BTreeSet, ops::Range, ptr};

const CAPACITY: u32 = 4096;

pub fn devices() -> Result<Vec<String>> {
    get_all_devices(CL_DEVICE_TYPE_GPU)?
        .into_iter()
        .map(|id| Ok(Device::new(id).name()?))
        .collect()
}

pub fn search(
    plan: &Plan,
    targets: &BTreeSet<u64>,
    range: Range<u64>,
    filter: &str,
    batch: u32,
    emit: &mut impl FnMut(String) -> Result<()>,
) -> Result<()> {
    if range.is_empty() {
        return Ok(());
    }
    if batch == 0 || batch > 16_777_216 || targets.is_empty() || targets.len() > u32::MAX as usize {
        return Err("invalid GPU batch or target count".into());
    }
    let mut selected = None;
    for id in get_all_devices(CL_DEVICE_TYPE_GPU)? {
        let device = Device::new(id);
        if device
            .name()?
            .to_ascii_lowercase()
            .contains(&filter.to_ascii_lowercase())
        {
            selected = Some(device);
            break;
        }
    }
    let device = selected.ok_or("no matching OpenCL GPU; use devices to list them")?;
    eprintln!("OpenCL GPU: {}", device.name()?);
    // Integer buffers must have the host's byte order; reject exotic mismatches.
    if device.endian_little()? != cfg!(target_endian = "little") {
        return Err("GPU/host byte order differs".into());
    }
    let context = Context::from_device(&device)?;
    let queue = CommandQueue::create_default(&context, 0)?;
    let program =
        Program::create_and_build_from_source(&context, include_str!("hash.cl"), "-cl-std=CL1.2")
            .map_err(|e| format!("OpenCL kernel build failed: {e}"))?;
    let kernel = Kernel::create(&program, "search_names")?;
    let mut data = Vec::<u8>::new();
    let mut offsets = vec![0u32];
    for word in &plan.words {
        data.extend_from_slice(word.as_bytes());
        offsets.push(u32::try_from(data.len())?);
    }
    let prefix_offset = u32::try_from(data.len())?;
    data.extend_from_slice(plan.prefix.as_bytes());
    let suffix_offset = u32::try_from(data.len())?;
    data.extend_from_slice(plan.suffix.as_bytes());
    let separator_offset = u32::try_from(data.len())?;
    data.extend_from_slice(plan.separator.as_bytes());
    u32::try_from(data.len())?;
    let targets: Vec<u64> = targets.iter().copied().collect();
    let words = u32::try_from(plan.words.len())?;
    let prefix_length = u32::try_from(plan.prefix.len())?;
    let suffix_length = u32::try_from(plan.suffix.len())?;
    let separator_length = u32::try_from(plan.separator.len())?;
    let target_count = u32::try_from(targets.len())?;
    // SAFETY: Buffers have the element types and sizes used by hash.cl. All host
    // transfers are blocking; buffers, kernel, queue and context remain alive
    // until completion. Only kernel-generated indices within the dispatched
    // range are accepted, and every hit is reconstructed and CPU-verified.
    unsafe {
        let mut data_buffer =
            Buffer::<u8>::create(&context, CL_MEM_READ_ONLY, data.len(), ptr::null_mut())?;
        let mut offsets_buffer =
            Buffer::<u32>::create(&context, CL_MEM_READ_ONLY, offsets.len(), ptr::null_mut())?;
        let mut targets_buffer =
            Buffer::<u64>::create(&context, CL_MEM_READ_ONLY, targets.len(), ptr::null_mut())?;
        let mut found_buffer =
            Buffer::<u32>::create(&context, CL_MEM_READ_WRITE, 1, ptr::null_mut())?;
        let indices_buffer = Buffer::<u64>::create(
            &context,
            CL_MEM_WRITE_ONLY,
            CAPACITY as usize,
            ptr::null_mut(),
        )?;
        queue.enqueue_write_buffer(&mut data_buffer, CL_BLOCKING, 0, &data, &[])?;
        queue.enqueue_write_buffer(&mut offsets_buffer, CL_BLOCKING, 0, &offsets, &[])?;
        queue.enqueue_write_buffer(&mut targets_buffer, CL_BLOCKING, 0, &targets, &[])?;
        let mut start = range.start;
        let mut last_update = std::time::Instant::now();
        while start < range.end {
            let count = (range.end - start).min(u64::from(batch)) as u32;
            queue.enqueue_write_buffer(&mut found_buffer, CL_BLOCKING, 0, &[0u32], &[])?;
            ExecuteKernel::new(&kernel)
                .set_arg(&data_buffer)
                .set_arg(&offsets_buffer)
                .set_arg(&words)
                .set_arg(&plan.parts)
                .set_arg(&prefix_offset)
                .set_arg(&prefix_length)
                .set_arg(&suffix_offset)
                .set_arg(&suffix_length)
                .set_arg(&separator_offset)
                .set_arg(&separator_length)
                .set_arg(&start)
                .set_arg(&count)
                .set_arg(&targets_buffer)
                .set_arg(&target_count)
                .set_arg(&found_buffer)
                .set_arg(&indices_buffer)
                .set_arg(&CAPACITY)
                .set_global_work_size(count as usize)
                .enqueue_nd_range(&queue)?
                .wait()?;
            let mut found = [0u32];
            queue.enqueue_read_buffer(&found_buffer, CL_BLOCKING, 0, &mut found, &[])?;
            if found[0] > CAPACITY {
                return Err(format!("GPU hit buffer overflow at index {start}; rerun with smaller --batch (no hits silently discarded)").into());
            }
            if found[0] > 0 {
                let mut hits = vec![0u64; found[0] as usize];
                queue.enqueue_read_buffer(&indices_buffer, CL_BLOCKING, 0, &mut hits, &[])?;
                hits.sort_unstable();
                for index in hits {
                    if index < start || index >= start + u64::from(count) {
                        return Err("GPU returned an out-of-range candidate".into());
                    }
                    let name = plan.candidate(index);
                    if targets
                        .binary_search(&hvk_tool::hash::xhash(name.as_bytes()))
                        .is_err()
                    {
                        return Err("GPU candidate failed CPU verification".into());
                    }
                    emit(name)?;
                }
            }
            start += u64::from(count);
            if last_update.elapsed().as_secs() >= 10 {
                eprintln!(
                    "Completed through index {start}; {} combinations remain",
                    range.end - start
                );
                last_update = std::time::Instant::now();
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Explicit hardware test; normal CI remains independent of OpenCL drivers.
    #[test]
    #[ignore = "requires an OpenCL GPU"]
    fn gpu_matches_cpu() -> Result<()> {
        let paths = Plan::paths(
            vec!["menu".into(), "player".into()],
            2,
            "ui\\pc\\".into(),
            ".lua".into(),
            "_".into(),
        )?;
        let targets = BTreeSet::from([hvk_tool::hash::xhash(b"ui/pc/menu_player.lua")]);
        let mut hits = vec![];
        search(&paths, &targets, 0..4, "", 2, &mut |s| {
            hits.push(s);
            Ok(())
        })?;
        assert_eq!(hits, ["ui/pc/menu_player.lua"]);
        for parts in [1, 2, 3, 4, 6, 8] {
            let plan = Plan::new(
                vec!["get".into(), "player".into(), "role".into()],
                parts,
                "UI_".into(),
                "42".into(),
                "_".into(),
            )?;
            let targets = BTreeSet::from([
                hvk_tool::hash::xhash(plan.candidate(0).as_bytes()),
                hvk_tool::hash::xhash(plan.candidate(plan.total - 1).as_bytes()),
                0,
                u64::MAX,
            ]);
            for start in [0, 1] {
                let mut cpu = BTreeSet::new();
                let mut gpu = BTreeSet::new();
                super::super::search::cpu(&plan, &targets, start..plan.total, &mut |s| {
                    cpu.insert(s);
                    Ok(())
                })?;
                search(&plan, &targets, start..plan.total, "", 7, &mut |s| {
                    gpu.insert(s);
                    Ok(())
                })?;
                assert_eq!(cpu, gpu, "parts={parts}, start={start}");
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires an OpenCL GPU"]
    fn gpu_preserves_indices_above_u32() -> Result<()> {
        let words = (0..300).map(|i| format!("word{i}")).collect();
        let plan = Plan::new(words, 4, String::new(), String::new(), String::new())?;
        for start in [u32::MAX as u64 - 3, u32::MAX as u64 + 3, plan.total - 9] {
            let end = (start + 8).min(plan.total);
            let targets = (start..end)
                .map(|i| hvk_tool::hash::xhash(plan.candidate(i).as_bytes()))
                .collect();
            let mut cpu = BTreeSet::new();
            let mut gpu = BTreeSet::new();
            super::super::search::cpu(&plan, &targets, start..end, &mut |s| {
                cpu.insert(s);
                Ok(())
            })?;
            search(&plan, &targets, start..end, "", 3, &mut |s| {
                gpu.insert(s);
                Ok(())
            })?;
            assert_eq!(cpu, gpu, "start={start}");
        }
        Ok(())
    }
}
