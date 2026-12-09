use std::fmt;

/// A password or token handed to a driver for one `connect` call.
///
/// It is deliberately not `Serialize`/`Deserialize` and never prints its contents,
/// so it cannot end up in JSON, logs or error messages by accident. Secrets are
/// read from the platform keychain by the app and passed in separately from
/// [`crate::ConnectionConfig`].
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The raw value, for the driver to hand to its client library.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}
