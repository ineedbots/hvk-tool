//! Native compiler for stripped T6, T7 and T8 HavokScript.
//! Use [`crate::compiler::codegen::compile_for_target`] to select a serialization profile.
pub mod codegen;
mod engine;
mod ir;
pub mod lexer;
pub mod literal;
mod optimize;
pub mod parser;
pub mod scope;
