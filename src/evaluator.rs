//! Simple forward evaluator for expressions
//! 
//! This handles the "simple" case where no optimization is needed -
//! just forward calculation of formulas.

use crate::ast::*;
use std::collections::HashMap;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum EvalError {
    #[error("Division by zero in expression")]
    DivisionByZero,
    
    #[error("Variable not found: {0}")]
    VariableNotFound(String),
    
    #[error("Invalid operation: {0}")]
    InvalidOperation(String),
    
    #[error("Circular dependency detected")]
    CircularDependency,
}

/// Evaluation context containing variable values
pub struct EvalContext {
    /// Variable values: variable_name -> period -> value
    values: HashMap<String, HashMap<i32, f64>>,
    
    /// Current period being evaluated
    current_period: i32,
    
    /// Variables that are being evaluated (for cycle detection)
    /// Reserved for future circular dependency detection at runtime
    #[allow(dead_code)]
    evaluating: Vec<(String, i32)>,
    
    /// Diagnostics collected during evaluation
    diagnostics: Vec<Diagnostic>,
    
    /// Incalculable variables (due to division by zero or dependencies)
    incalculable: HashMap<String, HashMap<i32, bool>>,
}

impl EvalContext {
    pub fn new() -> Self {
        Self {
            values: HashMap::new(),
            current_period: 1,
            evaluating: Vec::new(),
            diagnostics: Vec::new(),
            incalculable: HashMap::new(),
        }
    }
    
    /// Set a fixed input value
    pub fn set_value(&mut self, variable: &str, period: i32, value: f64) {
        self.values
            .entry(variable.to_string())
            .or_insert_with(HashMap::new)
            .insert(period, value);
    }
    
    /// Get a value (returns 0.0 if not set, like current Julia behavior)
    pub fn get_value(&self, variable: &str, period: i32) -> Option<f64> {
        self.values
            .get(variable)
            .and_then(|periods| periods.get(&period))
            .copied()
    }
    
    /// Check if a variable is marked as incalculable
    pub fn is_incalculable(&self, variable: &str, period: i32) -> bool {
        self.incalculable
            .get(variable)
            .and_then(|periods| periods.get(&period))
            .copied()
            .unwrap_or(false)
    }
    
    /// Mark a variable as incalculable
    pub fn mark_incalculable(&mut self, variable: &str, period: i32, reason: &str) {
        self.incalculable
            .entry(variable.to_string())
            .or_insert_with(HashMap::new)
            .insert(period, true);
        
        self.diagnostics.push(Diagnostic {
            diagnostic_type: DiagnosticType::IncalculableVariable,
            variable: Some(variable.to_string()),
            period: Some(period),
            message: reason.to_string(),
        });
    }
    
    /// Set current period for evaluation
    pub fn set_current_period(&mut self, period: i32) {
        self.current_period = period;
    }
    
    /// Get all diagnostics
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
    
    /// Get all values
    pub fn all_values(&self) -> &HashMap<String, HashMap<i32, f64>> {
        &self.values
    }
}

/// Evaluator for forward calculations (no optimization)
pub struct ForwardEvaluator {
    /// Formulas for each variable
    formulas: HashMap<String, Expr>,
    
    /// Dependency graph (variable -> dependencies)
    dependencies: HashMap<String, Vec<String>>,
    
    /// Topologically sorted evaluation order
    eval_order: Vec<String>,
}

impl ForwardEvaluator {
    pub fn new(formulas: HashMap<String, Expr>) -> Result<Self, EvalError> {
        let dependencies = Self::build_dependency_graph(&formulas);
        let eval_order = Self::topological_sort(&formulas, &dependencies)?;
        
        Ok(Self {
            formulas,
            dependencies,
            eval_order,
        })
    }
    
    /// Build dependency graph from formulas
    fn build_dependency_graph(formulas: &HashMap<String, Expr>) -> HashMap<String, Vec<String>> {
        let mut deps = HashMap::new();
        
        for (var, expr) in formulas {
            deps.insert(var.clone(), Self::extract_dependencies(expr));
        }
        
        deps
    }
    
    /// Extract all variable references from an expression
    fn extract_dependencies(expr: &Expr) -> Vec<String> {
        let mut deps = Vec::new();
        Self::extract_deps_recursive(expr, &mut deps);
        deps.sort();
        deps.dedup();
        deps
    }
    
    fn extract_deps_recursive(expr: &Expr, deps: &mut Vec<String>) {
        match expr {
            Expr::Variable { name, .. } => {
                deps.push(name.clone());
            }
            Expr::Add { left, right } |
            Expr::Sub { left, right } |
            Expr::Mul { left, right } |
            Expr::Div { left, right } |
            Expr::Mod { left, right } |
            Expr::Pow { base: left, exponent: right } |
            Expr::Eq { left, right } |
            Expr::Ne { left, right } |
            Expr::Lt { left, right } |
            Expr::Le { left, right } |
            Expr::Gt { left, right } |
            Expr::Ge { left, right } => {
                Self::extract_deps_recursive(left, deps);
                Self::extract_deps_recursive(right, deps);
            }
            Expr::Neg { operand } |
            Expr::Not { operand } |
            Expr::Floor { arg: operand } |
            Expr::Ceil { arg: operand } |
            Expr::Abs { arg: operand } |
            Expr::Sqrt { arg: operand } |
            Expr::Exp { arg: operand } |
            Expr::Ln { arg: operand } => {
                Self::extract_deps_recursive(operand, deps);
            }
            Expr::Log { arg, base } => {
                Self::extract_deps_recursive(arg, deps);
                if let Some(b) = base {
                    Self::extract_deps_recursive(b, deps);
                }
            }
            Expr::Round { arg, .. } => {
                Self::extract_deps_recursive(arg, deps);
            }
            Expr::IndexPeriod { offset } => {
                Self::extract_deps_recursive(offset, deps);
            }
            Expr::Min { args } |
            Expr::Max { args } |
            Expr::Sum { args } |
            Expr::Avg { args } => {
                for arg in args {
                    Self::extract_deps_recursive(arg, deps);
                }
            }
            Expr::IfThenElse { condition, then_branch, else_branch } => {
                Self::extract_deps_recursive(condition, deps);
                Self::extract_deps_recursive(then_branch, deps);
                Self::extract_deps_recursive(else_branch, deps);
            }
            // Period aggregation expressions - add variable dependency
            Expr::PeriodSumExpr { variable, from_expr, to_expr } |
            Expr::PeriodMinExpr { variable, from_expr, to_expr } |
            Expr::PeriodMaxExpr { variable, from_expr, to_expr } |
            Expr::PeriodAvgExpr { variable, from_expr, to_expr } => {
                deps.push(variable.clone());
                Self::extract_deps_recursive(from_expr, deps);
                Self::extract_deps_recursive(to_expr, deps);
            }
            // Variable at specific period: v1.period(n)
            Expr::VariableAtPeriod { variable, period_expr } => {
                deps.push(variable.clone());
                Self::extract_deps_recursive(period_expr, deps);
            }
            Expr::PeriodMin { variable, .. } |
            Expr::PeriodMax { variable, .. } |
            Expr::PeriodSum { variable, .. } |
            Expr::PeriodAvg { variable, .. } => {
                deps.push(variable.clone());
            }
            Expr::Number { .. } |
            Expr::SelfValue |
            Expr::Null |
            Expr::CurrentPeriod |
            Expr::FirstPeriod |
            Expr::LastPeriod |
            Expr::PreviousPeriod => {}
        }
    }
    
    /// Topological sort of variables based on dependencies
    fn topological_sort(
        formulas: &HashMap<String, Expr>,
        dependencies: &HashMap<String, Vec<String>>,
    ) -> Result<Vec<String>, EvalError> {
        let mut result = Vec::new();
        let mut visited = HashMap::new();
        let mut in_progress = HashMap::new();
        
        for var in formulas.keys() {
            if !visited.contains_key(var) {
                Self::dfs_visit(var, dependencies, formulas, &mut visited, &mut in_progress, &mut result)?;
            }
        }
        
        Ok(result)
    }
    
    fn dfs_visit(
        var: &str,
        dependencies: &HashMap<String, Vec<String>>,
        formulas: &HashMap<String, Expr>,
        visited: &mut HashMap<String, bool>,
        in_progress: &mut HashMap<String, bool>,
        result: &mut Vec<String>,
    ) -> Result<(), EvalError> {
        if in_progress.get(var).copied().unwrap_or(false) {
            return Err(EvalError::CircularDependency);
        }
        
        if visited.get(var).copied().unwrap_or(false) {
            return Ok(());
        }
        
        in_progress.insert(var.to_string(), true);
        
        if let Some(deps) = dependencies.get(var) {
            for dep in deps {
                // Only visit if it has a formula (not an input)
                if formulas.contains_key(dep) {
                    Self::dfs_visit(dep, dependencies, formulas, visited, in_progress, result)?;
                }
            }
        }
        
        in_progress.insert(var.to_string(), false);
        visited.insert(var.to_string(), true);
        result.push(var.to_string());
        
        Ok(())
    }
    
    /// Evaluate all formulas for a given period
    pub fn evaluate(&self, ctx: &mut EvalContext, period: i32) -> Result<(), EvalError> {
        ctx.set_current_period(period);
        
        for var in &self.eval_order {
            if let Some(expr) = self.formulas.get(var) {
                // Check if any dependency is incalculable
                let deps = self.dependencies.get(var).cloned().unwrap_or_default();
                let has_incalculable_dep = deps.iter().any(|d| ctx.is_incalculable(d, period));
                
                if has_incalculable_dep {
                    ctx.mark_incalculable(var, period, "Depends on incalculable variable");
                    ctx.set_value(var, period, 0.0); // Set to 0 internally
                    continue;
                }
                
                // Evaluate the expression
                match self.evaluate_expr(expr, ctx, period) {
                    Ok(value) => {
                        ctx.set_value(var, period, value);
                    }
                    Err(EvalError::DivisionByZero) => {
                        ctx.mark_incalculable(var, period, "Division by zero");
                        ctx.set_value(var, period, 0.0);
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        
        Ok(())
    }
    
    /// Evaluate a single expression
    fn evaluate_expr(&self, expr: &Expr, ctx: &EvalContext, period: i32) -> Result<f64, EvalError> {
        match expr {
            Expr::Number { value } => Ok(*value),
            
            Expr::Variable { name, period: var_period } => {
                let p = var_period.unwrap_or(period);
                // Return 0.0 if not found (matching Julia behavior)
                Ok(ctx.get_value(name, p).unwrap_or(0.0))
            }
            
            Expr::Add { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(l + r)
            }
            
            Expr::Sub { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(l - r)
            }
            
            Expr::Mul { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(l * r)
            }
            
            Expr::Div { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                if r == 0.0 {
                    Err(EvalError::DivisionByZero)
                } else {
                    Ok(l / r)
                }
            }
            
            Expr::Pow { base, exponent } => {
                let b = self.evaluate_expr(base, ctx, period)?;
                let e = self.evaluate_expr(exponent, ctx, period)?;
                Ok(b.powf(e))
            }
            
            Expr::Neg { operand } => {
                let v = self.evaluate_expr(operand, ctx, period)?;
                Ok(-v)
            }
            
            Expr::Min { args } => {
                let values: Result<Vec<f64>, _> = args.iter()
                    .map(|a| self.evaluate_expr(a, ctx, period))
                    .collect();
                Ok(values?.iter().cloned().fold(f64::INFINITY, f64::min))
            }
            
            Expr::Max { args } => {
                let values: Result<Vec<f64>, _> = args.iter()
                    .map(|a| self.evaluate_expr(a, ctx, period))
                    .collect();
                Ok(values?.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
            }
            
            Expr::Floor { arg } => {
                let v = self.evaluate_expr(arg, ctx, period)?;
                Ok(v.floor())
            }
            
            Expr::Ceil { arg } => {
                let v = self.evaluate_expr(arg, ctx, period)?;
                Ok(v.ceil())
            }
            
            Expr::Round { arg, digits } => {
                let v = self.evaluate_expr(arg, ctx, period)?;
                let d = digits.unwrap_or(0);
                let factor = 10f64.powi(d);
                Ok((v * factor).round() / factor)
            }
            
            Expr::Abs { arg } => {
                let v = self.evaluate_expr(arg, ctx, period)?;
                Ok(v.abs())
            }
            
            Expr::Sum { args } => {
                let values: Result<Vec<f64>, _> = args.iter()
                    .map(|a| self.evaluate_expr(a, ctx, period))
                    .collect();
                Ok(values?.iter().sum())
            }
            
            Expr::Avg { args } => {
                let values: Result<Vec<f64>, _> = args.iter()
                    .map(|a| self.evaluate_expr(a, ctx, period))
                    .collect();
                let v = values?;
                if v.is_empty() {
                    Ok(0.0)
                } else {
                    Ok(v.iter().sum::<f64>() / v.len() as f64)
                }
            }
            
            // Comparison operators (return 1.0 for true, 0.0 for false)
            Expr::Eq { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(if (l - r).abs() < 1e-9 { 1.0 } else { 0.0 })
            }
            
            Expr::Gt { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(if l > r { 1.0 } else { 0.0 })
            }
            
            Expr::Ge { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(if l >= r { 1.0 } else { 0.0 })
            }
            
            Expr::Lt { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(if l < r { 1.0 } else { 0.0 })
            }
            
            Expr::Le { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(if l <= r { 1.0 } else { 0.0 })
            }
            
            Expr::Ne { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                Ok(if (l - r).abs() >= 1e-9 { 1.0 } else { 0.0 })
            }
            
            Expr::Not { operand } => {
                let v = self.evaluate_expr(operand, ctx, period)?;
                Ok(if v == 0.0 { 1.0 } else { 0.0 })
            }
            
            Expr::Mod { left, right } => {
                let l = self.evaluate_expr(left, ctx, period)?;
                let r = self.evaluate_expr(right, ctx, period)?;
                if r == 0.0 {
                    Err(EvalError::DivisionByZero)
                } else {
                    Ok(l % r)
                }
            }
            
            Expr::Sqrt { arg } => {
                let v = self.evaluate_expr(arg, ctx, period)?;
                Ok(v.sqrt())
            }
            
            Expr::Exp { arg } => {
                let v = self.evaluate_expr(arg, ctx, period)?;
                Ok(v.exp())
            }
            
            Expr::Ln { arg } => {
                let v = self.evaluate_expr(arg, ctx, period)?;
                if v <= 0.0 {
                    Err(EvalError::InvalidOperation("ln of non-positive number".to_string()))
                } else {
                    Ok(v.ln())
                }
            }
            
            Expr::Log { arg, base } => {
                let v = self.evaluate_expr(arg, ctx, period)?;
                if v <= 0.0 {
                    return Err(EvalError::InvalidOperation("log of non-positive number".to_string()));
                }
                match base {
                    Some(b) => {
                        let base_val = self.evaluate_expr(b, ctx, period)?;
                        if base_val <= 0.0 || base_val == 1.0 {
                            Err(EvalError::InvalidOperation("invalid log base".to_string()))
                        } else {
                            Ok(v.log(base_val))
                        }
                    }
                    None => Ok(v.ln()),
                }
            }
            
            Expr::IfThenElse { condition, then_branch, else_branch } => {
                let cond = self.evaluate_expr(condition, ctx, period)?;
                if cond != 0.0 {
                    self.evaluate_expr(then_branch, ctx, period)
                } else {
                    self.evaluate_expr(else_branch, ctx, period)
                }
            }
            
            // Period utility functions
            Expr::CurrentPeriod => Ok(period as f64),
            Expr::FirstPeriod => Ok(1.0), // Default to 1, can be overridden by context
            Expr::LastPeriod => Ok(period as f64), // Default to current, should be from context
            Expr::PreviousPeriod => Ok((period - 1).max(1) as f64),
            Expr::IndexPeriod { offset } => {
                let off = self.evaluate_expr(offset, ctx, period)?;
                Ok((period - off as i32).max(1) as f64)
            }
            
            Expr::PeriodMin { variable, from_period, to_period } => {
                let mut min_val = f64::INFINITY;
                for p in *from_period..=*to_period {
                    if let Some(v) = ctx.get_value(variable, p) {
                        min_val = min_val.min(v);
                    }
                }
                Ok(if min_val.is_infinite() { 0.0 } else { min_val })
            }
            
            Expr::PeriodMax { variable, from_period, to_period } => {
                let mut max_val = f64::NEG_INFINITY;
                for p in *from_period..=*to_period {
                    if let Some(v) = ctx.get_value(variable, p) {
                        max_val = max_val.max(v);
                    }
                }
                Ok(if max_val.is_infinite() { 0.0 } else { max_val })
            }
            
            Expr::PeriodSum { variable, from_period, to_period } => {
                let mut sum = 0.0;
                for p in *from_period..=*to_period {
                    if let Some(v) = ctx.get_value(variable, p) {
                        sum += v;
                    }
                }
                Ok(sum)
            }
            
            Expr::PeriodAvg { variable, from_period, to_period } => {
                let mut sum = 0.0;
                let mut count = 0;
                for p in *from_period..=*to_period {
                    if let Some(v) = ctx.get_value(variable, p) {
                        sum += v;
                        count += 1;
                    }
                }
                Ok(if count > 0 { sum / count as f64 } else { 0.0 })
            }
            
            // Dynamic period aggregations (from method call syntax like v.pSum(from, to))
            Expr::PeriodSumExpr { variable, from_expr, to_expr } => {
                let from = self.evaluate_expr(from_expr, ctx, period)? as i32;
                let to = self.evaluate_expr(to_expr, ctx, period)? as i32;
                let mut sum = 0.0;
                for p in from..=to {
                    if let Some(v) = ctx.get_value(variable, p) {
                        sum += v;
                    }
                }
                Ok(sum)
            }
            
            Expr::PeriodMinExpr { variable, from_expr, to_expr } => {
                let from = self.evaluate_expr(from_expr, ctx, period)? as i32;
                let to = self.evaluate_expr(to_expr, ctx, period)? as i32;
                let mut min_val = f64::INFINITY;
                for p in from..=to {
                    if let Some(v) = ctx.get_value(variable, p) {
                        min_val = min_val.min(v);
                    }
                }
                Ok(if min_val.is_infinite() { 0.0 } else { min_val })
            }
            
            Expr::PeriodMaxExpr { variable, from_expr, to_expr } => {
                let from = self.evaluate_expr(from_expr, ctx, period)? as i32;
                let to = self.evaluate_expr(to_expr, ctx, period)? as i32;
                let mut max_val = f64::NEG_INFINITY;
                for p in from..=to {
                    if let Some(v) = ctx.get_value(variable, p) {
                        max_val = max_val.max(v);
                    }
                }
                Ok(if max_val.is_infinite() { 0.0 } else { max_val })
            }
            
            Expr::PeriodAvgExpr { variable, from_expr, to_expr } => {
                let from = self.evaluate_expr(from_expr, ctx, period)? as i32;
                let to = self.evaluate_expr(to_expr, ctx, period)? as i32;
                let mut sum = 0.0;
                let mut count = 0;
                for p in from..=to {
                    if let Some(v) = ctx.get_value(variable, p) {
                        sum += v;
                        count += 1;
                    }
                }
                Ok(if count > 0 { sum / count as f64 } else { 0.0 })
            }
            
            // Variable at specific period: v1.period(n)
            Expr::VariableAtPeriod { variable, period_expr } => {
                let target_period = self.evaluate_expr(period_expr, ctx, period)? as i32;
                ctx.get_value(variable, target_period).ok_or_else(|| {
                    EvalError::VariableNotFound(format!("{}[{}]", variable, target_period))
                })
            }
            
            Expr::SelfValue => {
                // This should be handled by the caller
                Err(EvalError::InvalidOperation("SelfValue not supported in expression evaluation".to_string()))
            }
            
            Expr::Null => Ok(0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_simple_addition() {
        let mut formulas = HashMap::new();
        formulas.insert("v2".to_string(), Expr::add(
            Expr::variable("v1"),
            Expr::number(10.0)
        ));
        
        let evaluator = ForwardEvaluator::new(formulas).unwrap();
        let mut ctx = EvalContext::new();
        ctx.set_value("v1", 1, 12.0);
        
        evaluator.evaluate(&mut ctx, 1).unwrap();
        
        assert_eq!(ctx.get_value("v2", 1), Some(22.0));
    }
    
    #[test]
    fn test_division_by_zero() {
        let mut formulas = HashMap::new();
        formulas.insert("v2".to_string(), Expr::div(
            Expr::variable("v1"),
            Expr::variable("v3")
        ));
        formulas.insert("v4".to_string(), Expr::add(
            Expr::variable("v2"),
            Expr::number(5.0)
        ));
        
        let evaluator = ForwardEvaluator::new(formulas).unwrap();
        let mut ctx = EvalContext::new();
        ctx.set_value("v1", 1, 12.0);
        ctx.set_value("v3", 1, 0.0);  // Division by zero!
        
        evaluator.evaluate(&mut ctx, 1).unwrap();
        
        // v2 should be incalculable
        assert!(ctx.is_incalculable("v2", 1));
        // v4 should also be incalculable (cascading)
        assert!(ctx.is_incalculable("v4", 1));
    }
    
    #[test]
    fn test_missing_input_defaults_to_zero() {
        let mut formulas = HashMap::new();
        formulas.insert("v2".to_string(), Expr::add(
            Expr::variable("v1"),  // Not set!
            Expr::number(10.0)
        ));
        
        let evaluator = ForwardEvaluator::new(formulas).unwrap();
        let mut ctx = EvalContext::new();
        // v1 is NOT set
        
        evaluator.evaluate(&mut ctx, 1).unwrap();
        
        // v2 = 0 + 10 = 10
        assert_eq!(ctx.get_value("v2", 1), Some(10.0));
    }
}
