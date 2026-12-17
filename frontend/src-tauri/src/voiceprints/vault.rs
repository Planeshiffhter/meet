use ring::{aead, pbkdf2, rand};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
use zeroize::{Zeroize, Zeroizing};

use super::model::{ECAPA_LEN, EMBEDDING_LEN};

const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const HEADER_LEN: usize = SALT_LEN + NONCE_LEN;
const AAD: &[u8] = b"Meet voiceprints v1: WeSpeaker ResNet34";
const UNLOCK_ERROR: &str = "Could not unlock voice profiles. Check your passphrase.";
const SAVE_ERROR: &str = "Could not encrypt voice profiles.";
pub(super) const MAX_PROFILES: usize = 32;
pub(super) const CONSENT_VERSION: u32 = 1;
pub(super) const CONSENT: &str = "I consent to Meet creating and storing an encrypted voiceprint from my sample on this device and using it to suggest my name in saved meetings. I can withdraw consent by deleting my profile.";

#[derive(Serialize, Deserialize)]
pub(super) struct Profile {
    pub id: String,
    pub name: String,
    pub signature: String,
    pub consent_version: u32,
    pub signed_at: chrono::DateTime<chrono::Utc>,
    pub embedding: Vec<f32>,
    // Existing signed profiles contain only WeSpeaker. Their raw audio
    // was never stored. An additional vector requires fresh enrollment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecapa: Option<Vec<f32>>,
}

impl Drop for Profile {
    fn drop(&mut self) {
        self.name.zeroize();
        self.signature.zeroize();
        self.embedding.zeroize();
        self.ecapa.zeroize();
    }
}

pub(super) fn validate_passphrase(passphrase: &str) -> Result<(), String> {
    if passphrase.chars().count() < 12 || passphrase.len() > 256 || passphrase.trim().is_empty() {
        return Err(
            "Use a vault passphrase of at least 12 characters and at most 256 bytes.".into(),
        );
    }
    Ok(())
}

pub(super) fn validate_consent(
    name: &str,
    signature: &str,
    consent_version: u32,
    confirmed: bool,
) -> Result<(), String> {
    if !confirmed || consent_version != CONSENT_VERSION {
        return Err("Read and sign the current consent statement before enrolling.".into());
    }
    let valid_text = |value: &str| {
        !value.trim().is_empty() && value.len() <= 160 && !value.chars().any(char::is_control)
    };
    if !valid_text(name) || !valid_text(signature) {
        return Err(
            "Enter a display name and type your name to sign the consent statement.".into(),
        );
    }
    Ok(())
}

fn encryption_key(passphrase: &str, salt: &[u8]) -> aead::LessSafeKey {
    let mut key = Zeroizing::new([0; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        ROUNDS,
        salt,
        passphrase.as_bytes(),
        &mut *key,
    );
    aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key.as_slice()).unwrap())
}

pub(super) fn seal(profiles: &[Profile], passphrase: &str) -> Result<Vec<u8>, String> {
    let rng = rand::SystemRandom::new();
    let salt = rand::generate::<[u8; SALT_LEN]>(&rng)
        .map_err(|_| SAVE_ERROR)?
        .expose();
    let nonce = rand::generate::<[u8; NONCE_LEN]>(&rng)
        .map_err(|_| SAVE_ERROR)?
        .expose();
    let mut payload = Zeroizing::new(serde_json::to_vec(profiles).map_err(|_| SAVE_ERROR)?);
    encryption_key(passphrase, &salt)
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(AAD),
            &mut *payload,
        )
        .map_err(|_| SAVE_ERROR)?;
    let mut sealed = Vec::with_capacity(HEADER_LEN + payload.len());
    sealed.extend_from_slice(&salt);
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(&payload);
    Ok(sealed)
}

pub(super) fn open(sealed: &[u8], passphrase: &str) -> Result<Vec<Profile>, String> {
    let (header, ciphertext) = sealed.split_at_checked(HEADER_LEN).ok_or(UNLOCK_ERROR)?;
    let (salt, nonce) = header.split_at(SALT_LEN);
    let mut payload = Zeroizing::new(ciphertext.to_vec());
    let plaintext = encryption_key(passphrase, salt)
        .open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| UNLOCK_ERROR)?,
            aead::Aad::from(AAD),
            &mut payload,
        )
        .map_err(|_| UNLOCK_ERROR)?;
    let profiles: Vec<Profile> = serde_json::from_slice(plaintext).map_err(|_| UNLOCK_ERROR)?;
    if profiles.len() > MAX_PROFILES
        || profiles.iter().any(|profile| {
            profile.embedding.len() != EMBEDDING_LEN
                || profile.embedding.iter().any(|value| !value.is_finite())
                || profile
                    .ecapa
                    .as_ref()
                    .is_some_and(|v| v.len() != ECAPA_LEN || v.iter().any(|x| !x.is_finite()))
                || validate_consent(
                    &profile.name,
                    &profile.signature,
                    profile.consent_version,
                    true,
                )
                .is_err()
        })
    {
        return Err(UNLOCK_ERROR.into());
    }
    Ok(profiles)
}

pub(super) fn best_match<'a>(profiles: &'a [Profile], embedding: &[f32]) -> Option<&'a Profile> {
    // Prefer leaving an excerpt unnamed, even when there is only one candidate.
    // A different synthetic voice scored 0.794 in the pinned model test.
    const MIN_SIMILARITY: f32 = 0.85;
    const MIN_MARGIN: f32 = 0.08;
    let mut best = None;
    let mut winner = -1.0;
    let mut runner_up = -1.0;
    for profile in profiles {
        let score = profile
            .embedding
            .iter()
            .zip(embedding)
            .map(|(left, right)| left * right)
            .sum();
        if score > winner {
            runner_up = winner;
            winner = score;
            best = Some(profile);
        } else if score > runner_up {
            runner_up = score;
        }
    }
    best.filter(|_| winner >= MIN_SIMILARITY && winner - runner_up >= MIN_MARGIN)
}

// Require the same winner in both spaces for a newly enrolled speaker.
// Never compare across model families or average away a failed check.
pub(super) fn verified_match<'a>(
    profiles: &'a [Profile],
    embedding: &[f32],
    ecapa: &[f32],
) -> Option<&'a Profile> {
    if embedding.len() != EMBEDDING_LEN
        || ecapa.len() != ECAPA_LEN
        || !ecapa.iter().chain(embedding).all(|v| v.is_finite())
    {
        return None;
    }
    let candidate = best_match(profiles, embedding)?;
    let score = |value: &[f32]| value.iter().zip(ecapa).map(|(x, y)| x * y).sum::<f32>();
    // Retain v1 matching for legacy profiles. A conflicting new profile
    // still vetoes the suggestion, including in mixed-version vaults.
    let confidence = candidate.ecapa.as_deref().map(score);
    const FLOOR: f32 = 0.80;
    if confidence.is_some_and(|v| v < FLOOR) {
        return None;
    }
    for rival in profiles {
        if rival.id != candidate.id
            && rival
                .ecapa
                .as_deref()
                .is_some_and(|v| score(v) >= confidence.map_or(FLOOR, |s| s - 0.08))
        {
            return None;
        }
    }
    Some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(in crate::voiceprints) fn profile(name: &str, embedding: Vec<f32>) -> Profile {
        Profile {
            id: name.into(),
            name: name.into(),
            signature: "Synthetic Consent Signature".into(),
            consent_version: CONSENT_VERSION,
            signed_at: chrono::Utc::now(),
            embedding,
            ecapa: None,
        }
    }

    #[test]
    fn encrypted_legacy_and_new_profiles_reject_disagreement_and_malformed_vectors() {
        let passphrase = "synthetic migration test";
        let known = vec![0.0625; EMBEDDING_LEN];
        let mut profiles = vec![profile("A", known.clone())];
        let mut vector = vec![0.0; ECAPA_LEN];
        vector[0] = 1.0;
        let old = open(&seal(&profiles, passphrase).unwrap(), passphrase).unwrap();
        assert!(old[0].ecapa.is_none());
        assert_eq!(verified_match(&old, &known, &vector).unwrap().id, "A");
        profiles[0].ecapa = Some(vector.clone());
        let fresh = open(&seal(&profiles, passphrase).unwrap(), passphrase).unwrap();
        assert_eq!(verified_match(&fresh, &known, &vector).unwrap().id, "A");
        assert!(verified_match(&fresh, &known, &vector[1..]).is_none());
        let mut other = vec![0.0; ECAPA_LEN];
        other[1] = 1.0;
        assert!(verified_match(&fresh, &known, &other).is_none());
        let mut rival = profile("B", known.iter().map(|x| -x).collect());
        rival.ecapa = Some(vector.clone());
        profiles.push(rival);
        assert!(verified_match(&profiles, &known, &vector).is_none());
        profiles[0].ecapa = Some(vec![1.0]);
        assert!(open(&seal(&profiles, passphrase).unwrap(), passphrase).is_err());
    }

    #[test]
    fn encrypted_profiles_require_the_passphrase_and_reject_tampering() {
        let passphrase = "synthetic test passphrase";
        let profiles = [profile("Synthetic Speaker", vec![0.0625; EMBEDDING_LEN])];
        let mut sealed = seal(&profiles, passphrase).unwrap();
        assert!(sealed.windows(7).all(|bytes| bytes != b"Speaker"));
        assert_ne!(sealed, seal(&profiles, passphrase).unwrap());
        let decoded = open(&sealed, passphrase).unwrap();
        assert_eq!(decoded[0].name, profiles[0].name);
        assert_eq!(decoded[0].signature, profiles[0].signature);
        assert_eq!(decoded[0].signed_at, profiles[0].signed_at);
        assert_eq!(decoded[0].embedding, profiles[0].embedding);
        assert!(open(&sealed, "wrong synthetic passphrase").is_err());
        sealed[HEADER_LEN] ^= 1;
        assert!(open(&sealed, passphrase).is_err());
    }

    #[test]
    fn encrypted_profiles_still_require_a_signed_current_consent() {
        let passphrase = "synthetic test passphrase";
        let mut profiles = [profile("Speaker", vec![0.0625; EMBEDDING_LEN])];
        profiles[0].signature.clear();
        assert!(open(&seal(&profiles, passphrase).unwrap(), passphrase).is_err());
        profiles[0].signature = "Signer".into();
        profiles[0].consent_version = 0;
        assert!(open(&seal(&profiles, passphrase).unwrap(), passphrase).is_err());
    }

    #[test]
    fn rejects_unsigned_and_stale_consent_and_ambiguous_voiceprints() {
        assert!(validate_consent("Speaker", "", CONSENT_VERSION, true).is_err());
        assert!(validate_consent("Speaker", "Signer", 0, true).is_err());
        assert!(validate_consent("Speaker", "Signer", CONSENT_VERSION, false).is_err());
        assert!(validate_consent("Speaker", "Signer", CONSENT_VERSION, true).is_ok());
        let mut registered = vec![profile("A", vec![0.0625; EMBEDDING_LEN])];
        let known = vec![0.0625; EMBEDDING_LEN];
        let unknown: Vec<f32> = (0..EMBEDDING_LEN)
            .map(|i| if i % 2 == 0 { 0.0625 } else { -0.0625 })
            .collect();
        assert_eq!(best_match(&registered, &known).unwrap().id, "A");
        assert!(best_match(&registered, &unknown).is_none());
        // The absence of a competing profile must not make a weak match acceptable.
        let similar: Vec<_> = known
            .iter()
            .zip(&unknown)
            .map(|(a, b)| 0.8 * a + 0.6 * b)
            .collect();
        assert!(best_match(&registered, &similar).is_none());
        registered.push(profile("B", known.clone()));
        assert!(best_match(&registered, &known).is_none());
    }
}

#[cfg(test)]
pub(super) use tests::profile as test_profile;
