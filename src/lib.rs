//! Rust Calculator POC Library
//! 
//! This is a proof-of-concept replacement for the Julia calculation engine.
//! It supports:
//! - Simple forward calculations (fast path)
//! - LP optimization (when doOptimize = true)
//! - Division by zero handling with cascading incalculability
//! - JSON input/output compatible with Java backend

pub mod ast;
pub mod parser;
pub mod evaluator;
pub mod optimizer;
pub mod calculator;

// Re-exports
pub use ast::*;
pub use calculator::Calculator;
pub use evaluator::{EvalContext, ForwardEvaluator};
pub use optimizer::MilpOptimizer;
pub use parser::{parse_formula, ParseError};
