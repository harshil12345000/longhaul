//! Longhaul shared contract: ids, the event and obligation model, and the command and view API.
//! TypeScript bindings are generated from these types. See `ide/DESIGN.md` section 19.

pub mod api;
pub mod ids;
pub mod model;

pub use ids::*;
pub use model::*;
