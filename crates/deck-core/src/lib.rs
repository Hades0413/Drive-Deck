//! Núcleo de Drive Deck.
//!
//! Define **qué** es un archivo remoto, dónde vive y qué se puede hacer con él,
//! sin saber **cómo** se hace. Los adaptadores (hoy el CLI oficial de Proton
//! Drive, mañana quizá el SDK) implementan los puertos de [`ports`]; la
//! interfaz solo habla con esos puertos.

pub mod actions;
pub mod cache;
pub mod error;
pub mod format;
pub mod listing;
pub mod node;
pub mod path;
pub mod ports;
pub mod sharing;
pub mod transfer;

pub use actions::{Action, Outcome, Refresh};
pub use cache::ListingCache;
pub use error::{DriveError, DriveResult};
pub use node::{Node, NodeKind};
pub use path::{RemotePath, Section};
pub use ports::{
    Albums, AuthService, Browser, DriveService, Editor, Invitations, Sharing, Transfers,
};
pub use sharing::{Invitation, LinkSettings, Member, PublicLink, Role, Secret, ShareStatus};
pub use transfer::{ConflictPolicy, TransferFailure, TransferSummary, TransferWatch};
