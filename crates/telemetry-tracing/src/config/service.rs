//! Identity of instance.

use serde::Deserialize;

/// Identity of instance.
#[derive(Debug, Clone, Deserialize)]
pub struct ServiceConfig {
    /// The environment (`local`, `dev`, `prod`) goes into the attributes of the tracks.
    pub environment: String,
    /// Build version: build info metric and trace attribute.
    pub version: String,
    /// Instance Zone or Data Center: `cloud.availability_zone` Trace Attribute. No Attribute.
    #[serde(default)]
    pub availability_zone: Option<String>,
}
