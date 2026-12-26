//! encryption, keyed hashes and random numbers, all from the system's openssl.

use std::ffi::{c_int, c_uchar, c_uint, c_void};
use std::ptr::null_mut;

const NONCE: usize = 12;
const TAG: usize = 16;
const GET_TAG: c_int = 0x10;
const SET_TAG: c_int = 0x11;

/// a 256-bit key.
pub type Key = [u8; 32];

#[link(name = "crypto")]
unsafe extern "C" {
    fn EVP_CIPHER_CTX_new() -> *mut c_void;
    fn EVP_CIPHER_CTX_free(ctx: *mut c_void);
    fn EVP_aes_256_gcm() -> *const c_void;
    fn EVP_CIPHER_CTX_ctrl(ctx: *mut c_void, kind: c_int, arg: c_int, ptr: *mut c_void) -> c_int;
    fn EVP_CipherInit_ex(
        ctx: *mut c_void,
        cipher: *const c_void,
        engine: *mut c_void,
        key: *const c_uchar,
        iv: *const c_uchar,
        encrypt: c_int,
    ) -> c_int;
    fn EVP_CipherUpdate(
        ctx: *mut c_void,
        out: *mut c_uchar,
        out_len: *mut c_int,
        input: *const c_uchar,
        input_len: c_int,
    ) -> c_int;
    fn EVP_CipherFinal_ex(ctx: *mut c_void, out: *mut c_uchar, out_len: *mut c_int) -> c_int;
    fn EVP_sha1() -> *const c_void;
    fn EVP_sha256() -> *const c_void;
    fn HMAC(
        hash: *const c_void,
        key: *const c_void,
        key_len: c_int,
        data: *const c_uchar,
        data_len: usize,
        out: *mut c_uchar,
        out_len: *mut c_uint,
    ) -> *mut c_uchar;
    fn CRYPTO_memcmp(a: *const c_void, b: *const c_void, len: usize) -> c_int;
    fn RAND_bytes(buffer: *mut c_uchar, len: c_int) -> c_int;
}

/// frees the openssl context however the function ends.
struct Context(*mut c_void);

impl Drop for Context {
    fn drop(&mut self) {
        // safety: the pointer came from EVP_CIPHER_CTX_new and is freed once
        unsafe { EVP_CIPHER_CTX_free(self.0) }
    }
}

/// turns openssl's 1-means-success into a result.
fn check(code: c_int) -> Result<(), String> {
    if code == 1 {
        Ok(())
    } else {
        Err("encryption step failed".into())
    }
}

/// runs the cipher one way. `tag` is written when encrypting and checked when decrypting.
fn cipher(
    key: &Key,
    nonce: &[u8; NONCE],
    label: &[u8],
    input: &[u8],
    tag: &mut [u8; TAG],
    encrypt: bool,
) -> Result<Vec<u8>, String> {
    let input_len = c_int::try_from(input.len()).map_err(|_| "input too long")?;
    let label_len = c_int::try_from(label.len()).map_err(|_| "label too long")?;
    // gcm output is the same length as its input; the extra block is headroom
    let mut out = vec![0u8; input.len() + 16];
    let (mut written, mut last, mut ignored) = (0, 0, 0);
    let mode = c_int::from(encrypt);
    // safety: every pointer refers to a live buffer of the length passed with it,
    // and gcm's default nonce length is the 12 bytes we supply
    unsafe {
        let ctx = Context(EVP_CIPHER_CTX_new());
        if ctx.0.is_null() {
            return Err("out of memory".into());
        }
        let (kind, iv) = (EVP_aes_256_gcm(), nonce.as_ptr());
        check(EVP_CipherInit_ex(
            ctx.0,
            kind,
            null_mut(),
            key.as_ptr(),
            iv,
            mode,
        ))?;
        check(EVP_CipherUpdate(
            ctx.0,
            null_mut(),
            &mut ignored,
            label.as_ptr(),
            label_len,
        ))?;
        check(EVP_CipherUpdate(
            ctx.0,
            out.as_mut_ptr(),
            &mut written,
            input.as_ptr(),
            input_len,
        ))?;
        let tag_ptr = tag.as_mut_ptr().cast::<c_void>();
        if !encrypt {
            check(EVP_CIPHER_CTX_ctrl(ctx.0, SET_TAG, TAG as c_int, tag_ptr))?;
        }
        check(EVP_CipherFinal_ex(
            ctx.0,
            out.as_mut_ptr().add(written as usize),
            &mut last,
        ))?;
        if encrypt {
            check(EVP_CIPHER_CTX_ctrl(ctx.0, GET_TAG, TAG as c_int, tag_ptr))?;
        }
    }
    out.truncate((written + last) as usize);
    Ok(out)
}

/// a keyed hash. `N` must be the length the hash produces.
fn hmac<const N: usize>(hash: *const c_void, key: &[u8], data: &[u8]) -> Result<[u8; N], String> {
    // room for the longest hash openssl has, so a wrong `N` can't write past the end
    let (mut out, mut len) = ([0u8; 64], 0);
    let key_len = c_int::try_from(key.len()).map_err(|_| "key too long")?;
    // safety: every pointer refers to a live buffer of the length passed with it
    let done = unsafe {
        HMAC(
            hash,
            key.as_ptr().cast(),
            key_len,
            data.as_ptr(),
            data.len(),
            out.as_mut_ptr(),
            &mut len,
        )
    };
    let result = out.get(..len as usize).and_then(|o| o.try_into().ok());
    result
        .filter(|_| !done.is_null())
        .ok_or_else(|| "hashing failed".into())
}

/// hmac-sha1, which authenticator codes are defined with. it's still sound for this use.
pub fn hmac_sha1(key: &[u8], data: &[u8]) -> Result<[u8; 20], String> {
    // safety: returns a static description of the hash
    hmac(unsafe { EVP_sha1() }, key, data)
}

/// makes a separate key for one purpose, so no two jobs ever share one.
pub fn derive(key: &Key, purpose: &str) -> Result<Key, String> {
    // safety: returns a static description of the hash
    hmac(unsafe { EVP_sha256() }, key, purpose.as_bytes())
}

/// unpredictable bytes.
pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    let len = c_int::try_from(N).map_err(|_| "too many random bytes")?;
    // safety: the buffer is exactly as long as the length passed
    check(unsafe { RAND_bytes(bytes.as_mut_ptr(), len) })?;
    Ok(bytes)
}

/// compares without giving away where the first difference is.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    // safety: both buffers are live and at least as long as the length passed
    a.len() == b.len()
        && unsafe { CRYPTO_memcmp(a.as_ptr().cast(), b.as_ptr().cast(), a.len()) } == 0
}

/// encrypts text. `label` ties the result to one row, so rows can't be swapped.
pub fn seal(key: &Key, label: &str, plain: &str) -> Result<String, String> {
    let nonce = random::<NONCE>()?;
    let mut tag = [0u8; TAG];
    let body = cipher(
        key,
        &nonce,
        label.as_bytes(),
        plain.as_bytes(),
        &mut tag,
        true,
    )?;
    Ok(to_hex(&[&nonce[..], &tag[..], &body[..]].concat()))
}

/// decrypts what `seal` made. fails if the key, label or data differ at all.
pub fn open(key: &Key, label: &str, sealed: &str) -> Result<String, String> {
    let data = from_hex(sealed).ok_or("stored secret is damaged")?;
    let (nonce, rest) = data
        .split_first_chunk::<NONCE>()
        .ok_or("stored secret is damaged")?;
    let (tag, body) = rest
        .split_first_chunk::<TAG>()
        .ok_or("stored secret is damaged")?;
    let plain = cipher(key, nonce, label.as_bytes(), body, &mut tag.clone(), false)
        .map_err(|_| "can't decrypt a stored secret, was SPROUT_KEY changed?")?;
    String::from_utf8(plain).map_err(|_| "stored secret is damaged".into())
}

/// lowercase hex.
pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// reads hex, or nothing if it isn't.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// reads the 64-character hex key from the environment.
pub fn parse_key(text: &str) -> Option<Key> {
    from_hex(text)?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::{derive, hmac_sha1, open, parse_key, random, same, seal, to_hex};

    #[test]
    fn hashes_match_published_ones() {
        // rfc 2202, test case 2
        let sha1 = hmac_sha1(b"Jefe", b"what do ya want for nothing?").expect("hashes");
        assert_eq!(to_hex(&sha1), "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79");
        // checked against python's hmac module
        let key = derive(&[0x0b; 32], "Hi There").expect("hashes");
        assert_eq!(
            to_hex(&key),
            "198a607eb44bfbc69903a0f1cf2bbdc5ba0aa3f3d9ae3c1c7a3b1696a0b68cf7"
        );
        assert_ne!(derive(&[7; 32], "a"), derive(&[7; 32], "b"));
    }

    #[test]
    fn compares_and_draws_random_bytes() {
        assert!(same(b"abc", b"abc") && same(b"", b""));
        assert!(!same(b"abc", b"abd") && !same(b"abc", b"ab"));
        assert_ne!(random::<16>(), random::<16>());
    }

    #[test]
    fn opens_only_with_same_key_and_label() {
        let (key, other) = ([7u8; 32], [8u8; 32]);
        let sealed = seal(&key, "item-1", "access-production-abc").expect("seals");
        assert_eq!(
            open(&key, "item-1", &sealed).as_deref(),
            Ok("access-production-abc")
        );
        assert!(open(&other, "item-1", &sealed).is_err());
        assert!(open(&key, "item-2", &sealed).is_err());
        assert_ne!(
            sealed,
            seal(&key, "item-1", "access-production-abc").expect("seals")
        );
    }

    #[test]
    fn notices_tampering() {
        let key = [7u8; 32];
        let sealed = seal(&key, "x", "secret").expect("seals");
        let flipped = if sealed.ends_with('0') { "1" } else { "0" };
        let changed = format!("{}{flipped}", &sealed[..sealed.len() - 1]);
        assert!(open(&key, "x", &changed).is_err());
        assert!(open(&key, "x", "zz").is_err());
        assert!(open(&key, "x", "é").is_err());
    }

    #[test]
    fn key_must_be_32_bytes_of_hex() {
        assert!(parse_key(&"ab".repeat(32)).is_some());
        assert!(parse_key(&"ab".repeat(31)).is_none());
        assert!(parse_key(&"zz".repeat(32)).is_none());
    }
}
