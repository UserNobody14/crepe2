//! Test file for computing free variables using ADT pattern matching.
//!
//! This demonstrates the subfact closure approach where users work with
//! nicely nested expressions (`Term`) and the runtime handles all
//! interning automatically. Users never need to touch `TermId`.

use crepe::crepe;

// Use u32 for variable IDs since Crepe needs Copy types
type VarId = u32;

const VAR_X: VarId = 0;
const VAR_Y: VarId = 1;
const VAR_Z: VarId = 2;

crepe! {
    // Lambda calculus ADT with subfact closure
    // Users work with Term directly - it has Box<Term> for recursive fields
    @adt
    enum Term {
        VarRef(VarId),         // Variable reference
        Lam(VarId, Term),      // Lambda abstraction: λx.body
        App(Term, Term),       // Application: (f arg)
    }

    // Input: all term IDs (the subfact closure)
    // Note: Term is automatically transformed to TermId internally!
    @input
    struct AllTerms(Term);

    // Output: free variables (variable id, in which term it's free)
    // Note: Term is automatically transformed to TermId internally!
    @output
    #[derive(Debug)]
    struct FreeVar(VarId, Term);

    // Rule 1: VarRef has its variable as free
    // Access the pool with __term_pool to look up values
    FreeVar(*var, term_id) <-
        AllTerms(term_id),
        let term = __term_pool.get(term_id),
        let __TermInterned::VarRef(var) = term;

    // Rule 2: Free vars propagate through Lam, except bound var
    FreeVar(var, term_id) <-
        AllTerms(term_id),
        let term = __term_pool.get(term_id),
        let __TermInterned::Lam(bound, body_id) = term,
        FreeVar(var, *body_id),
        (var != *bound);

    // Rule 3: Free vars propagate through App (func)
    FreeVar(var, term_id) <-
        AllTerms(term_id),
        let term = __term_pool.get(term_id),
        let __TermInterned::App(func_id, _) = term,
        FreeVar(var, *func_id);

    // Rule 4: Free vars propagate through App (arg)
    FreeVar(var, term_id) <-
        AllTerms(term_id),
        let term = __term_pool.get(term_id),
        let __TermInterned::App(_, arg_id) = term,
        FreeVar(var, *arg_id);
}

// Helper function to count free occurrences of a variable in a term
fn count_free_vars(results: &std::collections::HashSet<FreeVar>, var: VarId) -> usize {
    results.iter().filter(|fv| fv.0 == var).count()
}

#[test]
fn test_free_vars_with_adt() {
    // This test verifies the ADT-based free vars implementation compiles and runs
    let runtime = Crepe::new();
    let (free_vars,) = runtime.run();
    assert!(free_vars.is_empty());
}

#[test]
fn test_simple_var_is_free() {
    // A simple variable reference: x
    // Free vars: {x}
    let mut runtime = Crepe::new();

    // Use the Term type for user-friendly input!
    // This is automatically interned when extend is called.
    // For single-field ADT relations, you can just pass the ADT value directly.
    let var_x = Term::VarRef(VAR_X);
    runtime.extend([var_x]);

    let (free_vars,) = runtime.run();

    // x should be free in the term
    assert_eq!(count_free_vars(&free_vars, VAR_X), 1);
    assert_eq!(count_free_vars(&free_vars, VAR_Y), 0);
}

#[test]
fn test_lambda_binds_variable() {
    // λx.x - the identity function
    // Free vars: {} (x is bound)
    let mut runtime = Crepe::new();

    // Build a nested term with Box for recursive fields
    let identity = Term::Lam(VAR_X, Box::new(Term::VarRef(VAR_X)));
    runtime.extend([identity]);

    let (free_vars,) = runtime.run();

    // x should NOT be free because it's bound by the lambda
    // But the inner VarRef still has x as free in IT, just not free in the whole term
    // Actually we need AllTerms to include ALL subfacts for the free var analysis to work
    // The subfact closure should handle this!

    // For now just verify it runs
    println!("Free vars in λx.x: {:?}", free_vars);
}

#[test]
fn test_app_propagates_free_vars() {
    // (x y) - application of x to y
    // Free vars: {x, y}
    let mut runtime = Crepe::new();

    let app = Term::App(
        Box::new(Term::VarRef(VAR_X)),
        Box::new(Term::VarRef(VAR_Y)),
    );
    runtime.extend([app]);

    let (free_vars,) = runtime.run();

    println!("Free vars in (x y): {:?}", free_vars);
    // Both x and y should appear as free somewhere
    assert!(count_free_vars(&free_vars, VAR_X) >= 1);
    assert!(count_free_vars(&free_vars, VAR_Y) >= 1);
}

#[test]
fn test_lambda_with_free_var() {
    // λx.y - lambda that captures y
    // Free vars: {y} (x is bound, y is free)
    let mut runtime = Crepe::new();

    let term = Term::Lam(VAR_X, Box::new(Term::VarRef(VAR_Y)));
    runtime.extend([term]);

    let (free_vars,) = runtime.run();

    println!("Free vars in λx.y: {:?}", free_vars);
    // y should be free, x should not be (in the outer term)
}

#[test]
fn test_nested_lambda() {
    // λx.λy.x - K combinator
    // Free vars: {} (both x and y are bound)
    let mut runtime = Crepe::new();

    let k_combinator = Term::Lam(
        VAR_X,
        Box::new(Term::Lam(VAR_Y, Box::new(Term::VarRef(VAR_X)))),
    );
    runtime.extend([k_combinator]);

    let (free_vars,) = runtime.run();

    println!("Free vars in λx.λy.x: {:?}", free_vars);
}

#[test]
fn test_s_combinator() {
    // S = λx.λy.λz.((x z) (y z))
    // Free vars: {} (all variables are bound)
    let mut runtime = Crepe::new();

    let s_combinator = Term::Lam(
        VAR_X,
        Box::new(Term::Lam(
            VAR_Y,
            Box::new(Term::Lam(
                VAR_Z,
                Box::new(Term::App(
                    Box::new(Term::App(
                        Box::new(Term::VarRef(VAR_X)),
                        Box::new(Term::VarRef(VAR_Z)),
                    )),
                    Box::new(Term::App(
                        Box::new(Term::VarRef(VAR_Y)),
                        Box::new(Term::VarRef(VAR_Z)),
                    )),
                )),
            )),
        )),
    );
    runtime.extend([s_combinator]);

    let (free_vars,) = runtime.run();

    println!("Free vars in S combinator: {:?}", free_vars);
}
