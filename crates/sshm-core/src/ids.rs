//! Identifiers: UUID v7 (time-ordered, does not reveal counts).

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Validates an identifier received from the frontend.
pub fn is_valid_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok()
}
