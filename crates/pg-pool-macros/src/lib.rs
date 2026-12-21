//! Attributes are re-exported by pg-pool. All transaction handling stays in the runtime.
#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Span, TokenStream as Tokens};
use quote::quote;
use syn::{Data, DeriveInput, Error, Expr, Fields, Ident, ItemFn, LitBool, LitStr, Result, ReturnType, parse::Parser, parse_macro_input, parse_quote};

fn runtime() -> Result<Tokens> {
    match crate_name("pg-pool") {
        Ok(FoundCrate::Itself) => Ok(quote!(::pg_pool)),
        Ok(FoundCrate::Name(name)) => {
            let name = Ident::new(&name, Span::call_site());

            Ok(quote!(::#name))
        }
        Err(error) => Err(Error::new(Span::call_site(), error.to_string())),
    }
}

fn check_function(function: &ItemFn) -> Result<()> {
    let signature = &function.sig;
    if signature.asyncness.is_none() || signature.unsafety.is_some() || signature.constness.is_some() {
        return Err(Error::new_spanned(signature, "expected a safe async fn"));
    }

    Ok(())
}

#[derive(Default)]
struct Arguments {
    pool: Option<Expr>,
    tx: Option<Ident>,
    options: Option<Expr>,
    read_only: Option<LitBool>,
    isolation: Option<Ident>,
}

impl Arguments {
    fn parse(attributes: Tokens) -> Result<Self> {
        let mut arguments = Self::default();

        syn::meta::parser(|item| {
            if item.path.is_ident("pool") && arguments.pool.is_none() {
                arguments.pool = Some(item.value()?.parse()?);
            } else if item.path.is_ident("tx") && arguments.tx.is_none() {
                arguments.tx = Some(item.value()?.parse()?);
            } else if item.path.is_ident("options") && arguments.options.is_none() {
                arguments.options = Some(item.value()?.parse()?);
            } else if item.path.is_ident("read_only") && arguments.read_only.is_none() {
                arguments.read_only = Some(item.value()?.parse()?);
            } else if item.path.is_ident("isolation") && arguments.isolation.is_none() {
                arguments.isolation = Some(item.value()?.parse()?);
            } else {
                return Err(item.error("unknown or duplicate transactional argument"));
            }

            Ok(())
        })
        .parse2(attributes)?;

        Ok(arguments)
    }
}

/// Apply to a safe async function returning Result. Set `pool = self.pool` and optionally
/// `tx = tx` for an explicit borrow. Omitting tx selects contextual routing.
/// `read_only` and `isolation` override fields of `options` when supplied.
#[proc_macro_attribute]
pub fn transactional(attributes: TokenStream, input: TokenStream) -> TokenStream {
    let function = parse_macro_input!(input as ItemFn);

    wrap_transaction(attributes.into(), function).unwrap_or_else(Error::into_compile_error).into()
}

fn wrap_transaction(attributes: Tokens, mut function: ItemFn) -> Result<Tokens> {
    check_function(&function)?;
    if matches!(function.sig.output, ReturnType::Default) {
        return Err(Error::new_spanned(&function.sig, "transactional functions must return Result"));
    }

    let arguments = Arguments::parse(attributes)?;
    let pool = arguments.pool.ok_or_else(|| Error::new_spanned(&function.sig, "missing pool = ..."))?;
    let runtime = runtime()?;
    let body = &function.block;

    let mut options = match arguments.options {
        Some(options) => quote!((#options)),
        None => quote!(#runtime::TransactionOptions::new()),
    };

    if let Some(read_only) = arguments.read_only {
        options = quote!(#options.read_only(#read_only));
    }

    if let Some(isolation) = arguments.isolation {
        options = quote!(#options.isolation(#runtime::IsolationLevel::#isolation));
    }

    *function.block = if let Some(tx) = arguments.tx {
        parse_quote!({
            (#pool).in_transaction_with(#options, async |#tx| #body).await
        })
    } else {
        parse_quote!({
            (#pool).transaction_scope_with(#options, async #body).await
        })
    };

    Ok(quote!(#function))
}

/// Install a context without opening a connection.
#[proc_macro_attribute]
pub fn transaction_context(attributes: TokenStream, input: TokenStream) -> TokenStream {
    let mut function = parse_macro_input!(input as ItemFn);

    let mut expand = || -> Result<Tokens> {
        if !attributes.is_empty() {
            return Err(Error::new(Span::call_site(), "transaction_context takes no arguments"));
        }

        check_function(&function)?;

        let runtime = runtime()?;
        let body = &function.block;
        *function.block = parse_quote!({ #runtime::context::scope(async move #body).await });

        Ok(quote!(#function))
    };

    expand().unwrap_or_else(Error::into_compile_error).into()
}

/// Generate TryFrom<&Row> for a named-field struct. Use #[pg(rename = "column")] for aliases.
#[proc_macro_derive(PgRow, attributes(pg))]
pub fn derive_pg_row(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);

    expand_row(input).unwrap_or_else(Error::into_compile_error).into()
}

fn expand_row(input: DeriveInput) -> Result<Tokens> {
    let Data::Struct(ref structure) = input.data else {
        return Err(Error::new_spanned(input.ident, "PgRow expects a struct"));
    };

    let Fields::Named(ref fields) = structure.fields else {
        return Err(Error::new_spanned(input.ident, "PgRow expects named fields"));
    };

    let mut initializers = Vec::new();
    for field in &fields.named {
        let name = field.ident.as_ref().ok_or_else(|| Error::new_spanned(field, "expected a name"))?;
        let mut column: Option<LitStr> = None;

        for attribute in field.attrs.iter().filter(|attribute| attribute.path().is_ident("pg")) {
            attribute.parse_nested_meta(|item| {
                if !item.path.is_ident("rename") || column.is_some() {
                    return Err(item.error("expected a single rename = \"column\""));
                }

                column = Some(item.value()?.parse()?);

                Ok(())
            })?;
        }

        let column = column.unwrap_or_else(|| LitStr::new(name.to_string().trim_start_matches("r#"), name.span()));
        initializers.push(quote!(#name: database_row.try_get(#column)?));
    }

    let runtime = runtime()?;
    let name = input.ident;
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();

    Ok(quote! {
        impl #impl_generics ::core::convert::TryFrom<&#runtime::driver::Row> for #name #type_generics #where_clause {
            type Error = #runtime::driver::Error;

            fn try_from(database_row: &#runtime::driver::Row) -> ::core::result::Result<Self, Self::Error> {
                Ok(Self { #(#initializers,)* })
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_sync_functions_missing_pool_and_duplicate_options() {
        let sync_function = parse_quote!(
            fn write() {}
        );
        let async_function: ItemFn = parse_quote!(
            async fn write() -> Result<(), Error> {
                Ok(())
            }
        );

        assert!(wrap_transaction(quote!(pool = pool), sync_function).is_err());
        assert!(wrap_transaction(quote!(), async_function.clone()).is_err());
        assert!(wrap_transaction(quote!(pool = pool, tx = first, tx = second), async_function).is_err());
    }

    #[test]
    fn rejects_tuple_rows_and_invalid_column_attributes() {
        let tuple = parse_quote!(
            struct Record(i32);
        );
        let invalid = parse_quote!(
            struct Record {
                #[pg(alias = "id")]
                number: i32,
            }
        );

        assert!(expand_row(tuple).is_err());
        assert!(expand_row(invalid).is_err());
    }
}
