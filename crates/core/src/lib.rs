//! Domain model and suggestion engine for Readycheck.
//!
//! This crate is intentionally free of IO: everything here can be unit-tested with fixtures.

pub mod account;
pub mod activity;
pub mod evaluate;
pub mod goal;
pub mod keystone;
pub mod model;
pub mod progress;
pub mod readycheck;
pub mod realm;
pub mod reset;
pub mod season;
pub mod starttime;
pub mod suggest;

pub use activity::Activity;
pub use evaluate::{CharacterState, EvalContext, GoalStatus, evaluate};
pub use goal::Goal;
pub use keystone::Keystone;
pub use model::{Character, CharacterId, NewCharacter, Player, PlayerKind, Region, Role};
pub use progress::{CharacterProgress, DungeonBest, Shortfall};
pub use readycheck::{Answer, CloseReason, Preference, ReadyCheck, ReadyCheckId, Response};
pub use season::{Dungeon, Season};
