// Test recursive ADT support - Lambda calculus expressions
//
// Users work with the user-facing Term type (Box<Term> for recursive)

use crepe::crepe;

type VarName = u32; // Use u32 for variable names since Crepe needs Copy types

crepe! {

    // Input: the program AST
    @input
    struct Program(Term);

    @output
    struct HasProgram(bool);
    // Lambda calculus term ADT
    // Users work with Term directly (Box<Term> for recursive fields)
    @adt
    enum Term {
        Var(VarName),
        Lam(VarName, Term),  // Lambda abstraction: λx.body
        App(Term, Term),     // Application: (f arg)
    }

    // Simple rule to verify the ADT works
    HasProgram(true) <- Program(_);
}

#[test]
fn test_lambda_calculus_adt_compiles() {
    // Verify the lambda calculus ADT structure compiles
    let runtime = Crepe::new();
    let (has_program,) = runtime.run();

    // No program input, so empty output
    assert!(has_program.is_empty());
}

#[test]
fn test_user_facing_term() {
    let mut runtime = Crepe::new();

    // Create a lambda term: λx.x (identity function)
    let identity = Term::Lam(0, Box::new(Term::Var(0)));

    // Extend directly - interning happens automatically
    runtime.extend([identity]);

    let (has_program,) = runtime.run();
    assert!(!has_program.is_empty());
}

#[test]
fn test_term_id_properties() {
    // TermId should be Copy, Clone, Hash, Eq, Default
    fn assert_properties<T: Copy + Clone + std::hash::Hash + Eq + Default>() {}
    assert_properties::<TermId>();

    // Should be debuggable
    let id = TermId::default();
    let debug_str = format!("{:?}", id);
    assert!(debug_str.contains("TermId"));
}

#[test]
fn test_term_enum_is_hashable() {
    use std::collections::HashSet;

    let mut set = HashSet::new();

    // User-facing Term uses Box for recursive fields
    set.insert(Term::Var(0));
    set.insert(Term::Lam(1, Box::new(Term::Var(0))));
    set.insert(Term::App(
        Box::new(Term::Var(0)),
        Box::new(Term::Var(1)),
    ));

    assert_eq!(set.len(), 3);
}
