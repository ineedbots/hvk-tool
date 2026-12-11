//! Native compiler for stripped T6 PC x86/x64, Xbox 360, PS3, Wii U, PS4 and PS5 HavokScript.
//! Use [`crate::compiler::codegen::compile_for_target`] to select a serialization profile.
pub mod codegen;
mod engine;
mod ir;
pub mod lexer;
pub mod literal;
mod optimize;
pub mod parser;
pub mod scope;
