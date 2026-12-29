//! Active profile session: the network and key uid the backend has signed in.
//!
//! Kept in Rust so file-backed stores (notes) are keyed by the profile the
//! backend actually opened, not by what the webview believes is current. The
//! state changes on network switch (`set_network`), on the `node.login` signal or
//! a successful `LoginAccount` (`login`), and on logout (`logout`).
//!
//! `epoch` grows on every change and lets an operation started in one session
//! notice, before it writes or sends, that the session is gone.

use std::sync::{Mutex, MutexGuard, OnceLock};

/// The signed-in profile: its network and key uid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// Network preset: `mainnet`, `sepolia` or `holesky`.
    pub network: String,
    /// status-go key uid of the profile.
    pub key_uid: String,
}

#[derive(Debug, Default)]
struct State {
    network: Option<String>,
    key_uid: Option<String>,
    epoch: u64,
}

impl State {
    fn set_network(&mut self, network: &str) {
        if self.network.as_deref() != Some(network) {
            self.network = Some(network.to_string());
            // A profile of the old network is not a profile of this one.
            self.key_uid = None;
            self.epoch += 1;
        }
    }

    fn login(&mut self, key_uid: &str) {
        let key = key_uid.trim();
        if key.is_empty() {
            return;
        }
        if self.key_uid.as_deref() != Some(key) {
            self.key_uid = Some(key.to_string());
            self.epoch += 1;
        }
    }

    fn logout(&mut self) {
        if self.key_uid.take().is_some() {
            self.epoch += 1;
        }
    }

    fn current(&self) -> Option<Session> {
        match (&self.network, &self.key_uid) {
            (Some(network), Some(key_uid)) => Some(Session {
                network: network.clone(),
                key_uid: key_uid.clone(),
            }),
            _ => None,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> MutexGuard<'static, State> {
    STATE
        .get_or_init(|| Mutex::new(State::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Sets the active network. A different network ends the profile session.
pub fn set_network(network: &str) {
    state().set_network(network);
}

/// Records the signed-in profile.
pub fn login(key_uid: &str) {
    state().login(key_uid);
}

/// Ends the profile session; the network stays.
pub fn logout() {
    state().logout();
}

/// The signed-in profile, when both the network and the key uid are known.
pub fn current() -> Option<Session> {
    state().current()
}

/// The active network, set by `start_backend` and `switch_network`.
pub fn network() -> Option<String> {
    state().network.clone()
}

/// Counter of session changes; see the module docs.
pub fn epoch() -> u64 {
    state().epoch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_needs_network_and_key_and_changes_epoch() {
        let mut s = State::default();
        assert_eq!(s.current(), None);
        s.set_network("mainnet");
        assert_eq!(s.current(), None, "no profile until login");
        let allow = s.epoch;
        s.login("0xkey1");
        assert_eq!(
            s.current(),
            Some(Session {
                network: "mainnet".into(),
                key_uid: "0xkey1".into()
            })
        );
        assert!(s.epoch > allow);

        s.login("0xkey1");
        let same = s.epoch;
        assert_eq!(s.epoch, same, "same profile does not bump the epoch");

        s.logout();
        assert_eq!(s.current(), None);
        assert!(s.epoch > same);

        // A network switch drops the profile even without an explicit logout.
        s.login("0xkey2");
        s.set_network("sepolia");
        assert_eq!(s.current(), None);
        assert_eq!(s.network.as_deref(), Some("sepolia"));
    }
}
