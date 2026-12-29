#![deny(unused_imports)]
pub mod assembler;
pub mod frontend;
#[cfg(feature = "ir-verify")]
pub(crate) mod ir;
mod regutils;

/// The shared AST node kind, aliased for the backend's `From` impls.
pub type NodeKind = crate::frontend::AstNodeKind;
