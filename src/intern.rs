//! Code generation for ADT interning and subfact closure.
//!
//! This module generates the interning infrastructure that enables subfact closure:
//! - User-facing ADT types with Box<Self> for recursive fields (e.g., `Term`)
//! - InternId types (Copy, Hash, Eq) for efficient storage (e.g., `TermId`)
//! - Internal interned types with Id references (e.g., `__TermInterned`)
//! - Intern pools that map interned values to IDs
//! - Conversion functions from user-facing types to IDs

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::Ident;

use crate::parse::{AdtDecl, AdtVariant};

/// Generates the interned ID type for an ADT.
/// The ID is a newtype wrapper around u32 that implements Copy, Hash, Eq, etc.
pub fn make_intern_id_type(adt: &AdtDecl) -> TokenStream {
    let name = &adt.name;
    let id_name = format_ident!("{}Id", name);
    let vis = &adt.visibility;

    quote! {
        /// Interned ID for the #name ADT. This is a lightweight Copy type
        /// that references a value in the intern pool.
        #[derive(
            ::core::marker::Copy,
            ::core::clone::Clone,
            ::core::cmp::Eq,
            ::core::cmp::PartialEq,
            ::core::hash::Hash,
            ::core::default::Default,
        )]
        #vis struct #id_name(u32);

        impl ::core::fmt::Debug for #id_name {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                write!(f, "{}(#{})", stringify!(#id_name), self.0)
            }
        }
    }
}

/// Generates the USER-FACING ADT enum with Box<Self> for recursive fields.
/// This is the type users work with when constructing values.
pub fn make_adt_enum(adt: &AdtDecl) -> TokenStream {
    let attrs = &adt.attrs;
    let vis = &adt.visibility;
    let enum_token = &adt.enum_token;
    let name = &adt.name;
    let generics = &adt.generics;

    let variants: Vec<_> = adt
        .variants
        .iter()
        .map(|variant| {
            let variant_attrs = &variant.attrs;
            let variant_name = &variant.name;

            if let Some(ref fields) = variant.fields {
                // Replace self-references with Box<Self>
                let field_types: Vec<_> = fields
                    .fields
                    .iter()
                    .map(|ty| {
                        if is_self_reference(ty, name) {
                            quote! { ::std::boxed::Box<#name #generics> }
                        } else {
                            quote! { #ty }
                        }
                    })
                    .collect();

                quote! {
                    #(#variant_attrs)*
                    #variant_name(#(#field_types),*)
                }
            } else {
                quote! {
                    #(#variant_attrs)*
                    #variant_name
                }
            }
        })
        .collect();

    quote! {
        #[derive(
            ::core::clone::Clone,
            ::core::cmp::Eq,
            ::core::cmp::PartialEq,
            ::core::hash::Hash,
            ::core::fmt::Debug,
        )]
        #(#attrs)*
        #vis #enum_token #name #generics {
            #(#variants),*
        }
    }
}

/// Generates the INTERNAL interned ADT enum with TermId for recursive fields.
/// This is what gets stored in the intern pool.
pub fn make_interned_adt_enum(adt: &AdtDecl) -> TokenStream {
    let name = &adt.name;
    let interned_name = format_ident!("__{}Interned", name);
    let id_name = format_ident!("{}Id", name);
    let enum_token = &adt.enum_token;
    let generics = &adt.generics;

    let variants: Vec<_> = adt
        .variants
        .iter()
        .map(|variant| {
            let variant_name = &variant.name;

            if let Some(ref fields) = variant.fields {
                // Replace self-references with Id type
                let field_types: Vec<_> = fields
                    .fields
                    .iter()
                    .map(|ty| {
                        if is_self_reference(ty, name) {
                            quote! { #id_name }
                        } else {
                            quote! { #ty }
                        }
                    })
                    .collect();

                quote! {
                    #variant_name(#(#field_types),*)
                }
            } else {
                quote! {
                    #variant_name
                }
            }
        })
        .collect();

    quote! {
        #[derive(
            ::core::clone::Clone,
            ::core::cmp::Eq,
            ::core::cmp::PartialEq,
            ::core::hash::Hash,
            ::core::fmt::Debug,
        )]
        #enum_token #interned_name #generics {
            #(#variants),*
        }
    }
}

/// Generates the intern pool struct for an ADT.
/// The pool stores `__TermInterned` values (with TermId for recursive fields).
pub fn make_intern_pool(adt: &AdtDecl) -> TokenStream {
    let name = &adt.name;
    let id_name = format_ident!("{}Id", name);
    let interned_name = format_ident!("__{}Interned", name);
    let pool_name = format_ident!("__{}InternPool", name);
    let generics = &adt.generics;

    // Generate the where clause for the generics bounds
    let where_clause = if adt.generics.type_params().next().is_some() {
        let type_params = adt.generics.type_params();
        quote! {
            where #(#type_params: ::core::hash::Hash + ::core::cmp::Eq + ::core::clone::Clone),*
        }
    } else {
        quote! {}
    };

    quote! {
        /// Intern pool for #name ADT values.
        /// Stores the interned representation internally.
        struct #pool_name #generics #where_clause {
            /// Map from interned value to its ID
            value_to_id: ::std::collections::HashMap<#interned_name #generics, #id_name>,
            /// Vec from ID to interned value (for lookups)
            id_to_value: ::std::vec::Vec<#interned_name #generics>,
        }

        impl #generics ::core::default::Default for #pool_name #generics #where_clause {
            fn default() -> Self {
                Self {
                    value_to_id: ::std::collections::HashMap::new(),
                    id_to_value: ::std::vec::Vec::new(),
                }
            }
        }

        impl #generics #pool_name #generics #where_clause {
            /// Intern an interned value, returning its ID. If the value already exists,
            /// returns the existing ID.
            fn intern(&mut self, value: #interned_name #generics) -> #id_name {
                if let Some(&id) = self.value_to_id.get(&value) {
                    return id;
                }
                let id = #id_name(self.id_to_value.len() as u32);
                self.id_to_value.push(value.clone());
                self.value_to_id.insert(value, id);
                id
            }

            /// Look up an interned value by its ID.
            #[allow(dead_code)]
            fn get(&self, id: #id_name) -> &#interned_name #generics {
                &self.id_to_value[id.0 as usize]
            }
        }
    }
}

/// Generates a function to convert from the user-facing type (Term with Box<Term>)
/// to an interned ID, recursively interning all subfacts.
pub fn make_term_to_interned(adt: &AdtDecl) -> TokenStream {
    let name = &adt.name;
    let id_name = format_ident!("{}Id", name);
    let interned_name = format_ident!("__{}Interned", name);
    let pool_name = format_ident!("__{}InternPool", name);
    let converter_name = format_ident!("__intern_{}", to_lowercase(name));
    let generics = &adt.generics;

    // Generate the where clause for the generics bounds
    let where_clause = if adt.generics.type_params().next().is_some() {
        let type_params = adt.generics.type_params();
        quote! {
            where #(#type_params: ::core::hash::Hash + ::core::cmp::Eq + ::core::clone::Clone),*
        }
    } else {
        quote! {}
    };

    let match_arms: Vec<_> = adt
        .variants
        .iter()
        .map(|variant| {
            let variant_name = &variant.name;

            if let Some(ref fields) = variant.fields {
                let field_count = fields.fields.len();
                let field_names: Vec<_> = (0..field_count)
                    .map(|i| format_ident!("__field_{}", i))
                    .collect();

                let converted_fields: Vec<_> = fields
                    .fields
                    .iter()
                    .zip(field_names.iter())
                    .map(|(ty, field_name)| {
                        if is_self_reference(ty, name) {
                            // Recursive field: dereference Box and recurse
                            quote! { #converter_name(pool, subfact_set, *#field_name) }
                        } else {
                            quote! { #field_name }
                        }
                    })
                    .collect();

                quote! {
                    #name::#variant_name(#(#field_names),*) => {
                        let interned = #interned_name::#variant_name(#(#converted_fields),*);
                        let id = pool.intern(interned);
                        subfact_set.insert(id);
                        id
                    }
                }
            } else {
                quote! {
                    #name::#variant_name => {
                        let id = pool.intern(#interned_name::#variant_name);
                        subfact_set.insert(id);
                        id
                    }
                }
            }
        })
        .collect();

    quote! {
        /// Converts a user-facing Term value to an interned ID, recursively interning all subfacts.
        fn #converter_name #generics(
            pool: &mut #pool_name #generics,
            subfact_set: &mut ::std::collections::HashSet<#id_name>,
            value: #name #generics,
        ) -> #id_name #where_clause {
            match value {
                #(#match_arms)*
            }
        }
    }
}

/// Generates a function to convert from an interned ID back into the user-facing ADT value.
/// This is primarily used to support `@output @adt enum ...`.
pub fn make_unintern_function(adt: &AdtDecl) -> TokenStream {
    let name = &adt.name;
    let id_name = format_ident!("{}Id", name);
    let interned_name = format_ident!("__{}Interned", name);
    let pool_name = format_ident!("__{}InternPool", name);
    let unintern_name = format_ident!("__unintern_{}", to_lowercase(name));
    let generics = &adt.generics;

    let where_clause = if adt.generics.type_params().next().is_some() {
        let type_params = adt.generics.type_params();
        quote! {
            where #(#type_params: ::core::hash::Hash + ::core::cmp::Eq + ::core::clone::Clone),*
        }
    } else {
        quote! {}
    };

    let match_arms: Vec<_> = adt
        .variants
        .iter()
        .map(|variant| {
            let variant_name = &variant.name;
            if let Some(ref fields) = variant.fields {
                let field_count = fields.fields.len();
                let field_names: Vec<_> = (0..field_count)
                    .map(|i| format_ident!("__field_{}", i))
                    .collect();

                let rebuilt_fields: Vec<_> = fields
                    .fields
                    .iter()
                    .zip(field_names.iter())
                    .map(|(ty, field_name)| {
                        if is_self_reference(ty, name) {
                            quote! { ::std::boxed::Box::new(#unintern_name(pool, #field_name, memo)) }
                        } else {
                            quote! { (#field_name).clone() }
                        }
                    })
                    .collect();

                quote! {
                    &#interned_name::#variant_name(#(#field_names),*) => {
                        #name::#variant_name(#(#rebuilt_fields),*)
                    }
                }
            } else {
                quote! {
                    &#interned_name::#variant_name => #name::#variant_name
                }
            }
        })
        .collect();

    quote! {
        fn #unintern_name #generics(
            pool: &#pool_name #generics,
            id: #id_name,
            memo: &mut ::std::collections::HashMap<#id_name, #name #generics>,
        ) -> #name #generics #where_clause {
            if let Some(v) = memo.get(&id) {
                return v.clone();
            }
            let value = match pool.get(id) {
                #(#match_arms),*,
            };
            memo.insert(id, value.clone());
            value
        }
    }
}

/// Check if a type is a self-reference (the same as the ADT name).
fn is_self_reference(ty: &syn::Type, adt_name: &Ident) -> bool {
    match ty {
        syn::Type::Path(type_path) => {
            if type_path.qself.is_none() {
                if let Some(segment) = type_path.path.segments.last() {
                    return segment.ident == *adt_name;
                }
            }
            false
        }
        syn::Type::Paren(paren) => is_self_reference(&paren.elem, adt_name),
        _ => false,
    }
}

/// Convert an identifier to lowercase.
fn to_lowercase(name: &Ident) -> Ident {
    Ident::new(&name.to_string().to_lowercase(), name.span())
}

/// Generate all interning-related code for an ADT.
pub fn generate_adt_interning(adt: &AdtDecl) -> TokenStream {
    let id_type = make_intern_id_type(adt);
    let adt_enum = make_adt_enum(adt);           // User-facing Term with Box<Term>
    let interned_enum = make_interned_adt_enum(adt); // Internal __TermInterned with TermId
    let pool = make_intern_pool(adt);
    let converter = make_term_to_interned(adt);  // Convert Term -> TermId
    let unintern = make_unintern_function(adt);

    quote! {
        #id_type
        #adt_enum
        #interned_enum
        #pool
        #converter
        #unintern
    }
}

/// Get the variant names from an ADT for index generation.
#[allow(dead_code)]
pub fn get_variant_names(adt: &AdtDecl) -> Vec<&Ident> {
    adt.variants.iter().map(|v| &v.name).collect()
}

/// Get info about a variant's fields.
#[allow(dead_code)]
pub fn get_variant_fields(variant: &AdtVariant) -> Vec<(usize, bool)> {
    // Returns (index, is_recursive) for each field
    variant
        .fields
        .as_ref()
        .map(|fields| {
            fields
                .fields
                .iter()
                .enumerate()
                .map(|(i, _ty)| (i, false)) // TODO: detect recursive fields
                .collect()
        })
        .unwrap_or_default()
}

/// Generates variant-discriminant indices for an ADT.
/// This creates a HashMap from variant discriminant to a Vec of all IDs with that variant.
#[allow(dead_code)]
pub fn make_variant_indices(adt: &AdtDecl) -> TokenStream {
    let name = &adt.name;
    let id_name = format_ident!("{}Id", name);
    let _generics = &adt.generics;

    // Generate an index for each variant
    let variant_indices: Vec<_> = adt
        .variants
        .iter()
        .map(|variant| {
            let variant_name = &variant.name;
            let index_name = format_ident!(
                "__{}_variant_{}_index",
                to_lowercase(name),
                to_lowercase(variant_name)
            );

            quote! {
                let mut #index_name: ::std::vec::Vec<#id_name> = ::std::vec::Vec::new();
            }
        })
        .collect();

    // Generate code to populate the indices
    let populate_indices: Vec<_> = adt
        .variants
        .iter()
        .map(|variant| {
            let variant_name = &variant.name;
            let index_name = format_ident!(
                "__{}_variant_{}_index",
                to_lowercase(name),
                to_lowercase(variant_name)
            );

            if variant.fields.is_some() {
                quote! {
                    #name::#variant_name(..) => #index_name.push(id),
                }
            } else {
                quote! {
                    #name::#variant_name => #index_name.push(id),
                }
            }
        })
        .collect();

    let _pool_name = format_ident!("__{}InternPool", name);
    let pool_var = format_ident!("__{}_pool", to_lowercase(name));

    quote! {
        // Variant indices for #name
        #(#variant_indices)*

        // Populate variant indices from the intern pool
        for (idx, value) in #pool_var.id_to_value.iter().enumerate() {
            let id = #id_name(idx as u32);
            match value {
                #(#populate_indices)*
            }
        }
    }
}

/// Generate code to update variant indices when new subfacts are added.
#[allow(dead_code)]
pub fn make_variant_index_updates(adt: &AdtDecl) -> TokenStream {
    let name = &adt.name;
    let _id_name = format_ident!("{}Id", name);
    let pool_var = format_ident!("__{}_pool", to_lowercase(name));
    let subfact_var = format_ident!("__{}_subfacts", to_lowercase(name));

    let update_arms: Vec<_> = adt
        .variants
        .iter()
        .map(|variant| {
            let variant_name = &variant.name;
            let index_name = format_ident!(
                "__{}_variant_{}_index",
                to_lowercase(name),
                to_lowercase(variant_name)
            );

            if variant.fields.is_some() {
                quote! {
                    #name::#variant_name(..) => #index_name.push(id),
                }
            } else {
                quote! {
                    #name::#variant_name => #index_name.push(id),
                }
            }
        })
        .collect();

    quote! {
        // Update variant indices for new subfacts
        for &id in &#subfact_var {
            let value = #pool_var.get(id);
            match value {
                #(#update_arms)*
            }
        }
    }
}

