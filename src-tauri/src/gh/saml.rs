//! Typed mapping of HTTP 403 responses. A SAML-enforcement 403 names the org
//! so the UI can link to browser SSO authorization; any other 403 is a plain
//! forbidden. Pure: nothing here spawns gh or writes to GitHub.

/// What a 403 from GitHub means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Http403 {
    /// The org enforces SAML SSO and the token is not authorized for it.
    SamlRequired { org: String },
    /// Any other 403.
    Forbidden,
}

const SAML_TEXT: &str = "saml enforcement";

/// Maps the text of a 403 response (gh stderr or API message) for `org`.
pub fn map_403(org: &str, response: &str) -> Http403 {
    if response.to_ascii_lowercase().contains(SAML_TEXT) {
        Http403::SamlRequired {
            org: org.to_string(),
        }
    } else {
        Http403::Forbidden
    }
}
