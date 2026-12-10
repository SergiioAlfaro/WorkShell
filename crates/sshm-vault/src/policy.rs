//! Master password policy (RF-SEC-03). Enforced in the backend; the
//! frontend strength meter is only guidance.

use std::collections::HashSet;

pub const MIN_CHARS: usize = 12;
pub const MAX_CHARS: usize = 1024;
const MIN_UNIQUE_CHARS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyViolation {
    TooShort,
    TooLong,
    TooCommon,
    TooRepetitive,
}

impl PolicyViolation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TooShort => "too_short",
            Self::TooLong => "too_long",
            Self::TooCommon => "too_common",
            Self::TooRepetitive => "too_repetitive",
        }
    }
}

/// Fragments that make a password trivially guessable when they make up
/// most of it.
const COMMON: &[&str] = &[
    "password",
    "contraseña",
    "contrasena",
    "qwerty",
    "azerty",
    "123456",
    "654321",
    "abcdef",
    "letmein",
    "welcome",
    "bienvenido",
    "admin",
    "root",
    "iloveyou",
    "sshmanager",
    "ssh-manager",
    "workshell",
    "work-shell",
    "changeme",
    "secret",
    "secreto",
    "master",
    "maestra",
    "dragon",
    "monkey",
    "football",
    "futbol",
    "asdfgh",
    "zxcvbn",
    "111111",
    "000000",
    "abc123",
    "qazwsx",
];

pub fn validate_new_password(password: &str) -> Result<(), PolicyViolation> {
    let chars: Vec<char> = password.chars().collect();
    if chars.len() < MIN_CHARS {
        return Err(PolicyViolation::TooShort);
    }
    if chars.len() > MAX_CHARS {
        return Err(PolicyViolation::TooLong);
    }
    let unique: HashSet<char> = chars.iter().flat_map(|c| c.to_lowercase()).collect();
    if unique.len() < MIN_UNIQUE_CHARS {
        return Err(PolicyViolation::TooRepetitive);
    }
    if is_sequence(&chars) {
        return Err(PolicyViolation::TooRepetitive);
    }
    let lower = password.to_lowercase();
    let mut stripped = lower.clone();
    for c in COMMON {
        stripped = stripped.replace(c, "");
    }
    // Mostly made of common fragments, digits and punctuation?
    let meaningful = stripped.chars().filter(|c| c.is_alphabetic()).count();
    if stripped.chars().count() < MIN_CHARS / 2 && meaningful < 4 {
        return Err(PolicyViolation::TooCommon);
    }
    Ok(())
}

/// True for strictly ascending or descending runs ("abcdefghijkl", "987654321098").
fn is_sequence(chars: &[char]) -> bool {
    let diffs: Vec<i64> = chars
        .windows(2)
        .map(|w| w[1] as i64 - w[0] as i64)
        .collect();
    diffs.iter().all(|d| *d == 1 || *d == -9) || diffs.iter().all(|d| *d == -1 || *d == 9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_weak_passwords() {
        assert_eq!(
            validate_new_password("short"),
            Err(PolicyViolation::TooShort)
        );
        assert_eq!(
            validate_new_password("aaaaaaaaaaaaaaaa"),
            Err(PolicyViolation::TooRepetitive)
        );
        assert_eq!(
            validate_new_password("abababababababab"),
            Err(PolicyViolation::TooRepetitive)
        );
        assert_eq!(
            validate_new_password("abcdefghijklmnop"),
            Err(PolicyViolation::TooRepetitive)
        );
        assert_eq!(
            validate_new_password("123456789012"),
            Err(PolicyViolation::TooRepetitive)
        );
        assert_eq!(
            validate_new_password("Password123456!"),
            Err(PolicyViolation::TooCommon)
        );
        assert_eq!(
            validate_new_password("qwertyqwerty12"),
            Err(PolicyViolation::TooCommon)
        );
        assert_eq!(
            validate_new_password(&"x1y2".repeat(300)),
            Err(PolicyViolation::TooLong)
        );
    }

    #[test]
    fn accepts_reasonable_passwords() {
        assert!(validate_new_password("correct horse battery staple").is_ok());
        assert!(validate_new_password("Tr0mpeta-Lunar-93").is_ok());
        assert!(validate_new_password("el perro de san roque").is_ok());
        assert!(validate_new_password("ñandú-cigüeña-42").is_ok());
    }
}
