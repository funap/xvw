#![allow(dead_code)]

mod ast;
mod encoding;
mod eval;
mod lexer;
mod parser;

#[cfg(test)]
mod tests;

pub use ast::ExprAST;
#[cfg(test)]
pub use encoding::decode_bytes;
pub use encoding::try_decode_bytes;
pub use eval::{EvalContext, ExprEvaluator, ExprValue};
#[cfg(test)]
pub use eval::{G_EMPTY_ARRAY_MAP, G_EMPTY_BYTE_MAP};
