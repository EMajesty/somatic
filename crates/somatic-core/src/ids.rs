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
define_id!(CompositeId, "comp");
define_id!(AssemblyId, "pcb");
define_id!(BoardDesignId, "brd");
define_id!(BoardInstanceId, "inst");
define_id!(HarnessId, "hrn");
define_id!(DefinitionId, "def");
define_id!(GroupId, "grp");
define_id!(LayerId, "lyr");
define_id!(ModifierId, "mod");
define_id!(EffectId, "fx");

impl ComponentId {
    /// Construct a board-instance-qualified stable `ComponentId` (`"<instance_id>::<local_id>"`).
    ///
    /// Preserves stability across schematic reimports even when multiple physical instances share
    /// the same KiCad board design (and therefore identical local schematic UUIDs and references).
    pub fn board_qualified(instance_id: &BoardInstanceId, local_id: &ComponentId) -> Self {
        Self(format!("{}::{}", instance_id.0, local_id.0))
    }

    /// Split a board-qualified `ComponentId` into `(instance_id, local_id)`.
    pub fn split_board_qualified(&self) -> Option<(&str, &str)> {
        self.0.split_once("::")
    }
}
