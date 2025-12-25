//! Parsing logic

use quote::{quote, ToTokens};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{
    braced, parenthesized, parse_quote, token, Attribute, Expr, ExprLet, Field, Generics, Ident,
    Pat, Result, Token, Type, Visibility,
};

#[derive(Clone)]
pub struct Program {
    pub relations: Vec<Relation>,
    pub rules: Vec<Rule>,
    pub adts: Vec<AdtDecl>,
}

/// An ADT (Algebraic Data Type) declaration for subfact closure support.
/// Syntax: `@adt enum Name { Variant1(Type1, Type2), Variant2(Type3), ... }`
#[derive(Clone)]
pub struct AdtDecl {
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
        let _: Token![@] = input.parse()?;
        let _adt_ident: Ident = input.parse()?; // consume "adt"
        let content;
        #[allow(clippy::mixed_read_write_in_expression)]
        Ok(Self {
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
                } else {
                    // Parse @input or @output relation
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
                    } else if input.peek(Token![ref]) {
                        let ref_tok: Token![ref] = input.parse()?;
                        let ident: Ident = input.parse()?;
                        Ok(FactField::Ref(ref_tok, ident))
                    } else {
                        Ok(FactField::Expr(input.parse()?))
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
}

impl ToTokens for FactField {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        match self {
            FactField::Ignored(t) => tokens.extend(quote! { #t }),
            FactField::Ref(ref_tok, ident) => tokens.extend(quote! { #ref_tok #ident }),
            FactField::Expr(expr) => tokens.extend(quote! { #expr }),
        }
    }
}
