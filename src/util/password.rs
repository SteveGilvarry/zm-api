use super::hash;
use crate::error::{invalid_input_error, AppResult};
use bcrypt::verify as bcrypt_verify_bool;
use once_cell::sync::Lazy;
use tracing::debug;

pub async fn hash(password: String) -> AppResult<String> {
    let jh = tokio::task::spawn_blocking(move || hash::bcrypt_hash(password));
    let password = jh.await??;
    Ok(password)
}

/// Cached bcrypt hash of an arbitrary throwaway string, computed once on
/// first access. Used by [`verify_existing_or_dummy`] so a failed user
/// lookup still pays bcrypt's cost — closes the timing oracle that would
/// otherwise let an attacker enumerate valid usernames by measuring login
/// response latency.
static DUMMY_HASH: Lazy<String> =
    Lazy::new(|| hash::bcrypt_hash("not-a-real-password").expect("dummy bcrypt hash"));

/// The bcrypt costs to spend besides verifying against `hash`, so that it
/// takes as long as verifying against [`DUMMY_HASH`]. Each step of cost
/// doubles the work, so c + c + (c+1) + … + (D-1) comes to exactly D.
fn padding(hash: &str) -> Vec<u32> {
    match hash.parse::<bcrypt::HashParts>() {
        Ok(parts) => (parts.get_cost()..bcrypt::DEFAULT_COST).collect(),
        // Not bcrypt: the verify gave up at once.
        Err(_) => vec![bcrypt::DEFAULT_COST],
    }
}

/// Verify `password` against the user's hash if one was supplied;
/// otherwise verify against a fixed dummy hash so the call still spends
/// the same wall-clock cost. A hash that is cheaper to check than the dummy,
/// or that isn't bcrypt at all, is made up to the same cost for the same
/// reason. Returns `true` only when a real hash was supplied AND it matched.
pub async fn verify_existing_or_dummy(password: String, user_hash: Option<String>) -> bool {
    let had_real_hash = user_hash.is_some();
    let hash_to_check = user_hash.unwrap_or_else(|| DUMMY_HASH.clone());
    let jh = tokio::task::spawn_blocking(move || {
        let matched = bcrypt_verify_bool(password, &hash_to_check);
        for cost in padding(&hash_to_check) {
            let _ = std::hint::black_box(bcrypt::hash("padding", cost));
        }
        matches!(matched, Ok(true))
    });
    matches!(jh.await, Ok(true)) && had_real_hash
}

pub async fn verify(password: String, hashed_pass: String) -> AppResult {
    let jh = tokio::task::spawn_blocking(move || bcrypt_verify_bool(password, &hashed_pass));
    match jh.await? {
        Ok(true) => Ok(()),
        Ok(false) => {
            debug!("The password is not correct");
            Err(invalid_input_error(
                "password",
                "The password is not correct.",
            ))
        }
        Err(e) => {
            debug!("Password verification error: {e}");
            Err(invalid_input_error(
                "password",
                "The password is not correct.",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use fake::{Fake, Faker};

    use super::*;

    #[tokio::test]
    pub async fn test_password_hash() {
        let password: String = Faker.fake();
        let hash_pass = hash(password).await.unwrap();
        assert!(!hash_pass.is_empty());
    }

    /// Login must take as long for a real account as for a made-up name,
    /// whatever hash the account has: ZoneMinder's older formats, which bcrypt
    /// refuses at once, and PHP's cheaper bcrypt.
    #[test]
    fn every_hash_costs_as_much_as_the_dummy() {
        let work = |hash: &str| -> u64 { padding(hash).iter().map(|c| 1u64 << c).sum() };
        let full = 1u64 << bcrypt::DEFAULT_COST;
        let at = |cost: u32| bcrypt::hash("x", cost).unwrap();

        assert_eq!(work(&at(10)) + (1 << 10), full);
        assert_eq!(work(&at(4)) + (1 << 4), full);
        assert_eq!(work(&DUMMY_HASH), 0);
        for legacy in [
            "",
            "plain",
            "-ZM-$2y$10$abcdefghijklmnopqrstuv",
            "*4ACFE3202A5FF5CF467898FC58AAB1D615029441",
        ] {
            assert_eq!(work(legacy), full, "{legacy}");
        }
    }

    #[tokio::test]
    pub async fn test_password_hash_and_then_verify_it() {
        let password: String = Faker.fake();
        let hash_pass = hash(password.clone()).await.unwrap();
        verify(password, hash_pass).await.unwrap();
    }
}
