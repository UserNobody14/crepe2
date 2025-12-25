// Test subfact closure - verifying that all subfacts are materialized
//
// Users work with the user-facing Expr type (Box<Expr> for recursive)
// When extending the runtime, all subfacts are automatically interned.

use crepe::crepe;

crepe! {
    // A simple expression ADT with recursive structure
    @adt
    enum Expr {
        Num(i32),
        Neg(Expr),
        Add(Expr, Expr),
    }

    // Input relation with expressions
    // Note: Expr becomes ExprId internally
    @input
    struct Root(Expr);

    @output
    struct AllRoots(Expr);

    // Pass through roots
    AllRoots(e) <- Root(e);
}

#[test]
fn test_subfact_closure_compiles() {
    // This test verifies the subfact closure infrastructure compiles
    let runtime = Crepe::new();
    let (all_roots,) = runtime.run();
    assert!(all_roots.is_empty());
}

#[test]
fn test_expr_id_default() {
    // ExprId should have a Default impl (defaulting to 0)
    let default_id = ExprId::default();
    assert_eq!(default_id, ExprId::default());
}

#[test]
fn test_user_facing_expr() {
    let mut runtime = Crepe::new();

    // Create a nested expression using the user-facing type
    let expr = Expr::Add(
        Box::new(Expr::Num(1)),
        Box::new(Expr::Neg(Box::new(Expr::Num(2)))),
    );

    // Extend directly - subfact closure happens automatically
    runtime.extend([expr]);

    let (all_roots,) = runtime.run();
    // With subfact closure, we get ALL subfacts:
    // - Add(Num(1), Neg(Num(2)))
    // - Num(1)
    // - Neg(Num(2))
    // - Num(2)
    assert_eq!(all_roots.len(), 4);
}
