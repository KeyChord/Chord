use convert_case::{Case, Casing};
use proc_macro::TokenStream;
use quote::quote;
use syn::{FnArg, ItemTrait, Pat, TraitItem, TraitItemFn, parse_macro_input, parse_quote};

fn extract_arg_idents(method: &TraitItemFn) -> syn::Result<Vec<syn::Ident>> {
    let mut idents = Vec::new();

    for input in &method.sig.inputs {
        match input {
            FnArg::Typed(pat_ty) => match &*pat_ty.pat {
                Pat::Ident(pat_ident) => idents.push(pat_ident.ident.clone()),
                _ => {
                    return Err(syn::Error::new_spanned(
                        &pat_ty.pat,
                        "taurpc_api methods must use simple identifier arguments like `bundle_id: String`",
                    ));
                }
            },
            FnArg::Receiver(receiver) => {
                return Err(syn::Error::new_spanned(
                    receiver,
                    "taurpc_api trait methods must not declare `self`",
                ));
            }
        }
    }

    Ok(idents)
}

#[proc_macro_attribute]
pub fn taurpc_api(_attr: TokenStream, item: TokenStream) -> TokenStream {
    let mut item_trait = parse_macro_input!(item as ItemTrait);
    let trait_ident = item_trait.ident.clone();

    let mut resolver_mod_items = Vec::new();
    let mut impl_methods = Vec::new();

    for item in &mut item_trait.items {
        let TraitItem::Fn(method) = item else {
            continue;
        };

        let alias = method.sig.ident.to_string().to_case(Case::Camel);
        method.attrs.push(parse_quote! {
            #[taurpc(alias = #alias)]
        });

        let name = method.sig.ident.clone();

        let arg_idents = match extract_arg_idents(method) {
            Ok(arg_idents) => arg_idents,
            Err(error) => return error.to_compile_error().into(),
        };

        let mut impl_sig = method.sig.clone();
        impl_sig.inputs.insert(0, parse_quote!(self));

        resolver_mod_items.push(quote! {
            pub mod #name;
        });

        impl_methods.push(quote! {
            #impl_sig {
                self::resolvers::#name::#name(self, #(#arg_idents),*).await
            }
        });
    }

    TokenStream::from(quote! {
        #[taurpc::procedures]
        #item_trait

        pub mod resolvers {
            #(#resolver_mod_items)*
        }

        #[taurpc::resolvers]
        impl #trait_ident for ApiImpl {
            #(#impl_methods)*
        }
    })
}
