//! What can be cleaned: project build artifacts found in the scan tree and
//! the known caches of developer tools.

pub mod artifacts;
pub mod command;
pub mod tools;

pub use artifacts::{ArtifactKind, Candidate, detect_artifacts};
pub use command::{
    CommandResult, CommandRunner, CommandSpec, RunControl, SystemRunner, is_lock_wait, lock_hint,
};
pub mod resolve;
pub mod runtimes;
pub use tools::{Mode, ToolEntry, discover_tools};
pub mod afterremoval;
pub mod appfiles;
pub mod appmgr;
pub mod apppolicy;
pub mod apps;
pub mod appsdata;
pub mod confighint;
pub mod entitlements;
pub mod extras;
pub mod knownapps;
pub mod leftovers;
pub mod openfiles;
pub mod receipts;
pub mod rules;
pub mod sdkids;
pub mod split;
pub mod tempfiles;
