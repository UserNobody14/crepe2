//! Test file for list operations inspired by Slog tutorials.
//!
//! This demonstrates how to work with recursive list structures in Datalog
//! using the subfact closure pattern.
//!
//! In Slog, lists are represented as nested facts:
//! ```slog
//! (lst 1 (lst 2 (lst 3 (nil))))
//! ```
//!
//! We represent this with an ADT:
//! ```rust
//! enum List {
//!     Nil,
//!     Cons(i32, List),
//! }
//! ```

#![allow(irrefutable_let_patterns)]

use crepe::crepe;

// ============================================================================
// Basic List ADT and Length Computation
// ============================================================================

mod length {
    use super::*;

    crepe! {
        // List ADT - singly linked list
        @adt
        enum List {
            Nil,
            Cons(i32, List),  // (head, tail)
        }

        // Input: list we want to compute length for
        // The subfact closure automatically includes all sublists
        @input
        struct InputList(List);

        // Length result: (list_id, length)
        @output
        #[derive(Debug)]
        struct Length(List, i32);

        // Base case: length of Nil is 0
        Length(list_id, 0) <-
            InputList(List::Nil);

        // Recursive case: length of Cons(_, tail) is 1 + length(tail)
        Length(list_id, len + 1) <-
            InputList(List::Cons(_, tail_id)),
            Length(tail_id, len);
    }

    #[test]
    fn test_length_empty() {
        let mut runtime = Crepe::new();
        runtime.extend([List::Nil]);
        let (lengths,) = runtime.run();

        // Should have length 0 for Nil
        assert_eq!(lengths.len(), 1);
        let length: i32 = lengths.iter().next().unwrap().1;
        assert_eq!(length, 0);
    }

    #[test]
    fn test_length_single() {
        let mut runtime = Crepe::new();
        // List: [1]
        let list = List::Cons(1, Box::new(List::Nil));
        runtime.extend([list]);
        let (lengths,) = runtime.run();

        // Should have lengths for both Cons and Nil
        // Cons(1, Nil) -> length 1
        // Nil -> length 0
        assert_eq!(lengths.len(), 2);

        // Find the length of the full list (should be 1)
        let max_len = lengths.iter().map(|l| l.1).max().unwrap();
        assert_eq!(max_len, 1);
    }

    #[test]
    fn test_length_three_elements() {
        let mut runtime = Crepe::new();
        // List: [1, 2, 3]
        let list = List::Cons(
            1,
            Box::new(List::Cons(
                2,
                Box::new(List::Cons(3, Box::new(List::Nil))),
            )),
        );
        runtime.extend([list]);
        let (lengths,) = runtime.run();

        // Should have 4 length facts (one for each sublist)
        assert_eq!(lengths.len(), 4);

        // The max length should be 3
        let max_len = lengths.iter().map(|l| l.1).max().unwrap();
        assert_eq!(max_len, 3);

        println!("Lengths: {:?}", lengths);
    }
}

// ============================================================================
// Sum of List Elements
// ============================================================================

mod sum {
    use super::*;

    crepe! {
        @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        @input
        struct InputList(List);

        // Sum result: (list_id, sum)
        @output
        #[derive(Debug)]
        struct Sum(List, i32);

        // Base case: sum of Nil is 0
        Sum(list_id, 0) <-
            InputList(List::Nil);

        // Recursive case: sum of Cons(head, tail) is head + sum(tail)
        Sum(list_id, head + tail_sum) <-
            InputList(List::Cons(head, tail_id)),
            Sum(tail_id, tail_sum);
    }

    #[test]
    fn test_sum_empty() {
        let mut runtime = Crepe::new();
        runtime.extend([List::Nil]);
        let (sums,) = runtime.run();

        assert_eq!(sums.len(), 1);
        let sum = sums.iter().next().unwrap().1;
        assert_eq!(sum, 0);
    }

    #[test]
    fn test_sum_list() {
        let mut runtime = Crepe::new();
        // List: [1, 2, 3, 4] -> sum = 10
        let list = List::Cons(
            1,
            Box::new(List::Cons(
                2,
                Box::new(List::Cons(
                    3,
                    Box::new(List::Cons(4, Box::new(List::Nil))),
                )),
            )),
        );
        runtime.extend([list]);
        let (sums,) = runtime.run();

        // The max sum should be 10 (1+2+3+4)
        let max_sum = sums.iter().map(|s| s.1).max().unwrap();
        assert_eq!(max_sum, 10);

        println!("Sums: {:?}", sums);
    }
}

// ============================================================================
// Map: Apply a transformation to each element
// ============================================================================

mod map_double {
    use super::*;

    crepe! {
        @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        @input
        struct InputList(List);

        // Result of doubling each element
        @output
        #[derive(Debug)]
        struct DoubledElement(List, i32);

        // Extract and double each element
        DoubledElement(list_id, head * 2) <-
            InputList(List::Cons(head, _));
    }

    #[test]
    fn test_double_elements() {
        let mut runtime = Crepe::new();
        // List: [1, 2, 3]
        let list = List::Cons(
            1,
            Box::new(List::Cons(
                2,
                Box::new(List::Cons(3, Box::new(List::Nil))),
            )),
        );
        runtime.extend([list]);
        let (doubled,) = runtime.run();

        // Should have doubled values: 2, 4, 6
        let values: std::collections::HashSet<_> = doubled.iter().map(|d| d.1).collect();
        assert!(values.contains(&2));
        assert!(values.contains(&4));
        assert!(values.contains(&6));

        println!("Doubled: {:?}", doubled);
    }
}

// ============================================================================
// Filter: Extract elements matching a predicate
// ============================================================================

mod filter_positive {
    use super::*;

    crepe! {
        @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        @input
        struct InputList(List);

        // Positive elements in the list
        @output
        #[derive(Debug)]
        struct PositiveElement(i32);

        // Extract positive elements - clean pattern matching syntax!
        PositiveElement(head) <-
            InputList(List::Cons(head, _)),
            (head > 0);
    }

    #[test]
    fn test_filter_positive() {
        let mut runtime = Crepe::new();
        // List: [-1, 2, -3, 4, 0]
        let list = List::Cons(
            -1,
            Box::new(List::Cons(
                2,
                Box::new(List::Cons(
                    -3,
                    Box::new(List::Cons(
                        4,
                        Box::new(List::Cons(0, Box::new(List::Nil))),
                    )),
                )),
            )),
        );
        runtime.extend([list]);
        let (positives,) = runtime.run();

        let values: std::collections::HashSet<_> = positives.iter().map(|p| p.0).collect();
        assert_eq!(values.len(), 2); // Only 2 and 4 are positive
        assert!(values.contains(&2));
        assert!(values.contains(&4));

        println!("Positives: {:?}", positives);
    }
}

// ============================================================================
// Maximum Element
// ============================================================================

mod max_element {
    use super::*;

    crepe! {
        @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        @input
        struct InputList(List);

        // All elements in the list
        struct Element(i32);

        // Helper: there exists a greater element
        struct GreaterExists(i32);

        // Maximum element (no greater element exists)
        @output
        #[derive(Debug)]
        struct Maximum(i32);

        // Extract all elements
        Element(head) <-
            InputList(List::Cons(head, _));

        GreaterExists(x) <-
            Element(x),
            Element(y),
            (y > x);

        // An element is the maximum if no other element is greater
        Maximum(x) <-
            Element(x),
            !GreaterExists(x);
    }

    #[test]
    fn test_maximum() {
        let mut runtime = Crepe::new();
        // List: [3, 1, 4, 1, 5, 9, 2, 6]
        let list = List::Cons(
            3,
            Box::new(List::Cons(
                1,
                Box::new(List::Cons(
                    4,
                    Box::new(List::Cons(
                        1,
                        Box::new(List::Cons(
                            5,
                            Box::new(List::Cons(
                                9,
                                Box::new(List::Cons(
                                    2,
                                    Box::new(List::Cons(6, Box::new(List::Nil))),
                                )),
                            )),
                        )),
                    )),
                )),
            )),
        );
        runtime.extend([list]);
        let (maximums,) = runtime.run();

        assert_eq!(maximums.len(), 1);
        let max = maximums.iter().next().unwrap().0;
        assert_eq!(max, 9);

        println!("Maximum: {:?}", maximums);
    }
}

// ============================================================================
// Member Check - demonstrating demand-driven pattern
// ============================================================================

#[allow(unused_variables)]
mod member {
    use super::*;

    crepe! {
        @adt
        enum List {
            Nil,
            Cons(i32, List),
        }

        // Input list
        @input
        struct InputList(List);

        // Query: check if element is in list
        // This is the "demand" - we create this to trigger computation
        @input
        struct MemberQueryInput(i32);

        // Internal demand propagation (derived, not input)
        struct MemberQuery(i32, List);

        // Result: (element, list, is_member)
        @output
        #[derive(Debug)]
        struct Member(i32, List, bool);

        // Initialize query for the input list
        MemberQuery(x, list_id) <-
            MemberQueryInput(x),
            InputList(list_id);

        // Base case: nothing is a member of Nil
        Member(x, list_id, false) <-
            MemberQuery(x, list_id),
            InputList(List::Nil);

        // Found: x is the head of the list
        Member(x, list_id, true) <-
            MemberQuery(x, list_id),
            InputList(List::Cons(head, _)),
            (x == head);

        // Recursive: x is not the head, propagate query to tail
        MemberQuery(x, tail_id) <-
            MemberQuery(x, _list_id),
            InputList(List::Cons(head, tail_id)),
            (x != head);

        // Propagate result back up
        Member(x, list_id, result) <-
            MemberQuery(x, list_id),
            let List::Cons(head, tail_id) = list_id,
            (x != head),
            Member(x, tail_id, result);
    }

    #[test]
    fn test_member_found() {
        let mut runtime = Crepe::new();
        // List: [1, 2, 3]
        let list = List::Cons(
            1,
            Box::new(List::Cons(
                2,
                Box::new(List::Cons(3, Box::new(List::Nil))),
            )),
        );
        runtime.extend([list]);
        runtime.extend([MemberQueryInput(2)]); // Check if 2 is in list

        let (members,) = runtime.run();

        // Should find that 2 is a member
        let found_true = members.iter().any(|m| m.0 == 2 && m.2 == true);
        assert!(found_true, "2 should be found in list");

        println!("Member results: {:?}", members);
    }

    #[test]
    fn test_member_not_found() {
        let mut runtime = Crepe::new();
        // List: [1, 2, 3]
        let list = List::Cons(
            1,
            Box::new(List::Cons(
                2,
                Box::new(List::Cons(3, Box::new(List::Nil))),
            )),
        );
        runtime.extend([list]);
        runtime.extend([MemberQueryInput(5)]); // Check if 5 is in list

        let (members,) = runtime.run();

        // Should find that 5 is NOT a member (result is false at Nil)
        let found_false = members.iter().any(|m| m.0 == 5 && m.2 == false);
        assert!(found_false, "5 should not be found in list");

        println!("Member results: {:?}", members);
    }
}

// ============================================================================
// Slog-ish list ops using “call ADTs” + `!` (bang) to model Slog’s do-* idioms.
//
// This is intentionally shaped like the Slog snippets:
// - `(do-length lst)` becomes `DoLength::Call(lst_id)` (interned via `!`)
// - results are keyed by call-id, e.g. `Length(call_id, n)`
// - recursion “calls” the rest via `let tail_call = !DoLength::Call(tail_id)`
// - `{input-list}` splicing is approximated by iterating `InputList(list_id)`
// ============================================================================

mod slogish {
    use super::*;

    // --------------------
    // Length
    // --------------------
    mod length {
        use super::*;

        crepe! {
            @adt
            enum List {
                Nil,
                Cons(i32, List),
            }

            // “input-list”
            //
            // We deliberately include a dummy boolean so this input relation does NOT get automatic
            // subfact-closure seeding of all sublists (we want only the root list, like Slog’s input-list).
            @input
            struct InputList(bool, List);

            // (do-length lst) as a call-fact
            @adt
            enum DoLength {
                Call(ListId),
            }

            // (length (do-length lst) n)
            @output
            struct Length(DoLengthId, i32);

            // “print-length-res”
            @output
            struct PrintLengthRes(i32);

            // Root call(s) seeded from input; separated so printing can wait on Length facts.
            struct RootCall(DoLengthId);
            struct Started(bool);

            // Base case: (nil) -> 0
            Length(dolength_id, 0) <-
                DoLength(DoLength::Call(list_id)),
                Started(true),
                let List::Nil = list_id;

            // Call expansion (Slog-ish): whenever we see a cons list, "call" do-length on its tail.
            struct Progress(bool);
            Progress(true) <-
                DoLength(DoLength::Call(list_id)),
                Started(true),
                let List::Cons(_hd, tail_id) = list_id,
                !DoLength::Call(tail_id);

            // Step: (list hd rst) -> 1 + length(rst)
            Length(dolength_id, len_rst + 1) <-
                DoLength(DoLength::Call(list_id)),
                Started(true),
                let List::Cons(_hd, tail_id) = list_id,
                let tail_call = !DoLength::Call(tail_id),
                Length(tail_call, len_rst);

            // Seed a call for each input list
            RootCall(call_id) <-
                InputList(_, list_id),
                let call_id = !DoLength::Call(list_id),
                (true);

            Started(true) <- RootCall(_);

            // Print once Length exists (semi-naive-friendly)
            PrintLengthRes(res) <-
                RootCall(call_id),
                Length(call_id, res);
        }

        #[test]
        fn test_slogish_length() {
            let mut rt = Crepe::new();
            let list = List::Cons(
                1,
                Box::new(List::Cons(2, Box::new(List::Cons(3, Box::new(List::Nil))))),
            );
            rt.extend([(true, list)]);
            let (_lengths, printed) = rt.run();
            assert_eq!(printed.len(), 1);
            assert!(printed.contains(&PrintLengthRes(3)));
        }
    }

    // --------------------
    // Member
    // --------------------
    mod member {
        use super::*;

        crepe! {
            @adt
            enum List {
                Nil,
                Cons(i32, List),
            }

            @input
            struct InputList(bool, List);

            // Query element (like the literal `2` in the Slog example)
            @input
            struct Query(i32);

            @adt
            enum DoMember {
                Call(i32, ListId),
            }

            @output
            struct Member(DoMemberId, bool);

            @output
            struct PrintMemberRes(bool);

            struct RootCall(DoMemberId);
            struct Started(bool);

            // nil -> false
            Member(domember_id, false) <-
                DoMember(DoMember::Call(_x, list_id)),
                Started(true),
                let List::Nil = list_id;

            // head matches -> true
            Member(domember_id, true) <-
                DoMember(DoMember::Call(x, list_id)),
                Started(true),
                let List::Cons(hd, _rst) = list_id,
                (hd == x);

            // recurse: head != x -> propagate result from tail
            Member(domember_id, res) <-
                DoMember(DoMember::Call(x, list_id)),
                Started(true),
                let List::Cons(hd, rst) = list_id,
                (hd != x),
                let tail_call = !DoMember::Call(x, rst),
                Member(tail_call, res);

            // Call expansion (Slog-ish): if head != x, "call" do-member on tail.
            struct Progress(bool);
            Progress(true) <-
                DoMember(DoMember::Call(x, list_id)),
                Started(true),
                let List::Cons(hd, rst) = list_id,
                (hd != x),
                !DoMember::Call(x, rst);

            // driver
            RootCall(call_id) <-
                Query(x),
                InputList(_, list_id),
                let call_id = !DoMember::Call(x, list_id),
                (true);

            Started(true) <- RootCall(_);

            PrintMemberRes(res) <-
                RootCall(call_id),
                Member(call_id, res);
        }

        #[test]
        fn test_slogish_member_true() {
            let mut rt = Crepe::new();
            let list = List::Cons(
                1,
                Box::new(List::Cons(2, Box::new(List::Cons(3, Box::new(List::Nil))))),
            );
            rt.extend([(true, list)]);
            rt.extend([Query(2)]);
            let (_member, printed) = rt.run();
            assert!(printed.contains(&PrintMemberRes(true)));
        }

        #[test]
        fn test_slogish_member_false() {
            let mut rt = Crepe::new();
            let list = List::Cons(
                1,
                Box::new(List::Cons(2, Box::new(List::Cons(3, Box::new(List::Nil))))),
            );
            rt.extend([(true, list)]);
            rt.extend([Query(42)]);
            let (_member, printed) = rt.run();
            assert!(printed.contains(&PrintMemberRes(false)));
        }
    }

    // --------------------
    // Append element
    // --------------------
    mod append {
        use super::*;

        crepe! {
            @adt
            enum List {
                Nil,
                Cons(i32, List),
            }

            @input
            struct InputList(bool, List);

            @input
            struct ToAppend(i32);

            @adt
            enum DoAppend {
                Call(ListId, i32),
            }

            // append(call, out_list_id)
            @output
            struct Append(DoAppendId, ListId);

            @output
            struct PrintAppendRes(ListId);

            struct RootCall(DoAppendId);
            struct Started(bool);

            // nil -> (list x (nil))
            Append(doappend_id, out_id) <-
                DoAppend(DoAppend::Call(list_id, x)),
                Started(true),
                let List::Nil = list_id,
                let out_id = !List::Cons(x, List::Nil);

            // Call expansion (Slog-ish): expand append calls down the tail.
            struct Progress(bool);
            Progress(true) <-
                DoAppend(DoAppend::Call(list_id, x)),
                Started(true),
                let List::Cons(_hd, tail_id) = list_id,
                !DoAppend::Call(tail_id, x);

            // cons -> cons(hd, append(tail))
            Append(doappend_id, out_id) <-
                DoAppend(DoAppend::Call(list_id, x)),
                Started(true),
                let List::Cons(hd, tail_id) = list_id,
                let tail_call = !DoAppend::Call(tail_id, x),
                Append(tail_call, tail_appended),
                let out_id = !List::Cons(hd, tail_appended);

            // driver
            RootCall(call_id) <-
                InputList(_, list_id),
                ToAppend(x),
                let call_id = !DoAppend::Call(list_id, x),
                (true);

            Started(true) <- RootCall(_);

            PrintAppendRes(out_id) <-
                RootCall(call_id),
                Append(call_id, out_id);
        }

        #[test]
        fn test_slogish_append() {
            let mut rt = Crepe::new();
            let list = List::Cons(1, Box::new(List::Cons(2, Box::new(List::Nil))));
            rt.extend([(true, list)]);
            rt.extend([ToAppend(4)]);
            let (_append, printed) = rt.run();
            assert_eq!(printed.len(), 1);
        }
    }

    // --------------------
    // Reverse (Slog-ish “call ADT”, but implemented with an accumulator to avoid
    // cross-stratum ordering issues between reverse/append in semi-naive Crepe).
    // --------------------
    mod reverse {
        use super::*;

        crepe! {
            @adt
            enum List {
                Nil,
                Cons(i32, List),
            }

            @input
            struct InputList(bool, List);

            // (do-reverse lst acc)
            @adt
            enum DoReverse {
                Call(ListId, ListId),
            }

            @output
            struct Reverse(DoReverseId, ListId);

            @output
            struct PrintReverseRes(ListId);

            struct RootCall(DoReverseId);
            struct Started(bool);

            // Base: reverse(nil, acc) = acc
            Reverse(doreverse_id, out_id) <-
                DoReverse(DoReverse::Call(list_id, acc)),
                Started(true),
                let List::Nil = list_id,
                let out_id = acc;

            // Call expansion: reverse(cons(hd, tl), acc) calls reverse(tl, cons(hd, acc))
            struct Progress(bool);
            Progress(true) <-
                DoReverse(DoReverse::Call(list_id, acc)),
                Started(true),
                let List::Cons(hd, tail_id) = list_id,
                let new_acc = !List::Cons(hd, acc),
                !DoReverse::Call(tail_id, new_acc);

            // Step: wait for reverse(tail, new_acc) to return
            Reverse(doreverse_id, out_id) <-
                DoReverse(DoReverse::Call(list_id, acc)),
                Started(true),
                let List::Cons(hd, tail_id) = list_id,
                let new_acc = !List::Cons(hd, acc),
                let tail_call = !DoReverse::Call(tail_id, new_acc),
                Reverse(tail_call, out_id);

            // driver: seed (acc = nil)
            RootCall(call_id) <-
                InputList(_, list_id),
                let acc0 = !List::Nil,
                let call_id = !DoReverse::Call(list_id, acc0),
                (true);

            Started(true) <- RootCall(_);

            PrintReverseRes(out_id) <-
                RootCall(call_id),
                Reverse(call_id, out_id);
        }

        #[test]
        fn test_slogish_reverse() {
            let mut rt = Crepe::new();
            let list = List::Cons(
                1,
                Box::new(List::Cons(2, Box::new(List::Cons(3, Box::new(List::Nil))))),
            );
            rt.extend([(true, list)]);
            let (_reverse, printed) = rt.run();
            assert_eq!(printed.len(), 1);
        }
    }
}

