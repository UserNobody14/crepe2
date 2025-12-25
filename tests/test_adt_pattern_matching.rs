//! Test file for ADT pattern matching in Datalog rules.
//!
//! This test demonstrates the user-friendly API where:
//! - Users work with nicely nested `Term` values (Box<Term> for recursive)
//! - The runtime handles all interning automatically
//! - Users never need to touch `TermId` types
//!
//! The API:
//! 1. Define an @adt enum Term { ... }
//! 2. Use Term::Variant(...) to create nested terms (with Box for recursive)
//! 3. Call runtime.extend([(term,)]) - interning happens automatically
//! 4. Inside rules, use __term_pool.get(id) to access __TermInterned values

use crepe::crepe;

// Use u32 for variable IDs since Crepe needs Copy types
type VarId = u32;

const VAR_X: VarId = 0;
const VAR_Y: VarId = 1;

crepe! {
    // Lambda calculus ADT
    // Users work with Term directly - Box<Term> is used for recursive fields
    @adt enum Term {
        VarRef(VarId),         // Variable reference
        Lam(VarId, Term),      // Lambda abstraction
        App(Term, Term),       // Application
    }

    // Input: all term IDs (the subfact closure)
    // Note: Term in the relation becomes TermId automatically!
    @input
    struct AllTerms(Term);  // This becomes AllTerms(TermId) internally

    // Output: free variables
    @output
    #[derive(Debug)]
    struct FreeVar(VarId, Term);  // This becomes FreeVar(VarId, TermId)

    // Rule 1: VarRef has its variable as free
    // Inside rules, pool.get() returns &__TermInterned (internal type with TermId)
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

#[test]
fn test_adt_relation_type_transformation() {
    // This test verifies that the types are correctly generated
    // and the user-friendly API works

    // The user works with Term, not TermId!
    let mut runtime = Crepe::new();

    // Build a simple term using the nice nested API
    let term = Term::VarRef(VAR_X);
    runtime.extend([term]);

    let (free_vars,) = runtime.run();

    // x should be free in VarRef(x)
    assert!(!free_vars.is_empty());
    println!("Free vars: {:?}", free_vars);
}

#[test]
fn test_term_types_generated() {
    fn assert_copy<T: Copy>() {}
    fn assert_hash_eq<T: std::hash::Hash + Eq>() {}

    // TermId should be Copy, Hash, Eq (for efficient storage)
    assert_copy::<TermId>();
    assert_hash_eq::<TermId>();

    // Term (user-facing) should be Hash, Eq
    assert_hash_eq::<Term>();
}

#[test]
fn test_user_api_nested_term() {
    let mut runtime = Crepe::new();

    // Build: λx.(x y) - lambda with application inside
    // Users write Term::Variant with Box for recursive fields
    let term = Term::Lam(
        VAR_X,
        Box::new(Term::App(
            Box::new(Term::VarRef(VAR_X)),
            Box::new(Term::VarRef(VAR_Y)),
        )),
    );

    // For single-field ADT relations, just pass the value directly
    runtime.extend([term]);

    let (free_vars,) = runtime.run();

    println!("Free vars in λx.(x y): {:?}", free_vars);
    // y should be free (x is bound)
}
