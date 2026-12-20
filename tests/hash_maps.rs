use hvk_tool::{
    bytecode::{Target, write},
    compiler::codegen::compile_for_target,
    decompiler::{self, XHashNames},
    hash::xhash,
};

fn row(name: &str) -> String {
    format!("0x{:016x},{name}\r\n", xhash(name.as_bytes()))
}

fn recover(source: &str, map: &XHashNames) -> String {
    let mut output = String::new();
    for t in [Target::T8Pc, Target::T8Ps4] {
        let compile = |s: &str| compile_for_target(s.as_bytes(), "test.lua", false, t).unwrap();
        let chunk = compile(source);
        let text = decompiler::decompile_with_mappings(&chunk, "test.lua", &[], map).unwrap();
        assert_eq!(write(&compile(&text)).unwrap(), write(&chunk).unwrap());
        if !output.is_empty() {
            assert_eq!(output, text, "PC and PS4 rendering differs");
        }
        output = text;
    }
    output
}

#[test]
fn common_names_and_unknowns() {
    let src = "return Engine[0x440e824fe270e174xh](), Dvar[0x1ff54369d6573b91xh]:get(), 0xffffffffffffffffxh";
    let text = recover(src, XHashNames::common());
    assert!(text.contains("Engine[@\"GetModel\"]()"));
    assert!(text.contains("Dvar[@\"g_gametype\"]:get()"));
    assert!(text.contains("0xffffffffffffffffxh"));
    assert!(recover(src, &XHashNames::default()).contains("0x440e824fe270e174xh"));
}

#[test]
fn shipping_dvar_keys_keep_their_original_hashes() {
    let src = "return Dvar[0x44bade8473f0165fxh]:exists(), Dvar[0x261b37b5cd0c5cc1xh]:get(), Dvar[0x05bbb90c70820c04xh]:get()";
    let text = recover(src, XHashNames::common());
    assert!(text.contains("Dvar[@\"lobbyasyncmatchmaking\"]:exists()"));
    assert!(text.contains("Dvar[@\"motd_faked\"]:get()"));
    assert!(text.contains("Dvar[@\"arena_requiredplacementmatches\"]:get()"));
    let raw = recover(&text, &XHashNames::default());
    assert!(raw.contains("Dvar[0x44bade8473f0165fxh]:exists()"));
    assert!(raw.contains("Dvar[0x261b37b5cd0c5cc1xh]:get()"));
    assert!(raw.contains("Dvar[0x05bbb90c70820c04xh]:get()"));
}

#[test]
fn nested_names_and_escaping() {
    let name = "a,b \"\\é";
    let map =
        XHashNames::parse((row("OtherKey") + &row(name) + &row("OtherKey")).as_bytes()).unwrap();
    let text = recover(
        &format!(
            "return function(t) return t[@\"OtherKey\"], t[0x{:x}xh] end",
            xhash(name.as_bytes())
        ),
        &map,
    );
    assert!(text.contains("[@\"OtherKey\"]"));
    assert!(text.contains(r#"[@"a,b \"\\\195\169"]"#), "{text}");
}

#[test]
fn conflicts_are_sticky_and_order_independent() {
    for (a, b) in [("Alias", "alias"), ("alias", "Alias")] {
        let map =
            XHashNames::parse((row(a) + &row(b) + &row(a) + &row("getmodel")).as_bytes()).unwrap();
        let text = recover("return @Alias, @GetModel", &map);
        assert!(text.contains(&format!("0x{:016x}xh", xhash(b"Alias"))));
        assert!(text.contains("0x440e824fe270e174xh"));
    }
}

#[test]
fn bad_maps_and_wrong_targets() {
    for bad in [
        "foo",
        "0,",
        "1,GetModel",
        "0,\0",
        "+,abc",
        &row(&"x".repeat(1024)),
    ] {
        assert!(XHashNames::parse(bad.as_bytes()).is_err());
    }
    assert!(XHashNames::parse(&[255]).is_err());
    let chunk = compile_for_target(b"return 1", "test.lua", false, Target::T7Pc).unwrap();
    assert!(
        decompiler::decompile_with_mappings(&chunk, "test.lua", &[], XHashNames::common()).is_err()
    );
}

#[test]
fn repository_dictionary_is_verified_unique_and_sorted() {
    let csv = include_str!("../data/t8-hash-map.csv");
    let map = XHashNames::parse(csv.as_bytes()).unwrap();
    let mut previous = None;
    for line in csv.lines() {
        let (key, name) = line.split_once(',').unwrap();
        assert_eq!(key, format!("{:016x}", xhash(name.as_bytes())), "{name}");
        assert!(
            previous.is_none_or(|last| last < key),
            "duplicate or unsorted key {key}"
        );
        previous = Some(key);
    }
    let source =
        "return 0x0068ca5fcb835fb9xh, Dvar[0x04111196ebbd5d97xh]:get(), 0x0000000000000000xh";
    let text = recover(source, &map);
    assert!(text.contains(r#"@"demo/camera_up_down""#));
    assert!(text.contains("Dvar[@\"loot_shop_cycle_time\"]:get()"));
    assert!(text.contains(r#"@"""#));
    assert!(recover(&text, &XHashNames::default()).contains("0x0068ca5fcb835fb9xh"));
}

#[test]
fn distinct_names_with_the_same_hash_fall_back_to_raw() {
    let asset = "uie_zm_hud_allybgmainmask";
    let alias = "ui_hud_wz_hud_uie_umenu_futwo_pos_defaultscenecheck";
    let raw = "0x1a0dc137e93fba11xh";
    assert_eq!(xhash(asset.as_bytes()), xhash(alias.as_bytes()));
    let source = format!("return {raw}");
    for (first, second) in [(asset, alias), (alias, asset)] {
        let csv = row(first) + &row(second);
        let map = XHashNames::parse(csv.as_bytes()).unwrap();
        assert!(recover(&source, &map).contains(raw));
    }
}

#[test]
fn bom_and_blank_lines_are_accepted() {
    let map = XHashNames::parse(format!("\u{feff}\n\n{}", row("OtherKey")).as_bytes()).unwrap();
    assert!(recover("return @OtherKey", &map).contains("OtherKey"));
}

#[test]
fn require_paths_only_rewrite_eligible_calls() {
    let path = "ui/test/module";
    let map = XHashNames::parse(row(path).as_bytes()).unwrap();
    let encoded = format!("x64:{:x}", xhash(path.as_bytes()));
    let text = recover(
        &format!(
            "require \"ui.test.module\"; local t=...; t.require \"ui.test.module\"; t:require \"ui.test.module\"; return \"{encoded}\", f(\"{encoded}\"), require(\"{encoded}\", 1)"
        ),
        &map,
    );
    assert_eq!(
        text.matches("require \"ui/test/module\"").count(),
        3,
        "{text}"
    );
    assert!(text.contains(&format!("f(\"{encoded}\")")), "{text}");
    assert!(
        text.contains(&format!("require(\"{encoded}\", 1)")),
        "{text}"
    );
    let raw = recover("return require \"ui.test.module\"", &XHashNames::default());
    assert!(raw.contains(&encoded));
}

#[test]
fn require_mapping_rejects_inexact_path_rewrites() {
    let name = "ui.test.module";
    let map = XHashNames::parse(row(name).as_bytes()).unwrap();
    let encoded = format!("x64:{:x}", xhash(name.as_bytes()));
    assert!(recover(&format!("return require(\"{encoded}\")"), &map).contains(&encoded));
    let name = "a".repeat(256);
    let map = XHashNames::parse(row(&name).as_bytes()).unwrap();
    let encoded = format!("x64:{:x}", xhash(name.as_bytes()));
    assert!(recover(&format!("return require(\"{encoded}\")"), &map).contains(&encoded));
}

#[test]
fn older_targets_preserve_encoded_require_strings() {
    let source = format!("return require(\"x64:{:x}\")", xhash(b"GetModel"));
    for target in [Target::Pc, Target::T7Pc, Target::T7Ps4] {
        let chunk = compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
        let recovered = decompiler::decompile(&chunk, "test.lua").unwrap();
        assert!(recovered.contains("x64:440e824fe270e174"));
    }
}
