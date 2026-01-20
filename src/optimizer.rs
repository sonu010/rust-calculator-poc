//! Optimization solver using HiGHS (industrial-strength MILP solver)
//! 
//! This handles the "complex" case where optimization is needed -
//! minimize or maximize an objective subject to constraints.
//! 
//! HiGHS supports:
//! - Linear Programming (LP)
//! - Mixed-Integer Linear Programming (MILP)
//! - Variable bounds (min/max)
//! - Binary/Integer variables for min/max reformulation

use crate::ast::*;
use std::collections::HashMap;
use thiserror::Error;
use highs::{HighsModelStatus, RowProblem, Sense, Col};

#[derive(Error, Debug)]
pub enum OptimizeError {
    #[error("Solver error: {0}")]
    SolverError(String),
    
    #[error("Infeasible model: constraints cannot be satisfied")]
    Infeasible,
    
    #[error("Unbounded model: objective can be improved infinitely")]
    Unbounded,
    
    #[error("Division by zero in constraint")]
    DivisionByZero,
    
    #[error("Nonlinear expression not supported in LP: {0}")]
    NonlinearNotSupported(String),
    
    #[error("Variable not found: {0}")]
    VariableNotFound(String),
    
    #[error("Solver not available: {0}")]
    SolverNotAvailable(String),
}

/// Optimization-based calculator using HiGHS MILP solver
pub struct MilpOptimizer {
    /// Variable definitions with bounds
    variables: HashMap<String, VariableDefinition>,
    
    /// Diagnostics collected during solving
    diagnostics: Vec<Diagnostic>,
    
    /// Default Big-M value for reformulating min/max/if-else
    #[allow(dead_code)]
    big_m: f64,
}

impl MilpOptimizer {
    pub fn new(variables: Vec<VariableDefinition>) -> Self {
        let var_map: HashMap<_, _> = variables.iter()
            .map(|v| (v.id.clone(), v.clone()))
            .collect();
        
        Self {
            variables: var_map,
            diagnostics: Vec::new(),
            big_m: 1e8, // Default Big-M value
        }
    }
    
    /// Solve an optimization problem using HiGHS
    pub fn solve(
        &mut self,
        inputs: &HashMap<i32, HashMap<String, Option<f64>>>,
        formulas: &HashMap<String, Expr>,
        periods: &[i32],
        objective: Option<&Objective>,
    ) -> Result<HashMap<String, HashMap<i32, f64>>, OptimizeError> {
        
        // Create a map for fixed values (inputs)
        let mut fixed_vars: HashMap<(String, i32), f64> = HashMap::new();
        
        // Collect all fixed inputs
        for period in periods {
            if let Some(period_inputs) = inputs.get(period) {
                for (var_name, value) in period_inputs {
                    if let Some(val) = value {
                        fixed_vars.insert((var_name.clone(), *period), *val);
                    }
                }
            }
        }
        
        // Create HiGHS problem
        let mut pb = RowProblem::new();
        
        // Map of (variable_name, period) -> column (Col type)
        let mut col_indices: HashMap<(String, i32), Col> = HashMap::new();
        
        // Map of (variable_name, period) -> column index (usize for result extraction)
        let mut col_order: HashMap<(String, i32), usize> = HashMap::new();
        let mut next_col_idx: usize = 0;
        
        // Determine objective sense
        let sense = match objective.map(|o| o.sense).unwrap_or(ObjectiveSense::Minimize) {
            ObjectiveSense::Maximize => Sense::Maximise,
            ObjectiveSense::Minimize => Sense::Minimise,
        };
        
        // Create variables for each (variable, period) pair that's not fixed
        for period in periods {
            for (var_name, var_def) in &self.variables {
                // Skip if this is a fixed input
                if fixed_vars.contains_key(&(var_name.clone(), *period)) {
                    continue;
                }
                
                // Get bounds from variable definition
                let (lower, upper) = self.get_variable_bounds(var_def);
                
                // Get objective coefficient (0 unless in objective)
                let obj_coeff = if let Some(obj) = objective {
                    self.get_objective_coefficient(&obj.expression, var_name, *period, &fixed_vars)
                } else {
                    0.0
                };
                
                // Add column to problem
                let col = pb.add_column(obj_coeff, lower..upper);
                col_indices.insert((var_name.clone(), *period), col);
                col_order.insert((var_name.clone(), *period), next_col_idx);
                next_col_idx += 1;
            }
        }
        
        // Build equality constraints from formulas
        // For each formula: target_var = expr
        // Which becomes: target_var - expr_terms = constant
        for period in periods {
            for (target_var, expr) in formulas {
                // Skip if target is fixed
                if fixed_vars.contains_key(&(target_var.clone(), *period)) {
                    continue;
                }
                
                // Get the target column
                let target_col = match col_indices.get(&(target_var.clone(), *period)) {
                    Some(c) => *c,
                    None => continue,
                };
                
                // Build LP terms for the RHS expression
                match self.build_lp_terms(expr, &col_indices, &fixed_vars, *period) {
                    Ok((terms, constant)) => {
                        // Constraint: target - sum(terms) = constant
                        // So: -constant <= target - sum(terms) <= -constant (equality)
                        let rhs = constant;
                        
                        // Build constraint row: target_col has coeff 1, expr terms have negative coeffs
                        let mut row_terms: Vec<(highs::Col, f64)> = vec![(target_col, 1.0)];
                        for (col, coeff) in terms {
                            row_terms.push((col, -coeff));
                        }
                        
                        pb.add_row(rhs..=rhs, row_terms);
                    }
                    Err(OptimizeError::DivisionByZero) => {
                        self.diagnostics.push(Diagnostic {
                            diagnostic_type: DiagnosticType::DivisionByZero,
                            variable: Some(target_var.clone()),
                            period: Some(*period),
                            message: "Division by zero in formula".to_string(),
                        });
                        // Fix to 0: target = 0
                        pb.add_row(0.0..=0.0, [(target_col, 1.0)]);
                    }
                    Err(e) => {
                        self.diagnostics.push(Diagnostic {
                            diagnostic_type: DiagnosticType::Warning,
                            variable: Some(target_var.clone()),
                            period: Some(*period),
                            message: format!("Cannot optimize: {}", e),
                        });
                    }
                }
            }
        }
        
        // Add equality constraints from value_bounds
        for period in periods {
            for (var_name, var_def) in &self.variables {
                if let Some(bounds) = &var_def.value_bounds {
                    if let Some(eq_val) = bounds.equal_value {
                        if let Some(col) = col_indices.get(&(var_name.clone(), *period)) {
                            pb.add_row(eq_val..=eq_val, [(*col, 1.0)]);
                        }
                    }
                }
            }
        }
        
        // Solve the problem - note: optimise().solve() returns SolvedModel
        let solved = pb.optimise(sense).solve();
        
        // Check solution status
        let status = solved.status();
        match status {
            HighsModelStatus::Optimal | HighsModelStatus::ModelEmpty => {
                // OK - continue to extract solution
            }
            HighsModelStatus::Infeasible => {
                return Err(OptimizeError::Infeasible);
            }
            HighsModelStatus::Unbounded | HighsModelStatus::UnboundedOrInfeasible => {
                return Err(OptimizeError::Unbounded);
            }
            _ => {
                return Err(OptimizeError::SolverError(format!("HiGHS status: {:?}", status)));
            }
        }
        
        // Get solution values
        let solution = solved.get_solution();
        let col_values = solution.columns();
        
        // Extract results
        let mut results: HashMap<String, HashMap<i32, f64>> = HashMap::new();
        
        // Add fixed values
        for ((var_name, period), value) in &fixed_vars {
            results
                .entry(var_name.clone())
                .or_insert_with(HashMap::new)
                .insert(*period, *value);
        }
        
        // Add solved values - use col_order to map back to indices
        for ((var_name, period), col_idx) in &col_order {
            let value = col_values[*col_idx];
            results
                .entry(var_name.clone())
                .or_insert_with(HashMap::new)
                .insert(*period, value);
        }
        
        Ok(results)
    }
    
    /// Get variable bounds from definition
    fn get_variable_bounds(&self, var_def: &VariableDefinition) -> (f64, f64) {
        let mut lower = f64::NEG_INFINITY;
        let mut upper = f64::INFINITY;
        
        if let Some(bounds) = &var_def.value_bounds {
            if let Some(min) = bounds.min_bound {
                lower = min;
            }
            if let Some(max) = bounds.max_bound {
                upper = max;
            }
            // Equal value takes precedence
            if let Some(eq) = bounds.equal_value {
                lower = eq;
                upper = eq;
            }
        }
        
        (lower, upper)
    }
    
    /// Get objective coefficient for a variable
    fn get_objective_coefficient(&self, expr: &Expr, var_name: &str, period: i32, fixed_vars: &HashMap<(String, i32), f64>) -> f64 {
        // Simple linear coefficient extraction for objective
        match expr {
            Expr::Variable { name, period: var_period } => {
                let p = var_period.unwrap_or(period);
                if name == var_name && p == period {
                    1.0
                } else {
                    0.0
                }
            }
            Expr::Mul { left, right } => {
                // Check if one side is constant
                if let Expr::Number { value } = left.as_ref() {
                    *value * self.get_objective_coefficient(right, var_name, period, fixed_vars)
                } else if let Expr::Number { value } = right.as_ref() {
                    *value * self.get_objective_coefficient(left, var_name, period, fixed_vars)
                } else {
                    0.0
                }
            }
            Expr::Add { left, right } => {
                self.get_objective_coefficient(left, var_name, period, fixed_vars) +
                self.get_objective_coefficient(right, var_name, period, fixed_vars)
            }
            Expr::Sub { left, right } => {
                self.get_objective_coefficient(left, var_name, period, fixed_vars) -
                self.get_objective_coefficient(right, var_name, period, fixed_vars)
            }
            Expr::Neg { operand } => {
                -self.get_objective_coefficient(operand, var_name, period, fixed_vars)
            }
            _ => 0.0,
        }
    }
    
    /// Build LP terms from AST expression
    /// Returns (terms: Vec<(Col, coefficient)>, constant: f64)
    fn build_lp_terms(
        &self,
        expr: &Expr,
        col_indices: &HashMap<(String, i32), highs::Col>,
        fixed_vars: &HashMap<(String, i32), f64>,
        period: i32,
    ) -> Result<(Vec<(highs::Col, f64)>, f64), OptimizeError> {
        match expr {
            Expr::Number { value } => Ok((vec![], *value)),
            
            Expr::Variable { name, period: var_period } => {
                let p = var_period.unwrap_or(period);
                
                // Check if fixed
                if let Some(value) = fixed_vars.get(&(name.clone(), p)) {
                    return Ok((vec![], *value));
                }
                
                // Get column
                match col_indices.get(&(name.clone(), p)) {
                    Some(col) => Ok((vec![(*col, 1.0)], 0.0)),
                    None => {
                        // Variable not found - default to 0
                        Ok((vec![], 0.0))
                    }
                }
            }
            
            Expr::Add { left, right } => {
                let (mut terms_l, const_l) = self.build_lp_terms(left, col_indices, fixed_vars, period)?;
                let (terms_r, const_r) = self.build_lp_terms(right, col_indices, fixed_vars, period)?;
                terms_l.extend(terms_r);
                Ok((terms_l, const_l + const_r))
            }
            
            Expr::Sub { left, right } => {
                let (mut terms_l, const_l) = self.build_lp_terms(left, col_indices, fixed_vars, period)?;
                let (terms_r, const_r) = self.build_lp_terms(right, col_indices, fixed_vars, period)?;
                // Negate right side
                for (col, coeff) in terms_r {
                    terms_l.push((col, -coeff));
                }
                Ok((terms_l, const_l - const_r))
            }
            
            Expr::Mul { left, right } => {
                // LP only supports linear expressions - one side must be constant
                if self.is_constant(left, fixed_vars, period) {
                    let c = self.eval_constant(left, fixed_vars, period)?;
                    let (terms, const_r) = self.build_lp_terms(right, col_indices, fixed_vars, period)?;
                    let scaled_terms: Vec<_> = terms.into_iter().map(|(col, coef)| (col, coef * c)).collect();
                    Ok((scaled_terms, const_r * c))
                } else if self.is_constant(right, fixed_vars, period) {
                    let c = self.eval_constant(right, fixed_vars, period)?;
                    let (terms, const_l) = self.build_lp_terms(left, col_indices, fixed_vars, period)?;
                    let scaled_terms: Vec<_> = terms.into_iter().map(|(col, coef)| (col, coef * c)).collect();
                    Ok((scaled_terms, const_l * c))
                } else {
                    Err(OptimizeError::NonlinearNotSupported(
                        "Multiplication of two variables not supported in LP".to_string()
                    ))
                }
            }
            
            Expr::Div { left, right } => {
                // Division by constant is OK
                if self.is_constant(right, fixed_vars, period) {
                    let c = self.eval_constant(right, fixed_vars, period)?;
                    if c == 0.0 {
                        return Err(OptimizeError::DivisionByZero);
                    }
                    let (terms, const_l) = self.build_lp_terms(left, col_indices, fixed_vars, period)?;
                    let scaled_terms: Vec<_> = terms.into_iter().map(|(col, coef)| (col, coef / c)).collect();
                    Ok((scaled_terms, const_l / c))
                } else {
                    Err(OptimizeError::NonlinearNotSupported(
                        "Division by variable not supported in LP".to_string()
                    ))
                }
            }
            
            Expr::Neg { operand } => {
                let (terms, constant) = self.build_lp_terms(operand, col_indices, fixed_vars, period)?;
                let negated_terms: Vec<_> = terms.into_iter().map(|(col, coef)| (col, -coef)).collect();
                Ok((negated_terms, -constant))
            }
            
            Expr::Sum { args } => {
                let mut all_terms = vec![];
                let mut total_const = 0.0;
                for arg in args {
                    let (terms, c) = self.build_lp_terms(arg, col_indices, fixed_vars, period)?;
                    all_terms.extend(terms);
                    total_const += c;
                }
                Ok((all_terms, total_const))
            }
            
            // For min/max/if-else, use forward evaluator instead
            Expr::Min { .. } |
            Expr::Max { .. } |
            Expr::IfThenElse { .. } => {
                Err(OptimizeError::NonlinearNotSupported(
                    "min/max/if-else: use forward evaluator for these".to_string()
                ))
            }
            
            _ => Err(OptimizeError::NonlinearNotSupported(
                format!("Expression type not supported in LP: {:?}", expr)
            )),
        }
    }
    
    /// Check if an expression is a constant
    fn is_constant(&self, expr: &Expr, fixed_vars: &HashMap<(String, i32), f64>, period: i32) -> bool {
        match expr {
            Expr::Number { .. } => true,
            Expr::Variable { name, period: var_period } => {
                let p = var_period.unwrap_or(period);
                fixed_vars.contains_key(&(name.clone(), p))
            }
            Expr::Add { left, right } |
            Expr::Sub { left, right } |
            Expr::Mul { left, right } |
            Expr::Div { left, right } => {
                self.is_constant(left, fixed_vars, period) && 
                self.is_constant(right, fixed_vars, period)
            }
            Expr::Neg { operand } => self.is_constant(operand, fixed_vars, period),
            _ => false,
        }
    }
    
    /// Evaluate a constant expression
    fn eval_constant(&self, expr: &Expr, fixed_vars: &HashMap<(String, i32), f64>, period: i32) -> Result<f64, OptimizeError> {
        match expr {
            Expr::Number { value } => Ok(*value),
            Expr::Variable { name, period: var_period } => {
                let p = var_period.unwrap_or(period);
                fixed_vars.get(&(name.clone(), p))
                    .copied()
                    .ok_or_else(|| OptimizeError::VariableNotFound(name.clone()))
            }
            Expr::Add { left, right } => {
                Ok(self.eval_constant(left, fixed_vars, period)? + 
                   self.eval_constant(right, fixed_vars, period)?)
            }
            Expr::Sub { left, right } => {
                Ok(self.eval_constant(left, fixed_vars, period)? - 
                   self.eval_constant(right, fixed_vars, period)?)
            }
            Expr::Mul { left, right } => {
                Ok(self.eval_constant(left, fixed_vars, period)? * 
                   self.eval_constant(right, fixed_vars, period)?)
            }
            Expr::Div { left, right } => {
                let r = self.eval_constant(right, fixed_vars, period)?;
                if r == 0.0 {
                    return Err(OptimizeError::DivisionByZero);
                }
                Ok(self.eval_constant(left, fixed_vars, period)? / r)
            }
            Expr::Neg { operand } => {
                Ok(-self.eval_constant(operand, fixed_vars, period)?)
            }
            _ => Err(OptimizeError::NonlinearNotSupported(
                "Cannot evaluate as constant".to_string()
            )),
        }
    }
    
    /// Get collected diagnostics
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_simple_optimization() {
        let variables = vec![
            VariableDefinition {
                id: "v1".to_string(),
                name: "Input".to_string(),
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
        
        let mut optimizer = MilpOptimizer::new(variables);
        
        // v2 = v1 + 10
        let mut formulas = HashMap::new();
        formulas.insert("v2".to_string(), Expr::add(
            Expr::variable("v1"),
            Expr::number(10.0)
        ));
        
        // Fix v1 = 12
        let mut inputs = HashMap::new();
        let mut period1_inputs = HashMap::new();
        period1_inputs.insert("v1".to_string(), Some(12.0));
        inputs.insert(1, period1_inputs);
        
        let results = optimizer.solve(&inputs, &formulas, &[1], None).unwrap();
        
        assert_eq!(results.get("v1").and_then(|m| m.get(&1)), Some(&12.0));
        assert_eq!(results.get("v2").and_then(|m| m.get(&1)), Some(&22.0));
    }
    
    #[test]
    fn test_with_bounds() {
        let variables = vec![
            VariableDefinition {
                id: "x".to_string(),
                name: "Variable".to_string(),
                is_input: false,
                rounding: 4,
                value_bounds: Some(ValueBounds {
                    min_bound: Some(0.0),
                    max_bound: Some(100.0),
                    equal_value: None,
                    big_m: None,
                }),
                aggregated_from: None,
                is_satisfaction: None,
                backward_offset: None,
                forward_offset: None,
            },
        ];
        
        let mut optimizer = MilpOptimizer::new(variables);
        
        // Maximize x
        let objective = Objective {
            sense: ObjectiveSense::Maximize,
            expression: Expr::variable("x"),
        };
        
        let inputs = HashMap::new();
        let formulas = HashMap::new();
        
        let results = optimizer.solve(&inputs, &formulas, &[1], Some(&objective)).unwrap();
        
        // x should be at its upper bound (100)
        let x_value = results.get("x").and_then(|m| m.get(&1)).unwrap();
        assert!((x_value - 100.0).abs() < 0.001);
    }
}
