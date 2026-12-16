//! Parasolid XT transmit files, written from the vendor's published "Parasolid XT Format Reference" for
//! interoperability. No Parasolid code or library is involved.

pub mod blend;
pub mod model;
pub mod native;
pub mod read;
pub mod schema;
pub mod sldprt;
pub mod write;

pub use model::{Body, Mesh, bodies, first_corners};
pub use read::{Format, Node, Val, XtFile, parse};
pub use write::{AttrField, FaceAttribute, write_body, write_body_with_attributes, write_file, write_parts, write_solids};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unexpected end of transmit data")]
    Eof,
    #[error("bad transmit data: {0}")]
    Bad(String),
}

pub type Result<T> = std::result::Result<T, Error>;
