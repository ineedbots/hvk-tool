use hvk_tool::{
    assembly, bytecode,
    compiler::codegen,
    decompiler::{
        self,
        instruction::{Instruction, Op},
    },
};
#[path = "../tools/decompiler_snapshot.rs"]
mod snapshot;

fn analyze(code: &str) -> decompiler::analysis::Function {
    let text = format!(
        ".hvk 1 t6-pc\n.prototype 0 0 2 8\n.padding auto\n.code\n{code}\n.constants\nnumber 0x3f800000\n.hash none\n.children\n.end\n"
    );
    decompiler::analyze(&assembly::assemble(&text).unwrap()).unwrap()
}

#[test]
fn normalized_instructions_preserve_raw_variants_and_rk_bits() {
    use bytecode::opcode::Instruction as Raw;
    for (raw_op, normalized, bk) in [
        (5, Op::Eq, true),
        (41, Op::Add, true),
        (17, Op::SetTable, true),
        (19, Op::SetTable, true),
        (69, Op::Call, false),
        (68, Op::TailCall, false),
        (73, Op::GetField, false),
        (74, Op::SetField, false),
        (72, Op::Not, false),
    ] {
        let raw = Raw::abc(raw_op, 7, 12, 259).unwrap().0;
        let i = Instruction::decode(raw).unwrap();
        assert_eq!(i.raw, raw);
        assert_eq!(i.raw_opcode, raw_op);
        assert_eq!(i.op, normalized);
        assert_eq!(i.b, 12 | if bk { 256 } else { 0 });
        assert_eq!(i.c, 259);
    }
    for op in 0..77 {
        Instruction::decode(u32::from(op as u8) << 25).unwrap();
    }
    assert!(Instruction::decode(127 << 25).is_err());
}

#[test]
fn def_use_counts_distinct_instructions_and_stops_at_overwrites() {
    let f = analyze("LOADK 0 0\nADD 1 0 0\nMOVE 2 0 0\nLOADK 0 0\nRETURN 0 2 0");
    assert_eq!(f.reads[1], [0, 0]);
    assert_eq!(f.use_count(0, 0), 2);
    assert_eq!(f.use_count(3, 0), 1);
    assert_eq!(f.use_count(1, 1), 0);
    assert_eq!(f.blocks.len(), 1);
    assert!(f.reachable.iter().all(|&r| r));
    // A zero-value return from register zero must have an empty read set.
    assert!(analyze("RETURN 0 1 0").reads[0].is_empty());
}

#[test]
fn testset_defines_only_the_jump_edge() {
    let f = analyze("LOADK 0 0\nLOADK 1 0\nTESTSET 0 1 1\nJMP 0 1\nMOVE 2 0 0\nRETURN 0 2 0");
    assert_eq!(f.successors[2], [3, 4]);
    assert!(f.writes[2].is_empty());
    assert_eq!(f.use_count(0, 0), 2); // MOVE and RETURN reached through the non-writing edge
    assert_eq!(f.use_count(2, 0), 1); // RETURN reached through the JMP edge
    assert_eq!(f.use_count(1, 1), 1);
    assert_eq!(f.predecessors[5], [3, 4]);
}

#[test]
fn data_and_dead_code_do_not_become_execution_edges() {
    let f = analyze("LOADK 0 0\nDATA 0 0\nJMP 0 1\nMOVE 1 0 0\nRETURN 0 2 0");
    assert_eq!(f.successors[0], [2]);
    assert!(f.successors[1].is_empty());
    assert!(!f.reachable[1]);
    assert!(!f.reachable[3]);
    assert!(f.reachable[4]);
    assert_eq!(f.use_count(0, 0), 1);
    assert_eq!(f.block_at[0], f.block_at[1]);
    assert!(f.blocks.iter().any(|b| !b.reachable && b.start == 3));
}

#[test]
fn open_results_and_closure_reads_match_codegen() {
    let f = analyze("LOADK 0 0\nVARARG 1 0 0\nCALL 0 0 0\nRETURN 0 0 0\nRETURN 0 1 0");
    assert_eq!(f.multret_base, [None, None, Some(1), Some(0), Some(0)]);
    assert_eq!(f.reads[2], [0, 1]);
    assert_eq!(f.writes[2], [0]);
    assert_eq!(f.reads[3], [0]);
    assert_eq!(f.use_count(1, 1), 1);
    let chunk = codegen::compile(
        b"local x=1 local function f() return x,f end return f",
        "test.lua",
    )
    .unwrap();
    let f = decompiler::analyze(&chunk).unwrap();
    let closure = f.code.iter().position(|i| i.op == Op::Closure).unwrap();
    assert_eq!(f.reads[closure], [0]); // Recursive self capture is not an external read.
    assert_eq!(f.children.len(), 1);
}

#[test]
fn loops_terminate_and_cfg_blocks_have_reciprocal_edges() {
    let chunk =
        codegen::compile(b"local n=0 while n<10 do n=n+1 end return n", "test.lua").unwrap();
    let f = decompiler::analyze(&chunk).unwrap();
    assert!(f.blocks.len() > 1);
    for (index, block) in f.blocks.iter().enumerate() {
        for &s in &block.successors {
            assert!(f.blocks[s].predecessors.contains(&index));
        }
    }
    assert!(
        f.code
            .iter()
            .enumerate()
            .any(|(pc, i)| i.op == Op::Jump && f.jump_target(pc).unwrap() < pc)
    );
}

#[test]
fn supplied_scoreboard_analysis() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/scoreboard/scoreboard_target.luac");
    if !path.exists() {
        assert!(
            std::env::var_os("HVK_REQUIRE_SCOREBOARD").is_none(),
            "missing scoreboard fixture"
        );
        eprintln!("SKIP: private scoreboard_target.luac is absent");
        return;
    }
    let bytes = std::fs::read(path).unwrap();
    let chunk = bytecode::read(&bytes).unwrap();
    let f = decompiler::analyze(&chunk).unwrap();
    assert_eq!(f.code.len(), 275);
    assert_eq!(f.children.len(), 27);
    assert_eq!(bytecode::write(&chunk).unwrap(), bytes);
}

#[test]
fn external_game_dump_analysis_matches_optional_csharp_oracle() {
    let Some(root) = std::env::var_os("HVK_DUMP_ROOT") else {
        eprintln!("SKIP: HVK_DUMP_ROOT is unset; optional reference checks were not run");
        return;
    };
    let root = std::path::PathBuf::from(root);
    let oracle = std::env::var_os("HVK_DECOMPILER_ORACLE").map(std::path::PathBuf::from);
    if oracle.is_none() {
        eprintln!(
            "SKIP: HVK_DECOMPILER_ORACLE is unset; C# trace comparison was not run (native analysis still runs)"
        );
    }
    let mut dirs = vec![root.clone()];
    let mut count = 0;
    let mut functions = 0;
    let mut instructions = 0;
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if !path.extension().is_some_and(|e| e == "lua") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            if !bytes.starts_with(b"\x1bLua") {
                continue;
            }
            let chunk = bytecode::read(&bytes).unwrap();
            let analyzed =
                decompiler::analyze(&chunk).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let trace = snapshot::snapshot(&analyzed);
            instructions += trace.lines().count();
            functions += trace
                .lines()
                .filter(|line| line.split('\t').nth(1) == Some("0"))
                .count();
            if let Some(oracle) = &oracle {
                let expected = oracle
                    .join(path.strip_prefix(&root).unwrap())
                    .with_extension("lua.analysis");
                let expected = std::fs::read_to_string(&expected)
                    .unwrap_or_else(|e| panic!("{}: {e}", expected.display()));
                if trace != expected {
                    let difference = trace
                        .lines()
                        .zip(expected.lines())
                        .position(|(a, b)| a != b);
                    panic!(
                        "{}: C# trace differs at line {difference:?}; lengths {} and {}",
                        path.display(),
                        trace.len(),
                        expected.len()
                    );
                }
            }
            count += 1;
        }
    }
    assert!(count > 0, "no game bytecode found");
    println!(
        "Analyzed {count} chunks, {functions} functions, {instructions} instructions; C# oracle enabled: {}",
        oracle.is_some()
    );
}
