//! Ids of crash-reporting, updater and installer SDKs that many unrelated
//! apps embed. Data under such an id may still be used by software we did not
//! see, so the Leftovers page lists it but never marks it in bulk.

/// Ids matched whole or as a prefix before a dot (`io.sentry.data`), never as
/// a plain substring.
pub const SHARED_SDK_IDS: &[&str] = &[
    "com.crashlytics",
    "com.install4j",
    "io.sentry",
    "com.segment",
    "org.sparkle-project",
    "com.google.SoftwareUpdate",
    "com.google.Keystone",
];

/// What the details pane says about such a group.
pub const SHARED_SDK_NOTE: &str = "shared SDK data other software may use";

/// Ids of device-management, endpoint-security, antivirus and VPN vendors:
/// their services and data look abandoned once a program moves, but only the
/// vendor's own uninstaller removes them safely. Listed, dimmed, never in a
/// bulk mark. Matched whole or before a dot, as the SDK ids are.
pub const PROTECTED_VENDOR_PREFIXES: &[&str] = &[
    // device management
    "com.jamfsoftware",
    "com.jamf",
    "io.kandji",
    "com.kandji",
    "com.mosyle",
    "com.addigy",
    "com.simplemdm",
    "com.microsoft.intune",
    "com.microsoft.cp",
    "com.vmware.airwatch",
    "com.air-watch",
    // endpoint security and antivirus
    "com.crowdstrike",
    "com.sentinelone",
    "com.sophos",
    "com.eset",
    "com.malwarebytes",
    "com.avast",
    "com.avg",
    "com.bitdefender",
    "com.kaspersky",
    "com.symantec",
    "com.broadcom",
    "com.mcafee",
    "com.trendmicro",
    "com.carbonblack",
    "com.vmware.carbonblack",
    "com.cisco.amp",
    "com.paloaltonetworks.cortex",
    "com.trellix",
    "com.cylance",
    "com.webroot",
    "com.f-secure",
    "com.norton",
    "com.intego",
    "com.microsoft.wdav",
    "com.microsoft.dlp",
    // VPN and zero-trust clients
    "com.cisco.anyconnect",
    "com.cisco.secureclient",
    "com.paloaltonetworks.globalprotect",
    "net.pulsesecure",
    "com.fortinet",
    "com.zscaler",
    "com.cloudflare.warp",
    "com.nordvpn",
    "com.expressvpn",
    "com.wireguard",
    "io.tailscale",
    "com.tailscale",
    "net.openvpn",
    "com.openvpn",
    "ch.protonvpn",
    "com.protonvpn",
    "com.privateinternetaccess",
    "com.surfshark",
    "net.mullvad",
    "org.eduvpn",
    "com.checkpoint",
];

/// What the details pane says about such a group.
pub const PROTECTED_VENDOR_NOTE: &str = "remove with the vendor's own uninstaller";

/// Homebrew's service ids: owned by `brew services`, never leftovers.
pub const BREW_SERVICE_PREFIXES: &[&str] = &["sh.brew", "homebrew.mxcl"];

fn has_prefix(id: &str, list: &[&str]) -> bool {
    let id = id.to_ascii_lowercase();
    list.iter().any(|e| {
        let e = e.to_ascii_lowercase();
        id == e || id.strip_prefix(&e).is_some_and(|r| r.starts_with('.'))
    })
}

/// Is this id (or a child of it) a protected vendor's?
pub fn vendor_protected(id: &str) -> bool {
    has_prefix(id, PROTECTED_VENDOR_PREFIXES)
}

/// Is this a Homebrew service id?
pub fn brew_service(id: &str) -> bool {
    has_prefix(id, BREW_SERVICE_PREFIXES)
}

/// Is this id one of [`SHARED_SDK_IDS`] or a child of one? Case-insensitive,
/// anchored at both ends: `com.crashlytics2` is not a match.
pub fn shared_sdk(id: &str) -> bool {
    has_prefix(id, SHARED_SDK_IDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_ids_and_their_children_match() {
        for id in [
            "com.crashlytics",
            "com.crashlytics.data",
            "io.sentry.cocoa",
            "com.Google.keystone",
        ] {
            assert!(shared_sdk(id), "{id}");
        }
    }

    #[test]
    fn protected_vendors_and_brew_services_match_whole_or_before_a_dot() {
        assert!(vendor_protected("com.crowdstrike.falcon"));
        assert!(vendor_protected("COM.JAMF"));
        assert!(!vendor_protected("com.crowdstrikes.x"));
        assert!(!vendor_protected("com.jamfx"));
        assert!(brew_service("homebrew.mxcl.postgresql"));
        assert!(brew_service("sh.brew.thing"));
        assert!(!brew_service("sh.brewer"));
    }

    #[test]
    fn lookalike_id_not_matched() {
        for id in [
            "com.crashlytics2",
            "com.crashlyticsx.data",
            "io.sentryx",
            "com.google",
            "org.sparkle",
        ] {
            assert!(!shared_sdk(id), "{id}");
        }
    }
}
