//! Reusable filesystem primitives and path handling.

pub mod atomic;
pub mod canonical_root;
pub mod cas_alias;
pub mod confinement;
pub mod held_files;
pub mod language;
pub mod owned_folder;
pub mod path;
pub mod portable_name;
pub mod roots;
pub mod scope;
pub mod sweep_gate;

pub use atomic::AtomicFs;
pub use canonical_root::CanonicalRoot;
pub use cas_alias::{materialize_cas_alias, sibling_cas_path};
pub use path::{
    folder_name, path_to_string, plainly_spelled, resolved, resolved_or_ancestor, validate_path,
};
pub use portable_name::PortableFileName;
pub use sweep_gate::SweepGate;
