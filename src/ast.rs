//! Core Abstract Syntax Tree (AST) types for the calculator
//! 
//! This replaces Julia's dynamic expression system with a typed Rust structure.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Represents a parsed expression
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Expr {
    // Literals
    Number { value: f64 },
    Variable { name: String, period: Option<i32> },
    
    // Binary operations
    Add { left: Box<Expr>, right: Box<Expr> },
    Sub { left: Box<Expr>, right: Box<Expr> },
    Mul { left: Box<Expr>, right: Box<Expr> },
    Div { left: Box<Expr>, right: Box<Expr> },
    Pow { base: Box<Expr>, exponent: Box<Expr> },
    Mod { left: Box<Expr>, right: Box<Expr> },
    
    // Comparison operations
    Eq { left: Box<Expr>, right: Box<Expr> },
    Ne { left: Box<Expr>, right: Box<Expr> },
    Lt { left: Box<Expr>, right: Box<Expr> },
    Le { left: Box<Expr>, right: Box<Expr> },
    Gt { left: Box<Expr>, right: Box<Expr> },
    Ge { left: Box<Expr>, right: Box<Expr> },
    
    // Unary operations
    Neg { operand: Box<Expr> },
    Not { operand: Box<Expr> },
    
    // Math functions
    Min { args: Vec<Expr> },
    Max { args: Vec<Expr> },
    Floor { arg: Box<Expr> },
    Ceil { arg: Box<Expr> },
    Round { arg: Box<Expr>, digits: Option<i32> },
    Abs { arg: Box<Expr> },
    Sqrt { arg: Box<Expr> },
    Exp { arg: Box<Expr> },
    Ln { arg: Box<Expr> },
    Log { arg: Box<Expr>, base: Option<Box<Expr>> },
    
    // Aggregation functions
    Sum { args: Vec<Expr> },
    Avg { args: Vec<Expr> },
    
    // Period aggregation with static bounds (legacy)
    PeriodMin { variable: String, from_period: i32, to_period: i32 },
    PeriodMax { variable: String, from_period: i32, to_period: i32 },
    PeriodSum { variable: String, from_period: i32, to_period: i32 },
    PeriodAvg { variable: String, from_period: i32, to_period: i32 },
    
    // Period aggregation with dynamic bounds (new - for method call syntax)
    // e.g., v1.pSum(firstPeriod(), currentPeriod())
    PeriodSumExpr { variable: String, from_expr: Box<Expr>, to_expr: Box<Expr> },
    PeriodMinExpr { variable: String, from_expr: Box<Expr>, to_expr: Box<Expr> },
    PeriodMaxExpr { variable: String, from_expr: Box<Expr>, to_expr: Box<Expr> },
    PeriodAvgExpr { variable: String, from_expr: Box<Expr>, to_expr: Box<Expr> },
    
    // Access variable at specific period: v1.period(1) or v1.period(currentPeriod() - 1)
    VariableAtPeriod { variable: String, period_expr: Box<Expr> },
    
    // Period utility functions
    CurrentPeriod,
    FirstPeriod,
    LastPeriod,
    PreviousPeriod,
    IndexPeriod { offset: Box<Expr> },
    
    // Control flow
    IfThenElse { 
        condition: Box<Expr>, 
        then_branch: Box<Expr>, 
        else_branch: Box<Expr> 
    },
    
    // Special
    SelfValue,  // Reference to the value being calculated
    Null,       // Missing value
}

/// A constraint in the model
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Constraint {
    /// Equality constraint: lhs == rhs
    Equality { 
        variable: String, 
        period: i32,
        expression: Expr 
    },
    
    /// Inequality constraint: lhs >= rhs
    GreaterOrEqual { 
        left: Expr, 
        right: Expr 
    },
    
    /// Inequality constraint: lhs <= rhs
    LessOrEqual { 
        left: Expr, 
        right: Expr 
    },
    
    /// Fixed value constraint
    Fixed { 
        variable: String, 
        period: i32, 
        value: f64 
    },
}

/// Objective function for optimization
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Objective {
    pub sense: ObjectiveSense,
    pub expression: Expr,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObjectiveSense {
    Maximize,
    Minimize,
}

/// Input data for a calculation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalculationInput {
    /// Plan configuration
    pub plan_id: String,
    pub scenario_id: String,
    pub period_kind: String,
    
    /// Whether to run optimization or just forward calculation
    pub do_optimize: bool,
    
    /// Variable definitions
    pub variables: Vec<VariableDefinition>,
    
    /// Input values per period
    pub inputs: HashMap<i32, HashMap<String, Option<f64>>>,
    
    /// Formulas for each variable
    pub formulas: HashMap<String, FormulaDefinition>,
    
    /// Optional optimization objective
    pub objective: Option<Objective>,
    
    /// Derivation expression (for aggregated calculations)
    pub derivation_expression: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariableDefinition {
    pub id: String,
    pub name: String,
    pub is_input: bool,
    pub rounding: i32,
    
    /// Variable bounds for optimization (from valueBounds in calculationModel)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_bounds: Option<ValueBounds>,
    
    /// IDs of values this variable is aggregated from (for aggregated values)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregated_from: Option<Vec<String>>,
    
    /// Satisfaction level configuration
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_satisfaction: Option<bool>,
    
    /// Offset for rolling/period-based calculations
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backward_offset: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forward_offset: Option<i32>,
}

/// Variable bounds for optimization
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValueBounds {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_bound: Option<f64>,
    
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bound: Option<f64>,
    
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equal_value: Option<f64>,
    
    /// Big-M value for reformulating min/max/if-else as MILP constraints
    #[serde(skip_serializing_if = "Option::is_none")]
    pub big_m: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormulaDefinition {
    pub raw: String,
    pub parsed: Option<Expr>,
    pub phase: i32,
    
    /// Expression configuration for special handling
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expression_config: Option<String>,
}

/// Output of a calculation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalculationOutput {
    pub status: CalculationStatus,
    pub values: HashMap<String, HashMap<i32, Option<f64>>>,
    pub objective_value: Option<f64>,
    pub diagnostics: Vec<Diagnostic>,
    pub summary: CalculationSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CalculationStatus {
    Optimal,
    Infeasible,
    Unbounded,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub diagnostic_type: DiagnosticType,
    pub variable: Option<String>,
    pub period: Option<i32>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticType {
    DivisionByZero,
    IncalculableVariable,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalculationSummary {
    pub solve_time_ms: f64,
    pub num_variables: usize,
    pub num_constraints: usize,
    pub last_calculated: u64,
}

/// Helper methods for Expr
impl Expr {
    pub fn number(value: f64) -> Self {
        Expr::Number { value }
    }
    
    pub fn variable(name: impl Into<String>) -> Self {
        Expr::Variable { name: name.into(), period: None }
    }
    
    pub fn variable_at_period(name: impl Into<String>, period: i32) -> Self {
        Expr::Variable { name: name.into(), period: Some(period) }
    }
    
    pub fn add(left: Expr, right: Expr) -> Self {
        Expr::Add { 
            left: Box::new(left), 
            right: Box::new(right) 
        }
    }
    
    pub fn div(left: Expr, right: Expr) -> Self {
        Expr::Div { 
            left: Box::new(left), 
            right: Box::new(right) 
        }
    }
    
    pub fn if_then_else(condition: Expr, then_branch: Expr, else_branch: Expr) -> Self {
        Expr::IfThenElse {
            condition: Box::new(condition),
            then_branch: Box::new(then_branch),
            else_branch: Box::new(else_branch),
        }
    }
}
