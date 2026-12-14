//! Command modules

pub mod install;
pub mod remove;
pub mod list;
pub mod upgrade;
pub mod verify;
pub mod repo;
pub mod model;
pub mod transaction;
pub mod completion;

pub use install::cmd_install;
pub use remove::cmd_remove;
pub use list::{cmd_list, cmd_search, cmd_info};
pub use upgrade::cmd_upgrade;
pub use verify::{cmd_verify, cmd_gc, cmd_doctor};
pub use repo::cmd_repo;
pub use model::cmd_model;
pub use transaction::cmd_transaction;
pub use completion::cmd_completion;