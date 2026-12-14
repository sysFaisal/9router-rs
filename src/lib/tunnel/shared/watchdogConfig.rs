//! Port dari 9router `src/lib/tunnel/shared/watchdogConfig.js` (1:1).

pub const RESTART_COOLDOWN_MS: u64 = 120_000;
pub const NETWORK_SETTLE_MS: u64 = 2_500;
pub const WATCHDOG_INTERVAL_MS: u64 = 60_000;
pub const NETWORK_CHECK_INTERVAL_MS: u64 = 5_000;

/// Skip virtual/transient interfaces (tailscale utun, AirDrop awdl, bridges) that flap and cause false netchange
pub const VIRTUAL_IFACE_REGEX: &str = r"^(utun|awdl|llw|anpi|bridge|gif|stf|ipsec|ap|tun|tap|vmnet|veth|docker)";

/// ponytail: tanpa crate regex, implementasi `^`-anchored + case-insensitive
/// sama seperti `VIRTUAL_IFACE_REGEX` memakai prefix list eksplisit di bawah
/// (sumber kebenaran substring yang sama dengan regex asal).
const VIRTUAL_IFACE_PREFIXES: &[&str] = &[
    "utun", "awdl", "llw", "anpi", "bridge", "gif", "stf", "ipsec", "ap", "tun", "tap", "vmnet",
    "veth", "docker",
];

pub fn is_virtual_iface(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    VIRTUAL_IFACE_PREFIXES
        .iter()
        .any(|p| lower.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_iface_prefixes_match_js_regex() {
        assert!(is_virtual_iface("utun3"));
        assert!(is_virtual_iface("AWDL0"));
        assert!(is_virtual_iface("docker0"));
        assert!(!is_virtual_iface("eth0"));
        assert!(!is_virtual_iface("wlan0"));
    }
}
