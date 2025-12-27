use crepe::crepe;

// These tests exercise Slog-inspired surface features:
// - `!Adt::Variant(...)` (bang) to create/intern subfacts during rule evaluation
// - `?Adt::Variant(...)` (question-mark) to reference an existing subfact from a rule head
// - Using an ADT name as a 1-arity pseudo-relation over its subfacts: `Adt(Adt::Variant(...))`
// - `@input @adt` and `@output @adt` tags

mod qmark_in_head {
    use super::*;

    crepe! {
        @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        @input
        struct Root(List);

        @output
        struct HasNil(List);

        // If Nil exists as a subfact, we can reference it directly in the head via `?`.
        HasNil(?List::Nil) <- Root(_);
    }

    #[test]
    fn test_qmark_subfact_lookup_in_head() {
        let mut rt = Crepe::new();
        rt.extend([List::Cons(1, Box::new(List::Nil))]);
        let (has_nil,) = rt.run();
        assert_eq!(has_nil.len(), 1);
    }
}

mod bang_creates_subfact {
    use super::*;

    crepe! {
        @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        @input
        struct Root(List);

        @output
        struct Made(List);

        // Create a new list node during evaluation.
        Made(list_id) <- Root(_), let list_id = !List::Cons(42, List::Nil);
    }

    #[test]
    fn test_bang_interns_new_subfact() {
        let mut rt = Crepe::new();
        rt.extend([List::Nil]);
        let (made,) = rt.run();
        assert_eq!(made.len(), 1);
    }
}

mod adt_as_relation {
    use super::*;

    crepe! {
        @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        @input
        struct Root(List);

        @output
        struct Head(i32);

        // Iterate over all subfacts of type List.
        Head(h) <- List(List::Cons(h, _));
    }

    #[test]
    fn test_adt_pseudo_relation_iterates_subfacts() {
        let mut rt = Crepe::new();
        let list = List::Cons(1, Box::new(List::Cons(2, Box::new(List::Nil))));
        rt.extend([list]);
        let (heads,) = rt.run();
        // Two cons cells: heads are 1 and 2.
        assert_eq!(heads.len(), 2);
        assert!(heads.contains(&Head(1)));
        assert!(heads.contains(&Head(2)));
    }
}

mod input_output_adt_tags {
    use super::*;

    crepe! {
        @input @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        @output
        struct Head(i32);

        @output @adt
        enum OutList {
            Nil,
            Cons(i32, OutList),
        }

        // Produce heads from the input-ADT subfact relation.
        Head(h) <- List(List::Cons(h, _));

        @output
        struct Done(bool);

        // Ensure OutList is subfact-closed and returned via @output @adt.
        // We create an OutList subfact during evaluation.
        Done(true) <- (true), !OutList::Cons(9, OutList::Nil);
    }

    #[test]
    fn test_input_adt_and_output_adt() {
        let mut rt = Crepe::new();
        let list = List::Cons(7, Box::new(List::Cons(8, Box::new(List::Nil))));
        rt.extend([list]);
        let (heads, _done, out_lists) = rt.run();
        assert_eq!(heads.len(), 2);
        assert!(heads.contains(&Head(7)));
        assert!(heads.contains(&Head(8)));

        // OutList output contains at least Nil and the created Cons.
        assert!(out_lists.contains(&OutList::Nil));
        assert!(out_lists.iter().any(|v| matches!(v, OutList::Cons(9, _))));
    }
}


