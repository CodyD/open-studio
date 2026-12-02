use thiserror::Error;

/// Errors produced by the core model.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CoreError {
    /// An id is malformed or outside its namespace.
    #[error("invalid id: {0}")]
    InvalidId(String),
    /// An id is registered twice.
    #[error("duplicate id: {0}")]
    DuplicateId(String),
    /// A key chord cannot be parsed.
    #[error("invalid key chord `{0}`")]
    InvalidKeyChord(String),
    /// A plugin dependency is not registered.
    #[error("plugin `{plugin}` depends on unknown plugin `{dependency}`")]
    MissingDependency {
        /// The dependent plugin.
        plugin: String,
        /// The missing dependency.
        dependency: String,
    },
    /// Plugin dependencies form a cycle.
    #[error("plugin dependency cycle involving `{0}`")]
    DependencyCycle(String),
}
