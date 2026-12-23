use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

pub trait TofuStore: Send + Sync {
    fn fingerprint(&self, target: &str) -> Option<[u8; 32]>;
    fn pin(&self, target: &str, fingerprint: [u8; 32]);
    fn try_pin(&self, target: &str, fingerprint: [u8; 32]) -> Result<(), String> {
        self.pin(target, fingerprint);
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct InMemoryTofu {
    pins: Mutex<HashMap<String, [u8; 32]>>,
}

impl InMemoryTofu {
    pub fn new() -> Self {
        Self::default()
    }
}

impl TofuStore for InMemoryTofu {
    fn fingerprint(&self, host: &str) -> Option<[u8; 32]> {
        self.pins.lock().unwrap().get(host).copied()
    }
    fn pin(&self, host: &str, fingerprint: [u8; 32]) {
        self.pins
            .lock()
            .unwrap()
            .insert(host.to_string(), fingerprint);
    }
}

#[derive(Debug, Default)]
pub struct PermissiveTofu;

impl TofuStore for PermissiveTofu {
    fn fingerprint(&self, _host: &str) -> Option<[u8; 32]> {
        None
    }
    fn pin(&self, _host: &str, _fingerprint: [u8; 32]) {}
}

static TRUST_STORE: RwLock<Option<Arc<dyn TofuStore>>> = RwLock::new(None);

pub fn set_trust_store(store: Arc<dyn TofuStore>) {
    *TRUST_STORE.write().unwrap() = Some(store);
}

/// The store `set_trust_store` installed, if any.
pub fn trust_store() -> Option<Arc<dyn TofuStore>> {
    TRUST_STORE.read().unwrap().clone()
}

pub(crate) const NO_TRUST_STORE: &str = "no trust store installed: call set_trust_store \
    (gemini_protocol or errand) with a TofuStore before fetching; nothing is trusted by default";

pub(crate) fn fingerprint(cert_der: &[u8]) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, cert_der);
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn target(host: &str, port: u16) -> String {
    let host = host.to_ascii_lowercase();
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host
    };
    if port == crate::DEFAULT_PORT {
        host
    } else {
        format!("{host}:{port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct InfallibleHostStore(Mutex<HashMap<String, [u8; 32]>>);

    impl TofuStore for InfallibleHostStore {
        fn fingerprint(&self, target: &str) -> Option<[u8; 32]> {
            self.0.lock().unwrap().get(target).copied()
        }

        fn pin(&self, target: &str, fingerprint: [u8; 32]) {
            self.0
                .lock()
                .unwrap()
                .insert(target.to_string(), fingerprint);
        }
    }

    #[test]
    fn in_memory_pins_and_recalls_per_host() {
        let tofu = InMemoryTofu::new();
        assert!(tofu.fingerprint("a.example").is_none());
        tofu.pin("a.example", [1u8; 32]);
        assert_eq!(tofu.fingerprint("a.example"), Some([1u8; 32]));
        assert!(tofu.fingerprint("b.example").is_none(), "pins are per host");
    }

    #[test]
    fn permissive_never_pins() {
        let tofu = PermissiveTofu;
        tofu.pin("a.example", [1u8; 32]);
        assert!(
            tofu.fingerprint("a.example").is_none(),
            "permissive store treats every visit as first contact"
        );
    }

    #[test]
    fn fingerprint_is_stable_and_hex_round_trips() {
        assert_eq!(fingerprint(b"cert"), fingerprint(b"cert"));
        assert_ne!(fingerprint(b"cert"), fingerprint(b"other"));
        assert_eq!(hex(&[0xde, 0xad, 0x01]), "dead01");
    }

    #[test]
    fn existing_infallible_stores_inherit_the_fallible_hook() {
        let store = InfallibleHostStore::default();
        store.try_pin("a.example", [1u8; 32]).unwrap();
        assert_eq!(store.fingerprint("a.example"), Some([1u8; 32]));
    }

    #[test]
    fn trust_targets_distinguish_ports_and_normalize_ipv6() {
        assert_eq!(target("Capsule.Example", 1965), "capsule.example");
        assert_eq!(target("Capsule.Example", 1966), "capsule.example:1966");
        assert_eq!(target("2001:db8::1", 1965), "[2001:db8::1]");
        assert_eq!(target("2001:db8::1", 1966), "[2001:db8::1]:1966");
    }
}
