//! the 6-digit codes that authenticator apps show (rfc 6238).

use crate::crypto::{hmac_sha1, same};

/// seconds each code is shown for. apps assume 30, 6 digits and sha-1 unless told otherwise,
/// and microsoft authenticator may ignore being told
const STEP: i64 = 30;
/// 160 bits, the length rfc 4226 recommends
pub const SECRET: usize = 20;

/// the code for one 30-second step.
fn code(secret: &[u8], step: i64) -> Result<String, String> {
    let hash = hmac_sha1(secret, &step.to_be_bytes())?;
    // the last four bits pick which four bytes to use
    let at = usize::from(hash[19] & 15);
    let number = u32::from_be_bytes([hash[at] & 0x7f, hash[at + 1], hash[at + 2], hash[at + 3]]);
    Ok(format!("{:06}", number % 1_000_000))
}

/// the step a code belongs to, or nothing if it's wrong. one step either side is allowed for
/// slow typing and clocks that disagree, and anything up to `last` was already used.
pub fn matching_step(
    secret: &[u8],
    typed: &str,
    now: i64,
    last: i64,
) -> Result<Option<i64>, String> {
    let current = now.div_euclid(STEP);
    for step in current - 1..=current + 1 {
        if step > last && same(code(secret, step)?.as_bytes(), typed.as_bytes()) {
            return Ok(Some(step));
        }
    }
    Ok(None)
}

/// removes the spaces people type, and returns nothing unless 6 digits remain.
pub fn clean(typed: &str) -> Option<String> {
    let digits: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// a secret as the letters an authenticator app accepts by hand.
pub fn base32(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let (mut out, mut waiting, mut bits) = (String::new(), 0u32, 0);
    for byte in bytes {
        waiting = (waiting << 8 | u32::from(*byte)) & 0xffff;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(LETTERS[(waiting >> bits & 31) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(LETTERS[(waiting << (5 - bits) & 31) as usize]));
    }
    out
}

/// what the qr code says.
pub fn address(login: &str, secret: &[u8]) -> String {
    let label: String = login
        .bytes()
        .map(|b| match b {
            b if b.is_ascii_alphanumeric() || b"-._~".contains(&b) => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect();
    format!(
        "otpauth://totp/Sprout:{label}?secret={}&issuer=Sprout",
        base32(secret)
    )
}

#[cfg(test)]
mod tests {
    use super::{address, base32, clean, code, matching_step};

    const SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn matches_the_published_codes() {
        // rfc 6238 appendix b, shortened to 6 digits
        for (time, expected) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
            (20_000_000_000, "353130"),
        ] {
            assert_eq!(code(SECRET, time / 30).as_deref(), Ok(expected));
        }
    }

    #[test]
    fn codes_work_once_and_only_nearby() {
        let try_at = |now, last| matching_step(SECRET, "287082", now, last);
        assert_eq!(try_at(59, 0), Ok(Some(1)));
        assert_eq!(try_at(89, 0), Ok(Some(1)));
        assert_eq!(try_at(90, 0), Ok(None));
        assert_eq!(try_at(59, 1), Ok(None));
        assert_eq!(matching_step(SECRET, "287083", 59, 0), Ok(None));
        assert_eq!(matching_step(SECRET, "", 59, 0), Ok(None));
    }

    #[test]
    fn typed_codes_are_tidied() {
        assert_eq!(clean(" 287 082 ").as_deref(), Some("287082"));
        for text in ["", "28708", "2870822", "28708a", "٢٨٧٠٨٢"] {
            assert_eq!(clean(text), None, "should refuse {text:?}");
        }
    }

    #[test]
    fn writes_what_apps_read() {
        assert_eq!(base32(SECRET), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(base32(b"fooba"), "MZXW6YTB");
        assert_eq!(base32(b"foob"), "MZXW6YQ");
        assert_eq!(
            address("a+b@c.d", b"fooba"),
            "otpauth://totp/Sprout:a%2Bb%40c.d?secret=MZXW6YTB&issuer=Sprout"
        );
    }
}
