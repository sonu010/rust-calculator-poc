//! Formula parser using pest
//! 
//! Parses formula strings like "v1 / v2 + 10" into AST expressions.

use crate::ast::Expr;
use pest::Parser;
use pest_derive::Parser;
use thiserror::Error;

#[derive(Parser)]
#[grammar = "grammar.pest"]
pub struct FormulaParser;

#[derive(Error, Debug)]
pub enum ParseError {
    #[error("Parse error: {0}")]
    PestError(#[from] pest::error::Error<Rule>),
    
    #[error("Unexpected rule: {0:?}")]
    UnexpectedRule(Rule),
    
    #[error("Empty expression")]
    EmptyExpression,
    
    #[error("Invalid number: {0}")]
    InvalidNumber(String),
}

/// Parse a formula string into an AST expression
pub fn parse_formula(input: &str) -> Result<Expr, ParseError> {
    let pairs = FormulaParser::parse(Rule::formula, input)?;
    
    // Get the expression inside the formula
    for pair in pairs {
        if pair.as_rule() == Rule::formula {
            for inner in pair.into_inner() {
                if inner.as_rule() == Rule::expression {
                    return parse_expression(inner);
                }
            }
        }
    }
    
    Err(ParseError::EmptyExpression)
}

fn parse_expression(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let inner = pair.into_inner().next().ok_or(ParseError::EmptyExpression)?;
    parse_ternary(inner)
}

fn parse_ternary(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    // First is the comparison
    let first = inner.next().ok_or(ParseError::EmptyExpression)?;
    let condition = parse_comparison(first)?;
    
    // Check if there's a ternary part
    if let Some(then_expr) = inner.next() {
        let then_branch = parse_expression(then_expr)?;
        let else_expr = inner.next().ok_or(ParseError::EmptyExpression)?;
        let else_branch = parse_expression(else_expr)?;
        
        Ok(Expr::IfThenElse {
            condition: Box::new(condition),
            then_branch: Box::new(then_branch),
            else_branch: Box::new(else_branch),
        })
    } else {
        Ok(condition)
    }
}

fn parse_comparison(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    let first = inner.next().ok_or(ParseError::EmptyExpression)?;
    let mut left = parse_additive(first)?;
    
    while let Some(op) = inner.next() {
        if op.as_rule() == Rule::comparison_op {
            let right_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
            let right = parse_additive(right_pair)?;
            
            left = match op.as_str() {
                ">=" => Expr::Ge { left: Box::new(left), right: Box::new(right) },
                "<=" => Expr::Le { left: Box::new(left), right: Box::new(right) },
                "==" => Expr::Eq { left: Box::new(left), right: Box::new(right) },
                "!=" => Expr::Ne { left: Box::new(left), right: Box::new(right) },
                ">" => Expr::Gt { left: Box::new(left), right: Box::new(right) },
                "<" => Expr::Lt { left: Box::new(left), right: Box::new(right) },
                _ => return Err(ParseError::UnexpectedRule(op.as_rule())),
            };
        }
    }
    
    Ok(left)
}

fn parse_additive(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    let first = inner.next().ok_or(ParseError::EmptyExpression)?;
    let mut left = parse_multiplicative(first)?;
    
    while let Some(op) = inner.next() {
        if op.as_rule() == Rule::additive_op {
            let right_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
            let right = parse_multiplicative(right_pair)?;
            
            left = match op.as_str() {
                "+" => Expr::Add { left: Box::new(left), right: Box::new(right) },
                "-" => Expr::Sub { left: Box::new(left), right: Box::new(right) },
                _ => return Err(ParseError::UnexpectedRule(op.as_rule())),
            };
        }
    }
    
    Ok(left)
}

fn parse_multiplicative(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    let first = inner.next().ok_or(ParseError::EmptyExpression)?;
    let mut left = parse_unary(first)?;
    
    while let Some(op) = inner.next() {
        if op.as_rule() == Rule::multiplicative_op {
            let right_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
            let right = parse_unary(right_pair)?;
            
            left = match op.as_str() {
                "*" => Expr::Mul { left: Box::new(left), right: Box::new(right) },
                "/" => Expr::Div { left: Box::new(left), right: Box::new(right) },
                _ => return Err(ParseError::UnexpectedRule(op.as_rule())),
            };
        }
    }
    
    Ok(left)
}

fn parse_unary(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let inner = pair.into_inner();
    let mut ops: Vec<&str> = Vec::new();
    
    // Collect unary operators
    let mut expr_pair = None;
    for p in inner {
        match p.as_rule() {
            Rule::unary_op => ops.push(p.as_str()),
            Rule::power => expr_pair = Some(p),
            _ => {}
        }
    }
    
    let mut expr = parse_power(expr_pair.ok_or(ParseError::EmptyExpression)?)?;
    
    // Apply unary operators in reverse order
    for op in ops.into_iter().rev() {
        expr = match op {
            "-" => Expr::Neg { operand: Box::new(expr) },
            "!" => Expr::Not { operand: Box::new(expr) },
            _ => expr,
        };
    }
    
    Ok(expr)
}

fn parse_power(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    let base_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
    let base = parse_primary(base_pair)?;
    
    if let Some(exp_pair) = inner.next() {
        let exponent = parse_unary(exp_pair)?;
        Ok(Expr::Pow {
            base: Box::new(base),
            exponent: Box::new(exponent),
        })
    } else {
        Ok(base)
    }
}

fn parse_primary(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let inner = pair.into_inner().next().ok_or(ParseError::EmptyExpression)?;
    
    match inner.as_rule() {
        Rule::number => parse_number(inner),
        Rule::variable_ref => parse_variable_ref(inner),
        Rule::variable_with_method => parse_variable_with_method(inner),
        Rule::function_call => parse_function_call(inner),
        Rule::if_expression => parse_if_expression(inner),
        Rule::expression => parse_expression(inner),
        _ => Err(ParseError::UnexpectedRule(inner.as_rule())),
    }
}

/// Parse method call syntax like v1.pSum(from, to)
fn parse_variable_with_method(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    // First is the identifier (variable name)
    let identifier = inner.next().ok_or(ParseError::EmptyExpression)?;
    let variable_name = identifier.as_str().to_string();
    
    // Second is the method name
    let method_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
    let method_name = method_pair.as_str();
    
    // Parse method arguments
    let mut args: Vec<Expr> = Vec::new();
    if let Some(args_pair) = inner.next() {
        for arg in args_pair.into_inner() {
            if arg.as_rule() == Rule::expression {
                args.push(parse_expression(arg)?);
            }
        }
    }
    
    // Match method name to AST node
    match method_name {
        "pSum" => {
            if args.len() >= 2 {
                Ok(Expr::PeriodSumExpr {
                    variable: variable_name,
                    from_expr: Box::new(args.remove(0)),
                    to_expr: Box::new(args.remove(0)),
                })
            } else {
                // Default: sum from period 1 to current
                Ok(Expr::PeriodSumExpr {
                    variable: variable_name,
                    from_expr: Box::new(Expr::FirstPeriod),
                    to_expr: Box::new(Expr::CurrentPeriod),
                })
            }
        }
        "pMin" => {
            if args.len() >= 2 {
                Ok(Expr::PeriodMinExpr {
                    variable: variable_name,
                    from_expr: Box::new(args.remove(0)),
                    to_expr: Box::new(args.remove(0)),
                })
            } else {
                Ok(Expr::PeriodMinExpr {
                    variable: variable_name,
                    from_expr: Box::new(Expr::FirstPeriod),
                    to_expr: Box::new(Expr::CurrentPeriod),
                })
            }
        }
        "pMax" => {
            if args.len() >= 2 {
                Ok(Expr::PeriodMaxExpr {
                    variable: variable_name,
                    from_expr: Box::new(args.remove(0)),
                    to_expr: Box::new(args.remove(0)),
                })
            } else {
                Ok(Expr::PeriodMaxExpr {
                    variable: variable_name,
                    from_expr: Box::new(Expr::FirstPeriod),
                    to_expr: Box::new(Expr::CurrentPeriod),
                })
            }
        }
        "pAvg" => {
            if args.len() >= 2 {
                Ok(Expr::PeriodAvgExpr {
                    variable: variable_name,
                    from_expr: Box::new(args.remove(0)),
                    to_expr: Box::new(args.remove(0)),
                })
            } else {
                Ok(Expr::PeriodAvgExpr {
                    variable: variable_name,
                    from_expr: Box::new(Expr::FirstPeriod),
                    to_expr: Box::new(Expr::CurrentPeriod),
                })
            }
        }
        "period" => {
            // v1.period(n) - access variable at specific period
            if args.len() >= 1 {
                Ok(Expr::VariableAtPeriod {
                    variable: variable_name,
                    period_expr: Box::new(args.remove(0)),
                })
            } else {
                // Default to current period if no arg
                Ok(Expr::VariableAtPeriod {
                    variable: variable_name,
                    period_expr: Box::new(Expr::CurrentPeriod),
                })
            }
        }
        "dSum" | "dMin" | "dMax" => {
            // d-functions operate across sources (derivations)
            // For now, treat as regular variable access
            Ok(Expr::Variable { name: variable_name, period: None })
        }
        _ => {
            // Unknown method - return variable
            Ok(Expr::Variable { name: variable_name, period: None })
        }
    }
}

fn parse_number(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let s = pair.as_str();
    let value: f64 = s.parse()
        .map_err(|_| ParseError::InvalidNumber(s.to_string()))?;
    Ok(Expr::Number { value })
}

fn parse_variable_ref(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    let identifier = inner.next().ok_or(ParseError::EmptyExpression)?;
    let name = identifier.as_str().to_string();
    
    // Check for special names
    if name == "selfValue" {
        return Ok(Expr::SelfValue);
    }
    if name == "null" || name == "nothing" {
        return Ok(Expr::Null);
    }
    
    // Check for array index
    if let Some(index_pair) = inner.next() {
        // For now, we only support single integer index as period
        let index_inner: Vec<_> = index_pair.into_inner().collect();
        if index_inner.len() == 1 {
            // Single index - treat as period
            let period_expr = parse_expression(index_inner[0].clone())?;
            if let Expr::Number { value } = period_expr {
                return Ok(Expr::Variable {
                    name,
                    period: Some(value as i32),
                });
            }
        }
        // Multiple indices or non-numeric - store without specific period
        Ok(Expr::Variable { name, period: None })
    } else {
        Ok(Expr::Variable { name, period: None })
    }
}

fn parse_function_call(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    let name_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
    let func_name = name_pair.as_str();
    
    // Parse arguments
    let mut args: Vec<Expr> = Vec::new();
    if let Some(args_pair) = inner.next() {
        for arg in args_pair.into_inner() {
            if arg.as_rule() == Rule::expression {
                args.push(parse_expression(arg)?);
            }
        }
    }
    
    // Match function name to AST node
    match func_name {
        "min" | "minimum" => Ok(Expr::Min { args }),
        "max" | "maximum" => Ok(Expr::Max { args }),
        "floor" | "floorOf" => {
            if args.len() == 1 {
                Ok(Expr::Floor { arg: Box::new(args.remove(0)) })
            } else {
                Ok(Expr::Floor { arg: Box::new(Expr::Number { value: 0.0 }) })
            }
        }
        "ceil" | "ceilOf" => {
            if args.len() == 1 {
                Ok(Expr::Ceil { arg: Box::new(args.remove(0)) })
            } else {
                Ok(Expr::Ceil { arg: Box::new(Expr::Number { value: 0.0 }) })
            }
        }
        "round" | "roundOf" => {
            if args.len() >= 1 {
                let arg = args.remove(0);
                let digits = if args.len() >= 1 {
                    if let Expr::Number { value } = args.remove(0) {
                        Some(value as i32)
                    } else {
                        None
                    }
                } else {
                    None
                };
                Ok(Expr::Round { arg: Box::new(arg), digits })
            } else {
                Ok(Expr::Round { arg: Box::new(Expr::Number { value: 0.0 }), digits: None })
            }
        }
        "abs" => {
            if args.len() == 1 {
                Ok(Expr::Abs { arg: Box::new(args.remove(0)) })
            } else {
                Ok(Expr::Abs { arg: Box::new(Expr::Number { value: 0.0 }) })
            }
        }
        "sqrt" => {
            if args.len() == 1 {
                Ok(Expr::Sqrt { arg: Box::new(args.remove(0)) })
            } else {
                Ok(Expr::Sqrt { arg: Box::new(Expr::Number { value: 0.0 }) })
            }
        }
        "exp" => {
            if args.len() == 1 {
                Ok(Expr::Exp { arg: Box::new(args.remove(0)) })
            } else {
                Ok(Expr::Exp { arg: Box::new(Expr::Number { value: 0.0 }) })
            }
        }
        "ln" | "log" => {
            if args.len() == 1 {
                Ok(Expr::Ln { arg: Box::new(args.remove(0)) })
            } else if args.len() >= 2 {
                Ok(Expr::Log { 
                    arg: Box::new(args.remove(0)),
                    base: Some(Box::new(args.remove(0))),
                })
            } else {
                Ok(Expr::Ln { arg: Box::new(Expr::Number { value: 1.0 }) })
            }
        }
        "pow" => {
            if args.len() >= 2 {
                Ok(Expr::Pow {
                    base: Box::new(args.remove(0)),
                    exponent: Box::new(args.remove(0)),
                })
            } else {
                Ok(Expr::Number { value: 1.0 })
            }
        }
        "modOf" => {
            if args.len() >= 2 {
                Ok(Expr::Mod {
                    left: Box::new(args.remove(0)),
                    right: Box::new(args.remove(0)),
                })
            } else {
                Ok(Expr::Number { value: 0.0 })
            }
        }
        "sum" | "dSum" => Ok(Expr::Sum { args }),
        "avg" | "meanOf" => Ok(Expr::Avg { args }),
        // Period utility functions
        "currentPeriod" => Ok(Expr::CurrentPeriod),
        "firstPeriod" => Ok(Expr::FirstPeriod),
        "lastPeriod" => Ok(Expr::LastPeriod),
        "previousPeriod" => Ok(Expr::PreviousPeriod),
        "indexPeriod" => {
            if args.len() >= 1 {
                Ok(Expr::IndexPeriod { offset: Box::new(args.remove(0)) })
            } else {
                Ok(Expr::IndexPeriod { offset: Box::new(Expr::Number { value: 0.0 }) })
            }
        }
        // Period aggregation functions (function call syntax)
        "pSum" => {
            if args.len() >= 4 {
                // pSum(var, sourceId, fromPeriod, toPeriod)
                if let Expr::Variable { name, .. } = &args[0] {
                    return Ok(Expr::PeriodSumExpr {
                        variable: name.clone(),
                        from_expr: Box::new(args[2].clone()),
                        to_expr: Box::new(args[3].clone()),
                    });
                }
            } else if args.len() >= 2 {
                // pSum(fromPeriod, toPeriod) - uses context variable
                return Ok(Expr::Sum { args });
            }
            Ok(Expr::Sum { args })
        }
        "pMin" | "dMin" => {
            // pMin(var, sourceId, fromPeriod, toPeriod)
            if args.len() >= 3 {
                if let Expr::Variable { name, .. } = &args[0] {
                    if let (Expr::Number { value: from }, Expr::Number { value: to }) = 
                        (&args[1], &args[2]) {
                        return Ok(Expr::PeriodMin {
                            variable: name.clone(),
                            from_period: *from as i32,
                            to_period: *to as i32,
                        });
                    }
                }
            }
            Ok(Expr::Min { args })
        }
        "pMax" | "dMax" => {
            // pMax(var, sourceId, fromPeriod, toPeriod)
            if args.len() >= 3 {
                if let Expr::Variable { name, .. } = &args[0] {
                    if let (Expr::Number { value: from }, Expr::Number { value: to }) = 
                        (&args[1], &args[2]) {
                        return Ok(Expr::PeriodMax {
                            variable: name.clone(),
                            from_period: *from as i32,
                            to_period: *to as i32,
                        });
                    }
                }
            }
            Ok(Expr::Max { args })
        }
        "pAvg" => {
            if args.len() >= 3 {
                if let Expr::Variable { name, .. } = &args[0] {
                    if let (Expr::Number { value: from }, Expr::Number { value: to }) = 
                        (&args[1], &args[2]) {
                        return Ok(Expr::PeriodAvg {
                            variable: name.clone(),
                            from_period: *from as i32,
                            to_period: *to as i32,
                        });
                    }
                }
            }
            Ok(Expr::Avg { args })
        }
        "truncOf" => {
            if args.len() >= 1 {
                let arg = args.remove(0);
                let digits = if !args.is_empty() {
                    if let Expr::Number { value } = args.remove(0) {
                        Some(value as i32)
                    } else {
                        None
                    }
                } else {
                    Some(0)
                };
                // truncOf is like floor for positive, ceil for negative
                Ok(Expr::Floor { arg: Box::new(arg) })
            } else {
                Ok(Expr::Number { value: 0.0 })
            }
        }
        "firstYearPeriod" | "lastYearPeriod" | "indexYearPeriod" => {
            // These need runtime context - return as special expression
            // For now, return current period as placeholder
            Ok(Expr::CurrentPeriod)
        }
        _ => {
            // Unknown function - return first arg or null
            if !args.is_empty() {
                Ok(args.remove(0))
            } else {
                Ok(Expr::Null)
            }
        }
    }
}

fn parse_if_expression(pair: pest::iterators::Pair<Rule>) -> Result<Expr, ParseError> {
    let mut inner = pair.into_inner();
    
    let cond_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
    let condition = parse_expression(cond_pair)?;
    
    let then_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
    let then_branch = parse_expression(then_pair)?;
    
    let else_pair = inner.next().ok_or(ParseError::EmptyExpression)?;
    let else_branch = parse_expression(else_pair)?;
    
    Ok(Expr::IfThenElse {
        condition: Box::new(condition),
        then_branch: Box::new(then_branch),
        else_branch: Box::new(else_branch),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_simple_number() {
        let result = parse_formula("42").unwrap();
        assert!(matches!(result, Expr::Number { value } if value == 42.0));
    }
    
    #[test]
    fn test_decimal_number() {
        let result = parse_formula("3.14159").unwrap();
        assert!(matches!(result, Expr::Number { value } if (value - 3.14159).abs() < 0.0001));
    }
    
    #[test]
    fn test_negative_number() {
        let result = parse_formula("-10").unwrap();
        // This might be Neg { Number } or Number { -10 } depending on grammar
        match result {
            Expr::Number { value } => assert_eq!(value, -10.0),
            Expr::Neg { operand } => {
                if let Expr::Number { value } = *operand {
                    assert_eq!(value, 10.0);
                }
            }
            _ => panic!("Unexpected result: {:?}", result),
        }
    }
    
    #[test]
    fn test_variable() {
        let result = parse_formula("v1").unwrap();
        assert!(matches!(result, Expr::Variable { name, period: None } if name == "v1"));
    }
    
    #[test]
    fn test_addition() {
        let result = parse_formula("v1 + 10").unwrap();
        assert!(matches!(result, Expr::Add { .. }));
    }
    
    #[test]
    fn test_division() {
        let result = parse_formula("v1 / v2").unwrap();
        assert!(matches!(result, Expr::Div { .. }));
    }
    
    #[test]
    fn test_complex_expression() {
        let result = parse_formula("v1 / v2 + 10").unwrap();
        // Should parse as (v1 / v2) + 10 due to precedence
        assert!(matches!(result, Expr::Add { .. }));
    }
    
    #[test]
    fn test_parentheses() {
        let result = parse_formula("(v1 + v2) * v3").unwrap();
        assert!(matches!(result, Expr::Mul { .. }));
    }
    
    #[test]
    fn test_function_call() {
        let result = parse_formula("max(v1, v2)").unwrap();
        assert!(matches!(result, Expr::Max { args } if args.len() == 2));
    }
    
    #[test]
    fn test_nested_function() {
        let result = parse_formula("min(v1, max(v2, v3))").unwrap();
        assert!(matches!(result, Expr::Min { .. }));
    }
    
    #[test]
    fn test_ternary() {
        let result = parse_formula("v1 > 0 ? v1 : 0").unwrap();
        assert!(matches!(result, Expr::IfThenElse { .. }));
    }
    
    #[test]
    fn test_comparison() {
        let result = parse_formula("v1 >= v2").unwrap();
        assert!(matches!(result, Expr::Ge { .. }));
    }
    
    #[test]
    fn test_if_then_else() {
        let result = parse_formula("if v1 > 0 then v1 else 0").unwrap();
        assert!(matches!(result, Expr::IfThenElse { .. }));
    }
    
    #[test]
    fn test_power() {
        let result = parse_formula("v1 ^ 2").unwrap();
        assert!(matches!(result, Expr::Pow { .. }));
    }
    
    #[test]
    fn test_floor() {
        let result = parse_formula("floor(v1 / v2)").unwrap();
        assert!(matches!(result, Expr::Floor { .. }));
    }
    
    #[test]
    fn test_self_value() {
        let result = parse_formula("selfValue + 1").unwrap();
        match result {
            Expr::Add { left, .. } => {
                assert!(matches!(*left, Expr::SelfValue));
            }
            _ => panic!("Unexpected result: {:?}", result),
        }
    }
    
    #[test]
    fn test_method_call_psum() {
        let result = parse_formula("myVar.pSum(1, 10)").unwrap();
        match result {
            Expr::PeriodSumExpr { variable, from_expr, to_expr } => {
                assert_eq!(variable, "myVar");
                assert!(matches!(*from_expr, Expr::Number { value } if value == 1.0));
                assert!(matches!(*to_expr, Expr::Number { value } if value == 10.0));
            }
            _ => panic!("Expected PeriodSumExpr, got: {:?}", result),
        }
    }
    
    #[test]
    fn test_method_call_pmax() {
        let result = parse_formula("v1.pMax(firstPeriod(), currentPeriod())").unwrap();
        match result {
            Expr::PeriodMaxExpr { variable, from_expr, to_expr } => {
                assert_eq!(variable, "v1");
                assert!(matches!(*from_expr, Expr::FirstPeriod));
                assert!(matches!(*to_expr, Expr::CurrentPeriod));
            }
            _ => panic!("Expected PeriodMaxExpr, got: {:?}", result),
        }
    }
    
    #[test]
    fn test_current_period() {
        let result = parse_formula("currentPeriod()").unwrap();
        assert!(matches!(result, Expr::CurrentPeriod));
    }
    
    #[test]
    fn test_first_period() {
        let result = parse_formula("firstPeriod()").unwrap();
        assert!(matches!(result, Expr::FirstPeriod));
    }
}
