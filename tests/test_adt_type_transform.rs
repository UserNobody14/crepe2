// Test that ADT types in relations are transformed to ID types internally,
// but users work with the nice user-facing Term type.

use crepe::crepe;

crepe! {
    @adt
    enum Expr {
        Num(i32),
        Add(Expr, Expr),
    }

    // This should become Input(ExprId) internally after transformation
    // But users extend with Expr (the user-facing type with Box<Expr>)
    @input
    struct Input(Expr);

    @output
    struct Output(Expr);

    Output(e) <- Input(e);
}

#[test]
fn test_type_transformation() {
    // Users work with Expr directly, not ExprId
    let mut runtime = Crepe::new();

    // Create a simple expression - no tuple needed for single ADT field
    let expr = Expr::Num(42);
    runtime.extend([expr]);

    let (outputs,) = runtime.run();

    // The output should contain the same ID
    assert_eq!(outputs.len(), 1);
}

#[test]
fn test_nested_expr() {
    let mut runtime = Crepe::new();

    // Create a nested expression: Add(Num(1), Num(2))
    let expr = Expr::Add(
        Box::new(Expr::Num(1)),
        Box::new(Expr::Num(2)),
    );
    runtime.extend([expr]);

    let (outputs,) = runtime.run();

    // With subfact closure, we get ALL subfacts:
    // - Add(Num(1), Num(2))
    // - Num(1)
    // - Num(2)
    assert_eq!(outputs.len(), 3);
}
