//! Typed string ids. Ids are produced by the kernel from the ledger (a per-run counter, so they are
//! deterministic on replay): obligations `O12`, episodes `E7`, threads `T3`, messages `M40`, claims `C9`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

macro_rules! string_id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
        #[serde(transparent)]
        #[ts(export)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(s: impl Into<String>) -> Self {
                Self(s.into())
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.to_string())
            }
        }
        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(s)
            }
        }
    };
}

string_id!(
    /// One run of the kernel against one repository goal.
    RunId
);
string_id!(
    /// An obligation: a proposition about the repository plus an oracle that decides it.
    Oid
);
string_id!(
    /// One bounded invocation of a coding agent.
    Eid
);
string_id!(
    /// A message thread between roles (Parley).
    Tid
);
string_id!(
    /// A message envelope.
    Mid
);
string_id!(
    /// A claim carried by a message.
    Cid
);
string_id!(
    /// An oracle (a check).
    OracleId
);
string_id!(
    /// A card in the owner's review queue.
    CardId
);
string_id!(
    /// A taste knob (a typed style parameter).
    KnobId
);
