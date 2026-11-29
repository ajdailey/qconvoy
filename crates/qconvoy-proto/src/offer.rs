//! The receiver's `OFFER` metadata rules, whose violation is `NAK`.

use crate::frame::{ExtraField, Offer};
use crate::limits::{MAX_EXTRA_KEY, MAX_EXTRA_VALUE};
use crate::names::landed_name;
use crate::reason::Reason;

/// Checks an offer in the order of the specification's rule table and returns
/// the landed name the offered name maps to.
///
/// `max_file_size` 0 means no limit. The first failing rule gives the `NAK` reason.
pub fn check(offer: &Offer, now_unix_ms: u64, max_file_size: u64) -> Result<String, Reason> {
    offer.id.check(now_unix_ms)?;
    let landed = landed_name(&offer.name)?;
    if max_file_size != 0 && offer.size > max_file_size {
        return Err(Reason::TooLarge);
    }
    for (i, field) in offer.extras.iter().enumerate() {
        if !valid_key(&field.key)
            || offer.extras.iter().take(i).any(|f| f.key == field.key)
            || !valid_value(field)
        {
            return Err(Reason::MetadataInvalid);
        }
    }
    Ok(landed)
}

fn valid_key(key: &[u8]) -> bool {
    let allowed = |b: &u8| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-');
    (1..=MAX_EXTRA_KEY).contains(&key.len())
        && key.first().is_some_and(u8::is_ascii_alphanumeric)
        && key.iter().all(allowed)
}

fn valid_value(field: &ExtraField) -> bool {
    field.value.len() <= MAX_EXTRA_VALUE && std::str::from_utf8(&field.value).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::MessageId;

    const NOW: u64 = 1_764_288_000_000;

    fn offer(extras: &[(&[u8], &[u8])]) -> Offer {
        Offer {
            id: MessageId::new_v7(NOW, [7; 10]),
            size: 10,
            name: b"a.txt".to_vec(),
            extras: extras
                .iter()
                .map(|(k, v)| ExtraField {
                    key: k.to_vec(),
                    value: v.to_vec(),
                })
                .collect(),
        }
    }

    #[test]
    fn a_valid_offer_returns_its_landed_name() {
        let o = offer(&[
            (b"source.host", b"mock-host"),
            (b"0-a_b", b""),
            (b"qconvoy.reserved", b"ignored"),
        ]);
        assert_eq!(check(&o, NOW, 0).as_deref(), Ok("a.txt"));
        assert_eq!(check(&o, NOW, 10).as_deref(), Ok("a.txt"));
    }

    #[test]
    fn each_rule_gives_its_reason() {
        let mut o = offer(&[]);
        o.id.0[6] = 0;
        assert_eq!(check(&o, NOW, 0), Err(Reason::MetadataInvalid));
        let o = offer(&[]);
        assert_eq!(
            check(&o, NOW + 8 * 86_400_000, 0),
            Err(Reason::IdOutOfWindow)
        );
        let mut o = offer(&[]);
        o.name = b"a/b".to_vec();
        assert_eq!(check(&o, NOW, 0), Err(Reason::NameInvalid));
        assert_eq!(check(&offer(&[]), NOW, 9), Err(Reason::TooLarge));
        let long_key = [b'k'; 65];
        let long_value = [b'v'; 1025];
        for extras in [
            &[(&b""[..], &b""[..])][..],
            &[(b"Upper", b"")],
            &[(b"-lead", b"")],
            &[(b"sp ace", b"")],
            &[(&long_key, b"")],
            &[(b"k", &long_value)],
            &[(b"k", b"\xff")],
            &[(b"k", b""), (b"k", b"")],
        ] {
            assert_eq!(
                check(&offer(extras), NOW, 0),
                Err(Reason::MetadataInvalid),
                "{extras:?}"
            );
        }
    }

    #[test]
    fn the_first_failing_rule_wins() {
        let mut o = offer(&[(b"BAD", b"")]);
        o.name = b"..".to_vec();
        assert_eq!(check(&o, NOW, 1), Err(Reason::NameInvalid));
    }
}
