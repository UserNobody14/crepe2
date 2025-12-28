//! Parsing logic

use quote::{quote, ToTokens};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{
    braced, parenthesized, parse_quote, token, Attribute, Expr, ExprCall, ExprLet, ExprPath, Field, Generics, Ident,
    Pat, Path, Result, Token, Type, Visibility,
};

#[derive(Clone)]
pub struct Program {
    pub relations: Vec<Relation>,
    pub rules: Vec<Rule>,
    pub adts: Vec<AdtDecl>,
}

/// An ADT (Algebraic Data Type) declaration for subfact closure support.
/// Syntax:
/// - `@adt enum Name { Variant1(Type1, Type2), Variant2(Type3), ... }`
/// - `@input @adt enum Name { ... }`
/// - `@output @adt enum Name { ... }`
#[derive(Clone)]
pub struct AdtDecl {
    /// Optional IO tag (`input` or `output`) applied to this ADT.
    pub io_attribute: Option<Ident>,
    pub attrs: Vec<Attribute>,
    pub visibility: Visibility,
    pub enum_token: Token![enum],
    pub name: Ident,
    pub generics: Generics,
    pub _brace_token: token::Brace,
    pub variants: Punctuated<AdtVariant, Token![,]>,
}

/// A single variant of an ADT enum.
/// Syntax: `VariantName(Type1, Type2, ...)` or `VariantName` (unit variant)
#[derive(Clone)]
pub struct AdtVariant {
    pub attrs: Vec<Attribute>,
    pub name: Ident,
    pub fields: Option<AdtVariantFields>,
}

/// The fields of an ADT variant (tuple-style only for now).
#[derive(Clone)]
pub struct AdtVariantFields {
    pub _paren_token: token::Paren,
    pub fields: Punctuated<Type, Token![,]>,
}

impl Parse for AdtDecl {
    fn parse(input: ParseStream) -> Result<Self> {
        // Allow optional IO attribute before @adt.
        // Examples:
        // - @adt enum ...
        // - @input @adt enum ...
        // - @output @adt enum ...
        let _: Token![@] = input.parse()?;
        let first: Ident = input.parse()?;

        let io_attribute = if first == "input" || first == "output" {
            let _: Token![@] = input.parse()?;
            let adt_ident: Ident = input.parse()?;
            if adt_ident != "adt" {
                return Err(input.error("expected @adt after @input/@output"));
            }
            Some(first)
        } else {
            if first != "adt" {
                return Err(input.error("expected @adt or @input/@output @adt"));
            }
            None
        };

        let content;
        #[allow(clippy::mixed_read_write_in_expression)]
        Ok(Self {
            io_attribute,
            attrs: input.call(Attribute::parse_outer)?,
            visibility: input.parse()?,
            enum_token: input.parse()?,
            name: input.parse()?,
            generics: input.parse()?,
            _brace_token: braced!(content in input),
            variants: content.parse_terminated(AdtVariant::parse, Token![,])?,
        })
    }
}

impl Parse for AdtVariant {
    fn parse(input: ParseStream) -> Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let name: Ident = input.parse()?;

        let fields = if input.peek(token::Paren) {
            let content;
            Some(AdtVariantFields {
                _paren_token: parenthesized!(content in input),
                fields: content.parse_terminated(Type::parse, Token![,])?,
            })
        } else {
            None
        };

        Ok(Self { attrs, name, fields })
    }
}

impl Parse for Program {
    fn parse(input: ParseStream) -> Result<Self> {
        let mut relations: Vec<Relation> = Vec::new();
        let mut rules: Vec<Rule> = Vec::new();
        let mut adts: Vec<AdtDecl> = Vec::new();

        while !input.is_empty() {
            let lookahead = input.lookahead1();
            if lookahead.peek(Token![@]) {
                // Peek ahead to see if this is @adt or @input/@output
                let fork = input.fork();
                let _: Token![@] = fork.parse()?;
                let attr: Ident = fork.parse()?;

                if attr == "adt" {
                    // Parse @adt enum declaration
                    adts.push(input.parse()?);
                } else if attr == "input" || attr == "output" {
                    // Could be @input @adt ... or a normal @input/@output relation.
                    let fork2 = fork.fork();
                    if fork2.peek(Token![@]) {
                        let _: Token![@] = fork2.parse()?;
                        if let Ok(attr2) = fork2.parse::<Ident>() {
                            if attr2 == "adt" {
                                adts.push(input.parse()?);
                                continue;
                            }
                        }
                    }
                    relations.push(input.parse()?);
                } else {
                    // Parse @input/@output relation (or error later)
                    relations.push(input.parse()?);
                }
            } else if lookahead.peek(Token![struct]) {
                relations.push(input.parse()?);
            } else if lookahead.peek(Ident) {
                rules.push(input.parse()?);
            } else {
                return Err(lookahead.error());
            }
        }

        Ok(Self {
            relations,
            rules,
            adts,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationType {
    Input,
    Intermediate,
    Output,
}

#[derive(Clone)]
pub struct Relation {
    pub attribute: Option<Ident>,
    pub attrs: Vec<Attribute>,
    pub visibility: Visibility,
    pub struct_token: Token![struct],
    pub name: Ident,
    pub generics: Generics,
    pub _paren_token: token::Paren,
    pub fields: Punctuated<Field, Token![,]>,
    pub semi_token: Token![;],
}

impl Relation {
    pub fn relation_type(&self) -> std::result::Result<RelationType, &Ident> {
        if let Some(attr) = &self.attribute {
            if attr == "input" {
                Ok(RelationType::Input)
            } else if attr == "output" {
                Ok(RelationType::Output)
            } else {
                Err(attr)
            }
        } else {
            Ok(RelationType::Intermediate)
        }
    }
}

fn is_adt_attribute(attribute: Option<Ident>) -> (bool, Option<Ident>) {
    match attribute {
        Some(ident) => (ident == "adt", Some(ident)),
        None => (false, None),
    }
}
impl Parse for Relation {
    fn parse(input: ParseStream) -> Result<Self> {
        let attribute_raw = if input.peek(Token![@]) {
            let _: Token![@] = input.parse()?; // @
            Some(input.parse()?) // Ident
        } else {
            None
        };
        // If the attribute is "adt", throw an error
        let (is_adt, attribute) = is_adt_attribute(attribute_raw);
        if is_adt {

            return Err(input.error("adt is not a valid relation type"));
        }
        let content;
        #[allow(clippy::mixed_read_write_in_expression)]
        Ok(Self {
            attribute,
            attrs: input.call(Attribute::parse_outer)?,
            visibility: input.parse()?,
            struct_token: input.parse()?,
            name: input.parse()?,
            generics: input.parse()?,
            _paren_token: parenthesized!(content in input),
            fields: content.parse_terminated(Field::parse_unnamed, Token![,])?,
            semi_token: input.parse()?,
        })
    }
}

#[derive(Clone)]
pub struct Rule {
    pub goal: Fact,
    pub _arrow_token: Token![<-],
    pub clauses: Punctuated<Clause, Token![,]>,
    pub _semi_token: Token![;],
}

impl Parse for Rule {
    fn parse(input: ParseStream) -> Result<Self> {
        let goal = input.parse()?;
        let lookahead = input.lookahead1();

        // A fact followed by a semicolon is the same as a rule with a single
        // clause of `(true)`
        if lookahead.peek(Token![;]) {
            let _semi_token = input.parse()?;

            let _arrow_token = parse_quote!(<-);
            let clauses = parse_quote!((true));

            Ok(Self {
                goal,
                _arrow_token,
                clauses,
                _semi_token,
            })
        } else {
            Ok(Self {
                goal,
                _arrow_token: input.parse()?,
                clauses: Punctuated::parse_separated_nonempty(input)?,
                _semi_token: input.parse()?,
            })
        }
    }
}

#[derive(Clone)]
pub enum Clause {
    Fact(Fact),
    Expr(Expr),
    Let(ExprLet),
    For(For),
    /// Bang clause: `!Adt::Variant(...)` creates/interns an ADT subfact during rule evaluation.
    Bang(Expr),
    /// Bare ADT subfact clause (Slog-ish): `DoLength::Call(x)` used as a body clause.
    Adt(Expr),
}

impl Parse for Clause {
    fn parse(input: ParseStream) -> Result<Self> {
        let lookahead = input.lookahead1();
        if lookahead.peek(token::Paren) {
            input.parse().map(Clause::Expr)
        } else if lookahead.peek(Token![let]) {
            input.parse().map(Clause::Let)
        } else if lookahead.peek(Token![for]) {
            input.parse().map(Clause::For)
        } else if lookahead.peek(Ident) || lookahead.peek(Token![!]) {
            // If this begins with `!`, it could be either:
            // - a negated fact: !Rel(...)
            // - a bang ADT constructor: !Adt::Variant(...)
            if lookahead.peek(Token![!]) {
                let fork = input.fork();
                let _: Token![!] = fork.parse()?;
                if let Ok(path) = fork.parse::<Path>() {
                    if path.segments.len() == 2 {
                        // Treat as bang constructor.
                        let _bang: Token![!] = input.parse()?;
                        let expr = parse_adt_constructor_expr(input)?;
                        return Ok(Clause::Bang(expr));
                    }
                }
            }

            // Slog-ish: allow bare ADT subfact clause like `DoLength::Call(list_id)` (or unit variant `DoLength::Nil`)
            // without wrapping it as `DoLength(DoLength::Call(list_id))`.
            // We detect it as a 2-segment path `Adt::Variant` and parse it as an ADT constructor expression.
            let fork = input.fork();
            if let Ok(path) = fork.parse::<Path>() {
                if path.segments.len() == 2 {
                    if path.segments[0]
                        .ident
                        .to_string()
                        .chars()
                        .next()
                        .map(|c| c.is_uppercase())
                        .unwrap_or(false)
                    {
                        let expr = parse_adt_constructor_expr(input)?;
                        return Ok(Clause::Adt(expr));
                    }
                }
            }

            // Check if this might be an ADT pattern let binding (e.g., List::Cons(...) = ...)
            let fork = input.fork();
            if let Ok(path) = fork.parse::<Path>() {
                if path.segments.len() == 2 {
                    // Check if first segment starts with uppercase (likely an ADT)
                    let first_seg = &path.segments[0];
                    if first_seg.ident.to_string().chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
                        // Check if it has parentheses and then an equals sign
                        if fork.peek(token::Paren) {
                            let content;
                            let _ = parenthesized!(content in fork);
                            // Skip the content for now - we'll parse it properly below
                            if fork.peek(Token![=]) {
                                // This looks like an ADT pattern let binding - parse it
                                let pat = Pat::parse_single(input)?;
                                let _eq: Token![=] = input.parse()?;
                                let expr: Expr = input.parse()?;
                                // Create an ExprLet with the pattern and expression
                                return Ok(Clause::Let(ExprLet {
                                    attrs: Vec::new(),
                                    let_token: parse_quote!(let),
                                    pat: Box::new(pat),
                                    eq_token: parse_quote!(=),
                                    expr: Box::new(expr),
                                }));
                            }
                        }
                    }
                }
            }
            // Not an ADT pattern let binding - parse as fact
            input.parse().map(Clause::Fact)
        } else {
            Err(lookahead.error())
        }
    }
}

#[derive(Clone)]
pub struct Fact {
    pub negate: Option<Token![!]>,
    pub relation: Ident,
    pub _paren_token: token::Paren,
    pub fields: Punctuated<FactField, Token![,]>,
}

impl Parse for Fact {
    fn parse(input: ParseStream) -> Result<Self> {
        let content;
        #[allow(clippy::mixed_read_write_in_expression)]
        Ok(Self {
            negate: input.parse()?,
            relation: input.parse()?,
            _paren_token: parenthesized!(content in input),
            fields: content.parse_terminated(
                |input| {
                    if input.peek(Token![_]) {
                        Ok(FactField::Ignored(input.parse()?))
                    } else if input.peek(Token![?]) {
                        let q: Token![?] = input.parse()?;
                        let expr = parse_adt_constructor_expr(input)?;
                        Ok(FactField::SubfactRef(q, Box::new(expr)))
                    } else if input.peek(Token![ref]) {
                        let ref_tok: Token![ref] = input.parse()?;
                        let ident: Ident = input.parse()?;
                        Ok(FactField::Ref(ref_tok, ident))
                    } else {
                        // Try to parse ADT patterns specially to allow _ in argument positions
                        // Peek ahead to see if this looks like an ADT pattern (Ident::Ident(...))
                        if let Ok(expr) = parse_adt_pattern_expr(input) {
                            Ok(FactField::Expr(Box::new(expr)))
                        } else {
                            // Fall back to regular expression parsing
                            Ok(FactField::Expr(input.parse()?))
                        }
                    }
                },
                Token![,],
            )?,
        })
    }
}

#[derive(Clone)]
pub struct For {
    pub _for_token: Token![for],
    pub pat: Pat,
    pub _in_token: Token![in],
    pub expr: Expr,
}

impl Parse for For {
    fn parse(input: ParseStream) -> Result<Self> {
        #[allow(clippy::mixed_read_write_in_expression)]
        Ok(Self {
            _for_token: input.parse()?,
            pat: Pat::parse_single(input)?,
            _in_token: input.parse()?,
            expr: input.parse()?,
        })
    }
}

#[derive(Clone)]
pub enum FactField {
    Ignored(Token![_]),
    Ref(Token![ref], Ident),
    Expr(Box<Expr>),
    /// Subfact reference (lookup-only): `?Adt::Variant(...)` in a head field.
    SubfactRef(Token![?], Box<Expr>),
}

/// Parse an ADT pattern expression that allows `_` in argument positions.
/// For example: `Term::App(func_id, _)` where `_` is allowed.
fn parse_adt_pattern_expr(input: syn::parse::ParseStream) -> syn::Result<Expr> {
    // Peek to see if we have Ident::Ident pattern
    let fork = input.fork();

    // Try to parse as path with two segments (e.g., Term::App)
    if let Ok(path) = fork.parse::<Path>() {
        if path.segments.len() == 2 {
            // Check if first segment starts with uppercase (likely an ADT)
            let first_seg = &path.segments[0];
            if first_seg.ident.to_string().chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
                // This looks like an ADT pattern - check if it has arguments
                if fork.peek(token::Paren) {
                    // Advance the real input to match what we parsed
                    let path = input.parse::<Path>()?;
                    let content;
                    let paren_token = parenthesized!(content in input);

                    // Parse arguments, allowing _ as wildcard
                    let mut args = syn::punctuated::Punctuated::new();
                    while !content.is_empty() {
                        if content.peek(Token![_]) {
                            // Parse _ as a wildcard - use Verbatim to avoid type checking
                            let _token: Token![_] = content.parse()?;
                            // Use Verbatim so Rust doesn't try to type-check _ as an expression
                            // Get span from the token stream position
                            let span = proc_macro2::Span::call_site();
                            args.push(Expr::Verbatim(quote::quote_spanned!(span=> _)));
                        } else {
                            // Parse as regular expression
                            args.push(content.parse()?);
                        }

                        if content.is_empty() {
                            break;
                        }
                        let _comma: Token![,] = content.parse()?;
                    }

                    // Build the Expr::Call
                    return Ok(Expr::Call(ExprCall {
                        attrs: Vec::new(),
                        func: Box::new(Expr::Path(ExprPath {
                            attrs: Vec::new(),
                            qself: None,
                            path,
                        })),
                        paren_token,
                        args,
                    }));
                }
            }
        }
    }

    // Not an ADT pattern, return error to fall back to regular parsing
    Err(input.error("not an ADT pattern"))
}

/// Parse an ADT constructor expression of the form `Adt::Variant(...)` or `Adt::Variant`.
/// This is used by bang (`!`) and question-mark (`?`) subfact forms.
fn parse_adt_constructor_expr(input: syn::parse::ParseStream) -> syn::Result<Expr> {
    let fork = input.fork();
    if let Ok(path) = fork.parse::<Path>() {
        if path.segments.len() == 2 {
            // Advance the real input to match what we parsed
            let path = input.parse::<Path>()?;

            if input.peek(token::Paren) {
                let content;
                let paren_token = parenthesized!(content in input);
                let args: Punctuated<Expr, Token![,]> =
                    content.parse_terminated(Expr::parse, Token![,])?;
                return Ok(Expr::Call(ExprCall {
                    attrs: Vec::new(),
                    func: Box::new(Expr::Path(ExprPath {
                        attrs: Vec::new(),
                        qself: None,
                        path,
                    })),
                    paren_token,
                    args,
                }));
            }

            return Ok(Expr::Path(ExprPath {
                attrs: Vec::new(),
                qself: None,
                path,
            }));
        }
    }
    Err(input.error("expected ADT constructor of the form Adt::Variant(...)"))
}

impl ToTokens for FactField {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        match self {
            FactField::Ignored(t) => tokens.extend(quote! { #t }),
            FactField::Ref(ref_tok, ident) => tokens.extend(quote! { #ref_tok #ident }),
            FactField::Expr(expr) => tokens.extend(quote! { #expr }),
            FactField::SubfactRef(q, expr) => tokens.extend(quote! { #q #expr }),
        }
    }
}
