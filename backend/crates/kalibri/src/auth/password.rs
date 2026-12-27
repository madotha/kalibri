//! Password hashing (Argon2id), as in Gefuel.
//!
//! Hashing is slow on purpose. It runs on the blocking thread pool, at most
//! [`MAX_CONCURRENT_HASHES`] at a time, so a flood of sign-ins cannot use up the
//! memory (64 MiB per hash) or the async threads. The rules for new passwords
//! come with the first password change (M0.10).

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use tokio::sync::{OnceCell, Semaphore};

use crate::error::ApiError;

/// Argon2id parameters: 64 MiB memory, 3 passes, 1 lane. The salt is 16 random
/// bytes (the crate's default), the output 32 bytes.
const M_COST_KIB: u32 = 64 * 1024;
const T_COST: u32 = 3;
const P_COST: u32 = 1;

pub const MAX_CONCURRENT_HASHES: usize = 2;
/// At most this many password checks wait for a slot; more get `busy`.
pub const MAX_WAITING: usize = 32;
/// A check that waited this long for a slot gives up with `busy`.
pub const MAX_WAIT: Duration = Duration::from_secs(5);
/// `Retry-After` for `busy`.
const BUSY_RETRY_SECS: u64 = 5;

fn production_params() -> Params {
    Params::new(M_COST_KIB, T_COST, P_COST, None).expect("valid Argon2 parameters")
}

/// Hashes and verifies passwords; one per app.
pub struct Hasher {
    /// The parameters of new hashes; a stored hash with others is redone at
    /// the next sign-in.
    params: Params,
    permits: Semaphore,
    waiting: AtomicUsize,
    max_waiting: usize,
    max_wait: Duration,
    /// How many Argon2id hashes and verifications ran (see [`Self::argon2_runs`]).
    runs: Arc<AtomicU64>,
    /// A hash of a random password, verified against when the user is unknown
    /// (or has no password), so that case takes as long as a wrong password.
    dummy: OnceCell<String>,
}

/// The result of checking a password against a stored hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verified {
    No,
    Yes,
    /// Correct, but the hash uses other parameters: store a new hash.
    YesRehash,
}

impl Default for Hasher {
    fn default() -> Self {
        Self::with_limits(MAX_CONCURRENT_HASHES, MAX_WAITING, MAX_WAIT)
    }
}

impl Hasher {
    /// Custom limits (tests use small ones).
    #[must_use]
    pub fn with_limits(concurrent: usize, max_waiting: usize, max_wait: Duration) -> Self {
        Self {
            params: production_params(),
            permits: Semaphore::new(concurrent),
            waiting: AtomicUsize::new(0),
            max_waiting,
            max_wait,
            runs: Arc::new(AtomicU64::new(0)),
            dummy: OnceCell::new(),
        }
    }

    /// The same hasher with the cheapest Argon2id parameters (8 KiB, 1 pass), for
    /// the API tests: a real hash costs a few hundred milliseconds and most tests
    /// sign in several times. Only in debug builds, so a release binary cannot
    /// contain it. The tests about the hash itself and the timing of answers use
    /// the real parameters.
    #[cfg(debug_assertions)]
    #[must_use]
    pub fn cheap_for_tests(mut self) -> Self {
        self.params = Params::new(8, 1, 1, None).expect("valid Argon2 parameters");
        self
    }

    fn argon2(&self) -> Argon2<'static> {
        Argon2::new(Algorithm::Argon2id, Version::V0x13, self.params.clone())
    }

    /// A new PHC string (`$argon2id$v=19$m=65536,t=3,p=1$...`).
    pub async fn hash(&self, password: &str) -> Result<String, ApiError> {
        let owned = password.to_owned();
        let runs = Arc::clone(&self.runs);
        let argon2 = self.argon2();
        self.blocking(move || {
            runs.fetch_add(1, Ordering::SeqCst);
            argon2
                .hash_password(owned.as_bytes())
                .map(|hash| hash.to_string())
                .map_err(|error| ApiError::Internal(error.to_string().into()))
        })
        .await
    }

    /// Computes the dummy hash now, so the first sign-in of an unknown user is not
    /// slower than later ones.
    pub async fn warm_up(&self) -> Result<(), ApiError> {
        self.verify("", None).await.map(|_| ())
    }

    /// Checks `password` against `stored`. `None` (unknown user, or a user who can
    /// only use single sign-on) is checked against a dummy hash and never matches,
    /// in the same time.
    pub async fn verify(&self, password: &str, stored: Option<&str>) -> Result<Verified, ApiError> {
        let dummy = self
            .dummy
            .get_or_try_init(|| async {
                let mut random = [0u8; 32];
                rand::fill(&mut random);
                self.hash(&String::from_utf8_lossy(&random)).await
            })
            .await?
            .clone();
        let real = stored.is_some();
        let stored = stored.map_or(dummy, str::to_owned);
        let typed = password.to_owned();
        let runs = Arc::clone(&self.runs);
        let argon2 = self.argon2();
        self.blocking(move || {
            // A stored value that does not parse cannot match; it is not an error
            // for the client.
            let Ok(hash) = PasswordHash::new(&stored) else {
                return Ok(Verified::No);
            };
            runs.fetch_add(1, Ordering::SeqCst);
            let matches = argon2.verify_password(typed.as_bytes(), &hash).is_ok();
            Ok(match (real && matches, needs_rehash(&argon2, &hash)) {
                (false, _) => Verified::No,
                (true, false) => Verified::Yes,
                (true, true) => Verified::YesRehash,
            })
        })
        .await
    }

    /// How many Argon2id hashes and verifications this hasher has run. Lets tests
    /// check that every password check costs the same work, whatever the user.
    #[must_use]
    pub fn argon2_runs(&self) -> u64 {
        self.runs.load(Ordering::SeqCst)
    }

    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let busy = ApiError::Busy {
            retry_after_secs: BUSY_RETRY_SECS,
        };
        // A bounded queue: past the cap, or after waiting too long, answer
        // `busy` at once instead of piling up requests (and memory).
        if self.waiting.fetch_add(1, Ordering::SeqCst) >= self.max_waiting {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            return Err(busy);
        }
        let acquired = tokio::time::timeout(self.max_wait, self.permits.acquire()).await;
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        let _permit = acquired.map_err(|_| busy)?.map_err(ApiError::internal)?;
        tokio::task::spawn_blocking(work)
            .await
            .map_err(ApiError::internal)?
    }
}

fn needs_rehash(current: &Argon2, hash: &PasswordHash) -> bool {
    hash.algorithm.as_str() != "argon2id"
        || hash.version != Some(Version::V0x13.into())
        || Params::try_from(hash).map_or(true, |params| {
            params.m_cost() != current.params().m_cost()
                || params.t_cost() != current.params().t_cost()
                || params.p_cost() != current.params().p_cost()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hash_and_verify() {
        let hasher = Hasher::default();
        let hash = hasher.hash("correct horse").await.unwrap();
        assert!(
            hash.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"),
            "{hash}"
        );
        assert_eq!(
            hasher.verify("correct horse", Some(&hash)).await.unwrap(),
            Verified::Yes
        );
        assert_eq!(
            hasher.verify("wrong horse", Some(&hash)).await.unwrap(),
            Verified::No
        );
        assert_eq!(
            hasher.verify("correct horse", None).await.unwrap(),
            Verified::No
        );
        assert_eq!(
            hasher.verify("x", Some("not a phc string")).await.unwrap(),
            Verified::No
        );
    }

    #[tokio::test]
    async fn a_full_queue_answers_busy() {
        // One slot, one waiter, short wait: of six checks at once, one runs, one
        // waits (and times out), the rest are refused at once.
        let hasher = Arc::new(Hasher::with_limits(1, 1, Duration::from_millis(50)));
        let hash = hasher.hash("x").await.unwrap();
        hasher.warm_up().await.unwrap();
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..6 {
            let hasher = Arc::clone(&hasher);
            let hash = hash.clone();
            tasks.spawn(async move { hasher.verify("x", Some(&hash)).await });
        }
        let results = tasks.join_all().await;
        let busy = results
            .iter()
            .filter(|r| {
                matches!(
                    r,
                    Err(ApiError::Busy {
                        retry_after_secs: 5
                    })
                )
            })
            .count();
        let done = results
            .iter()
            .filter(|r| matches!(r, Ok(Verified::Yes)))
            .count();
        assert!(done >= 1, "{results:?}");
        assert!(busy >= 4, "{results:?}");
        assert_eq!(busy + done, 6);
        assert_eq!(hasher.waiting.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn other_parameters_ask_for_a_new_hash() {
        let weak = Argon2::new(
            Algorithm::Argon2id,
            Version::V0x13,
            Params::new(8 * 1024, 1, 1, None).unwrap(),
        )
        .hash_password(b"correct horse")
        .unwrap()
        .to_string();
        let hasher = Hasher::default();
        assert_eq!(
            hasher.verify("correct horse", Some(&weak)).await.unwrap(),
            Verified::YesRehash
        );
        assert_eq!(
            hasher.verify("wrong", Some(&weak)).await.unwrap(),
            Verified::No
        );
    }

    #[tokio::test]
    async fn the_test_hasher_is_cheap_and_its_hashes_are_redone_by_the_real_one() {
        let cheap = Hasher::default().cheap_for_tests();
        let hash = cheap.hash("correct horse").await.unwrap();
        assert!(hash.starts_with("$argon2id$v=19$m=8,t=1,p=1$"), "{hash}");
        assert_eq!(
            cheap.verify("correct horse", Some(&hash)).await.unwrap(),
            Verified::Yes
        );
        // A cheap hash that reached a real database would be replaced at once.
        assert_eq!(
            Hasher::default()
                .verify("correct horse", Some(&hash))
                .await
                .unwrap(),
            Verified::YesRehash
        );
    }
}
