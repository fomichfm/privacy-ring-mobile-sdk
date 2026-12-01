//! The wallet crate's types, declared again here so UniFFI can carry them.
//!
//! UniFFI derives work only on types of this crate, and the wallet crate
//! (`spr-mobile`) stays free of binding attributes other than Flutter's. Each
//! record and enum the bindings carry is therefore written out once more with
//! [`mirror_record!`] or [`mirror_enum!`], under the wallet crate's own name,
//! with a conversion each way.
//!
//! The conversions name every field and every variant, without `..`, so a
//! field or variant the wallet crate adds, removes or retypes fails this
//! crate's build instead of being dropped at the boundary.

use std::collections::HashMap;

/// A value as its twin on the other side of the binding.
pub(crate) trait Mirror<T> {
    fn mirror(self) -> T;
}

macro_rules! same {
    ($($ty:ty),* $(,)?) => {
        $(impl Mirror<$ty> for $ty {
            fn mirror(self) -> $ty {
                self
            }
        })*
    };
}

same!(bool, u8, u16, u32, u64, i64, String, HashMap<String, String>);

impl<A: Mirror<B>, B> Mirror<Option<B>> for Option<A> {
    fn mirror(self) -> Option<B> {
        self.map(Mirror::mirror)
    }
}

impl<A: Mirror<B>, B> Mirror<Vec<B>> for Vec<A> {
    fn mirror(self) -> Vec<B> {
        self.into_iter().map(Mirror::mirror).collect()
    }
}

/// A struct of the wallet crate with public fields, under the same name.
macro_rules! mirror_record {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $( $(#[$field_meta:meta])* pub $field:ident : $ty:ty ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        pub struct $name {
            $( $(#[$field_meta])* pub $field: $ty ),*
        }

        impl $crate::mirror::Mirror<$name> for ::spr_mobile::$name {
            fn mirror(self) -> $name {
                let ::spr_mobile::$name { $( $field ),* } = self;
                $name { $( $field: $crate::mirror::Mirror::mirror($field) ),* }
            }
        }

        impl $crate::mirror::Mirror<::spr_mobile::$name> for $name {
            fn mirror(self) -> ::spr_mobile::$name {
                let $name { $( $field ),* } = self;
                ::spr_mobile::$name { $( $field: $crate::mirror::Mirror::mirror($field) ),* }
            }
        }
    };
}

/// An enum of the wallet crate, unit and struct variants, under the same name.
macro_rules! mirror_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $(
                $(#[$variant_meta:meta])*
                $variant:ident $( { $( $(#[$field_meta:meta])* $field:ident : $ty:ty ),* $(,)? } )?
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        pub enum $name {
            $(
                $(#[$variant_meta])*
                $variant $( { $( $(#[$field_meta])* $field: $ty ),* } )?
            ),*
        }

        impl $crate::mirror::Mirror<$name> for ::spr_mobile::$name {
            fn mirror(self) -> $name {
                match self {
                    $(
                        ::spr_mobile::$name::$variant $( { $( $field ),* } )? =>
                            $name::$variant $( { $( $field: $crate::mirror::Mirror::mirror($field) ),* } )?
                    ),*
                }
            }
        }

        impl $crate::mirror::Mirror<::spr_mobile::$name> for $name {
            fn mirror(self) -> ::spr_mobile::$name {
                match self {
                    $(
                        $name::$variant $( { $( $field ),* } )? =>
                            ::spr_mobile::$name::$variant $( { $( $field: $crate::mirror::Mirror::mirror($field) ),* } )?
                    ),*
                }
            }
        }
    };
}

pub(crate) use {mirror_enum, mirror_record};

#[cfg(test)]
mod tests {
    use super::Mirror;
    use crate::{
        error::WalletError,
        types::{Operation, Output, WalletConfig},
    };

    #[test]
    fn a_nested_value_survives_the_round_trip() {
        let spend = Operation::Spend {
            mint: Some("So11111111111111111111111111111111111111112".to_string()),
            outputs: vec![
                Output::Private {
                    recipient: "a".to_string(),
                    amount: 1,
                },
                Output::Public {
                    recipient: "b".to_string(),
                    amount: u64::MAX,
                },
            ],
            created_token_accounts: vec!["b".to_string()],
        };
        let native: spr_mobile::Operation = spend.clone().mirror();
        let back: Operation = native.mirror();
        assert_eq!(back, spend);
    }

    #[test]
    fn a_failure_keeps_its_fields() {
        let native = spr_mobile::WalletError::MergeRequired {
            amount: 7,
            max_inputs: 40,
        };
        let failure: WalletError = native.mirror();
        assert_eq!(
            failure,
            WalletError::MergeRequired {
                amount: 7,
                max_inputs: 40
            }
        );
    }

    #[test]
    fn an_unset_option_stays_unset() {
        let config = WalletConfig {
            rpc_url: "rpc".to_string(),
            indexer_url: "indexer".to_string(),
            proving_key_dir: "keys".to_string(),
            proving_key_url: None,
            proving_key_catalog: None,
            proving: None,
            prover_url: None,
            require_prover_tee: None,
            prover_tee_policy: None,
            prover_tee_network: None,
            prover_tee_policy_url: None,
            prover_sync_only: None,
            max_spend_inputs: Some(8),
            reuse_notes_ms: None,
            mints: None,
            priority_fee_lamports: None,
        };
        let native: spr_mobile::WalletConfig = config.mirror();
        assert_eq!(native.max_spend_inputs, Some(8));
        assert!(native.proving.is_none() && native.mints.is_none());
    }
}
