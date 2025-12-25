---
name: Subfact Closure Implementation
overview: Implement subfact closure with ADT support for Crepe, enabling structured/nested facts using Rust enums with automatic interning and subfact materialization. This allows writing rules that pattern-match on recursive data structures while maintaining efficient evaluation.
todos:
  - id: parse-adt
    content: Extend parse.rs to support @adt enum declarations within the macro
    status: completed
  - id: intern-module
    content: Create src/intern.rs module for generating intern pool infrastructure
    status: completed
    dependencies:
      - parse-adt
  - id: context-adt
    content: Modify Context struct in lib.rs to store and validate ADT declarations
    status: completed
    dependencies:
      - parse-adt
  - id: subfact-gen
    content: Implement subfact extraction/closure generation during fact insertion
    status: completed
    dependencies:
      - intern-module
      - context-adt
  - id: pattern-match
    content: Extend rule compilation to handle ADT pattern matching in clauses
    status: completed
    dependencies:
      - subfact-gen
  - id: adt-indices
    content: Generate variant-discriminant and field-level indices for ADT types
    status: completed
    dependencies:
      - pattern-match
  - id: testing
    content: Create comprehensive tests for ADT support and subfact closure
    status: completed
    dependencies:
      - adt-indices
---

# Subfact Closure Implementation Plan

## Overview

This plan adds ADT (Algebraic Data Type) support to Crepe through a subfact closure system. When a structured fact containing nested enums is inserted, all subfacts are automatically materialized as first-class facts, enabling efficient querying and pattern matching on recursive data structures.

## Key Concepts from the Paper

The Slog paper's "subfact closure property" ensures:

1. Every subfact within a structured fact is materialized as an independent, queryable fact
2. Facts are interned for efficient comparison and deduplication
3. Pattern matching can destructure nested structures efficiently
```mermaid
graph TD
    A["App(Lam(x, Var(x)), Num(5))"] --> B["Lam(x, Var(x))"]
    A --> C["Num(5)"]
    B --> D["Var(x)"]
    
    subgraph subfact_pool [Interned Subfact Pool]
        A
        B
        C
        D
    end
```




## Architecture Changes

### Current vs New Data Flow

```mermaid
flowchart LR
    subgraph current [Current Crepe]
        Input1[Flat Relations] --> HashSet1[HashSet Storage]
        HashSet1 --> Rules1[Rule Evaluation]
    end
    
    subgraph new_arch [New Architecture]
        Input2[ADT Relations] --> Intern[Intern Pool]
        Intern --> Subfact[Subfact Closure]
        Subfact --> HashSet2[Interned Refs Storage]
        HashSet2 --> Rules2[Pattern Match Rules]
    end
```



## Implementation Phases

### Phase 1: Extend Parsing for ADT Declarations

Extend [`src/parse.rs`](src/parse.rs) to support a new `@adt` attribute for enum declarations within the macro:

```rust
crepe! {
    @adt
    enum Expr {
        Var(String),
        Lam(String, Expr),  // Recursive reference
        App(Expr, Expr),
    }
    
    @input
    struct Ast(Expr);  // Relation using the ADT
}
```

Changes needed:

- Add `AdtDecl` struct to parse enum declarations
- Store ADTs in `Program` alongside relations
- Validate recursive references within ADT variants

### Phase 2: Implement Interning System

Create a new [`src/intern.rs`](src/intern.rs) module to generate an interning infrastructure:

1. Generate a thread-local or runtime-scoped intern pool
2. Each ADT value gets a unique `InternId` (typically `u32` or `u64`)
3. Intern lookup is O(1) via hash-consing

Generated code structure:

```rust
// Auto-generated intern pool
struct ExprIntern {
    pool: HashMap<Expr, InternId>,
    values: Vec<Expr>,
}

impl ExprIntern {
    fn intern(&mut self, expr: Expr) -> InternId { ... }
    fn get(&self, id: InternId) -> &Expr { ... }
}
```



### Phase 3: Subfact Closure Generation

Modify [`src/lib.rs`](src/lib.rs) to automatically extract and materialize subfacts when facts are inserted:

1. For each ADT enum, generate a "subfact extraction" function
2. When a fact containing an ADT is inserted, recursively intern all nested values
3. Each subfact becomes a queryable fact in its own right
```rust
// Example: inserting App(Lam("x", Var("x")), Num(5))
// Auto-generates these subfact entries:
//   - Var("x") -> id_1
//   - Lam("x", id_1) -> id_2  
//   - Num(5) -> id_3
//   - App(id_2, id_3) -> id_4
```




### Phase 4: Pattern Matching in Rules

Extend rule compilation to handle ADT pattern matching:

```rust
// User writes:
HasVar(name) <- Ast(Expr::Var(name));
HasVar(name) <- Ast(Expr::Lam(_, body)), HasVar(body, name);

// Compiles to iteration over interned values with match guards
```

Changes needed in `make_clause` and `make_rule`:

- Detect when a field is an enum pattern (e.g., `Expr::Var(name)`)
- Generate match expressions to destructure interned values
- Handle recursive subfact queries

### Phase 5: Index Generation for Subfacts

Extend the existing [`Index`](src/lib.rs#L486) system to support:

- Indexing by variant discriminant (e.g., all `Expr::Lam` values)
- Indexing by specific fields within variants
- Composite indices for nested patterns

## File Changes Summary

| File | Changes ||------|---------|| [`src/parse.rs`](src/parse.rs) | Add `AdtDecl` parsing, extend `Program` struct || [`src/lib.rs`](src/lib.rs) | Modify `Context` to store ADTs, extend code generation || `src/intern.rs` (new) | Intern pool generation logic || [`src/strata.rs`](src/strata.rs) | Consider ADT dependencies in stratification |

## Example: Lambda Calculus AST Analysis

After implementation, users can write:

```rust
crepe! {
    @adt
    enum Term {
        Var(String),
        Lam(String, Term),
        App(Term, Term),
    }
    
    @input
    struct Program(Term);
    
    @output  
    struct FreeVar(Term, String);
    
    @output
    struct Subterm(Term, Term);
    
    // Free variables
    FreeVar(t, x) <- Program(t @ Term::Var(x));
    FreeVar(t, x) <- Program(t @ Term::Lam(bound, body)), 
                     FreeVar(body, x), (x != bound);
    FreeVar(t, x) <- Program(t @ Term::App(e1, e2)),
                     (FreeVar(e1, x) | FreeVar(e2, x));
    
    // Subfact closure gives us all subterms for free
    Subterm(t, t) <- Program(t);
    Subterm(t, sub) <- Subterm(t, Term::Lam(_, body)), Subterm(body, sub);
    Subterm(t, sub) <- Subterm(t, Term::App(e1, _)), Subterm(e1, sub);
    Subterm(t, sub) <- Subterm(t, Term::App(_, e2)), Subterm(e2, sub);
}
```



## Technical Considerations

1. **Memory layout**: Interned IDs should be `Copy` to maintain Crepe's current semantics
2. **Lifetime management**: The intern pool lives for the duration of `run()`
3. **Recursive types**: Need to handle `Box<T>` or similar indirection in enum fields
4. **Backwards compatibility**: Existing programs without `@adt` should work unchanged

## Testing Strategy

Create new test files: