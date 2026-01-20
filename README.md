# Rust Calculator POC

A proof-of-concept implementation of the calculation engine in Rust, as an alternative to the Julia + JuMP + SCIP solution.

## Architecture Comparison

### Current Julia Approach

```
┌─────────────┐    ANTLR     ┌─────────────┐    Julia    ┌─────────────┐
│   Formula   │ ──────────→  │   Julia     │ ──────────→ │   Execute   │
│   String    │   (Java)     │   Code (.jl)│   (JIT)     │   (JuMP)    │
└─────────────┘              └─────────────┘             └─────────────┘
                                    │
                                    │ requires new file per plan
                                    │ ~5-10s startup time
                                    ▼
                             ┌─────────────┐
                             │    SCIP     │
                             │   Solver    │
                             └─────────────┘
```

### Rust Approach

```
┌─────────────┐    Parser    ┌─────────────┐    Rust     ┌─────────────┐
│   Formula   │ ──────────→  │    AST      │ ──────────→ │   Execute   │
│   String    │  (pest/ANTLR)│   (JSON)    │  (native)   │  (direct)   │
└─────────────┘              └─────────────┘             └─────────────┘
                                    │
                                    │ same binary, different data
                                    │ ~0ms startup time
                                    ▼
                           ┌────────────────────┐
                           │  Simple?           │
                           │  ┌───────┬───────┐ │
                           │  │Forward│  LP   │ │
                           │  │ Eval  │Solver │ │
                           │  └───────┴───────┘ │
                           └────────────────────┘
```

## Key Differences

| Aspect | Julia | Rust |
|--------|-------|------|
| **Code generation** | Generate `.jl` file per plan | No code generation - interpret AST |
| **Startup time** | ~5-10s (JIT compilation) | ~0ms |
| **Memory** | ~500MB per instance | ~50MB per instance |
| **Expression system** | Julia macros (`@safe_constraint`) | Typed AST + interpreter |
| **Optimization** | SCIP (full MILP) | `good_lp` (linear) or custom |
| **Deployment** | Julia runtime + SCIP + many deps | Single binary |
| **WASM support** | No | Yes (for simple calcs) |

## Project Structure

```
rust-calculator-poc/
├── Cargo.toml              # Dependencies
├── src/
│   ├── lib.rs              # Library entry point
│   ├── ast.rs              # Expression AST (replaces Julia Expr)
│   ├── grammar.pest        # Formula grammar (alternative to ANTLR)
│   ├── evaluator.rs        # Forward evaluator (simple case)
│   ├── optimizer.rs        # LP optimizer (complex case)
│   ├── calculator.rs       # Main orchestrator (like VMPUtil.jl)
│   └── main.rs             # Executable (server or demo)
└── README.md
```

## Features Implemented

### ✅ Completed

- [x] **AST representation** - Typed expressions (Expr enum)
- [x] **Forward evaluation** - For simple calculations
- [x] **Dependency resolution** - Topological sort for evaluation order
- [x] **Division by zero handling** - Detect and mark variables as incalculable
- [x] **Cascading incalculability** - If v2 depends on v1 and v1 is incalculable, v2 is also incalculable
- [x] **LP optimization** - Using `good_lp` crate
- [x] **Simple model detection** - Determine if model needs optimizer or just forward eval
- [x] **JSON output** - Compatible with Java backend format
- [x] **TCP server mode** - Like Julia's socket server

### 🚧 TODO

- [ ] **Full formula parser** - Parse strings like "v1 / v2 + 10" to AST
- [ ] **Min/Max in optimizer** - Requires MILP (integer variables)
- [ ] **Derivation expressions** - Aggregation calculations
- [ ] **Period functions** - pMin, pMax, firstPeriod, lastPeriod
- [ ] **Full ANTLR integration** - Use same grammar as Java

## Using with ANTLR

You can use the same ANTLR grammar (.g4) you use for Julia, but instead of generating Julia code, generate AST JSON:

### ANTLR Approach

```java
// In JuliaCodeGenerator.java (or new RustCodeGenerator.java)
public String generateRustAST(Formula formula) {
    FormulaVisitor visitor = new RustASTVisitor();  // New visitor
    Expr ast = visitor.visit(formula.getTree());
    return new ObjectMapper().writeValueAsString(ast);
}

// The RustASTVisitor outputs AST objects instead of Julia code:
class RustASTVisitor extends FormulaBaseVisitor<Expr> {
    @Override
    public Expr visitAddition(AdditionContext ctx) {
        return new Expr.Add(
            visit(ctx.left),
            visit(ctx.right)
        );
    }
    // ...
}
```

### Alternative: Pest Parser (Rust-native)

```rust
// Parse directly in Rust using pest (see grammar.pest)
let pairs = FormulaParser::parse(Rule::formula, "v1 / v2 + 10")?;
let ast = build_ast(pairs);
```

## Running the Demo

```bash
cd rust-calculator-poc
cargo run --release
```

Expected output:
```
=== Rust Calculator POC Demo ===

Input:
  Period 1: v1=12, v2=0 (division by zero case)
  Period 2: v1=14, v2=2 (normal case)

Formulas:
  v3 = v1 / v2
  v4 = v3 + 10

Model type: SIMPLE (forward eval)

Results:
─────────────────────────────────────
  v1[1] = 12.0000
  v1[2] = 14.0000
  v2[1] = 0.0000
  v2[2] = 2.0000
  v3[1] = NULL (incalculable)      ← Division by zero
  v3[2] = 7.0000
  v4[1] = NULL (incalculable)      ← Cascading incalculability
  v4[2] = 17.0000

Diagnostics:
─────────────────────────────────────
  [DivisionByZero] v3 (period Some(1)): Division by zero
  [IncalculableVariable] v4 (period Some(1)): Depends on incalculable variable

Summary:
─────────────────────────────────────
  Solve time: 0.123ms
  Variables: 8
  Constraints: 4

=== Demo Complete ===
```

## Running as Server

```bash
cargo run --release -- server 127.0.0.1:9999
```

The server accepts JSON over TCP, same as Julia's socket server.

## Integration with Java

Replace the Julia process manager with a Rust process:

```java
// Current
ProcessManager juliaProcess = new JuliaProcessManager(scriptPath);

// New
ProcessManager rustProcess = new RustProcessManager("rust-calculator");
```

Input/output JSON format is compatible.

## Performance Expectations

| Metric | Julia + SCIP | Rust (simple) | Rust (LP) |
|--------|-------------|---------------|-----------|
| Cold start | 5-10s | <10ms | <10ms |
| Simple calc (10 vars) | ~100ms | ~0.1ms | ~1ms |
| Complex calc (100 vars) | ~1s | ~1ms | ~10ms |
| Memory | ~500MB | ~50MB | ~100MB |

## Next Steps

1. **Add formula parser** - Either integrate ANTLR or use pest
2. **Test with real formulas** - Generate AST from existing ANTLR grammar
3. **Add MILP support** - For min/max/if-else in optimizer
4. **Benchmark** - Compare performance with Julia
5. **Integrate with Java** - Replace Julia process with Rust binary
