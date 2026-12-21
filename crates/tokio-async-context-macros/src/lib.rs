//! Attribute macros for [`tokio-async-context`](https://docs.rs/tokio-async-context).
//!
//! Use them through the runtime crate, which re-exports them: `use tokio_async_context::{async_context, context_scope};`.
//! The macros only transform syntax; the runtime context lives in `tokio-async-context`, found with
//! `proc-macro-crate` (a renamed dependency works too).
#![forbid(unsafe_code)]
#![warn(missing_docs)]
use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Ident, Span, TokenStream as Tokens};
use quote::quote;
use syn::{Expr, ItemFn, Token, parse_macro_input, punctuated::Punctuated, visit::Visit};

fn runtime_path() -> syn::Result<Tokens> {
    match crate_name("tokio-async-context") {
        Ok(FoundCrate::Itself) => Ok(quote!(::tokio_async_context)),
        Ok(FoundCrate::Name(crate_name_string)) => {
            let crate_identifier = Ident::new(&crate_name_string, Span::call_site());
            Ok(quote!(::#crate_identifier))
        }
        Err(error) => Err(syn::Error::new(Span::call_site(), error.to_string())),
    }
}

/// Validate the function signature before expanding the context attribute.
fn check_async(function: &ItemFn) -> syn::Result<()> {
    if function.sig.asyncness.is_none() {
        return Err(syn::Error::new_spanned(&function.sig, "context attributes require an async fn"));
    }

    // Context wrapping supports only safe, non-const async functions.
    if function.sig.constness.is_some() || matches!(function.sig.safety, syn::Safety::Unsafe(_)) {
        return Err(syn::Error::new_spanned(&function.sig, "const/unsafe functions are not supported"));
    }

    Ok(())
}

struct BindingFinder<'a> {
    target: &'a Ident,
    found: bool,
}
impl<'ast> Visit<'ast> for BindingFinder<'_> {
    fn visit_pat_ident(&mut self, pattern: &'ast syn::PatIdent) {
        if pattern.ident == *self.target {
            self.found = true;
        }
        syn::visit::visit_pat_ident(self, pattern);
    }
}

/// Runs the body of an `async fn` inside `scope(ctx.clone(), ..)`, where `ctx` is an `AsyncContext` argument.
///
/// `#[async_context]` looks for the argument binding `ctx`; `#[async_context(other)]` uses another name, including a
/// binding inside a destructuring pattern. The body runs on the **same level** as the argument: `set_*` inside are
/// visible through the argument after the call. Use it at entry points that receive a context explicitly (queue
/// consumers, workers, tests); under a tower layer or axum middleware that already installed a scope it is not needed.
///
/// ```rust,ignore
/// use tokio_async_context::{self as context, async_context, AsyncContext};
///
/// #[async_context]
/// async fn handle(ctx: AsyncContext, order_id: u64) -> String {
///     load_order(order_id).await // no ctx parameter below
/// }
///
/// async fn load_order(order_id: u64) -> String {
///     format!("order {order_id} for request {}", context::request_id())
/// }
///
/// #[async_context(request_context)]
/// async fn handle_renamed(request_context: AsyncContext) -> context::Uuid {
///     context::request_id()
/// }
/// ```
///
/// Compile errors: a non-`async` (or `const`/`unsafe`) function, a missing binding, extra attribute tokens.
#[proc_macro_attribute]
pub fn async_context(attribute_tokens: TokenStream, function_tokens: TokenStream) -> TokenStream {
    let context_identifier = if attribute_tokens.is_empty() {
        Ident::new("ctx", Span::call_site())
    } else {
        parse_macro_input!(attribute_tokens as Ident)
    };
    let mut function = parse_macro_input!(function_tokens as ItemFn);

    let rewrite_result = (|| -> syn::Result<()> {
        check_async(&function)?;

        let mut binding_finder = BindingFinder {
            target: &context_identifier,
            found: false,
        };
        for function_argument in &function.sig.inputs {
            if let syn::FnArg::Typed(typed_argument) = function_argument {
                binding_finder.visit_pat(&typed_argument.pat);
            }
        }

        if !binding_finder.found {
            return Err(syn::Error::new_spanned(
                &function.sig,
                format!("context binding `{context_identifier}` not found in function parameters"),
            ));
        }

        let runtime_path_tokens = runtime_path()?;
        let function_body = &function.block;
        *function.block = syn::parse_quote!({
            #runtime_path_tokens::scope(
                #runtime_path_tokens::AsyncContext::clone(&#context_identifier),
                async move #function_body
            ).await
        });

        Ok(())
    })();

    match rewrite_result {
        Ok(()) => quote!(#function).into(),
        Err(syntax_error) => syntax_error.into_compile_error().into(),
    }
}

/// Runs the body of an `async fn` in a **new level**: a snapshot of the current one plus the given typed values.
///
/// Creates one snapshot, then inserts the remaining typed values in evaluation order. The values are visible inside the
/// function and below; after it returns they are gone. `set_*` inside do not reach the caller. Panics if no context
/// is installed.
///
/// ```rust,ignore
/// use tokio_async_context::{self as context, context_scope};
///
/// struct ModelName(String);
///
/// #[context_scope(ModelName(model.to_owned()))]
/// async fn call_model(model: &str) -> Option<String> {
///     context::get::<ModelName>().map(|model_name| model_name.0.clone())
/// }
/// ```
///
/// Requires at least one value and an `async fn`.
#[proc_macro_attribute]
pub fn context_scope(attribute_tokens: TokenStream, function_tokens: TokenStream) -> TokenStream {
    let context_values = parse_macro_input!(attribute_tokens with Punctuated::<Expr, Token![,]>::parse_terminated);
    let mut function = parse_macro_input!(function_tokens as ItemFn);

    let rewrite_result = (|| -> syn::Result<()> {
        check_async(&function)?;

        let runtime_path_tokens = runtime_path()?;
        let derived_context_identifier = Ident::new("__async_context_derived", Span::mixed_site());
        let function_body = &function.block;
        let mut context_value_expressions = context_values.iter();
        let first = context_value_expressions
            .next()
            .ok_or_else(|| syn::Error::new(Span::call_site(), "context_scope requires a value"))?;

        *function.block = syn::parse_quote!({
            let #derived_context_identifier = #runtime_path_tokens::current().with(#first);
            #(#derived_context_identifier.insert(#context_value_expressions);)*

            #runtime_path_tokens::scope(#derived_context_identifier, async move #function_body).await
        });

        Ok(())
    })();

    match rewrite_result {
        Ok(()) => quote!(#function).into(),
        Err(syntax_error) => syntax_error.into_compile_error().into(),
    }
}

#[cfg(test)]
mod tests {
    use syn::{ItemFn, parse_quote};

    use super::check_async;

    #[test]
    fn accepts_async_functions_and_rejects_sync_and_unsafe_functions() {
        let valid_function: ItemFn = parse_quote!(
            async fn handle_request() {}
        );

        assert!(check_async(&valid_function).is_ok());

        let synchronous_function: ItemFn = parse_quote!(
            fn handle_request() {}
        );

        assert_eq!(
            check_async(&synchronous_function).unwrap_err().to_string(),
            "context attributes require an async fn"
        );

        let unsafe_async_function: ItemFn = parse_quote!(
            async unsafe fn handle_request() {}
        );

        assert_eq!(
            check_async(&unsafe_async_function).unwrap_err().to_string(),
            "const/unsafe functions are not supported"
        );
    }
}
