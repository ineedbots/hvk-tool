//! Small repeatable performance probe; timings are evidence, never test gates.
use hvk_tool::{
    bytecode::Constant,
    compiler::{
        codegen::{self, Constants},
        parser,
    },
};
use std::{hint::black_box, time::Instant};

fn measure(name: &str, size: usize, mut operation: impl FnMut()) {
    operation();
    let mut samples = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        operation();
        samples.push(start.elapsed().as_micros());
    }
    samples.sort_unstable();
    println!("{name},{size},{}", samples[2]);
}

fn main() {
    println!("case,size,median_microseconds");
    for size in [1000, 4000, 16000] {
        measure("unique_numbers", size, || {
            let mut pool = Constants::default();
            for i in 0..size {
                black_box(pool.intern(Constant::Number((i as f32).to_bits())).unwrap());
            }
            black_box(pool);
        });
        let strings: Vec<_> = (0..size)
            .map(|i| Constant::String(Some(format!("constant-{i}\0").into_bytes())))
            .collect();
        measure("strings_insert_and_reuse", size, || {
            let mut pool = Constants::default();
            for _ in 0..2 {
                for value in &strings {
                    black_box(pool.intern(value.clone()).unwrap());
                }
            }
            black_box(pool);
        });
    }
    for size in [1000, 4000, 16000] {
        let fields = vec!["x"; size].join(",");
        let table = format!("return ({{{fields}}}){}", ".x".repeat(96));
        let call = format!("return f({fields}){}", ".x".repeat(96));
        for (name, source) in [("wide_table_suffixes", table), ("wide_call_suffixes", call)] {
            measure(name, size, || {
                black_box(parser::parse(source.as_bytes(), false).unwrap());
            });
        }
    }
    for size in [4, 16, 64, 256] {
        let values = (0..size)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let source = format!("local t={{{values}}}; return t");
        measure("compile_table_100_times", size, || {
            for _ in 0..100 {
                black_box(codegen::compile(source.as_bytes(), "test.lua").unwrap());
            }
        });
    }
}
