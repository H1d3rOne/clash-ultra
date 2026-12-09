//! Native store for one MCP endpoint. No token is exposed through app configuration.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use subtle::ConstantTimeEq as _;
use tokio::sync::Mutex;

const STORE_ERROR: &str = "MCP credential store unavailable";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Read,
    ReadOrCreate,
    Rotate,
}

pub(crate) struct NativeToken {
    service: &'static str,
    account: String,
    cached: Mutex<Option<String>>,
}

impl NativeToken {
    pub(crate) fn new(service: &'static str, account: String) -> Self {
        Self {
            service,
            account,
            cached: Mutex::new(None),
        }
    }

    pub(crate) async fn get(&self, action: Action) -> Result<String, &'static str> {
        let mut cache = self.cached.lock().await;
        if action != Action::Rotate
            && let Some(token) = cache.as_ref()
        {
            return Ok(token.clone());
        }
        let (service, account) = (self.service, self.account.clone());
        let token = tokio::task::spawn_blocking(move || {
            let entry = keyring::Entry::new(service, &account).map_err(|_| STORE_ERROR)?;
            if action != Action::Rotate {
                match entry.get_password() {
                    Ok(s) if URL_SAFE_NO_PAD.decode(&s).is_ok_and(|v| v.len() == 32) => return Ok(s),
                    Err(keyring::Error::NoEntry) if action == Action::ReadOrCreate => (),
                    _ => return Err(STORE_ERROR),
                }
            }
            let mut random = [0; 32];
            getrandom::fill(&mut random).map_err(|_| STORE_ERROR)?;
            let token = URL_SAFE_NO_PAD.encode(random);
            entry.set_password(&token).map_err(|_| STORE_ERROR)?;
            Ok(token)
        })
        .await
        .map_err(|_| STORE_ERROR)??;
        *cache = Some(token.clone());
        Ok(token)
    }

    pub(crate) async fn matches(&self, candidate: &str) -> bool {
        candidate.len() == 43
            && self
                .get(Action::Read)
                .await
                .is_ok_and(|s| bool::from(s.as_bytes().ct_eq(candidate.as_bytes())))
    }
}
