//! Development-only interchange with the pinned C# analysis oracle.
use hvk_tool::decompiler::{analysis::Function, instruction::Op};
use std::fmt::Write;

pub fn snapshot(f: &Function) -> String {
    fn list<T: ToString>(items: impl IntoIterator<Item = T>) -> String {
        items
            .into_iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }
    fn function(f: &Function, output: &mut String) {
        for (pc, i) in f.code.iter().enumerate() {
            let mut definitions = f.writes[pc].clone();
            if i.op == Op::TestSet {
                definitions.push(i.a);
            }
            let uses = list(
                definitions
                    .iter()
                    .map(|&r| format!("{r}:{}", f.use_count(pc, r))),
            );
            writeln!(
                output,
                "{}\t{pc}\t{:08x}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{uses}",
                f.path,
                i.raw,
                i.raw_opcode,
                i.op as u8,
                i.a,
                i.b,
                i.c,
                i.bx,
                i.sbx,
                f.multret_base[pc].map_or(-1, i32::from),
                list(&f.reads[pc]),
                list(&f.writes[pc]),
                list(&f.successors[pc])
            )
            .unwrap();
        }
        for child in &f.children {
            function(child, output);
        }
    }
    let mut output = String::new();
    function(f, &mut output);
    output
}
