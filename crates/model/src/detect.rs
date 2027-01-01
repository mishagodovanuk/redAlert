use crate::{
    Entity, EntityType, tidy,
    value::{coordinates, is_cve},
};

/// Possible types of a pasted text, most likely first. Empty only for blank input.
///
/// If there are several, let the user choose.
#[must_use]
pub fn detect(text: &str) -> Vec<EntityType> {
    use EntityType as T;
    let s = text.trim();
    if tidy(s).is_empty() {
        return Vec::new();
    }
    let is = |t: T| Entity::new(t, s).is_ok();
    let mut found = Vec::new();
    if is_cve(s) {
        found.push(T::VULNERABILITY);
    }
    // Require a decimal point: "10, 20" could be anything.
    if s.contains('.') && coordinates(s).is_some() {
        found.push(T::LOCATION);
    }
    // Bare numbers are rarely AS numbers.
    let asn = is(T::ASN) && !s.starts_with(|c: char| c.is_ascii_digit());
    let phone = is(T::PHONE) && (s.starts_with('+') || s.bytes().filter(u8::is_ascii_digit).count() >= 9);
    for (yes, t) in [
        (is(T::URL), T::URL),
        (is(T::NETBLOCK), T::NETBLOCK),
        (is(T::IP), T::IP),
        (asn, T::ASN),
        (is(T::EMAIL), T::EMAIL),
        (is(T::DOMAIN), T::DOMAIN),
    ] {
        if yes {
            found.push(t);
        }
    }
    if is(T::FILE_HASH) {
        found.extend([T::FILE_HASH, T::CERTIFICATE]);
    } else if phone && found.is_empty() {
        found.push(T::PHONE);
    }
    let certain = found
        .iter()
        .any(|t| *t != T::DOMAIN && *t != T::ASN && *t != T::PHONE);
    if !certain && is(T::USERNAME) {
        found.push(T::USERNAME);
    }
    if !certain && !s.starts_with('@') && found.first() != Some(&T::DOMAIN) {
        found.extend([T::PERSON, T::COMPANY, T::ADDRESS]);
    }
    if found.is_empty() {
        found.push(T::PERSON);
    }
    found
}
