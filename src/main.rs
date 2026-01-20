//! Main executable for the Rust calculator
//! 
//! This can run as a server (like Julia's socket server) or as a CLI tool.

use rust_calculator::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

fn handle_client(mut stream: TcpStream) {
    let reader = BufReader::new(stream.try_clone().unwrap());
    
    for line in reader.lines() {
        match line {
            Ok(data) => {
                if data.is_empty() {
                    stream.write_all(b"\n").ok();
                    continue;
                }
                
                println!("Received: {}", &data[..data.len().min(200)]);
                
                // Parse input JSON
                let result = match serde_json::from_str::<CalculationInput>(&data) {
                    Ok(input) => process_calculation(input),
                    Err(e) => {
                        eprintln!("JSON parse error: {}", e);
                        serde_json::json!({
                            "error": format!("JSON parsing error: {}", e)
                        })
                    }
                };
                
                // Send response
                let response = serde_json::to_string(&result).unwrap();
                stream.write_all(response.as_bytes()).ok();
                stream.write_all(b"\n").ok();
            }
            Err(e) => {
                eprintln!("Error reading from client: {}", e);
                break;
            }
        }
    }
}

fn process_calculation(input: CalculationInput) -> serde_json::Value {
    let start = std::time::Instant::now();
    
    // Parse formulas (in real impl, this would use ANTLR or pest parser)
    let calculator = match Calculator::from_input(&input) {
        Ok(c) => c,
        Err(e) => {
            return serde_json::json!({
                "error": format!("Calculator creation error: {}", e)
            });
        }
    };
    
    // Run calculation
    match calculator.calculate(&input) {
        Ok(output) => {
            let elapsed = start.elapsed();
            println!("Calculation completed in {:.2}ms", elapsed.as_secs_f64() * 1000.0);
            
            let result = output.to_json_format();
            serde_json::to_value(result).unwrap()
        }
        Err(e) => {
            serde_json::json!({
                "error": format!("Calculation error: {}", e)
            })
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("demo");
    
    match mode {
        "server" => {
            // Run as TCP server (like Julia)
            let addr = args.get(2).map(|s| s.as_str()).unwrap_or("127.0.0.1:9999");
            println!("Starting Rust Calculator Server on {}", addr);
            
            let listener = TcpListener::bind(addr).expect("Failed to bind");
            
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        println!("Client connected");
                        std::thread::spawn(move || handle_client(stream));
                    }
                    Err(e) => {
                        eprintln!("Connection failed: {}", e);
                    }
                }
            }
        }
        
        "demo" | _ => {
            // Run demo calculation
            println!("=== Rust Calculator POC Demo ===\n");
            
            // First, demonstrate the parser
            println!("=== Formula Parser Demo ===\n");
            
            let test_formulas = [
                "v1 / v2",
                "v1 + 10",
                "max(v1, v2, v3)",
                "v1 > 0 ? v1 : 0",
                "if v1 > 0 then v1 else 0", 
                "(v1 + v2) * v3",
                "floor(v1 / v2)",
                "v1 ^ 2 + v2 ^ 2",
            ];
            
            for formula_str in &test_formulas {
                match parse_formula(formula_str) {
                    Ok(ast) => println!("  ✓ \"{}\" => {:?}", formula_str, ast),
                    Err(e) => println!("  ✗ \"{}\" => Error: {}", formula_str, e),
                }
            }
            println!();
            
            // Create test variables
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
                    name: "Input2 (denominator)".to_string(),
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
                    name: "Result1 (v1/v2)".to_string(),
                    is_input: false,
                    rounding: 4,
                    value_bounds: None,
                    aggregated_from: None,
                    is_satisfaction: None,
                    backward_offset: None,
                    forward_offset: None,
                },
                VariableDefinition {
                    id: "v4".to_string(),
                    name: "Result2 (v3+10)".to_string(),
                    is_input: false,
                    rounding: 4,
                    value_bounds: None,
                    aggregated_from: None,
                    is_satisfaction: None,
                    backward_offset: None,
                    forward_offset: None,
                },
            ];
            
            // Create formulas by PARSING FROM STRINGS (no manual AST construction!)
            let mut formulas = HashMap::new();
            
            // v3 = v1 / v2 - PARSED!
            let v3_formula = "v1 / v2";
            formulas.insert("v3".to_string(), FormulaDefinition {
                raw: v3_formula.to_string(),
                parsed: Some(parse_formula(v3_formula).unwrap()),
                phase: 1,
                expression_config: None,
            });
            
            // v4 = v3 + 10 - PARSED!
            let v4_formula = "v3 + 10";
            formulas.insert("v4".to_string(), FormulaDefinition {
                raw: v4_formula.to_string(),
                parsed: Some(parse_formula(v4_formula).unwrap()),
                phase: 1,
                expression_config: None,
            });
            
            // Create inputs for 2 periods
            let mut inputs = HashMap::new();
            
            // Period 1: v2 = 0 (DIVISION BY ZERO!)
            let mut p1 = HashMap::new();
            p1.insert("v1".to_string(), Some(12.0));
            p1.insert("v2".to_string(), Some(0.0));  // Will cause div by zero
            inputs.insert(1, p1);
            
            // Period 2: Normal calculation
            let mut p2 = HashMap::new();
            p2.insert("v1".to_string(), Some(14.0));
            p2.insert("v2".to_string(), Some(2.0));  // Normal
            inputs.insert(2, p2);
            
            let input = CalculationInput {
                plan_id: "demo-plan".to_string(),
                scenario_id: "demo-scenario".to_string(),
                period_kind: "Monthly".to_string(),
                do_optimize: false,
                variables: variables.clone(),
                inputs,
                formulas,
                objective: None,
                derivation_expression: None,
            };
            
            // Run calculation
            println!("Input:");
            println!("  Period 1: v1=12, v2=0 (division by zero case)");
            println!("  Period 2: v1=14, v2=2 (normal case)");
            println!("\nFormulas:");
            println!("  v3 = v1 / v2");
            println!("  v4 = v3 + 10");
            println!();
            
            let calculator = Calculator::from_input(&input).unwrap();
            
            println!("Model type: {}", if calculator.is_simple_model(&input) { "SIMPLE (forward eval)" } else { "COMPLEX (LP solver)" });
            println!();
            
            let result = calculator.calculate(&input).unwrap();
            
            println!("Results:");
            println!("─────────────────────────────────────");
            
            for var in &variables {
                if let Some(periods) = result.values.get(&var.id) {
                    for (period, value) in periods {
                        let val_str = match value {
                            Some(v) => format!("{:.4}", v),
                            None => "NULL (incalculable)".to_string(),
                        };
                        println!("  {}[{}] = {}", var.id, period, val_str);
                    }
                }
            }
            
            println!("\nDiagnostics:");
            println!("─────────────────────────────────────");
            for diag in &result.diagnostics {
                println!("  [{:?}] {} (period {:?}): {}", 
                    diag.diagnostic_type,
                    diag.variable.as_deref().unwrap_or("?"),
                    diag.period,
                    diag.message
                );
            }
            
            println!("\nSummary:");
            println!("─────────────────────────────────────");
            println!("  Solve time: {:.3}ms", result.summary.solve_time_ms);
            println!("  Variables: {}", result.summary.num_variables);
            println!("  Constraints: {}", result.summary.num_constraints);
            
            println!("\n=== Demo Complete ===");
        }
    }
}
