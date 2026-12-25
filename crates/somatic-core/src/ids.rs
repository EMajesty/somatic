use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

macro_rules! define_id {
    ($name:ident, $prefix:literal) => {
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(id: impl Into<String>) -> Self {
                Self(id.into())
            }

            pub fn generate() -> Self {
                let short = &Uuid::new_v4().simple().to_string()[..8];
                Self(format!("{}_{}", $prefix, short))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }
    };
}

define_id!(ComponentId, "cmp");
define_id!(DefinitionId, "def");
define_id!(GroupId, "grp");
define_id!(LayerId, "lyr");
define_id!(ModifierId, "mod");
define_id!(HardwareNodeId, "hw");
define_id!(BusId, "bus");
define_id!(MatrixId, "mtx");
define_id!(ChainId, "chn");
define_id!(EffectId, "fx");
