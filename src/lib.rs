//! Crepe is a library that allows you to write declarative logic programs in
//! Rust, with a [Datalog](https://en.wikipedia.org/wiki/Datalog)-like syntax.
//! It provides a procedural macro that generates efficient, safe code and
//! interoperates seamlessly with Rust programs.
//!
//! # Documentation
//! See the [`crepe!`](macro.crepe.html) macro for detailed documentation.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate proc_macro;

mod intern;
mod parse;
mod strata;

use proc_macro::TokenStream;
use proc_macro_error::{abort, emit_error, proc_macro_error};
use quote::{format_ident, quote, quote_spanned};
use std::collections::{HashMap, HashSet};
use std::fmt::{self, Display, Formatter};
use syn::{parse_macro_input, spanned::Spanned, Expr, Ident, Lifetime, Pat, Type};

use intern::generate_adt_interning;
use parse::{AdtDecl, Clause, Fact, FactField, For, Program, Relation, RelationType, Rule};
use strata::Strata;

/// The main macro, which lets you write a Datalog program declaratively.
///
/// # Example
/// A program to calculate transitive closure might be written as:
/// ```
/// mod datalog {
///     use crepe::crepe;
///
///     crepe! {
///         @input
///         struct Edge(i32, i32);
///
///         @output
///         struct Tc(i32, i32);
///
///         Tc(x, y) <- Edge(x, y);
///         Tc(x, z) <- Edge(x, y), Tc(y, z);
///     }
///
///     pub fn run(edges: &[(i32, i32)]) -> Vec<(i32, i32)> {
///         let mut runtime = Crepe::new();
///         runtime.extend(edges.iter().map(|&(a, b)| Edge(a, b)));
///         let (tc,) = runtime.run();
///         tc.into_iter().map(|Tc(a, b)| (a, b)).collect()
///     }
/// }
/// # fn main() {}
/// ```
///
/// # Generated Code
/// Each `struct` in the program is turned into a Datalog relation, while each
/// line of the form `goal <- clause1, clause2, ...;` or `fact;` defines a
/// logic programming rule that is used to derive new relations.
///
/// In addition to the relation structs, the macro also defines a `Crepe`
/// struct representing the runtime. This is the primary way that you interact
/// with Crepe. It provides a couple methods and traits (here `Rel` is a
/// placeholder for the name of your relation):
///
/// - `Crepe::new()`: construct a new runtime
/// - Implements `std::iter::Extend<Rel>` for each @input struct.
///   - `Crepe::extend(&mut self, iter: impl IntoIterator<Item = Rel>)`
/// - Implements `std::iter::Extend<&'a Rel>` for each @input struct.
///   - `Crepe::extend(&mut self, iter: impl IntoIterator<Item = &'a Rel>)`
/// - `Crepe::run(self)`: evaluates the Datalog program on the given inputs,
///   consuming the runtime object, and returns a tuple of `HashSet<Rel>`s
///   containing the final derived @output structs.
/// - `Crepe::run_with_hasher::<S: BuildHasher + Default>(self)`: similar to the
///   `run` method, but internally uses a custom hasher.
///
/// In order for the engine to work, all relations must be tuple structs, and
/// they automatically derive the `Eq`, `PartialEq`, `Hash`, `Copy`, and
/// `Clone` traits. This is necessary in order to create efficient indices that
/// are used in Datalog evaluation. If you want to use Crepe with types that
/// do not implement `Copy`, consider passing references instead.
///
/// # Datalog Syntax Extensions
/// This library supports arbitrary Rust expression syntax within rules for
/// constructing new relations, as well as Boolean expressions that are
/// evaluated directly as clauses in rules. Basically, this gives you seamless
/// Rust interoperability within your Datalog programs.
///
/// For instance, here is a program that calculates the first 25 Fibonacci
/// numbers using arithmetic functors:
/// ```
/// # mod datalog {
/// #     use crepe::crepe;
/// crepe! {
///     @output
///     struct Fib(u32, u32);
///
///     Fib(0, 0) <- (true);
///     Fib(1, 1); // shorthand for `Fib(1, 1) <- (true);`
///
///     Fib(n + 2, x + y) <- Fib(n, x), Fib(n + 1, y), (n + 2 <= 25);
/// }
/// #     pub fn run() -> Vec<(u32, u32)> {
/// #         let (fib,) = Crepe::new().run();
/// #         let mut output: Vec<_> = fib.into_iter().map(|Fib(x, y)| (x, y)).collect();
/// #         output.sort();
/// #         output
/// #     }
/// # }
/// #
/// # fn main() {
/// #     let results = datalog::run();
/// #     assert_eq!(
/// #         results,
/// #         [
/// #             (0, 0),
/// #             (1, 1),
/// #             (2, 1),
/// #             (3, 2),
/// #             (4, 3),
/// #             (5, 5),
/// #             (6, 8),
/// #             (7, 13),
/// #             (8, 21),
/// #             (9, 34),
/// #             (10, 55),
/// #             (11, 89),
/// #             (12, 144),
/// #             (13, 233),
/// #             (14, 377),
/// #             (15, 610),
/// #             (16, 987),
/// #             (17, 1597),
/// #             (18, 2584),
/// #             (19, 4181),
/// #             (20, 6765),
/// #             (21, 10946),
/// #             (22, 17711),
/// #             (23, 28657),
/// #             (24, 46368),
/// #             (25, 75025)
/// #         ]
/// #     );
/// # }
/// ```
/// Note that all Boolean conditions within the clauses of rules are evaluated
/// in-place, and they must be surrounded by parentheses.
///
/// We also support let-bindings in rules, including bindings that destructure
/// their arguments conditionally. See `tests/test_destructure.rs` for an
/// example of this.
/// ```
/// # use crepe::crepe;
/// crepe! {
///     @input
///     struct Value<'a>(&'a str);
///
///     @output
/// #   #[derive(Debug)]
///     struct Squared(i32, i32);
///
///     Squared(n, x) <-
///         Value(string),
///         let Ok(n) = string.parse(),
///         let x = n * n;
/// }
/// # fn main() {
/// #     let mut rt = Crepe::new();
/// #     rt.extend([Value("hello"), Value("42")]);
/// #     let (squared,) = rt.run();
/// #     assert_eq!(squared.into_iter().collect::<Vec<_>>(), [Squared(42, 1764)]);
/// # }
/// ```
/// The last built-in control flow feature is iteration over data. Rules can
/// enumerate values from an iterator, allowing them to use data from outside of
/// Crepe without having to convert functions to use work-arounds. For example,
/// to access the characters of a string, you could write:
/// ```
/// # use crepe::crepe;
/// crepe! {
///     @input
///     struct Name<'a>(&'a str);
///
///     @output
///     struct NameContainsLetter<'a>(&'a str, char);
///
///     NameContainsLetter(name, letter) <- Name(name), for letter in name.chars();
/// }
/// ```
///
/// # Evaluation Mode
/// All generated code uses semi-naive evaluation (see Chapter 3 of _Datalog
/// and Recursive Query Processing_), and it is split into multiple strata to
/// enable stratified negation. For example, we can extend the first example to
/// also compute the complement of transitive closure in a graph:
/// ```
/// mod datalog {
///     use crepe::crepe;
///
///     crepe! {
///         @input
///         struct Edge(i32, i32);
///
///         @output
///         struct Tc(i32, i32);
///
///         struct Node(i32);
///
///         @output
///         struct NotTc(i32, i32);
///
///         Tc(x, y) <- Edge(x, y);
///         Tc(x, z) <- Edge(x, y), Tc(y, z);
///
///         Node(x) <- Edge(x, _);
///         Node(x) <- Edge(_, x);
///         NotTc(x, y) <- Node(x), Node(y), !Tc(x, y);
///     }
///
///     pub fn run(edges: &[(i32, i32)]) -> (Vec<(i32, i32)>, Vec<(i32, i32)>) {
///         let mut runtime = Crepe::new();
///         runtime.extend(edges.iter().map(|&(a, b)| Edge(a, b)));
///         let (tc, not_tc) = runtime.run();
///         (
///             tc.into_iter().map(|Tc(a, b)| (a, b)).collect(),
///             not_tc.into_iter().map(|NotTc(a, b)| (a, b)).collect(),
///         )
///     }
/// }
/// # fn main() {}
/// ```
///
/// # Lifetimes and Attributes
/// This macro allows you to specify attributes, visibility modifiers, and
/// lifetimes on the relation structs. These can include additional `derive`
/// attributes, and lifetimes can be used to construct relations that include
/// non-owning references. The following example computes suffixes of words.
/// ```
/// use crepe::crepe;
///
/// crepe! {
///     @input
///     struct Word<'a>(&'a str);
///
///     @output
///     #[derive(Debug)]
///     struct Suffix<'a>(&'a str);
///
///     Suffix(w) <- Word(w);
///     Suffix(&w[1..]) <- Suffix(w), (!w.is_empty());
/// }
///
/// fn main() {
///     let mut runtime = Crepe::new();
///     runtime.extend([Word("banana"), Word("bandana")]);
///     let (suffixes,) = runtime.run();
///     println!("{:?}", suffixes);
/// }
/// ```
/// We also support the `ref` keyword for binding a variable by reference rather
/// than copying it, which can improve performance in some cases.
///
/// # Hygiene
/// In addition to the relation structs, this macro generates implementations
/// of a public struct named `Crepe` for the runtime. It is recommended to place
/// each Datalog program within its own module to prevent name collisions.
#[proc_macro]
#[proc_macro_error]
pub fn crepe(input: TokenStream) -> TokenStream {
    let program = parse_macro_input!(input as Program);
    let context = Context::new(program);

    let adt_decls = make_adt_decls(&context);
    let struct_decls = make_struct_decls(&context);
    let runtime_decl = make_runtime_decl(&context);
    let runtime_impl = make_runtime_impl(&context);

    let expanded = quote! {
        #struct_decls
        #adt_decls
        #runtime_decl
        #runtime_impl
    };

    expanded.into()
}

/// Function that takes a `TokenStream` as input, and returns a `TokenStream`
type QuoteWrapper = dyn Fn(proc_macro2::TokenStream) -> proc_macro2::TokenStream;

/// Intermediate representation for Datalog compilation
struct Context {
    has_input_lifetime: bool,
    rels_input: HashMap<String, Relation>,
    rels_output: HashMap<String, Relation>,
    output_order: Vec<Ident>,
    rels_intermediate: HashMap<String, Relation>,
    rules: Vec<Rule>,
    strata: Strata,
    /// ADT declarations for subfact closure support
    adts: HashMap<String, AdtDecl>,
    /// ADTs in source order (important for allowing later ADTs to reference earlier `*Id` types).
    adt_order: Vec<String>,
    /// ADTs tagged as @input @adt
    adts_input: Vec<Ident>,
    /// ADTs tagged as @output @adt
    adts_output: Vec<Ident>,
}

impl Context {
    pub fn new(program: Program) -> Self {
        // Read in relations, ensure no duplicates
        let mut rels_input = HashMap::new();
        let mut rels_output = HashMap::new();
        let mut rels_intermediate = HashMap::new();
        let mut rel_names = HashSet::new();
        let mut output_order = Vec::new();

        let mut has_input_lifetime = false;
        let mut has_output_lifetime = false;

        program.relations.into_iter().for_each(|relation| {
            let name = relation.name.to_string();
            if !rel_names.insert(relation.name.clone()) {
                abort!(relation.name.span(), "Duplicate relation name: {}", name);
            }

            validate_generic_params(&relation);
            let num_lifetimes = relation.generics.lifetimes().count();

            match relation.relation_type() {
                Ok(RelationType::Input) => {
                    rels_input.insert(name, relation);
                    if num_lifetimes > 0 {
                        has_input_lifetime = true;
                    }
                }
                Ok(RelationType::Output) => {
                    output_order.push(relation.name.clone());
                    rels_output.insert(name, relation);
                    if num_lifetimes > 0 {
                        has_output_lifetime = true;
                    }
                }
                Ok(RelationType::Intermediate) => {
                    rels_intermediate.insert(name, relation);
                }
                Err(attr) => {
                    abort!(
                        attr.span(),
                        "Invalid attribute @{}, expected '@input' or '@output'",
                        attr
                    )
                }
            }
        });

        // all lifetimes currently are set to the input lifetime, so one needs to
        // be present somewhere
        if has_output_lifetime && !has_input_lifetime {
            // This should be the exception (assuming most crepe programs are
            // well "lifetimed") so for all structs that have lifetimes but
            // should not have one, an error gets emitted

            for r in rels_output.values() {
                if r.generics.lifetimes().next().is_some() {
                    emit_error!(
                        r.generics,
                        "Lifetime on output relation without any input relations having a lifetime"
                    );
                }
            }
        }

        // Read in rules, ensuring that there are no undefined relations, or
        // relations declared with incorrect arity.
        //
        // Also generate dependency edges between relations for stratification.
        let adt_name_strings: HashSet<String> = program
            .adts
            .iter()
            .map(|a| a.name.to_string())
            .collect();
        let mut dependencies = HashSet::new();
        let check_clause_fact = |fact: &Fact| {
            let name = fact.relation.to_string();
            if adt_name_strings.contains(&name) {
                // ADT-as-relation pseudo facts must have arity 1.
                if fact.fields.len() != 1 {
                    abort!(
                        fact.relation.span(),
                        "ADT '{}' used as a fact must have arity 1 (e.g. {}(id) or {}({}::Variant(...))).",
                        name,
                        name,
                        name,
                        name
                    );
                }
                return;
            }
            if !rel_names.contains(&fact.relation) {
                abort!(
                    fact.relation.span(),
                    "Relation name '{}' was not found. Did you misspell it?",
                    name
                );
            }
            let rel = rels_input
                .get(&name)
                .or_else(|| rels_output.get(&name))
                .or_else(|| rels_intermediate.get(&name))
                .expect("relation should exist");
            if rel.fields.len() != fact.fields.len() {
                abort!(
                    fact.relation.span(),
                    "Relation '{}' was declared with arity {}, but constructed with arity {} here.",
                    name,
                    rel.fields.len(),
                    fact.fields.len(),
                );
            }
        };
        let check_goal = |goal: &Fact| {
            let name = goal.relation.to_string();
            if adt_name_strings.contains(&name) {
                abort!(
                    goal.relation.span(),
                    "ADT '{}' cannot appear as the goal of a rule. Use `!{}::Variant(...)` to create subfacts, \
                     or tag the ADT as `@output @adt` to retrieve it.",
                    name,
                    name
                );
            }
            // Reuse clause checker (for arity and existence) for real relations.
            check_clause_fact(goal);
        };

        program.rules.iter().for_each(|rule| {
            check_goal(&rule.goal);
            if rels_input.contains_key(&rule.goal.relation.to_string()) {
                abort!(
                    rule.goal.relation.span(),
                    "Relations marked as @input cannot be derived from a rule."
                )
            }

            for f in &rule.goal.fields {
                match f {
                    FactField::Ignored(token) => {
                        abort!(token.span(), "Cannot have _ in goal atom of rule.")
                    }
                    FactField::Ref(token, _) => {
                        abort!(token.span(), "Cannot have `ref` in goal atom of rule.")
                    }
                    FactField::Expr(_) => (),
                    FactField::SubfactRef(_, _) => (),
                }
            }
            rule.clauses.iter().for_each(|clause| {
                if let Clause::Fact(fact) = clause {
                    check_clause_fact(fact);
                    if !adt_name_strings.contains(&fact.relation.to_string()) {
                        dependencies.insert((&rule.goal.relation, &fact.relation));
                    }
                }
            });
        });

        // Keep a copy of relation names for ADT validation
        let rel_name_strings: HashSet<String> =
            rel_names.iter().map(|n| n.to_string()).collect();

        // Now we can stratify the relations
        let strata = Strata::new(rel_names, dependencies);

        // Check for dependency cycles in datalog negations
        for rule in &program.rules {
            let goal_stratum = strata.find_relation(&rule.goal.relation);
            for clause in &rule.clauses {
                if let Clause::Fact(fact) = clause {
                    if fact.negate.is_some() {
                        if adt_name_strings.contains(&fact.relation.to_string()) {
                            abort!(
                                fact.relation.span(),
                                "Negation over ADT subfacts ('!{}(...)') is not supported.",
                                fact.relation
                            );
                        }
                        let fact_stratum = strata.find_relation(&fact.relation);
                        if goal_stratum == fact_stratum {
                            abort!(
                                fact.relation.span(),
                                "Negation of relation '{}' creates a dependency cycle \
                                and cannot be stratified.",
                                fact.relation
                            );
                        }
                        // This should be guaranteed by reverse topological order
                        assert!(goal_stratum > fact_stratum);
                    }
                }
            }
        }

        // If all the relations are OK, we simply update the rules as-is.
        //
        // There's no need to do complex parsing logic yet; we can work that
        // out when we actually generate the runtime code, since that's
        // context-sensitive logic.
        let rules = program.rules;

        // Process ADT declarations
        let mut adts = HashMap::new();
        let mut adts_input: Vec<Ident> = Vec::new();
        let mut adts_output: Vec<Ident> = Vec::new();
        let mut adt_order: Vec<String> = Vec::new();
        for adt in program.adts {
            let name = adt.name.to_string();
            if adts.contains_key(&name) {
                abort!(adt.name.span(), "Duplicate ADT name: {}", name);
            }
            // Validate that ADT variants don't conflict with relation names
            if rel_name_strings.contains(&name) {
                abort!(
                    adt.name.span(),
                    "ADT name '{}' conflicts with a relation name",
                    name
                );
            }

            if let Some(io) = &adt.io_attribute {
                if io == "input" {
                    adts_input.push(adt.name.clone());
                } else if io == "output" {
                    adts_output.push(adt.name.clone());
                } else {
                    abort!(io.span(), "Invalid ADT tag @{}, expected '@input' or '@output'", io);
                }
            }

            adt_order.push(name.clone());
            adts.insert(name, adt);
        }

        // Avoid confusing/overlapping input modes:
        // If an ADT is tagged @input @adt, disallow also having an @input single-field relation of that ADT,
        // because both would try to provide an `Extend<Adt>` impl (and the semantics would be ambiguous).
        let type_adt_name = |ty: &Type| -> Option<String> {
            if let Type::Path(type_path) = ty {
                if type_path.qself.is_none() {
                    if let Some(segment) = type_path.path.segments.last() {
                        let name = segment.ident.to_string();
                        if adts.contains_key(&name) {
                            return Some(name);
                        }
                    }
                }
            }
            None
        };
        let mut adt_single_input_rel: HashSet<String> = HashSet::new();
        for rel in rels_input.values() {
            if rel.fields.len() == 1 {
                if let Some(adt_name) = type_adt_name(&rel.fields[0].ty) {
                    adt_single_input_rel.insert(adt_name);
                }
            }
        }
        for adt_name in &adts_input {
            if adt_single_input_rel.contains(&adt_name.to_string()) {
                abort!(
                    adt_name.span(),
                    "ADT '{}' is tagged @input @adt, but there is also an @input single-field relation of this ADT. \
                     Use only one input mechanism (either `@input @adt enum {}` or `@input struct Rel({});`).",
                    adt_name,
                    adt_name,
                    adt_name
                );
            }
        }

        Self {
            has_input_lifetime,
            rels_input,
            rels_output,
            output_order,
            rels_intermediate,
            rules,
            strata,
            adts,
            adt_order,
            adts_input,
            adts_output,
        }
    }

    fn get_relation(&self, name: &str) -> Option<&Relation> {
        self.rels_input
            .get(name)
            .or_else(|| self.rels_intermediate.get(name))
            .or_else(|| self.rels_output.get(name))
    }

    fn all_relations(&self) -> impl Iterator<Item = &Relation> {
        self.rels_input
            .values()
            .chain(self.rels_intermediate.values())
            .chain(self.rels_output.values())
    }

    /// Check if a type name corresponds to a declared ADT.
    #[allow(dead_code)]
    fn get_adt(&self, name: &str) -> Option<&AdtDecl> {
        self.adts.get(name)
    }

    /// Check if a type is an ADT or an ADT ID type.
    fn is_adt_type(&self, ty: &Type) -> Option<&AdtDecl> {
        if let Type::Path(type_path) = ty {
            if type_path.qself.is_none() {
                if let Some(segment) = type_path.path.segments.last() {
                    let name = segment.ident.to_string();
                    // Check for AdtName or AdtNameId
                    if let Some(adt) = self.adts.get(&name) {
                        return Some(adt);
                    }
                    // Check for AdtNameId -> get the base AdtName
                    if name.ends_with("Id") {
                        let base_name = &name[..name.len() - 2];
                        if let Some(adt) = self.adts.get(base_name) {
                            return Some(adt);
                        }
                    }
                }
            }
        }
        None
    }

    /// Check if any relation contains ADT fields.
    #[allow(dead_code)]
    fn has_adt_relations(&self) -> bool {
        self.all_relations().any(|rel| {
            rel.fields.iter().any(|field| self.is_adt_type(&field.ty).is_some())
        })
    }

    /// Transform a type, replacing ADT types with their ID types.
    /// For example, `Expr` becomes `ExprId`.
    fn transform_adt_type(&self, ty: &Type) -> proc_macro2::TokenStream {
        if let Type::Path(type_path) = ty {
            if type_path.qself.is_none() {
                if let Some(segment) = type_path.path.segments.last() {
                    let name = segment.ident.to_string();
                    if self.adts.contains_key(&name) {
                        let id_name = format_ident!("{}Id", name);
                        return quote! { #id_name };
                    }
                }
            }
        }
        quote! { #ty }
    }

    /// Get the user-facing type for a field.
    /// ADT types are returned as-is (user writes `Term`, not `TermBuilder`).
    fn user_facing_type(&self, ty: &Type) -> proc_macro2::TokenStream {
        // ADT types are used directly by users (Term with Box<Term> for recursive)
        quote! { #ty }
    }

    /// Check if a type is an ADT type (returns the ADT name if so).
    fn get_adt_name(&self, ty: &Type) -> Option<String> {
        if let Type::Path(type_path) = ty {
            if type_path.qself.is_none() {
                if let Some(segment) = type_path.path.segments.last() {
                    let name = segment.ident.to_string();
                    if self.adts.contains_key(&name) {
                        return Some(name);
                    }
                }
            }
        }
        None
    }

    /// Check if a relation has any ADT fields.
    fn relation_has_adt_fields(&self, relation: &Relation) -> bool {
        relation.fields.iter().any(|field| self.get_adt_name(&field.ty).is_some())
    }
}

#[derive(Eq, PartialEq, Hash, Copy, Clone)]
enum IndexMode {
    Bound,
    Free,
}

#[derive(Eq, PartialEq, Hash, Clone)]
struct Index {
    name: Ident,
    mode: Vec<IndexMode>,
}

impl Index {
    fn to_ident(&self) -> Ident {
        Ident::new(&self.to_string(), self.name.span())
    }

    fn key_type(&self, context: &Context) -> Vec<proc_macro2::TokenStream> {
        let rel = context
            .get_relation(&self.name.to_string())
            .expect("could not find relation of index name");
        self.mode
            .iter()
            .zip(rel.fields.iter())
            .filter_map(|(mode, field)| match mode {
                IndexMode::Bound => Some(context.transform_adt_type(&field.ty)),
                IndexMode::Free => None,
            })
            .collect()
    }

    fn bound_pos(&self) -> Vec<syn::Index> {
        self.mode
            .iter()
            .enumerate()
            .filter_map(|(i, mode)| match mode {
                IndexMode::Bound => Some(syn::Index::from(i)),
                IndexMode::Free => None,
            })
            .collect()
    }
}

impl Display for Index {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mode: String = self
            .mode
            .iter()
            .map(|mode| match mode {
                IndexMode::Bound => 'b',
                IndexMode::Free => 'f',
            })
            .collect();
        write!(f, "__{}_index{}", to_lowercase(&self.name), mode)
    }
}

fn make_adt_decls(context: &Context) -> proc_macro2::TokenStream {
    context
        .adt_order
        .iter()
        .map(|name| {
            let adt = context.adts.get(name).expect("ADT should exist");
            generate_adt_interning(adt)
        })
        .collect()
}

fn make_struct_decls(context: &Context) -> proc_macro2::TokenStream {
    context
        .all_relations()
        .map(|relation| {
            let attrs = &relation.attrs;
            let struct_token = &relation.struct_token;
            let vis = &relation.visibility;
            let name = &relation.name;
            let generics = &relation.generics;
            let semi_token = &relation.semi_token;

            // Transform field types: replace ADT types with their ID types
            let transformed_fields: Vec<_> = relation
                .fields
                .iter()
                .map(|field| {
                    let field_vis = &field.vis;
                    let field_attrs = &field.attrs;
                    let transformed_ty = context.transform_adt_type(&field.ty);
                    quote! { #(#field_attrs)* #field_vis #transformed_ty }
                })
                .collect();

            quote_spanned! {name.span()=>
                #[derive(
                    ::core::marker::Copy,
                    ::core::clone::Clone,
                    ::core::cmp::Eq,
                    ::core::cmp::PartialEq,
                    ::core::hash::Hash,
                )]
                #(#attrs)*
                #vis #struct_token #name #generics (#(#transformed_fields),*)#semi_token
            }
        })
        .collect()
}

fn make_runtime_decl(context: &Context) -> proc_macro2::TokenStream {
    // Input relation storage fields
    let input_fields: proc_macro2::TokenStream = context
        .rels_input
        .values()
        .map(|relation| {
            let rel_ty = relation_type(relation, LifetimeUsage::Item);
            let lowercase_name = to_lowercase(&relation.name);
            quote! {
                #lowercase_name: ::std::vec::Vec<#rel_ty>,
            }
        })
        .collect();

    // Intern pool fields for ADTs
    let pool_fields: proc_macro2::TokenStream = context
        .adt_order
        .iter()
        .map(|name| {
            let adt = context.adts.get(name).expect("ADT should exist");
            let name = &adt.name;
            let id_name = format_ident!("{}Id", name);
            let pool_name = format_ident!("__{}InternPool", name);
            let pool_field = format_ident!("__{}_pool", to_lowercase(name));
            let subfact_field = format_ident!("__{}_subfacts", to_lowercase(name));
            quote! {
                #pool_field: #pool_name,
                #subfact_field: ::std::vec::Vec<#id_name>,
            }
        })
        .collect();

    let generics_decl = generic_params_decl(context);

    quote! {
        /// The Crepe runtime generated from a Datalog program.
        #[derive(::core::default::Default)]
        pub struct Crepe #generics_decl {
            #input_fields
            #pool_fields
        }
    }
}

fn make_runtime_impl(context: &Context) -> proc_macro2::TokenStream {
    let builders = make_extend(context);
    let run = make_run(context);

    let generics_decl = generic_params_decl(context);
    let generics_args = generic_params_args(context);

    quote! {
        impl #generics_decl Crepe #generics_args {
            pub fn new() -> Self {
                ::core::default::Default::default()
            }
            #run
        }
        #builders
    }
}

fn make_extend(context: &Context) -> proc_macro2::TokenStream {
    let adt_builders = context.adts_input.iter().map(|adt_name| {
        let generics_decl = generic_params_decl(context);
        let generics_args = generic_params_args(context);
        let lower = adt_name.to_string().to_lowercase();
        let converter = format_ident!("__intern_{}", lower);
        let pool_field = format_ident!("__{}_pool", lower);
        let subfact_field = format_ident!("__{}_subfacts", lower);
        quote! {
            impl #generics_decl ::core::iter::Extend<#adt_name> for Crepe #generics_args {
                fn extend<__I>(&mut self, iter: __I)
                where
                    __I: ::core::iter::IntoIterator<Item = #adt_name>,
                {
                    for __input in iter {
                        let mut __subfacts = ::std::collections::HashSet::new();
                        let _ = #converter(&mut self.#pool_field, &mut __subfacts, __input);
                        self.#subfact_field.extend(__subfacts);
                    }
                }
            }
        }
    });

    adt_builders
        .chain(context.rels_input.values().map(|relation| {
            let rel_name = &relation.name;
            let generics_decl = generic_params_decl(context);
            let generics_args = generic_params_args(context);
            let lower = to_lowercase(&relation.name);

            // Check if this relation has ADT fields
            if context.relation_has_adt_fields(relation) {
                // For single-field ADT relations, accept just the ADT type (not a tuple)
                // For multi-field relations, use a tuple
                let num_fields = relation.fields.len();

                if num_fields == 1 && context.get_adt_name(&relation.fields[0].ty).is_some() {
                    // Single ADT field - accept the ADT type directly
                    let adt_name = context.get_adt_name(&relation.fields[0].ty).unwrap();
                    let adt_type = &relation.fields[0].ty;
                    let converter = format_ident!("__intern_{}", adt_name.to_lowercase());
                    let pool_field = format_ident!("__{}_pool", adt_name.to_lowercase());
                    let subfact_field = format_ident!("__{}_subfacts", adt_name.to_lowercase());
                    let rel_ty = relation_type(relation, LifetimeUsage::Item);

                    quote! {
                        impl #generics_decl ::core::iter::Extend<#adt_type> for Crepe #generics_args {
                            fn extend<__I>(&mut self, iter: __I)
                            where
                                __I: ::core::iter::IntoIterator<Item = #adt_type>,
                            {
                                for __input in iter {
                                    let mut __subfacts = ::std::collections::HashSet::new();
                                    let __id = #converter(&mut self.#pool_field, &mut __subfacts, __input);
                                    self.#subfact_field.extend(__subfacts);
                                    let __converted = #rel_name(__id);
                                    self.#lower.push(__converted);
                                }
                            }
                        }

                        // Also allow extending the relation struct directly (more Slog-ish ergonomics).
                        impl #generics_decl ::core::iter::Extend<#rel_ty> for Crepe #generics_args {
                            fn extend<__I>(&mut self, iter: __I)
                            where
                                __I: ::core::iter::IntoIterator<Item = #rel_ty>,
                            {
                                self.#lower.extend(iter);
                            }
                        }
                    }
                } else {
                    // Multi-field or mixed - use tuple input
                    let user_field_types: Vec<_> = relation
                        .fields
                        .iter()
                        .map(|field| context.user_facing_type(&field.ty))
                        .collect();

                    let field_conversions: Vec<_> = relation
                        .fields
                        .iter()
                        .enumerate()
                        .map(|(i, field)| {
                            let idx = syn::Index::from(i);
                            if let Some(adt_name) = context.get_adt_name(&field.ty) {
                                let converter = format_ident!("__intern_{}", adt_name.to_lowercase());
                                let pool_field = format_ident!("__{}_pool", adt_name.to_lowercase());
                                let subfact_field = format_ident!("__{}_subfacts", adt_name.to_lowercase());
                                quote! {
                                    {
                                        let mut __subfacts = ::std::collections::HashSet::new();
                                        let __id = #converter(&mut self.#pool_field, &mut __subfacts, __input.#idx);
                                        self.#subfact_field.extend(__subfacts);
                                        __id
                                    }
                                }
                            } else {
                                quote! { __input.#idx }
                            }
                        })
                        .collect();

                    // Tuple type with trailing comma for single element
                    let user_input_type = if num_fields == 1 {
                        let ty = &user_field_types[0];
                        quote! { (#ty,) }
                    } else {
                        quote! { (#(#user_field_types),*) }
                    };

                    quote! {
                        impl #generics_decl ::core::iter::Extend<#user_input_type> for Crepe #generics_args {
                            fn extend<__I>(&mut self, iter: __I)
                            where
                                __I: ::core::iter::IntoIterator<Item = #user_input_type>,
                            {
                                for __input in iter {
                                    let __converted = #rel_name(#(#field_conversions),*);
                                    self.#lower.push(__converted);
                                }
                            }
                        }
                    }
                }
            } else {
                // No ADT fields - simple pass-through
                let rel_ty = relation_type(relation, LifetimeUsage::Item);

                // For the reference impl, we need to add the lifetime to the existing generics
                let ref_impl_generics = {
                    let mut items = vec![quote! { 'a }];
                    for tp in collect_generic_params(context) {
                        items.push(merge_bounds_with_required(tp));
                    }
                    format_generics(items)
                };

                quote! {
                    impl #generics_decl ::core::iter::Extend<#rel_ty> for Crepe #generics_args {
                        fn extend<__I>(&mut self, iter: __I)
                        where
                            __I: ::core::iter::IntoIterator<Item = #rel_ty>,
                        {
                            self.#lower.extend(iter);
                        }
                    }
                    impl #ref_impl_generics ::core::iter::Extend<&'a #rel_ty> for Crepe #generics_args {
                        fn extend<__I>(&mut self, iter: __I)
                        where
                            __I: ::core::iter::IntoIterator<Item = &'a #rel_ty>,
                        {
                            self.extend(iter.into_iter().copied());
                        }
                    }
                }
            }
        }))
        .collect()
}

/// This is the primary method, which consumes the builder. It should compile
/// declarative Datalog into imperative logic to generate facts, essentially
/// what we signed up for!
///
/// Here's an example of what might be generated for transitive closure:
/// ```ignore
/// fn run_with_hasher<CrepeHasher: BuildHasher + Default>(
///     self,
/// ) -> (::std::collections::HashSet<Tc, CrepeHasher>,) {
///     // Relations
///     let mut __edge: ::std::collections::HashSet<Edge, CrepeHasher> =
///         ::std::collections::HashSet::default();
///     let mut __edge_update: ::std::collections::HashSet<Edge, CrepeHasher> =
///         ::std::collections::HashSet::default();
///     let mut __tc: ::std::collections::HashSet<Tc, CrepeHasher> =
///         ::std::collections::HashSet::default();
///     let mut __tc_update: ::std::collections::HashSet<Tc, CrepeHasher> =
///         ::std::collections::HashSet::default();
///
///     // Indices
///     let mut __tc_index_bf: ::std::collections::HashMap<
///         (i32,),
///         ::std::vec::Vec<Tc>,
///         CrepeHasher,
///     > = ::std::collections::HashMap::default();
///
///     // Input relations
///     __edge_update.extend(self.edge);
///
///     // Main loop, single stratum for simplicity
///     let mut __crepe_first_iteration = true;
///     while __crepe_first_iteration || !(__edge_update.is_empty() && __tc_update.is_empty()) {
///         __tc.extend(&__tc_update);
///         for __crepe_var in &__tc_update {
///             __tc_index_bf
///                 .entry((__crepe_var.0,))
///                 .or_default()
///                 .push(*__crepe_var);
///         }
///         __edge.extend(&__edge_update);
///
///         let mut __tc_new: ::std::collections::HashSet<Tc, CrepeHasher> =
///             ::std::collections::HashSet::default();
///         let mut __edge_new: ::std::collections::HashSet<Edge, CrepeHasher> =
///             ::std::collections::HashSet::default();
///
///         for __crepe_var in &__edge {
///             let x = __crepe_var.0;
///             let y = __crepe_var.1;
///             let __crepe_goal = Tc(x, y);
///             if !__tc.contains(&__crepe_goal) {
///                 __tc_new.insert(__crepe_goal);
///             }
///         }
///
///         for __crepe_var in &__edge {
///             let x = __crepe_var.0;
///             let y = __crepe_var.1;
///             if let Some(__crepe_iter) = __tc_index_bf.get(&(y,)) {
///                 for __crepe_var in __crepe_iter {
///                     let z = __crepe_var.1;
///                     let __crepe_goal = Tc(x, z);
///                     if !__tc.contains(&__crepe_goal) {
///                         __tc_new.insert(__crepe_goal);
///                     }
///                 }
///             }
///         }
///
///         __tc_update = __tc_new;
///         __edge_update = __edge_new;
///         __crepe_first_iteration = false;
///     }
///
///     // Return value
///     (__tc,)
/// }
/// ```
/// Please note that this example uses naive evaluation for simplicity, but we
/// actually generate code for semi-naive evaluation.
fn make_run(context: &Context) -> proc_macro2::TokenStream {
    let mut indices: HashSet<Index> = HashSet::new();

    let main_loops = {
        let mut loop_wrappers = Vec::new();
        for stratum in context.strata.iter() {
            loop_wrappers.push(make_stratum(context, stratum, &mut indices));
        }
        loop_wrappers
            .iter()
            .zip(context.strata.iter())
            .map(|(f, stratum)| f(make_updates(context, stratum, &indices)))
            .collect::<proc_macro2::TokenStream>()
    };

    let has_bang = context.rules.iter().any(|rule| {
        rule.clauses.iter().any(|c| matches!(c, Clause::Bang(_)))
            || rule.clauses.iter().any(|c| match c {
                Clause::Let(let_expr) => is_unary_bang(&let_expr.expr)
                    .is_some_and(|inner| extract_adt_pattern(inner).is_some()),
                _ => false,
            })
            || rule.goal.fields.iter().any(|f| match f {
                FactField::Expr(expr) => {
                    is_unary_bang(expr).is_some_and(|inner| extract_adt_pattern(inner).is_some())
                }
                _ => false,
            })
    });

    let initialize = {
        // Move intern pools and subfacts from self (filled during extend)
        let init_adts = context.adt_order.iter().map(|name| {
            let adt = context.adts.get(name).expect("ADT should exist");
            let name = &adt.name;
            let id_name = format_ident!("{}Id", name);
            let pool_var = format_ident!("__{}_pool", to_lowercase(name));
            let subfact_var = format_ident!("__{}_subfacts", to_lowercase(name));
            let self_pool_field = format_ident!("__{}_pool", to_lowercase(name));
            let self_subfact_field = format_ident!("__{}_subfacts", to_lowercase(name));

            quote! {
                // Move the pool from self (it was filled during extend)
                let mut #pool_var = self.#self_pool_field;
                // Convert subfacts from Vec to HashSet
                let mut #subfact_var: ::std::collections::HashSet<#id_name, CrepeHasher> =
                    self.#self_subfact_field.into_iter().collect();
            }
        });

        let init_rels = context.all_relations().map(|rel| {
            let rel_ty = relation_type(rel, LifetimeUsage::Local);
            let lower = to_lowercase(&rel.name);
            let var = format_ident!("__{}", lower);
            let var_update = format_ident!("__{}_update", lower);

            quote! {
                let mut #var: ::std::collections::HashSet<#rel_ty, CrepeHasher> =
                    ::std::collections::HashSet::default();
                let mut #var_update: ::std::collections::HashSet<#rel_ty, CrepeHasher> =
                    ::std::collections::HashSet::default();
            }
        });
        let init_indices = indices.iter().map(|index| {
            let rel = context
                .get_relation(&index.name.to_string())
                .expect("index relation should be found in context");
            let rel_ty = relation_type(rel, LifetimeUsage::Local);
            let index_name = index.to_ident();
            let key_type = index.key_type(context);

            quote! {
                let mut #index_name:
                    ::std::collections::HashMap<(#(#key_type,)*), ::std::vec::Vec<#rel_ty>, CrepeHasher> =
                    ::std::collections::HashMap::default();
            }
        });
        let load_inputs = context.rels_input.values().map(|rel| {
            let rel_name = &rel.name;
            let lower = to_lowercase(&rel.name);
            let var_update = format_ident!("__{}_update", lower);

            // Check if this is a single-field ADT relation that should get subfact closure
            if rel.fields.len() == 1 {
                if let Some(adt_name) = context.get_adt_name(&rel.fields[0].ty) {
                    let subfact_var = format_ident!("__{}_subfacts", adt_name.to_lowercase());
                    // For ADT relations, add all subfacts too (subfact closure)
                    return quote! {
                        #var_update.extend(self.#lower);
                        // Also add all subfacts from this ADT type (subfact closure)
                        for &__subfact_id in #subfact_var.iter() {
                            #var_update.insert(#rel_name(__subfact_id));
                        }
                    };
                }
            }

            quote! {
                #var_update.extend(self.#lower);
            }
        });
        init_adts
            .chain(init_rels)
            .chain(init_indices)
            .chain(load_inputs)
            .collect::<proc_macro2::TokenStream>()
    };

    let output = {
        // Compute @output @adt sets (as user-facing ADT values) from subfacts.
        let output_adt_defs: proc_macro2::TokenStream = context
            .adts_output
            .iter()
            .map(|adt_name| {
                let lower = adt_name.to_string().to_lowercase();
                let out_var = format_ident!("__{}_out", lower);
                let memo_var = format_ident!("__{}_out_memo", lower);
                let pool_var = format_ident!("__{}_pool", lower);
                let subfact_var = format_ident!("__{}_subfacts", lower);
                let id_ty = format_ident!("{}Id", adt_name);
                let unintern_fn = format_ident!("__unintern_{}", lower);
                quote! {
                    let mut #memo_var: ::std::collections::HashMap<#id_ty, #adt_name> =
                        ::std::collections::HashMap::new();
                    let #out_var: ::std::collections::HashSet<#adt_name, CrepeHasher> =
                        #subfact_var
                            .iter()
                            .map(|&__id| #unintern_fn(&#pool_var, __id, &mut #memo_var))
                            .collect();
                }
            })
            .collect();

        let output_rel_fields = context.output_order.iter().map(|name| {
            let lower = to_lowercase(name);
            format_ident!("__{}", lower)
        });
        let output_adt_fields = context
            .adts_output
            .iter()
            .map(|adt_name| format_ident!("__{}_out", adt_name.to_string().to_lowercase()));

        quote! {
            #output_adt_defs
            (#(#output_rel_fields,)* #(#output_adt_fields,)*)
        }
    };

    let output_ty_hasher = make_output_ty(context, quote! { CrepeHasher });
    let output_ty_default = make_output_ty(context, quote! {});
    let loops = if has_bang {
        quote! {
            // Slog-ish: bangs (`!`) can create ADT subfacts that earlier strata consume.
            // We therefore run strata in order repeatedly until a full pass adds no new subfacts.
            let mut __crepe_global_subfacts_changed = true;
            while __crepe_global_subfacts_changed {
                __crepe_global_subfacts_changed = false;
                #main_loops
            }
        }
    } else {
        quote! { #main_loops }
    };
    quote! {
        #[allow(clippy::collapsible_if)]
        pub fn run_with_hasher<CrepeHasher: ::std::hash::BuildHasher + ::core::default::Default>(
            self
        ) -> #output_ty_hasher {
            #initialize
            #loops
            #output
        }

        pub fn run(self) -> #output_ty_default {
            self.run_with_hasher::<::std::collections::hash_map::RandomState>()
        }
    }
}

fn make_stratum(
    context: &Context,
    stratum: &[Ident],
    indices: &mut HashSet<Index>,
) -> Box<QuoteWrapper> {
    let stratum: HashSet<_> = stratum.iter().collect();
    let current_rels: Vec<_> = stratum
        .iter()
        .map(|name| {
            context
                .get_relation(&name.to_string())
                .expect("cannot find relation from stratum")
        })
        .collect();

    let empty_cond: proc_macro2::TokenStream = current_rels
        .iter()
        .map(|rel| {
            let lower = to_lowercase(&rel.name);
            let rel_update = format_ident!("__{}_update", lower);
            quote! {
                #rel_update.is_empty() &&
            }
        })
        .chain(std::iter::once(quote! {true}))
        .collect();

    let new_decls: proc_macro2::TokenStream = current_rels
        .iter()
        .map(|rel| {
            let rel_ty = relation_type(rel, LifetimeUsage::Local);
            let lower = to_lowercase(&rel.name);
            let rel_new = format_ident!("__{}_new", lower);
            quote! {
                let mut #rel_new: ::std::collections::HashSet<#rel_ty, CrepeHasher> =
                    ::std::collections::HashSet::default();
            }
        })
        .collect();

    let rules: proc_macro2::TokenStream = context
        .rules
        .iter()
        .filter(|rule| stratum.contains(&rule.goal.relation))
        .map(|rule| make_rule(context, rule, &stratum, indices))
        .collect();

    let set_update_to_new: proc_macro2::TokenStream = current_rels
        .iter()
        .map(|rel| {
            let lower = to_lowercase(&rel.name);
            let rel_update = format_ident!("__{}_update", lower);
            let rel_new = format_ident!("__{}_new", lower);
            quote! {
                #rel_update = #rel_new;
            }
        })
        .collect();

    // We can only compute the updates later, when all indices are known
    Box::new(move |updates| {
        quote! {
            let mut __crepe_first_iteration = true;
            let mut __crepe_subfacts_changed = true;
            while __crepe_first_iteration || !(#empty_cond && !__crepe_subfacts_changed) {
                __crepe_subfacts_changed = false;
                #updates
                #new_decls
                #rules
                #set_update_to_new
                __crepe_first_iteration = false;
            }
        }
    })
}

fn make_updates(
    context: &Context,
    stratum: &[Ident],
    indices: &HashSet<Index>,
) -> proc_macro2::TokenStream {
    let rel_updates = stratum.iter().map(|name| {
        let lower = to_lowercase(name);
        let rel = format_ident!("__{}", lower);
        let rel_update = format_ident!("__{}_update", lower);
        quote! {
            #rel.extend(&#rel_update);
        }
    });
    let index_updates = indices.iter().filter_map(|index| {
        if !stratum.contains(&index.name) {
            return None;
        }

        let rel = context
            .get_relation(&index.name.to_string())
            .expect("index relation should be found in context");

        let rel_ty = relation_type(rel, LifetimeUsage::Local);
        let rel_update = format_ident!("__{}_update", to_lowercase(&rel.name));

        let index_name = index.to_ident();
        let index_name_update = format_ident!("{}_update", index_name);
        let key_type = index.key_type(context);
        let bound_pos = index.bound_pos();
        Some(quote! {
            let mut #index_name_update: ::std::collections::HashMap<
                (#(#key_type,)*),
                ::std::vec::Vec<#rel_ty>,
                CrepeHasher
            > = ::std::collections::HashMap::default();
            for __crepe_var in &#rel_update {
                #index_name
                    .entry((#(__crepe_var.#bound_pos,)*))
                    .or_default()
                    .push(*__crepe_var);
                #index_name_update
                    .entry((#(__crepe_var.#bound_pos,)*))
                    .or_default()
                    .push(*__crepe_var);
            }
        })
    });
    rel_updates.chain(index_updates).collect()
}

fn make_rule(
    context: &Context,
    rule: &Rule,
    stratum: &HashSet<&Ident>,
    indices: &mut HashSet<Index>,
) -> proc_macro2::TokenStream {
    let goal = {
        let relation = &rule.goal.relation;
        let name = format_ident!("__{}", to_lowercase(relation));
        let name_new = format_ident!("__{}_new", to_lowercase(relation));

        let mut prelude: Vec<proc_macro2::TokenStream> = Vec::new();
        let mut field_exprs: Vec<proc_macro2::TokenStream> = Vec::new();
        let mut q_wrappers: Vec<(Ident, proc_macro2::TokenStream)> = Vec::new();

        for (i, f) in rule.goal.fields.iter().enumerate() {
            match f {
                FactField::Expr(expr) => {
                    // Treat `!Adt::Variant(...)` in head position as "create subfact".
                    if let Some(inner) = is_unary_bang(expr.as_ref()) {
                        if extract_adt_pattern(inner).is_some() {
                            let tmp = format_ident!("__crepe_bang_goal_{}", i);
                            let create = emit_adt_intern_expr(context, AdtInternMode::Create, inner);
                            prelude.push(quote! { let #tmp = #create; });
                            field_exprs.push(quote! { #tmp });
                            continue;
                        }
                    }
                    field_exprs.push(quote! { #expr });
                }
                FactField::SubfactRef(_q, expr) => {
                    // `?Adt::Variant(...)` in head position: lookup-only. If absent, rule does not fire.
                    let tmp = format_ident!("__crepe_q_goal_{}", i);
                    let lookup = emit_adt_intern_expr(context, AdtInternMode::Lookup, expr.as_ref());
                    q_wrappers.push((tmp.clone(), lookup));
                    field_exprs.push(quote! { #tmp });
                }
                FactField::Ignored(t) => {
                    abort!(t.span(), "Cannot have _ in goal atom of rule.")
                }
                FactField::Ref(t, _) => {
                    abort!(t.span(), "Cannot have `ref` in goal atom of rule.")
                }
            }
        }

        let core = quote! {
            #(#prelude)*
            let __crepe_goal = #relation(#(#field_exprs),*);
            if !#name.contains(&__crepe_goal) {
                #name_new.insert(__crepe_goal);
            }
        };

        q_wrappers
            .into_iter()
            .rev()
            .fold(core, |acc, (tmp, lookup)| quote! { if let Some(#tmp) = #lookup { #acc } })
    };
    let fact_positions: Vec<_> = rule
        .clauses
        .iter()
        .enumerate()
        .filter_map(|(i, clause)| match clause {
            Clause::Fact(fact) => {
                if stratum.contains(&fact.relation) {
                    Some(i)
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect();

    // Slog-ish: if the rule contains a bang that interns subfacts, we must evaluate it every iteration
    // (even if it would normally only be triggered by relation updates), because bang is effectful and
    // is used to seed/expand call facts.
    let has_bang = rule.clauses.iter().any(|c| match c {
        Clause::Bang(_) => true,
        Clause::Let(let_expr) => is_unary_bang(&let_expr.expr)
            .is_some_and(|inner| extract_adt_pattern(inner).is_some()),
        _ => false,
    }) || rule.goal.fields.iter().any(|f| match f {
        FactField::Expr(expr) => is_unary_bang(expr).is_some_and(|inner| extract_adt_pattern(inner).is_some()),
        _ => false,
    });

    if fact_positions.is_empty() || has_bang {
        // If the rule depends on ADT subfacts (via `Adt(...)` pseudo-relations),
        // then it *can* change as new ADT subfacts are interned. In that case,
        // we must evaluate it every iteration of the stratum loop.
        let has_adt_fact = rule.clauses.iter().any(|c| match c {
            Clause::Fact(f) => context.adts.contains_key(&f.relation.to_string()),
            Clause::Adt(_) => true,
            _ => false,
        });

        // Otherwise, it will not change, so we only need to evaluate it once.
        let mut datalog_vars: HashSet<String> = HashSet::new();
        #[allow(clippy::needless_collect)]
        let fragments: Vec<_> = rule
            .clauses
            .iter()
            .cloned()
            .map(|clause| make_clause(context, clause, false, &mut datalog_vars, indices))
            .collect();
        let eval_loop = fragments.into_iter().rev().fold(goal, |x, f| f(x));
        if has_adt_fact || has_bang {
            quote! { #eval_loop }
        } else {
            quote! {
                if __crepe_first_iteration {
                    #eval_loop
                }
            }
        }
    } else {
        // Rule has one or more facts, so we use semi-naive evaluation
        let mut variants = Vec::new();
        for update_position in fact_positions {
            let mut datalog_vars: HashSet<String> = HashSet::new();
            #[allow(clippy::needless_collect)]
            let fragments: Vec<_> = rule
                .clauses
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, clause)| {
                    make_clause(context, clause, update_position == i, &mut datalog_vars, indices)
                })
                .collect();
            let eval_loop = fragments.into_iter().rev().fold(goal.clone(), |x, f| f(x));
            variants.push(eval_loop);
        }
        variants.into_iter().collect()
    }
}

fn make_clause(
    context: &Context,
    clause: Clause,
    only_update: bool,
    datalog_vars: &mut HashSet<String>,
    indices: &mut HashSet<Index>,
) -> Box<QuoteWrapper> {
    match clause {
        Clause::Fact(fact) => {
            let name = &fact.relation;
            // ADT-as-relation pseudo-clause: `Adt(x)` or `Adt(Adt::Variant(...))`
            if context.adts.contains_key(&name.to_string()) {
                assert!(!only_update);
                return make_adt_subfact_clause(fact, datalog_vars);
            }

            let rel = context.get_relation(&name.to_string()).expect("relation should exist");

            // Check if any field has an ADT pattern match
            let mut has_adt_pattern = false;
            let mut adt_patterns: Vec<Option<(String, AdtPattern)>> = Vec::new();

            for (i, field) in fact.fields.iter().enumerate() {
                if let FactField::Expr(expr) = field {
                    if let Some(pattern) = extract_adt_pattern(expr) {
                        // Check if this field's type is an ADT ID type
                        let field_ty = &rel.fields[i].ty;
                        if let Some(adt_decl) = context.is_adt_type(field_ty) {
                            let adt_name = adt_decl.name.to_string();
                            has_adt_pattern = true;
                            adt_patterns.push(Some((adt_name, pattern)));
                            continue;
                        }
                    }
                }
                adt_patterns.push(None);
            }

            // If we have ADT patterns, check if we need to bind fact field values
            // by looking at what variables are already in datalog_vars (from the goal)
            // This is a heuristic - we'll bind fact fields if a matching variable exists

            if fact.negate.is_some() {
                // Special case: stratified negation, needs to be handled separately
                assert!(!only_update);
                if has_adt_pattern {
                    abort!(fact.relation.span(), "ADT pattern matching not supported in negated clauses");
                }
                let to_mode = |f: &FactField| match f {
                    FactField::Ignored(_) => IndexMode::Free,
                    FactField::Ref(_, ident) => {
                        abort!(ident, "Unable to bind values in negated clause")
                    }
                    FactField::Expr(_) => IndexMode::Bound,
                    FactField::SubfactRef(q, _) => {
                        abort!(q.span(), "`?Adt::Variant(...)` is not supported in negated clauses")
                    }
                };
                let index = Index {
                    name: name.clone(),
                    mode: fact.fields.iter().map(to_mode).collect(),
                };
                let index_name = index.to_ident();
                indices.insert(index);
                let bound_fields: Vec<_> = fact
                    .fields
                    .iter()
                    .filter(|t| matches!(t, FactField::Expr(_)))
                    .cloned()
                    .collect();
                return Box::new(move |body| {
                    quote_spanned! {fact.relation.span()=>
                        if !#index_name.contains_key(&(#(#bound_fields,)*)) {
                            #body
                        }
                    }
                });
            }

            // Handle ADT pattern matching
            if has_adt_pattern {
                return make_adt_pattern_clause(context, &fact, rel, only_update, datalog_vars, indices, adt_patterns);
            }

            let mut setters = Vec::new();
            let mut index_mode = Vec::new();
            for (i, field) in fact.fields.iter().enumerate() {
                let idx = syn::Index::from(i);
                match field {
                    FactField::Ignored(_) => index_mode.push(IndexMode::Free),
                    FactField::Ref(_, ident) => {
                        index_mode.push(IndexMode::Free);
                        datalog_vars.insert(ident.to_string());
                        setters.push(quote! {
                            let #ident = &__crepe_var.#idx;
                        });
                    }
                    FactField::Expr(expr) => {
                        if let Some(var) = is_datalog_var(expr) {
                            let var_name = var.to_string();
                            if datalog_vars.contains(&var_name) {
                                index_mode.push(IndexMode::Bound);
                            } else {
                                index_mode.push(IndexMode::Free);
                                datalog_vars.insert(var_name);
                                setters.push(quote! {
                                    let #field = __crepe_var.#idx;
                                });
                            }
                        } else {
                            index_mode.push(IndexMode::Bound);
                        }
                    }
                    FactField::SubfactRef(q, _) => {
                        abort!(q.span(), "`?Adt::Variant(...)` is only supported in rule heads")
                    }
                }
            }
            let setters: proc_macro2::TokenStream = setters.into_iter().collect();

            if !index_mode.contains(&IndexMode::Bound) {
                let mut rel = format_ident!("__{}", &to_lowercase(name));
                if only_update {
                    rel = format_ident!("{}_update", rel);
                }
                // If no fields are bound, we don't need an index
                Box::new(move |body| {
                    quote_spanned! {fact.relation.span()=>
                        for __crepe_var in &#rel {
                            #setters
                            #body
                        }
                    }
                })
            } else {
                // Otherwise, we're going to need an index!
                let bound_fields: Vec<_> = index_mode
                    .iter()
                    .zip(fact.fields.iter())
                    .filter_map(|(mode, field)| match mode {
                        IndexMode::Bound => Some(field.clone()),
                        IndexMode::Free => None,
                    })
                    .collect();
                let index = Index {
                    name: name.clone(),
                    mode: index_mode,
                };
                let mut index_name = Ident::new(&index.to_string(), name.span());
                if only_update {
                    index_name = format_ident!("{}_update", index_name);
                }
                indices.insert(index);
                Box::new(move |body| {
                    quote_spanned! {fact.relation.span()=>
                        if let Some(__crepe_iter) = #index_name.get(&(#(#bound_fields,)*)) {
                            for __crepe_var in __crepe_iter {
                                #setters
                                #body
                            }
                        }
                    }
                })
            }
        }
        Clause::Adt(expr) => {
            assert!(!only_update);
            let pattern = extract_adt_pattern(&expr).unwrap_or_else(|| {
                abort!(expr.span(), "Expected an ADT constructor like `DoLength::Call(x)`")
            });

            let adt_name = pattern.adt_name;
            let variant_name = pattern.variant_name;
            let args = pattern.fields;

            let adt_decl = context.adts.get(&adt_name.to_string()).unwrap_or_else(|| {
                abort!(adt_name.span(), "Unknown ADT '{}'", adt_name)
            });

            let expected_types = adt_variant_field_types(adt_decl, &variant_name).unwrap_or_else(|| {
                abort!(variant_name.span(), "Unknown variant '{}::{}'", adt_name, variant_name)
            });

            if expected_types.len() != args.len() {
                abort!(
                    expr.span(),
                    "ADT constructor '{}::{}' expects {} argument(s), got {}",
                    adt_name,
                    variant_name,
                    expected_types.len(),
                    args.len()
                );
            }

            // Bind datalog vars found in constructor args
            for a in &args {
                if let Some(v) = is_datalog_var(a) {
                    datalog_vars.insert(v.to_string());
                }
            }

            let lower = adt_name.to_string().to_lowercase();
            let subfact_var = format_ident!("__{}_subfacts", lower);
            let pool_var = format_ident!("__{}_pool", lower);
            let interned_name = format_ident!("__{}Interned", adt_name);

            // Build pattern fields / equality checks.
            let mut pattern_fields: Vec<proc_macro2::TokenStream> = Vec::new();
            let mut checks: Vec<proc_macro2::TokenStream> = Vec::new();

            for (i, (arg, expected_ty)) in args.iter().zip(expected_types.iter()).enumerate() {
                let tmp = format_ident!("__field_{}", i);
                pattern_fields.push(quote! { #tmp });

                if is_self_reference_type(expected_ty, &adt_decl.name) {
                    // recursive field (Id type): match by equality with value
                    let arg_ts = quote! { #arg };
                    checks.push(quote! { if #tmp != #arg_ts { continue; } });
                } else if let Some(var) = is_datalog_var(arg) {
                    // bind variable by value
                    checks.push(quote! { let #var = #tmp; });
                } else if matches!(arg, syn::Expr::Verbatim(_)) {
                    // wildcard
                } else {
                    let arg_ts = quote! { #arg };
                    checks.push(quote! { if #tmp != #arg_ts { continue; } });
                }
            }

            let is_unit = pattern_fields.is_empty();

            Box::new(move |body| {
                if is_unit {
                    quote! {
                        let __crepe_subfacts_snapshot: ::std::vec::Vec<_> =
                            #subfact_var.iter().copied().collect();
                        for __crepe_id in __crepe_subfacts_snapshot {
                            let __adt_value = #pool_var.get(__crepe_id).clone();
                            if let #interned_name::#variant_name = __adt_value {
                                #body
                            }
                        }
                    }
                } else {
                    quote! {
                        let __crepe_subfacts_snapshot: ::std::vec::Vec<_> =
                            #subfact_var.iter().copied().collect();
                        for __crepe_id in __crepe_subfacts_snapshot {
                            let __adt_value = #pool_var.get(__crepe_id).clone();
                            if let #interned_name::#variant_name(#(#pattern_fields),*) = __adt_value {
                                #(#checks)*
                                #body
                            }
                        }
                    }
                }
            })
        }
        Clause::Expr(expr) => {
            assert!(!only_update);
            Box::new(move |body| {
                quote! {
                    #[allow(unused_parens)]
                    if #expr { #body }
                }
            })
        }
        Clause::Let(guard) => {
            assert!(!only_update);

            // Check if this is an ADT pattern match like `List::Cons(head, tail_id) = list_id`
            if let Some((adt_name, variant_name, field_pats, rhs_ident)) = extract_adt_pattern_from_let(&guard.pat, &guard.expr, context) {
                // Generate ADT pattern matching code
                let pool_var = format_ident!("__{}_pool", adt_name.to_string().to_lowercase());
                let interned_name = format_ident!("__{}Interned", adt_name);
                let adt_value_var = format_ident!("__adt_value_let");

                // Extract variables from field patterns
                let mut field_bindings = Vec::new();
                let mut pattern_fields: Vec<proc_macro2::TokenStream> = Vec::new();

                for (i, field_pat) in field_pats.iter().enumerate() {
                    // Check if field pattern is a variable or wildcard
                    match field_pat {
                        Pat::Wild(_) => {
                            pattern_fields.push(quote! { _ });
                        }
                        Pat::Ident(pi) => {
                            let var_name = &pi.ident;
                            datalog_vars.insert(var_name.to_string());
                            let temp_var = format_ident!("__field_{}", i);
                            pattern_fields.push(quote! { #temp_var });
                            let var_name_clone = var_name.clone();
                            field_bindings.push(quote! {
                                let #var_name_clone = #temp_var;
                            });
                        }
                        _ => {
                            // Other patterns - bind to temp and check equality
                            let temp_var = format_ident!("__field_{}", i);
                            pattern_fields.push(quote! { #temp_var });
                            let field_pat_clone = field_pat.clone();
                            field_bindings.push(quote! {
                                if !matches!(#temp_var, #field_pat_clone) {
                                    continue;
                                }
                            });
                        }
                    }
                }

                let field_bindings: proc_macro2::TokenStream = field_bindings.into_iter().collect();
                let pool_var_clone = pool_var.clone();
                let interned_name_clone = interned_name.clone();
                let variant_name_clone = variant_name.clone();
                let adt_value_var_clone = adt_value_var.clone();
                let rhs_ident_clone = rhs_ident.clone();

                if field_pats.is_empty() {
                    // Unit variant
                    return Box::new(move |body| {
                        quote! {
                            let #adt_value_var_clone = #pool_var_clone.get(#rhs_ident_clone).clone();
                            if let #interned_name_clone::#variant_name_clone = #adt_value_var_clone {
                                #body
                            }
                        }
                    });
                } else {
                    // Variant with fields
                    let pattern_fields_clone = pattern_fields.clone();
                    let field_bindings_clone = field_bindings.clone();
                    return Box::new(move |body| {
                        quote! {
                            let #adt_value_var_clone = #pool_var_clone.get(#rhs_ident_clone).clone();
                            if let #interned_name_clone::#variant_name_clone(#(#pattern_fields_clone),*) = #adt_value_var_clone {
                                #field_bindings_clone
                                #body
                            }
                        }
                    });
                }
            }

            // Regular let binding - not an ADT pattern
            pat_datalog_vars(&guard.pat, datalog_vars);
            let pat = guard.pat;
            let expr = guard.expr;
            // Slog-ish splice: allow `let x = !Adt::Variant({Rel})` to expand over all facts in a 1-arity relation.
            if let Some(inner) = is_unary_bang(expr.as_ref()) {
                if let Some(p) = extract_adt_pattern(inner) {
                    let mut splice_rel: Option<Ident> = None;
                    let mut splice_arg_idx: Option<usize> = None;
                    for (i, a) in p.fields.iter().enumerate() {
                        if let Some(rel) = extract_brace_relation(a) {
                            splice_rel = Some(rel);
                            splice_arg_idx = Some(i);
                            break;
                        }
                    }

                    if let (Some(rel_name), Some(splice_i)) = (splice_rel, splice_arg_idx) {
                        // Validate relation exists and has arity 1.
                        let rel = context.get_relation(&rel_name.to_string()).unwrap_or_else(|| {
                            abort!(
                                rel_name.span(),
                                "Unknown relation '{}' used in {{...}} splice",
                                rel_name
                            )
                        });
                        if rel.fields.len() != 1 {
                            abort!(
                                rel_name.span(),
                                "{{{}}} splice is only supported for 1-arity relations",
                                rel_name
                            );
                        }

                        // Replace the splice argument with a temporary variable that will be bound in the loop.
                        let splice_var = format_ident!("__crepe_splice");
                        let mut new_fields = p.fields.clone();
                        new_fields[splice_i] = syn::parse_quote!(#splice_var);

                        let adt_name = p.adt_name.clone();
                        let variant_name = p.variant_name.clone();
                        let field_ts: Vec<proc_macro2::TokenStream> =
                            new_fields.iter().map(|e| quote! { #e }).collect();
                        let ctor_ts = if field_ts.is_empty() {
                            quote! { #adt_name::#variant_name }
                        } else {
                            quote! { #adt_name::#variant_name(#(#field_ts),*) }
                        };
                        let ctor_expr: Expr = syn::parse2(ctor_ts)
                            .expect("internal error: could not parse synthesized ADT constructor");

                        let rhs = emit_adt_intern_expr(context, AdtInternMode::Create, &ctor_expr);
                        let rel_var = format_ident!("__{}", to_lowercase(&rel_name));
                        let rel_update = format_ident!("{}_update", rel_var);

                        return Box::new(move |body| {
                            quote! {
                                let __crepe_rel_snapshot: ::std::vec::Vec<_> =
                                    #rel_var.iter().chain(#rel_update.iter()).copied().collect();
                                for __crepe_row in __crepe_rel_snapshot {
                                    // Note: __crepe_row is the relation tuple struct value (Copy), not a reference.
                                    let #splice_var = __crepe_row.0;
                                    #[allow(irrefutable_let_patterns)]
                                    if let #pat = #rhs {
                                        #body
                                    }
                                }
                            }
                        });
                    }
                }
            }

            let rhs: proc_macro2::TokenStream = if let Some(inner) = is_unary_bang(expr.as_ref()) {
                if extract_adt_pattern(inner).is_some() {
                    emit_adt_intern_expr(context, AdtInternMode::Create, inner)
                } else {
                    quote! { #expr }
                }
            } else {
                quote! { #expr }
            };

            Box::new(move |body| {
                quote! {
                    #[allow(irrefutable_let_patterns)]
                    if let #pat = #rhs { #body }
                }
            })
        }
        Clause::For(For { pat, expr, .. }) => {
            assert!(!only_update);
            Box::new(move |body| {
                quote! {
                    for #pat in #expr { #body }
                }
            })
        }
        Clause::Bang(expr) => {
            assert!(!only_update);
            let create = emit_adt_intern_expr(context, AdtInternMode::Create, &expr);
            Box::new(move |body| {
                quote! {
                    let _ = #create;
                    #body
                }
            })
        }
    }
}

fn make_adt_subfact_clause(
    fact: Fact,
    datalog_vars: &mut HashSet<String>,
) -> Box<QuoteWrapper> {
    let adt_name = fact.relation.clone();
    let subfact_var = format_ident!("__{}_subfacts", adt_name.to_string().to_lowercase());
    let pool_var = format_ident!("__{}_pool", adt_name.to_string().to_lowercase());
    let interned_name = format_ident!("__{}Interned", adt_name);

    let fact_field_var_name = format!("{}_id", adt_name.to_string().to_lowercase());
    let span = adt_name.span();
    let fact_field_var = Ident::new(&fact_field_var_name, span);
    datalog_vars.insert(fact_field_var_name);

    if fact.fields.len() != 1 {
        abort!(
            span,
            "ADT '{}' used as a fact must have arity 1",
            adt_name
        );
    }

    let field = fact.fields.iter().next().expect("arity checked");

    match field {
        FactField::Ignored(_) => Box::new(move |body| {
            quote_spanned! {span=>
                let __crepe_subfacts_snapshot: ::std::vec::Vec<_> =
                    #subfact_var.iter().copied().collect();
                for #fact_field_var in __crepe_subfacts_snapshot {
                    #body
                }
            }
        }),
        FactField::Ref(_, ident) => {
            datalog_vars.insert(ident.to_string());
            let ident = ident.clone();
            Box::new(move |body| {
                quote_spanned! {span=>
                    let __crepe_subfacts_snapshot: ::std::vec::Vec<_> =
                        #subfact_var.iter().copied().collect();
                    for #fact_field_var in __crepe_subfacts_snapshot {
                        let #ident = &#fact_field_var;
                        #body
                    }
                }
            })
        }
        FactField::Expr(expr) => {
            // Pattern form: Adt(Adt::Variant(...))
            if let Some(pattern) = extract_adt_pattern(expr.as_ref()) {
                // Bind pattern variables
                for v in adt_pattern_datalog_vars(&pattern) {
                    datalog_vars.insert(v.to_string());
                }

                let variant_name = pattern.variant_name;
                let mut pattern_fields: Vec<proc_macro2::TokenStream> = Vec::new();
                let mut field_bindings: Vec<proc_macro2::TokenStream> = Vec::new();

                for (i, arg) in pattern.fields.iter().enumerate() {
                    // Wildcard `_` is stored as Expr::Verbatim in our ADT pattern parser.
                    let is_wildcard = matches!(arg, syn::Expr::Verbatim(_))
                        || matches!(
                            arg,
                            syn::Expr::Path(syn::ExprPath { path, .. })
                                if path.is_ident(&syn::Ident::new("_", arg.span()))
                        );
                    if is_wildcard {
                        pattern_fields.push(quote! { _ });
                        continue;
                    }

                    let tmp = format_ident!("__field_{}", i);
                    pattern_fields.push(quote! { #tmp });

                    if let Some(var) = is_datalog_var(arg) {
                        field_bindings.push(quote! { let #var = #tmp; });
                    } else {
                        let arg_ts = quote! { #arg };
                        field_bindings.push(quote! {
                            if #arg_ts != #tmp {
                                continue;
                            }
                        });
                    }
                }

                let is_unit_variant = pattern.fields.is_empty();
                return Box::new(move |body| {
                    if is_unit_variant {
                        quote_spanned! {span=>
                            let __crepe_subfacts_snapshot: ::std::vec::Vec<_> =
                                #subfact_var.iter().copied().collect();
                            for #fact_field_var in __crepe_subfacts_snapshot {
                                let __adt_value = #pool_var.get(#fact_field_var).clone();
                                if let #interned_name::#variant_name = __adt_value {
                                    #(#field_bindings)*
                                    #body
                                }
                            }
                        }
                    } else {
                        quote_spanned! {span=>
                            let __crepe_subfacts_snapshot: ::std::vec::Vec<_> =
                                #subfact_var.iter().copied().collect();
                            for #fact_field_var in __crepe_subfacts_snapshot {
                                let __adt_value = #pool_var.get(#fact_field_var).clone();
                                if let #interned_name::#variant_name(#(#pattern_fields),*) = __adt_value {
                                    #(#field_bindings)*
                                    #body
                                }
                            }
                        }
                    }
                });
            }

            // Non-pattern form: Adt(id_or_var)
            if let Some(var) = is_datalog_var(expr.as_ref()) {
                let var_name = var.to_string();
                if datalog_vars.contains(&var_name) {
                    // Bound: membership test
                    let bound_expr = expr.clone();
                    return Box::new(move |body| {
                        quote_spanned! {span=>
                            if #subfact_var.contains(&#bound_expr) {
                                #body
                            }
                        }
                    });
                }
                datalog_vars.insert(var_name);
                let expr = expr.clone();
                return Box::new(move |body| {
                    quote_spanned! {span=>
                        let __crepe_subfacts_snapshot: ::std::vec::Vec<_> =
                            #subfact_var.iter().copied().collect();
                        for #fact_field_var in __crepe_subfacts_snapshot {
                            let #expr = #fact_field_var;
                            #body
                        }
                    }
                });
            }

            // Otherwise: treat as membership test against an expression
            let bound_expr = expr.clone();
            Box::new(move |body| {
                quote_spanned! {span=>
                    if #subfact_var.contains(&#bound_expr) {
                        #body
                    }
                }
            })
        }
        FactField::SubfactRef(q, _) => abort!(q.span(), "`?Adt::Variant(...)` is only supported in rule heads"),
    }
}

fn make_output_ty(context: &Context, hasher: proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let rel_fields = context.output_order.iter().map(|name| {
        let rel = context.rels_output.get(&name.to_string()).unwrap();
        relation_type(rel, LifetimeUsage::Item)
    });
    let adt_fields = context.adts_output.iter().map(|name| {
        let adt = context
            .adts
            .get(&name.to_string())
            .expect("ADT should exist");
        let generics = &adt.generics;
        quote! { #name #generics }
    });

    quote! {
        (
            #(::std::collections::HashSet<#rel_fields, #hasher>,)*
            #(::std::collections::HashSet<#adt_fields, #hasher>,)*
        )
    }
}

/// Returns whether an expression in a relation is a Datalog variable.
///
/// - `is_datalog_var(x) => Some(Ident("x"))`
/// - `is_datalog_var(_helloWorld) => Some(Ident("_helloWorld"))`
/// - `is_datalog_var(x + y) => None`
/// - `is_datalog_var(StartsWithCapitalLetter) => None`
/// - `is_datalog_var(true) => None`
fn is_datalog_var(expr: &Expr) -> Option<Ident> {
    use syn::{ExprPath, Path, PathArguments};
    match expr {
        Expr::Path(ExprPath {
            attrs,
            qself: None,
            path:
                Path {
                    leading_colon: None,
                    segments,
                },
        }) => {
            if attrs.is_empty() && segments.len() == 1 {
                let segment = segments.iter().next()?;
                if let PathArguments::None = segment.arguments {
                    let ident = segment.ident.clone();
                    match ident.to_string().chars().next() {
                        Some('a'..='z') | Some('_') => return Some(ident),
                        _ => (),
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Information about an ADT pattern match extracted from an expression.
/// For example, `Expr::Var(name)` extracts to AdtPattern { adt_name: "Expr", variant: "Var", fields: [name] }
#[derive(Clone)]
#[allow(dead_code)]
struct AdtPattern {
    /// The ADT type name (e.g., "Expr")
    adt_name: Ident,
    /// The variant name (e.g., "Var")
    variant_name: Ident,
    /// The field expressions/patterns
    fields: Vec<Expr>,
}

/// Check if an expression is an ADT pattern (like `Expr::Var(x)` or `Expr::App(e1, e2)`).
/// Returns the ADT name, variant name, and field expressions if it matches.
#[allow(dead_code)]
fn extract_adt_pattern(expr: &Expr) -> Option<AdtPattern> {
    use syn::{ExprCall, ExprPath};

    match expr {
        // Handle Expr::Variant(fields...) which parses as a Call expression
        Expr::Call(ExprCall { func, args, .. }) => {
            // The function should be a path like Expr::Var
            if let Expr::Path(ExprPath { path, qself: None, .. }) = func.as_ref() {
                if path.segments.len() == 2 {
                    let adt_name = path.segments[0].ident.clone();
                    let variant_name = path.segments[1].ident.clone();

                    // Check if ADT name starts with capital letter
                    if adt_name.to_string().chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
                        return Some(AdtPattern {
                            adt_name,
                            variant_name,
                            fields: args.iter().cloned().collect(),
                        });
                    }
                }
            }
            None
        }
        // Handle unit variants like Expr::Nil (parsed as a path)
        Expr::Path(ExprPath { path, qself: None, .. }) => {
            if path.segments.len() == 2 {
                let adt_name = path.segments[0].ident.clone();
                let variant_name = path.segments[1].ident.clone();

                // Check if ADT name starts with capital letter
                if adt_name.to_string().chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
                    return Some(AdtPattern {
                        adt_name,
                        variant_name,
                        fields: Vec::new(),
                    });
                }
            }
            None
        }
        _ => None,
    }
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum AdtInternMode {
    /// Create / intern (Slog `!` semantics)
    Create,
    /// Lookup-only (Slog `?` semantics)
    Lookup,
}

fn is_unary_bang(expr: &Expr) -> Option<&Expr> {
    match expr {
        Expr::Unary(u) => match &u.op {
            syn::UnOp::Not(_) => Some(u.expr.as_ref()),
            _ => None,
        },
        _ => None,
    }
}

fn extract_brace_relation(expr: &Expr) -> Option<Ident> {
    // Detect `{RelName}` as a block with a single expression statement that is a simple ident.
    if let Expr::Block(b) = expr {
        if b.block.stmts.len() == 1 {
            if let syn::Stmt::Expr(inner, _) = &b.block.stmts[0] {
                if let Expr::Path(p) = inner {
                    if p.attrs.is_empty()
                        && p.qself.is_none()
                        && p.path.leading_colon.is_none()
                        && p.path.segments.len() == 1
                        && matches!(p.path.segments[0].arguments, syn::PathArguments::None)
                    {
                        return Some(p.path.segments[0].ident.clone());
                    }
                }
            }
        }
    }
    None
}

fn adt_variant_field_types<'a>(adt: &'a AdtDecl, variant: &Ident) -> Option<Vec<&'a Type>> {
    for v in adt.variants.iter() {
        if v.name == *variant {
            if let Some(fields) = &v.fields {
                return Some(fields.fields.iter().collect());
            }
            return Some(Vec::new());
        }
    }
    None
}

fn is_self_reference_type(ty: &Type, adt_name: &Ident) -> bool {
    match ty {
        Type::Path(type_path) => {
            if type_path.qself.is_none() {
                if let Some(segment) = type_path.path.segments.last() {
                    return segment.ident == *adt_name;
                }
            }
            false
        }
        Type::Paren(paren) => is_self_reference_type(&paren.elem, adt_name),
        _ => false,
    }
}

fn emit_adt_intern_expr(
    context: &Context,
    mode: AdtInternMode,
    ctor_expr: &Expr,
) -> proc_macro2::TokenStream {
    let pattern = extract_adt_pattern(ctor_expr).unwrap_or_else(|| {
        abort!(
            ctor_expr.span(),
            "Expected an ADT constructor like `Adt::Variant(...)`"
        )
    });

    let adt_name = pattern.adt_name;
    let variant_name = pattern.variant_name;
    let args = pattern.fields;

    let adt_decl = context.adts.get(&adt_name.to_string()).unwrap_or_else(|| {
        abort!(
            adt_name.span(),
            "Unknown ADT '{}'. Did you forget to declare it with `@adt enum {}`?",
            adt_name,
            adt_name
        )
    });

    let expected_types = adt_variant_field_types(adt_decl, &variant_name).unwrap_or_else(|| {
        abort!(
            variant_name.span(),
            "Unknown variant '{}::{}'",
            adt_name,
            variant_name
        )
    });

    if expected_types.len() != args.len() {
        abort!(
            ctor_expr.span(),
            "ADT constructor '{}::{}' expects {} argument(s), got {}",
            adt_name,
            variant_name,
            expected_types.len(),
            args.len()
        );
    }

    let pool_var = format_ident!("__{}_pool", adt_name.to_string().to_lowercase());
    let subfact_var = format_ident!("__{}_subfacts", adt_name.to_string().to_lowercase());
    let interned_name = format_ident!("__{}Interned", adt_name);

    let mut arg_toks: Vec<proc_macro2::TokenStream> = Vec::new();
    for (arg_expr, expected_ty) in args.iter().zip(expected_types.iter()) {
        if is_self_reference_type(expected_ty, &adt_decl.name) {
            // Recursive position: should be an AdtId. Permit nested constructors in Create mode.
            if let Some(inner) = is_unary_bang(arg_expr) {
                if mode == AdtInternMode::Lookup {
                    abort!(arg_expr.span(), "Nested `!` is not allowed inside `?` subfact lookup");
                }
                arg_toks.push(emit_adt_intern_expr(context, AdtInternMode::Create, inner));
                continue;
            }
            if extract_adt_pattern(arg_expr).is_some() {
                if mode == AdtInternMode::Create {
                    arg_toks.push(emit_adt_intern_expr(context, AdtInternMode::Create, arg_expr));
                    continue;
                }
                abort!(
                    arg_expr.span(),
                    "Nested ADT constructors are not allowed inside `?` subfact lookup; pass an `{}`Id instead",
                    adt_name
                );
            }
        }
        arg_toks.push(quote! { #arg_expr });
    }

    let interned_value = if arg_toks.is_empty() {
        quote! { #interned_name::#variant_name }
    } else {
        quote! { #interned_name::#variant_name(#(#arg_toks),*) }
    };

    match mode {
        AdtInternMode::Create => {
            quote! {{
                let __interned = #interned_value;
                let __id = #pool_var.intern(__interned);
                let __added = #subfact_var.insert(__id);
                __crepe_subfacts_changed |= __added;
                __crepe_global_subfacts_changed |= __added;
                __id
            }}
        }
        AdtInternMode::Lookup => {
            quote! {
                #pool_var.value_to_id.get(&#interned_value).copied()
            }
        }
    }
}

/// Extract all datalog variable names from an ADT pattern's fields.
fn adt_pattern_datalog_vars(pattern: &AdtPattern) -> Vec<Ident> {
    pattern
        .fields
        .iter()
        .filter_map(|expr| is_datalog_var(expr))
        .collect()
}

/// Generate code for a fact clause that contains ADT pattern matching.
/// For example, `AllTerms(Term::VarRef(var))` should iterate over AllTerms,
/// look up each term_id in the pool, and match against the pattern.
fn make_adt_pattern_clause(
    _context: &Context,
    fact: &Fact,
    _rel: &Relation,
    only_update: bool,
    datalog_vars: &mut HashSet<String>,
    _indices: &mut HashSet<Index>,
    adt_patterns: Vec<Option<(String, AdtPattern)>>,
) -> Box<QuoteWrapper> {
    let name = &fact.relation;
    let rel_var_name = if only_update {
        format_ident!("__{}_update", &to_lowercase(name))
    } else {
        format_ident!("__{}", &to_lowercase(name))
    };

    // Build nested pattern matching code
    // We'll create nested if-let statements for each ADT pattern
    let mut setters = Vec::new();
    // Store owned information needed for code generation
    #[allow(clippy::type_complexity)]
    let mut adt_match_info: Vec<(usize, Ident, Ident, Ident, usize, Ident, Vec<(Option<Ident>, Option<proc_macro2::TokenStream>, bool)>, syn::Index, Ident)> = Vec::new();

            // First pass: collect setters for non-ADT fields and collect ADT match info
    for (i, field) in fact.fields.iter().enumerate() {
        if let Some((ref adt_name, ref pattern)) = adt_patterns[i] {
            // This field has an ADT pattern - store info for later code generation
            let pool_var = format_ident!("__{}_pool", adt_name.to_lowercase());
            let interned_name = format_ident!("__{}Interned", adt_name);
            let adt_value_var = format_ident!("__adt_value_{}", i);
            let variant_name = pattern.variant_name.clone();
            let fact_field_idx = syn::Index::from(i);

            // Extract the fact field value (e.g., term_id from AllTerms(term_id))
            // Use naming convention: {adt_name}_id (e.g., term_id for Term, list_id for List)
            let fact_field_var_name = format!("{}_id", adt_name.to_lowercase());
            let fact_field_var = Ident::new(&fact_field_var_name, fact.relation.span());

            // Register the fact field variable so it can be used in the goal
            datalog_vars.insert(fact_field_var_name.clone());

            // Extract field info: handle wildcards and variables
            let mut field_info = Vec::new();
            for expr in &pattern.fields {
                // Check if it's a wildcard `_`
                // `_` can be parsed as Expr::Path or Expr::Verbatim depending on context
                let is_wildcard = match expr {
                    syn::Expr::Path(syn::ExprPath { path, .. }) => {
                        path.is_ident(&syn::Ident::new("_", expr.span()))
                    }
                    syn::Expr::Verbatim(_) => {
                        // Verbatim expressions are used for _ wildcards to avoid type checking
                        // We can detect them by checking if the expression is Verbatim
                        // (all _ wildcards in ADT patterns are stored as Verbatim)
                        true
                    }
                    _ => false,
                };

                if is_wildcard {
                    field_info.push((None, None, true)); // (var, expr, is_wildcard)
                } else if let Some(var) = is_datalog_var(expr) {
                    field_info.push((Some(var.clone()), None, false));
                } else {
                    field_info.push((None, Some(quote! { #expr }), false));
                }
            }

            // Extract variables from the pattern fields (excluding wildcards)
            let pattern_vars: Vec<_> = pattern.fields.iter()
                .filter_map(|expr| {
                    // Skip wildcards (both Path and Verbatim)
                    match expr {
                        syn::Expr::Path(syn::ExprPath { path, .. }) => {
                            if path.is_ident(&syn::Ident::new("_", expr.span())) {
                                return None;
                            }
                        }
                        syn::Expr::Verbatim(_) => {
                            // Verbatim expressions are wildcards
                            return None;
                        }
                        _ => {}
                    }
                    is_datalog_var(expr)
                })
                .collect();

            // Register these variables as datalog vars
            for var in &pattern_vars {
                datalog_vars.insert(var.to_string());
            }

            adt_match_info.push((i, pool_var, interned_name, adt_value_var, i, variant_name, field_info, fact_field_idx, fact_field_var));
        } else {
            // Regular field handling - add to setters
            let idx = syn::Index::from(i);
            match field {
                FactField::Ignored(_) => {
                    // No code needed
                }
                FactField::Ref(_, ident) => {
                    datalog_vars.insert(ident.to_string());
                    setters.push(quote! {
                        let #ident = &__crepe_var.#idx;
                    });
                }
                FactField::Expr(expr) => {
                    if let Some(var) = is_datalog_var(expr) {
                        let var_name = var.to_string();
                        if !datalog_vars.contains(&var_name) {
                            datalog_vars.insert(var_name);
                            setters.push(quote! {
                                let #field = __crepe_var.#idx;
                            });
                        }
                    }
                }
                FactField::SubfactRef(q, _) => {
                    abort!(q.span(), "`?Adt::Variant(...)` is only supported in rule heads")
                }
            }
        }
    }

    let setters: proc_macro2::TokenStream = setters.into_iter().collect();

    // Build nested pattern match chain
    Box::new(move |body| {
        // Start with the body and setters
        let mut code = quote! {
            #setters
            #body
        };

        // Wrap with ADT pattern matches in reverse order (innermost first)
        for (_i, pool_var, interned_name, adt_value_var, _field_idx, variant_name, field_info, fact_field_idx, fact_field_var) in adt_match_info.iter().rev() {
            // Extract the fact field value (the ADT ID) - bind it so it can be used in the goal
            // We'll bind it with a name that matches common patterns (like term_id for Term fields)
            let fact_field_binding = quote! {
                let #fact_field_var = __crepe_var.#fact_field_idx;
            };
            // Build pattern matching - need to use proper tuple struct field syntax
            let mut pattern_fields: Vec<proc_macro2::TokenStream> = Vec::new();
            let mut field_bindings: Vec<proc_macro2::TokenStream> = Vec::new();

            for (j, (var_opt, expr_ts_opt, is_wildcard)) in field_info.iter().enumerate() {
                if *is_wildcard {
                    // Wildcard - use _ in the pattern (this is valid in pattern context)
                    pattern_fields.push(quote! { _ });
                } else {
                    // For pattern matching, we bind the field to a temporary or variable
                    let temp_var = format_ident!("__field_{}", j);
                    pattern_fields.push(quote! { #temp_var });

                    if let Some(var) = var_opt {
                        // Variable field - bind it from the temp
                        field_bindings.push(quote! {
                            let #var = #temp_var;
                        });
                    } else if let Some(expr_ts) = expr_ts_opt {
                        // Non-variable field - generate equality check
                        field_bindings.push(quote! {
                            if #expr_ts != #temp_var {
                                continue;
                            }
                        });
                    }
                }
            }

            if field_info.is_empty() {
                // Unit variant
                code = quote! {
                    #fact_field_binding
                    let #adt_value_var = #pool_var.get(#fact_field_var).clone();
                    if let #interned_name::#variant_name = #adt_value_var {
                        #code
                    }
                };
            } else {
                // Variant with fields - use tuple struct pattern matching
                code = quote! {
                    #fact_field_binding
                    let #adt_value_var = #pool_var.get(#fact_field_var).clone();
                    if let #interned_name::#variant_name(#(#pattern_fields),*) = #adt_value_var {
                        #(#field_bindings)*
                        #code
                    }
                };
            }
        }

        quote! {
            for __crepe_var in &#rel_var_name {
                #code
            }
        }
    })
}

/// Extract ADT pattern from a let binding like `List::Cons(head, tail_id) = list_id`.
/// Returns (adt_name, variant_name, field_patterns, rhs_variable) if it's an ADT pattern match.
fn extract_adt_pattern_from_let(
    pat: &Pat,
    expr: &Expr,
    context: &Context,
) -> Option<(Ident, Ident, Vec<Pat>, Ident)> {
    use syn::{PatPath, PatTupleStruct};

    // Check if pattern is a tuple struct pattern like List::Cons(...)
    if let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = pat {
        if path.segments.len() == 2 {
            let adt_name = &path.segments[0].ident;
            let variant_name = &path.segments[1].ident;

            // Check if ADT name starts with uppercase and exists in context
            if adt_name.to_string().chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
                if context.adts.contains_key(&adt_name.to_string()) {
                    // Check if RHS is a variable
                    if let Some(rhs_var) = is_datalog_var(expr) {
                        return Some((
                            adt_name.clone(),
                            variant_name.clone(),
                            elems.iter().cloned().collect(),
                            rhs_var,
                        ));
                    }
                }
            }
        }
    }

    // Also support unit variants like `let List::Nil = list_id`.
    if let Pat::Path(PatPath { path, .. }) = pat {
        if path.segments.len() == 2 {
            let adt_name = &path.segments[0].ident;
            let variant_name = &path.segments[1].ident;
            if adt_name
                .to_string()
                .chars()
                .next()
                .map(|c| c.is_uppercase())
                .unwrap_or(false)
                && context.adts.contains_key(&adt_name.to_string())
            {
                if let Some(rhs_var) = is_datalog_var(expr) {
                    return Some((adt_name.clone(), variant_name.clone(), Vec::new(), rhs_var));
                }
            }
        }
    }
    None
}

/// Visits a pattern in `ExprLet` position, returning all Datalog variables that
/// are bound by that pattern.
fn pat_datalog_vars(pat: &Pat, datalog_vars: &mut HashSet<String>) {
    match pat {
        Pat::Const(_) => (),
        Pat::Ident(pi) => {
            datalog_vars.insert(pi.ident.to_string());
            if let Some((_, ref p)) = pi.subpat {
                pat_datalog_vars(p, datalog_vars);
            }
        }
        Pat::Lit(_) => (),
        Pat::Macro(pm) => abort!(pm.span(), "Macros not allowed in let bindings."),
        Pat::Or(_) => (),
        Pat::Paren(pp) => pat_datalog_vars(&pp.pat, datalog_vars),
        Pat::Path(_) => (),
        Pat::Range(_) => (),
        Pat::Reference(pr) => pat_datalog_vars(&pr.pat, datalog_vars),
        Pat::Rest(_) => (),
        Pat::Slice(ps) => {
            for e in &ps.elems {
                pat_datalog_vars(e, datalog_vars);
            }
        }
        Pat::Struct(ps) => {
            for field_pat in &ps.fields {
                pat_datalog_vars(&field_pat.pat, datalog_vars);
            }
        }
        Pat::Tuple(pt) => {
            for e in &pt.elems {
                pat_datalog_vars(e, datalog_vars);
            }
        }
        Pat::TupleStruct(pts) => {
            for e in &pts.elems {
                pat_datalog_vars(e, datalog_vars);
            }
        }
        Pat::Type(pt) => pat_datalog_vars(&pt.pat, datalog_vars),
        Pat::Verbatim(pv) => abort!(pv.span(), "Cannot parse verbatim pattern."),
        Pat::Wild(_) => (),
        _ => abort!(pat.span(), "Unsupported pattern type."),
    }
}

/// Converts an `Ident` to lowercase, with the same `Span`
fn to_lowercase(name: &Ident) -> Ident {
    let s = name.to_string().to_lowercase();
    Ident::new(&s, name.span())
}

/// Validate generic paraeters on a relation.
fn validate_generic_params(relation: &Relation) {
    if let Some(c) = relation.generics.const_params().next() {
        abort!(
            c.span(),
            "Const parameters are not yet supported in relations"
        );
    }

    // Where clauses are not yet supported
    if let Some(where_clause) = &relation.generics.where_clause {
        abort!(
            where_clause.where_token.span(),
            "Where clauses are not yet supported in relations. \
             Please specify trait bounds directly on the type parameter instead, e.g., `T: Trait`"
        );
    }

    // Check for default type parameters (not supported)
    for type_param in relation.generics.type_params() {
        if type_param.default.is_some() {
            abort!(
                type_param.ident.span(),
                "Default type parameters are not supported in relations. \
                 Please remove the default value from type parameter `{}`",
                type_param.ident
            );
        }
    }

    // Check for lifetime bounds (not supported)
    for lifetime_param in relation.generics.lifetimes() {
        if !lifetime_param.bounds.is_empty() {
            abort!(
                lifetime_param.lifetime.span(),
                "Lifetime bounds are not supported in relations. \
                 Please remove bounds from lifetime parameter `{}`",
                lifetime_param.lifetime
            );
        }
    }
}

/// Collect all unique type parameters from input relations.
fn collect_generic_params(context: &Context) -> Vec<&syn::TypeParam> {
    let mut seen = HashSet::new();
    let mut params = Vec::new();

    for relation in context.rels_input.values() {
        for param in relation.generics.type_params() {
            if seen.insert(param.ident.to_string()) {
                params.push(param);
            }
        }
    }

    params
}

/// Check if a type parameter has a specific trait bound.
fn has_bound(tp: &syn::TypeParam, bound_name: &str) -> bool {
    tp.bounds.iter().any(|b| match b {
        syn::TypeParamBound::Trait(trait_bound) => trait_bound
            .path
            .segments
            .last()
            .is_some_and(|seg| seg.ident == bound_name),
        _ => false,
    })
}

/// Required trait bounds for all generic types in Datalog relations.
const REQUIRED_BOUNDS: &[&str] = &["Hash", "Eq", "Clone", "Copy", "Default"];

/// Get the TokenStream for a required bound.
fn required_bound_token(name: &str) -> proc_macro2::TokenStream {
    match name {
        "Hash" => quote! { ::core::hash::Hash },
        "Eq" => quote! { ::std::cmp::Eq },
        "Clone" => quote! { ::std::clone::Clone },
        "Copy" => quote! { ::std::marker::Copy },
        "Default" => quote! { ::std::default::Default },
        _ => panic!("Unknown required bound: {}", name),
    }
}

/// Merge user bounds with required bounds, avoiding duplicates.
fn merge_bounds_with_required(tp: &syn::TypeParam) -> proc_macro2::TokenStream {
    let ident = &tp.ident;
    let user_bounds = &tp.bounds;

    // Collect missing required bounds
    let missing_bounds: Vec<_> = REQUIRED_BOUNDS
        .iter()
        .filter(|&req| !has_bound(tp, req))
        .map(|req| required_bound_token(req))
        .collect();

    // Combine user bounds + missing required bounds
    match (user_bounds.is_empty(), missing_bounds.is_empty()) {
        (true, true) => quote! { #ident }, // No bounds at all (shouldn't happen)
        (true, false) => quote! { #ident: #(#missing_bounds)+* },
        (false, true) => quote! { #ident: #user_bounds },
        (false, false) => quote! { #ident: #user_bounds + #(#missing_bounds)+* },
    }
}

/// Helper to format generic parameters with angle brackets.
/// Returns `<item1, item2, ...>` or empty if the list is empty.
fn format_generics(items: Vec<proc_macro2::TokenStream>) -> proc_macro2::TokenStream {
    if items.is_empty() {
        quote! {}
    } else {
        quote! { <#(#items),*> }
    }
}

/// Create a TokenStream for generic parameters (lifetimes + type params).
fn generic_params_decl(context: &Context) -> proc_macro2::TokenStream {
    let mut items = Vec::new();
    if context.has_input_lifetime {
        items.push(quote! { 'a });
    }
    items.extend(
        collect_generic_params(context)
            .into_iter()
            .map(merge_bounds_with_required),
    );
    format_generics(items)
}

/// Create a TokenStream for generic arguments (just the names, no bounds).
fn generic_params_args(context: &Context) -> proc_macro2::TokenStream {
    let mut items = Vec::new();
    if context.has_input_lifetime {
        items.push(quote! { 'a });
    }
    items.extend(collect_generic_params(context).into_iter().map(|tp| {
        let ident = &tp.ident;
        quote! { #ident }
    }));
    format_generics(items)
}

enum LifetimeUsage {
    Item,
    Local,
}

/// Returns the type of a relation, with appropriate lifetimes and type parameters.
fn relation_type(rel: &Relation, usage: LifetimeUsage) -> proc_macro2::TokenStream {
    let symbol = match rel.relation_type().unwrap() {
        RelationType::Input | RelationType::Output => "'a",
        RelationType::Intermediate => match usage {
            LifetimeUsage::Item => "'a",
            LifetimeUsage::Local => "'_",
        },
    };

    let name = &rel.name;

    // Build list of generic arguments
    let mut items = Vec::new();
    items.extend(rel.generics.lifetimes().map(|l| {
        let lifetime = Lifetime::new(symbol, l.span());
        quote! { #lifetime }
    }));
    items.extend(rel.generics.type_params().map(|tp| {
        let ident = &tp.ident;
        quote! { #ident }
    }));

    // Format with angle brackets if there are any generics
    if items.is_empty() {
        quote! { #name }
    } else {
        quote! { #name<#(#items),*> }
    }
}
