//! Main calculator module that orchestrates evaluation vs optimization
//! 
//! This is the equivalent of VMPUtil.jl - the main entry point for calculations.

use crate::ast::*;
use crate::evaluator::{EvalContext, EvalError, ForwardEvaluator};
use crate::optimizer::{MilpOptimizer, OptimizeError};
use crate::parser::parse_formula;
use std::collections::HashMap;
use std::time::Instant;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum CalculatorError {
    #[error("Evaluation error: {0}")]
    EvalError(#[from] EvalError),
    
    #[error("Optimization error: {0}")]
    OptimizeError(#[from] OptimizeError),
    
    #[error("Configuration error: {0}")]
    ConfigError(String),
    
    #[error("Parse error: {0}")]
    ParseError(String),
}

/// Main calculator that handles both simple and complex calculations
pub struct Calculator {
    /// Variable definitions
    variables: Vec<VariableDefinition>,
    
    /// Formulas for each variable (variable_id -> expression)
    formulas: HashMap<String, Expr>,
    
    /// Periods to calculate
    periods: Vec<i32>,
}

impl Calculator {
    /// Create a new calculator
    pub fn new(
        variables: Vec<VariableDefinition>,
        formulas: HashMap<String, Expr>,
        periods: Vec<i32>,
    ) -> Self {
        Self {
            variables,
            formulas,
            periods,
        }
    }
    
    /// Create from CalculationInput
    /// 
    /// This will parse raw formula strings if 'parsed' is None.
    /// This allows Java to send raw formulas without pre-parsing.
    pub fn from_input(input: &CalculationInput) -> Result<Self, CalculatorError> {
        let mut formulas = HashMap::new();
        
        for (var_id, formula_def) in &input.formulas {
            // Use parsed if available, otherwise parse the raw formula
            let expr = if let Some(parsed) = &formula_def.parsed {
                parsed.clone()
            } else if !formula_def.raw.is_empty() {
                // Parse the raw formula string
                parse_formula(&formula_def.raw)
                    .map_err(|e| CalculatorError::ParseError(format!(
                        "Failed to parse formula for {}: {} (formula: '{}')", 
                        var_id, e, formula_def.raw
                    )))?
            } else {
                continue; // Skip variables without formulas
            };
            
            formulas.insert(var_id.clone(), expr);
        }
        
        // Determine periods from inputs
        let mut periods: Vec<i32> = input.inputs.keys().cloned().collect();
        periods.sort();
        
        Ok(Self::new(input.variables.clone(), formulas, periods))
    }
    
    /// Determine if this is a simple model (forward calculation only)
    pub fn is_simple_model(&self, input: &CalculationInput) -> bool {
        // Not simple if optimization is requested
        if input.do_optimize {
            return false;
        }
        
        // Not simple if there's an objective function
        if input.objective.is_some() {
            return false;
        }
        
        // Check formulas for complex features
        for (_var, expr) in &self.formulas {
            if self.contains_complex_features(expr) {
                return false;
            }
        }
        
        true
    }
    
    /// Check if expression contains features requiring LP solver
    fn contains_complex_features(&self, expr: &Expr) -> bool {
        match expr {
            // These might require MILP (not simple LP)
            Expr::Min { args } if args.iter().any(|a| !self.is_constant_expr(a)) => true,
            Expr::Max { args } if args.iter().any(|a| !self.is_constant_expr(a)) => true,
            
            // Recursively check
            Expr::Add { left, right } |
            Expr::Sub { left, right } |
            Expr::Mul { left, right } |
            Expr::Div { left, right } => {
                self.contains_complex_features(left) || self.contains_complex_features(right)
            }
            
            Expr::IfThenElse { condition, then_branch, else_branch } => {
                self.contains_complex_features(condition) ||
                self.contains_complex_features(then_branch) ||
                self.contains_complex_features(else_branch)
            }
            
            _ => false,
        }
    }
    
    fn is_constant_expr(&self, expr: &Expr) -> bool {
        matches!(expr, Expr::Number { .. })
    }
    
    /// Run the calculation
    pub fn calculate(&self, input: &CalculationInput) -> Result<CalculationOutput, CalculatorError> {
        let start = Instant::now();
        
        let (values, diagnostics) = if self.is_simple_model(input) {
            // Use forward evaluator (fast path)
            self.calculate_forward(input)?
        } else {
            // Use LP optimizer
            self.calculate_optimize(input)?
        };
        
        let elapsed = start.elapsed();
        
        Ok(CalculationOutput {
            status: CalculationStatus::Optimal,
            values,
            objective_value: None,
            diagnostics,
            summary: CalculationSummary {
                solve_time_ms: elapsed.as_secs_f64() * 1000.0,
                num_variables: self.variables.len() * self.periods.len(),
                num_constraints: self.formulas.len() * self.periods.len(),
                last_calculated: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_millis() as u64,
            },
        })
    }
    
    /// Forward calculation (no optimization)
    fn calculate_forward(
        &self,
        input: &CalculationInput,
    ) -> Result<(HashMap<String, HashMap<i32, Option<f64>>>, Vec<Diagnostic>), CalculatorError> {
        let evaluator = ForwardEvaluator::new(self.formulas.clone())?;
        let mut ctx = EvalContext::new();
        
        // Set input values
        for (period, period_inputs) in &input.inputs {
            for (var_name, value) in period_inputs {
                if let Some(v) = value {
                    ctx.set_value(var_name, *period, *v);
                }
            }
        }
        
        // Evaluate for each period
        for period in &self.periods {
            evaluator.evaluate(&mut ctx, *period)?;
        }
        
        // Convert to output format
        let mut values: HashMap<String, HashMap<i32, Option<f64>>> = HashMap::new();
        
        for (var_name, period_values) in ctx.all_values() {
            for (period, value) in period_values {
                // Check if incalculable
                let output_value = if ctx.is_incalculable(var_name, *period) {
                    None  // Return None for incalculable values
                } else {
                    Some(*value)
                };
                
                values
                    .entry(var_name.clone())
                    .or_insert_with(HashMap::new)
                    .insert(*period, output_value);
            }
        }
        
        Ok((values, ctx.diagnostics().to_vec()))
    }
    
    /// Optimization-based calculation
    fn calculate_optimize(
        &self,
        input: &CalculationInput,
    ) -> Result<(HashMap<String, HashMap<i32, Option<f64>>>, Vec<Diagnostic>), CalculatorError> {
        let mut optimizer = MilpOptimizer::new(self.variables.clone());
        
        let results = optimizer.solve(
            &input.inputs,
            &self.formulas,
            &self.periods,
            input.objective.as_ref(),
        )?;
        
        // Convert to output format (all values are Some since LP succeeded)
        let values: HashMap<String, HashMap<i32, Option<f64>>> = results
            .into_iter()
            .map(|(var, periods)| {
                let period_values: HashMap<i32, Option<f64>> = periods
                    .into_iter()
                    .map(|(p, v)| (p, Some(v)))
                    .collect();
                (var, period_values)
            })
            .collect();
        
        Ok((values, optimizer.diagnostics().to_vec()))
    }
}

/// Helper to create CalculationOutput from results
impl CalculationOutput {
    /// Format for JSON output (matching Julia format)
    pub fn to_json_format(&self) -> HashMap<String, serde_json::Value> {
        use serde_json::json;
        
        let mut result = HashMap::new();
        
        result.insert("status".to_string(), json!(format!("{:?}", self.status)));
        
        // Values in Julia format: "variable_id[period]" -> value
        for (var_name, period_values) in &self.values {
            for (period, value) in period_values {
                let key = format!("{}[{}]", var_name, period);
                match value {
                    Some(v) => result.insert(key, json!(v)),
                    None => result.insert(key, serde_json::Value::Null),
                };
            }
        }
        
        if let Some(obj_val) = self.objective_value {
            result.insert("objective_value".to_string(), json!(obj_val));
        }
        
        result.insert("summary".to_string(), json!({
            "solve_time": self.summary.solve_time_ms,
            "lastCalculated": self.summary.last_calculated,
        }));
        
        if !self.diagnostics.is_empty() {
            let diags: Vec<_> = self.diagnostics.iter().map(|d| json!({
                "type": format!("{:?}", d.diagnostic_type),
                "variable": d.variable,
                "period": d.period,
                "message": d.message,
            })).collect();
            result.insert("model_diagnostics".to_string(), json!(diags));
        }
        
        result
    }
}        

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_full_calculation() {
        let variables = vec![
            VariableDefinition {
                id: "v1".to_string(),
                name: "Input1".to_string(),
                is_input: true,
                rounding: 4,
                value_bounds: None,
                aggregated_from: None,
                is_satisfaction: None,
                backward_offset: None,
                forward_offset: None,
            },
            VariableDefinition {
                id: "v2".to_string(),
                name: "Input2".to_string(),
                is_input: true,
                rounding: 4,
                value_bounds: None,
                aggregated_from: None,
                is_satisfaction: None,
                backward_offset: None,
                forward_offset: None,
            },
            VariableDefinition {
                id: "v3".to_string(),
                name: "Output".to_string(),
                is_input: false,
                rounding: 4,
                value_bounds: None,
                aggregated_from: None,
                is_satisfaction: None,
                backward_offset: None,
                forward_offset: None,
            },
        ];
        
        let mut formulas = HashMap::new();
        // v3 = v1 / v2
        formulas.insert("v3".to_string(), Expr::div(
            Expr::variable("v1"),
            Expr::variable("v2")
        ));
        
        let calculator = Calculator::new(variables.clone(), formulas.clone(), vec![1, 2]);
        
        // Period 1: v2 = 0 (division by zero)
        // Period 2: v2 = 2 (normal calculation)
        let mut inputs = HashMap::new();
        
        let mut p1 = HashMap::new();
        p1.insert("v1".to_string(), Some(12.0));
        p1.insert("v2".to_string(), Some(0.0));  // Division by zero!
        inputs.insert(1, p1);
        
        let mut p2 = HashMap::new();
        p2.insert("v1".to_string(), Some(12.0));
        p2.insert("v2".to_string(), Some(2.0));  // Normal
        inputs.insert(2, p2);
        
        let input = CalculationInput {
            plan_id: "test".to_string(),
            scenario_id: "test".to_string(),
            period_kind: "Monthly".to_string(),
            do_optimize: false,
            variables,
            inputs,
            formulas: formulas.into_iter().map(|(k, v)| {
                (k, FormulaDefinition {
                    raw: "".to_string(),
                    parsed: Some(v),
                    phase: 1,
                    expression_config: None,
                })
            }).collect(),
            objective: None,
            derivation_expression: None,
        };
        
        let result = calculator.calculate(&input).unwrap();
        
        // Period 1: v3 should be None (incalculable)
        assert_eq!(
            result.values.get("v3").and_then(|m| m.get(&1)),
            Some(&None)
        );
        
        // Period 2: v3 should be 6.0
        assert_eq!(
            result.values.get("v3").and_then(|m| m.get(&2)),
            Some(&Some(6.0))
        );
        
        // Should have a diagnostic for period 1 (marked as incalculable due to division by zero)
        assert!(result.diagnostics.iter().any(|d| 
            matches!(d.diagnostic_type, DiagnosticType::IncalculableVariable) &&
            d.period == Some(1)
        ));
    }
}
