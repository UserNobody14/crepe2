// Test basic ADT declaration and interning support
//
// Users work with the user-facing Term type (with Box<Term> for recursive)
// The runtime handles interning automatically.

use crepe::crepe;

crepe! {
    // Declare a simple ADT for expressions
    // Users work with Expr directly (Box<Expr> for recursive fields)
    @adt enum Expr {
        Num(i32),
        Add(Expr, Expr),
    }

    // Relations using the ADT
    // Note: Expr in the relation becomes ExprId internally
    @input
    struct Input(Expr);

    @output
    struct HasNum(Expr);

    // Simple rule - just pass through for now
    HasNum(e) <- Input(e);
}

#[test]
fn test_adt_basic_compiles() {
    // This test verifies that the ADT declaration syntax compiles correctly
    // and generates the expected types
    let runtime = Crepe::new();

    // The macro should generate:
    // - Expr enum with Box<Expr> for recursive fields (user-facing)
    // - __ExprInterned enum with ExprId for recursive fields (internal)
    // - ExprId type (Copy, Hash, Eq)
    // - Intern pool infrastructure

    // For now, just verify the runtime can be created and run
    let (has_num,) = runtime.run();
    assert!(has_num.is_empty());
}

#[test]
fn test_adt_id_is_copy() {
    // ExprId should be Copy since it's just a u32 wrapper
    fn assert_copy<T: Copy>() {}
    assert_copy::<ExprId>();
}

#[test]
fn test_adt_id_is_hash_eq() {
    // ExprId should be Hash and Eq for use in HashSets
    fn assert_hash_eq<T: std::hash::Hash + Eq>() {}
    assert_hash_eq::<ExprId>();
}

#[test]
fn test_user_facing_expr() {
    let mut runtime = Crepe::new();

    // Users create Expr values with Box for recursive fields
    let expr = Expr::Add(
        Box::new(Expr::Num(1)),
        Box::new(Expr::Num(2)),
    );

    // Extend directly - interning happens automatically
    runtime.extend([expr]);

    let (has_num,) = runtime.run();
    assert!(!has_num.is_empty());
}
