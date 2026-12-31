use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral};
use ring::hkdf::{HKDF_SHA256, Salt};
use ring::rand::SystemRandom;
use serde_json::{Value, json};

const INFO: &[u8] = b"vouy push v1";

pub fn phone_key(b64: &str) -> Result<Vec<u8>, String> {
    let raw = STANDARD.decode(b64.trim()).map_err(|_| "The phone's key is not valid.".to_string())?;
    if raw.len() != 32 {
        return Err("The phone's key is not valid.".into());
    }
    Ok(raw)
}

fn key_for(secret: &[u8], ours: &[u8], theirs: &[u8]) -> Result<LessSafeKey, String> {
    let mut salt = ours.to_vec();
    salt.extend_from_slice(theirs);
    let prk = Salt::new(HKDF_SHA256, &salt).extract(secret);
    let okm = prk.expand(&[INFO], &AES_256_GCM).map_err(|_| "seal".to_string())?;
    Ok(LessSafeKey::new(UnboundKey::from(okm)))
}

pub fn seal(phone: &[u8], plain: &[u8]) -> Result<Value, String> {
    let rng = SystemRandom::new();
    let mine = EphemeralPrivateKey::generate(&X25519, &rng).map_err(|_| "seal".to_string())?;
    let public = mine.compute_public_key().map_err(|_| "seal".to_string())?;
    let public = public.as_ref().to_vec();
    let key = agree_ephemeral(mine, &UnparsedPublicKey::new(&X25519, phone), |secret| key_for(secret, &public, phone)).map_err(|_| "The phone's key is not valid.".to_string())??;
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let mut body = plain.to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut body).map_err(|_| "seal".to_string())?;
    Ok(json!({"v": 1, "epk": STANDARD.encode(&public), "n": STANDARD.encode(nonce), "box": STANDARD.encode(body)}))
}

#[cfg(test)]
pub fn open(phone: EphemeralPrivateKey, phone_public: &[u8], sealed: &Value) -> Result<Vec<u8>, String> {
    let epk = STANDARD.decode(sealed["epk"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
    let nonce: [u8; 12] = STANDARD.decode(sealed["n"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?.try_into().map_err(|_| "nonce".to_string())?;
    let mut body = STANDARD.decode(sealed["box"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
    let key = agree_ephemeral(phone, &UnparsedPublicKey::new(&X25519, &epk), |secret| key_for(secret, &epk, phone_public)).map_err(|_| "agree".to_string())??;
    let plain = key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut body).map_err(|_| "open".to_string())?;
    Ok(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_phone_can_read_it() {
        let rng = SystemRandom::new();
        let phone = EphemeralPrivateKey::generate(&X25519, &rng).unwrap();
        let public = phone.compute_public_key().unwrap().as_ref().to_vec();
        let sealed = seal(&public, br#"{"kind":"ask","title":"Release 0.4.2 needs you"}"#).unwrap();
        assert!(!sealed.to_string().contains("Release"));
        let other = EphemeralPrivateKey::generate(&X25519, &rng).unwrap();
        let other_public = other.compute_public_key().unwrap().as_ref().to_vec();
        assert!(open(other, &other_public, &sealed).is_err());
        assert_eq!(open(phone, &public, &sealed).unwrap(), br#"{"kind":"ask","title":"Release 0.4.2 needs you"}"#);
        assert!(phone_key("AAAA").is_err());
    }
}
