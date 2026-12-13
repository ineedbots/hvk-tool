//! Public format evidence and optional original-byte corpus verification for T8 PS4.
use hvk_tool::{
    assembly,
    bytecode::{self, Constant, Generation, Target},
    compiler::{codegen, literal},
};
#[allow(dead_code)]
mod common;

#[test]
fn constructed_identifier_alias_preserves_the_entire_chunk() {
    // Constructed for this synthetic identifier, not extracted game metadata.
    let original = "qxvOriginalAliasTarget";
    let alias = "hvk_alias_chkqqaqaqaqqqqaqaqaqqqqaqqaaqaaaaqaaqqqqaaqaaaaaqqqqaaaaqqaaaqaaa";
    assert_eq!(
        hvk_tool::hash::xhash(original.as_bytes()),
        hvk_tool::hash::xhash(alias.as_bytes())
    );
    let source = format!("function Registry.@{original}(x) return x+1 end");
    let chunk =
        codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T8Ps4).unwrap();
    let recovered =
        hvk_tool::decompiler::decompile_with_hash_names(&chunk, "test.lua", &[alias.into()])
            .unwrap();
    let rebuilt =
        codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, Target::T8Ps4)
            .unwrap();
    assert_eq!(
        bytecode::write(&chunk).unwrap(),
        bytecode::write(&rebuilt).unwrap()
    );
}

#[test]
fn local_table_hash_fields_share_a_consistent_root_name() {
    use hvk_tool::decompiler::decompile_with_hash_names;
    let source=b"local t={} function t.Known() return 1 end function t.@qxvFirstHiddenField(x) return x end function t.@qxvSecondHiddenField(x) return x+1 end return t";
    let chunk = codegen::compile_for_target(source, "test.lua", false, Target::T8Ps4).unwrap();
    let recovered = decompile_with_hash_names(
        &chunk,
        "test.lua",
        &["qxvfirsthiddenfield".into(), "qxvsecondhiddenfield".into()],
    )
    .unwrap();
    let rebuilt =
        codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, Target::T8Ps4)
            .unwrap();
    assert_eq!(
        bytecode::write(&chunk).unwrap(),
        bytecode::write(&rebuilt).unwrap()
    );
}

#[test]
fn external_preimages_preserve_exactness_checks() {
    use hvk_tool::decompiler::{decompile, decompile_with_hash_names};
    let name = "qxvHiddenIdentifierOpaque";
    let source = format!("function Registry.@{name}(a) return a + 1 end");
    let chunk =
        codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T8Ps4).unwrap();
    assert!(decompile(&chunk, "test.lua").is_err());
    let recovered =
        decompile_with_hash_names(&chunk, "test.lua", &[name.to_ascii_lowercase()]).unwrap();
    let rebuilt =
        codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, Target::T8Ps4)
            .unwrap();
    assert_eq!(
        bytecode::write(&chunk).unwrap(),
        bytecode::write(&rebuilt).unwrap()
    );
    assert!(decompile_with_hash_names(&chunk, "wrong.lua", &[name.into()]).is_err());
    assert!(decompile_with_hash_names(&chunk, "test.lua", &["wrongName".into()]).is_err());
    assert!(decompile_with_hash_names(&chunk, "test.lua", &["bad name".into()]).is_err());
    let mut corrupt = chunk.clone();
    corrupt.main.children[0].hash = Some(0x12345678);
    // A supplied preimage is not permission to discard or override the debug hash.
    if let Ok(text) = decompile_with_hash_names(&corrupt, "test.lua", &[name.into()]) {
        let rebuilt =
            codegen::compile_for_target(text.as_bytes(), "test.lua", false, Target::T8Ps4).unwrap();
        assert_eq!(
            bytecode::write(&corrupt).unwrap(),
            bytecode::write(&rebuilt).unwrap()
        );
    }
    let old = codegen::compile_for_target(b"return 1", "test.lua", false, Target::Pc).unwrap();
    assert!(decompile_with_hash_names(&old, "test.lua", &[name.into()]).is_err());
}

#[test]
fn repeated_negated_operands_keep_nested_materialization() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        common::recovery::assert_exact(
            "local a,b,c,flag,other=...; a=(((not other and not other) and (not other or b <= c))) and ((math.abs((0.5 * 0)) * (- (c * a)))) or b; return a, f(a,b), f((math.abs((0.5 * 0)) * (- (c * a))),...)",
            "test.lua",
            target,
        );
    }
}

#[test]
fn comparison_operand_local_survives_value_branches() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        common::recovery::assert_exact(
            "local mode = Engine.mode(); local base = mode == Enum.Mode.Special and CoD.Score.Special or CoD.Score.Normal; if not CoD.cache then CoD.cache = {} end; return CoD.cache",
            "test.lua",
            target,
        );
    }
}

#[test]
fn explicit_profile_and_exact_hash_literals() {
    let target = Target::T8Ps4;
    assert_eq!(Target::parse("t8-ps4").unwrap(), target);
    assert_eq!(target.generation(), Generation::T8);
    assert_eq!(target.header(), Target::T7Ps4.header());
    assert_eq!(target.size_width(), 8);
    assert!(!target.is_big_endian());
    for source in [
        "return 0x3083c9b5de1d9371xh",
        "return function(t,x) return t[0xffffffffffffffffxh], (x << 2) | 1 end",
        "local t={[0x123456789abcdef0xh]=0x123456789abcdef0xh}; return t",
    ] {
        let chunk = common::recovery::assert_exact(source, "test.lua", target);
        let bytes = bytecode::write(&chunk).unwrap();
        assert_eq!(bytecode::read(&bytes).unwrap(), chunk);
        assert_eq!(chunk.types.last().unwrap().name, b"TXHASH\0");
        for other in [Target::T7Pc, Target::T7Ps4, Target::T7Ps4Hash2, Target::Ps4] {
            assert!(bytecode::read_for_target(&bytes, other).is_err());
            assert!(
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, other).is_err()
            );
        }
    }
    for text in [b"0xxh".as_slice(), b"0x10000000000000000xh", b"0x12_zxh"] {
        assert!(literal::parse_for_target(text, false, target).is_err());
    }
    assert_eq!(
        literal::parse_for_target(b"0xffffffffffffffffxh", false, target).unwrap(),
        Constant::XHash(u64::MAX)
    );
}

#[test]
fn independent_tag_13_fixture_preserves_every_bit() {
    // Hand-authored bytes: one TXHASH type, LOADK r0,K0; RETURN r0,2,0.
    // No compiler/serializer creates this fixture.
    let mut bytes = vec![0x1b, b'L', b'u', b'a', 0x51, 14, 1, 4, 8, 4, 4, 0, 0, 0];
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&13u32.to_le_bytes());
    bytes.extend_from_slice(&7u32.to_le_bytes());
    bytes.extend_from_slice(b"TXHASH\0");
    bytes.extend_from_slice(&0u32.to_le_bytes()); // upvalues
    bytes.extend_from_slice(&0u32.to_le_bytes()); // parameters
    bytes.push(2); // vararg
    bytes.extend_from_slice(&2u32.to_le_bytes()); // registers
    bytes.extend_from_slice(&2u64.to_le_bytes()); // instructions
    while bytes.len() % 4 != 0 {
        bytes.push(b'_');
    }
    bytes.extend_from_slice(&0x32000000u32.to_le_bytes());
    bytes.extend_from_slice(&0x12040000u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.push(13);
    bytes.extend_from_slice(&0xfedcba9876543210u64.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes()); // stripped, no hash
    bytes.extend_from_slice(&0u32.to_le_bytes()); // no children
    let chunk = bytecode::read(&bytes).unwrap();
    assert_eq!(chunk.target, Target::T8Ps4);
    assert_eq!(chunk.main.constants, [Constant::XHash(0xfedcba9876543210)]);
    assert_eq!(bytecode::write(&chunk).unwrap(), bytes);
    let pc = bytecode::read_for_target(&bytes, Target::T8Pc).unwrap();
    assert_eq!(pc.target, Target::T8Pc);
    assert_eq!(pc.main, chunk.main);
    assert_eq!(bytecode::write(&pc).unwrap(), bytes);
    let pc_text = assembly::disassemble_editable(&pc).unwrap();
    let restored_pc = assembly::assemble_checked(&pc_text).unwrap();
    assert_eq!(restored_pc.target, Target::T8Pc);
    assert_eq!(bytecode::write(&restored_pc).unwrap(), bytes);
    let text = assembly::disassemble_editable(&chunk).unwrap();
    assert!(text.contains("xhash 0xfedcba9876543210"));
    assert_eq!(
        bytecode::write(&assembly::assemble_checked(&text).unwrap()).unwrap(),
        bytes
    );
    for n in 0..bytes.len() {
        assert!(bytecode::read(&bytes[..n]).is_err());
    }
    let mut wrong = chunk;
    wrong.target = Target::T7Pc;
    assert!(bytecode::write(&wrong).is_err());
}

#[test]
fn cli_roundtrips() {
    common::cli(Target::T8Ps4);
}

#[test]
fn shipping_hash_name_rules_preserve_keys_and_function_hashes() {
    assert_eq!(
        hvk_tool::hash::xhash(b"CallingCards_CODE_CC"),
        0x2c339fa55ef8b2dd
    );
    assert_eq!(
        hvk_tool::hash::xhash(b"callingcards_code_cc"),
        0x2c339fa55ef8b2dd
    );
    assert_eq!(hvk_tool::hash::xhash(b""), 0);
    assert_eq!(hvk_tool::hash::xhash(b"a\0b"), hvk_tool::hash::xhash(b"a"));
    assert_eq!(
        hvk_tool::hash::xhash(&vec![b'a'; 1024]),
        hvk_tool::hash::xhash(&vec![b'a'; 1023])
    );
    for source in [
        "CoD.@CallingCards_CODE_CC = {}; function CoD.@CallingCards_CODE_CC.new() return 1 end",
        "local t={}; function t.@CallingCards_CODE_CC() return 2 end; return t",
        "CoD.@CallingCards_CODE_CC={}; function CoD.@CallingCards_CODE_CC:f(x) return self,x end",
        "return @\"CallingCards_CODE_CC\", @CallingCards_CODE_CC, @\"\"",
    ] {
        common::recovery::assert_exact(
            source,
            "ui/uieditor/widgets/callingcards/callingcards_code_cc.lua",
            Target::T8Ps4,
        );
    }
    for source in ["return @123", "return @{}", "return @"] {
        assert!(
            codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T8Ps4)
                .is_err()
        );
    }
    for target in [Target::Pc, Target::T7Pc] {
        assert!(codegen::compile_for_target(b"return @\"x\"", "test.lua", false, target).is_err());
    }
    common::recovery::assert_exact(
        "function CoD.@and() return 1 end",
        "ui/and.lua",
        Target::T8Ps4,
    );
    common::recovery::assert_exact(
        "CoD.t={}; function CoD.t:@Method() return self, 'Method' end; return CoD.t:@Method()",
        "test.lua",
        Target::T8Ps4,
    );
}

#[test]
fn long_hashed_function_paths_keep_both_hashes() {
    common::recovery::assert_exact(
        "CoD.@CallingCards_Operations_Humiliation_Unforgiving={}; function CoD.@CallingCards_Operations_Humiliation_Unforgiving.new() return 1 end",
        "ui/callingcards_operations_humiliation_unforgiving.lua",
        Target::T8Ps4,
    );
}

#[test]
fn hash_name_preimages_can_come_from_nested_diagnostics() {
    common::recovery::assert_exact(
        "CoD.utility={}; function CoD.utility.@Some_Hashed_Utility_Function() return 'diagnostic: Some_Hashed_Utility_Function failed' end",
        "ui/unrelated.lua",
        Target::T8Ps4,
    );
}

#[test]
fn hashed_function_names_can_combine_existing_identifier_words() {
    for name in ["LookupSetData", "LookupRareSetData"] {
        let source = format!(
            "CoD.utility={{}}; function CoD.utility.@{name}() return 'LookupNames','RareThing','SetFlag','DataModel' end"
        );
        common::recovery::assert_exact(&source, "ui/unrelated.lua", Target::T8Ps4);
    }
}

#[test]
fn shipping_require_sugar_hashes_only_immediately_quoted_paths() {
    use hvk_tool::compiler::lexer::{Kind, Lexer};
    let mut lexer = Lexer::for_target(b"require 'ui.foo'", Target::T8Ps4);
    assert_eq!(
        lexer.next_token().unwrap().kind,
        Kind::Name(b"require".to_vec())
    );
    assert_eq!(
        lexer.next_token().unwrap().kind,
        Kind::String(b"x64:38f28dd2fb024054".to_vec())
    );
    for source in [
        "require 'ui.foo'",
        "require('ui.foo')",
        "require [[ui.foo]]",
    ] {
        common::recovery::assert_exact(source, "test.lua", Target::T8Ps4);
    }
    let chunk = codegen::compile_for_target(b"require('ui.foo')", "test.lua", false, Target::T8Ps4)
        .unwrap();
    assert!(
        chunk
            .main
            .constants
            .contains(&Constant::String(Some(b"ui.foo\0".to_vec())))
    );
    // The observed rewrite is lexical. Document our behavior for shadowing
    // and fields until a canonical compiler can independently check these cases.
    for source in ["t.require 'ui.foo'", "local require = f; require 'ui.foo'"] {
        let chunk =
            codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T8Ps4)
                .unwrap();
        assert!(
            chunk
                .main
                .constants
                .contains(&Constant::String(Some(b"x64:38f28dd2fb024054\0".to_vec())))
        );
    }
    let source = format!("require '{}'", "a".repeat(256));
    assert!(
        codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T8Ps4).is_err()
    );
}

#[test]
fn indexed_local_keeps_its_explicit_assignment_move() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        common::recovery::assert_exact(
            "return function(o,flag) local result if flag then local a=o.a local b=o.b result=b end return result end",
            "test.lua",
            target,
        );
        for value in ["1", "true", "nil", "'text'"] {
            let source =
                format!("return function(x) if x then local n={value}; x=n end return x end");
            common::recovery::assert_exact(&source, "test.lua", target);
        }
    }
}

#[test]
fn an_object_alias_keeps_its_store_and_register_lifetime() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        for source in [
            "return function(a,b,c) local self=a self.field=true end",
            "return function(a,b,c) local self=a self.field=true f() end",
            "return function(a,b) a.field,a=true,b end",
        ] {
            common::recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn a_compared_local_remains_live_across_boolean_branches() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        for source in [
            "return function(o) local flag=false if o then local session=f() local n=g(session) or 0 flag=n>1 or h()=='x' end return flag end",
            "return function(o) local flag=false if o then local session=f() flag=(g(session) or 0)>1 or h()=='x' end return flag end",
            "return function(n) local x=f() n=n+(x and A.wide or A.standard) return n end",
            "return function(n) n=n+(f() and A.wide or A.standard) return n end",
        ] {
            common::recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn nested_boolean_operands_recover_their_own_result_registers() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        for source in [
            "return function(data,model) local scene=data and data.scenes and data.scenes[(model:create('i'):get() or 0)+1] if scene then f(scene) end end",
            "return function(a,b,c,d) return f(a,c,d) or b and g(b,a,'x') end",
            "return function(a,b,c,d) local x=f(a,c,d) x=x or b and g(b,a,'x') return x end",
            "return function(b,c) return a() or b and (not c or d()) or e() end",
            "return function(data,key,flag) flag=data and data[key] and data[key]:get() or nil return flag end",
            "return function(data,model) return data and data.scenes and data.scenes[model:get() or 0] end",
        ] {
            common::recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn a_guarded_closure_stays_inside_its_constructor_argument() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        for source in [
            "f('name',{value=Flags.enabled or function() return 1 end})",
            "f('name',{value=Flags.enabled and function() return 1 end})",
            "return Flags.enabled or function() return 1 end",
            "f('name',{value=(Flags.enabled or true) and function() return 1 end})",
            "f('name',{value=(Flags.enabled and nil) or function() return 1 end})",
            "f('name',{value=(Flags.enabled or true) and 42})",
            "f('name',{[Keys.value]=(Flags.enabled and nil) or 'value'})",
        ] {
            common::recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn a_reused_constructor_register_can_become_an_indexed_callee() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        for source in [
            "return function(c) local p=f() local q=g() if ready() then local t={field=c,other=true} end Engine.h(c) end",
            "return function(c) local p=f() local q=g() do local t=ready() and {field=c,other=true} end Engine:h(c) end",
        ] {
            common::recovery::assert_exact(source, "test.lua", target);
        }
    }
}

#[test]
fn threaded_else_breaks_keep_their_physical_branches() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        common::recovery::assert_exact(
            "return function(t,n) local x=0 if flag() then for i=n,0,-1 do local v=f(i) if v==t then x=i else break end end else for i=n,n+5 do local v=f(i) if v==t then x=i else break end end end return x end",
            "test.lua",
            target,
        );
    }
}

#[test]
fn empty_constructor_can_be_a_short_circuit_operand() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        common::recovery::assert_exact(
            "return function(o,arg) o._autoSize=arg and {} or nil end",
            "test.lua",
            target,
        );
    }
}

#[test]
fn negated_boolean_group_keeps_its_materialization_boundary() {
    for target in [Target::Pc, Target::T7Pc, Target::T8Ps4, Target::T8Pc] {
        common::recovery::assert_exact(
            "return function() return not (a() or b() or not c()) and not d() and (e() and f()) end",
            "test.lua",
            target,
        );
        common::recovery::assert_exact(
            "return function(o) local x=not(o.a or f() and not o.b) and not g() and h(); return x end",
            "test.lua",
            target,
        );
        common::recovery::assert_exact(
            "return function(o) if not(o.a or f() and not o.b) and not g() and h() then k() end end",
            "test.lua",
            target,
        );
        common::recovery::assert_exact(
            "return function() return not(a() or b() or not c()) or d() end",
            "test.lua",
            target,
        );
    }
}

#[test]
#[cfg_attr(not(hvk_corpus = "T8_PS4"), ignore = "requires HVK_T8_PS4_ROOT")]
fn shipping_binary_roundtrips() {
    use sha2::{Digest, Sha256};
    let root = std::env::var_os("HVK_T8_PS4_ROOT").expect("requires HVK_T8_PS4_ROOT");
    let root = std::path::PathBuf::from(root);
    let mut seen = std::collections::BTreeSet::new();
    let mut occurrences = 0;
    for line in include_str!("fixtures/t8-ps4/manifest.tsv").lines().skip(1) {
        let f: Vec<_> = line.split('\t').collect();
        let bytes = std::fs::read(root.join(f[1])).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), f[0], "{}", f[1]);
        occurrences += 1;
        if !seen.insert(f[0]) {
            continue;
        }
        let chunk = bytecode::read(&bytes).unwrap();
        assert_eq!(chunk.target, Target::T8Ps4);
        let expected_hash = format!("@{}(main chunk)", f[2])
            .bytes()
            .fold(5381u32, |h, b| {
                h.wrapping_mul(33).wrapping_add(u32::from(b))
            });
        assert_eq!(chunk.main.hash, Some(expected_hash), "{}", f[1]);
        assert_eq!(bytecode::write(&chunk).unwrap(), bytes, "{} codec", f[1]);
        for editable in [false, true] {
            let text = if editable {
                assembly::disassemble_editable(&chunk)
            } else {
                assembly::disassemble(&chunk)
            }
            .unwrap();
            let restored = if editable {
                assembly::assemble_checked(&text)
            } else {
                assembly::assemble(&text)
            }
            .unwrap();
            assert_eq!(
                bytecode::write(&restored).unwrap(),
                bytes,
                "{} assembly",
                f[1]
            );
        }
        hvk_tool::decompiler::analyze(&chunk).unwrap();
    }
    assert_eq!(occurrences, 4436);
    assert_eq!(seen.len(), 4087);
    println!(
        "t8-ps4 binary corpus: {occurrences} SHA-256 checks; {} exact codec/assembly/analysis roundtrips",
        seen.len()
    );
}

/// Strict completion gate; optional HVK_T8_HASH_NAMES supplies external preimages.
#[test]
#[cfg_attr(not(hvk_corpus = "T8_PS4"), ignore = "requires HVK_T8_PS4_ROOT")]
fn shipping_roundtrips() {
    let inputs = include_str!("fixtures/t8-ps4/manifest.tsv")
        .lines()
        .skip(1)
        .map(|line| {
            let f: Vec<_> = line.split('\t').collect();
            assert_eq!(f.len(), 3);
            common::CorpusInput {
                hash: f[0],
                file: f[1],
                logical: f[2],
            }
        });
    common::corpus_inputs(
        Target::T8Ps4,
        "HVK_T8_PS4_ROOT",
        "HVK_REQUIRE_T8_PS4",
        inputs,
        4436,
        Some(4087),
    );
}

#[test]
fn manifest_preserves_source_identities() {
    use std::collections::{BTreeMap, BTreeSet};
    let mut unique = BTreeMap::new();
    let mut paths = BTreeSet::new();
    let mut fastfiles = BTreeSet::new();
    for line in include_str!("fixtures/t8-ps4/manifest.tsv").lines().skip(1) {
        let f: Vec<_> = line.split('\t').collect();
        assert_eq!(f.len(), 3);
        assert_eq!(f[0].len(), 64);
        assert!(f[0].bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(f[1].split('/').all(|s| !s.is_empty() && s != ".."));
        assert!(paths.insert(f[1]));
        let (fastfile, logical) = f[1].split_once('/').unwrap();
        fastfiles.insert(fastfile);
        assert_eq!(logical, f[2]);
        assert!(logical.ends_with(".lua"));
        if let Some(previous) = unique.insert(f[0], logical) {
            assert_eq!(previous, logical);
        }
    }
    assert_eq!(paths.len(), 4436);
    assert_eq!(unique.len(), 4087);
    assert_eq!(fastfiles.len(), 5);
    let mut failures = BTreeSet::new();
    for line in include_str!("fixtures/t8-ps4/source-recovery-failures.tsv")
        .lines()
        .skip(1)
    {
        let f: Vec<_> = line.splitn(3, '\t').collect();
        assert_eq!(f.len(), 3);
        assert!(unique.contains_key(f[0]));
        assert!(paths.contains(f[1]));
        assert!(!f[2].is_empty());
        assert!(failures.insert(f[0]));
    }
    assert_eq!(failures.len(), 8);
}

#[test]
fn bounded_dictionary_parser() {
    use hvk_tool::decompiler::parse_hash_names;
    assert_eq!(
        parse_hash_names(b"\nEngine\r\nDvar\n").unwrap(),
        ["Engine", "Dvar"]
    );
    for invalid in [&b"a b"[..], b"\xff", &vec![b'a'; 1024]] {
        assert!(parse_hash_names(invalid).is_err());
    }
    assert_eq!(
        parse_hash_names(&b"a\n".repeat(hvk_tool::bytecode::MAX_ITEMS + 1))
            .unwrap_err()
            .message,
        "too many hash names"
    );
}

#[test]
fn decimal_xhash_assembly() {
    let chunk = codegen::compile_for_target(
        b"return 0xffffffffffffffffxh",
        "test.lua",
        false,
        Target::T8Ps4,
    )
    .unwrap();
    let text = hvk_tool::assembly::disassemble(&chunk).unwrap();
    let line = text
        .lines()
        .find(|line| line.starts_with("xhash "))
        .unwrap();
    let decimal = text.replace(line, "xhash 18446744073709551615");
    assert_eq!(
        hvk_tool::assembly::assemble_checked(&decimal).unwrap(),
        chunk
    );
    assert!(
        hvk_tool::assembly::assemble(&text.replace(line, "xhash 18446744073709551616")).is_err()
    );
}
