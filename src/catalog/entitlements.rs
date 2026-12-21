//! The app groups an app declares in its code signature
//! (`com.apple.security.application-groups`), read in process with the
//! Security framework: no subprocess, no password, nothing is run. Used on the
//! Uninstall page only (reading every app's signature costs seconds).
//!
//! The crate has no call for signing information, so one function is declared
//! here by hand. Spike (2026-12-21, five kinds of real app: sandboxed, hardened,
//! ad-hoc, unsigned, damaged, plus a missing path): every one answered or gave
//! a clean error with no crash; the first read of a big app can take about a
//! second while the system warms its cache, later ones about 10 ms.

use std::ffi::c_void;
use std::path::Path;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::url::CFURL;
use security_framework::os::macos::code_signing::{Flags, SecStaticCode};

/// `kSecCSSigningInformation`: the flag that makes the entitlements appear.
const SIGNING_INFORMATION: u32 = 1 << 1;

/// The entitlement that lists an app's groups.
pub const GROUPS_KEY: &str = "com.apple.security.application-groups";

unsafe extern "C" {
    fn SecCodeCopySigningInformation(
        code: *const c_void,
        flags: u32,
        info: *mut CFDictionaryRef,
    ) -> i32;
    static kSecCodeInfoEntitlementsDict: CFStringRef;
}

/// The group names a bundle's signature declares. `None` when the signature
/// cannot be read (unsigned, damaged, missing) or declares no groups: the
/// caller then keeps its name-based rule.
pub fn app_groups(bundle: &Path) -> Option<Vec<String>> {
    let raw = read_groups(bundle)?;
    let groups = clean_groups(raw);
    (!groups.is_empty()).then_some(groups)
}

/// Group names fit to be matched against folder names: plain, not empty,
/// without a path separator or `..`, each once, in the order given.
pub fn clean_groups(raw: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for g in raw {
        let ok = super::apps::plain_component(&g) && !g.contains("..") && g.len() <= 255;
        if ok && !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

/// The one place that talks to the Security framework.
fn read_groups(bundle: &Path) -> Option<Vec<String>> {
    let url = CFURL::from_path(bundle, true)?;
    let code = SecStaticCode::from_path(&url, Flags::NONE).ok()?;
    let mut info: CFDictionaryRef = std::ptr::null();
    // SAFETY: `code` is a live SecStaticCode for the whole call; `info`
    // receives either null or a dictionary we own (create rule), wrapped below.
    let rc = unsafe {
        SecCodeCopySigningInformation(
            code.as_concrete_TypeRef() as *const c_void,
            SIGNING_INFORMATION,
            &mut info,
        )
    };
    if rc != 0 || info.is_null() {
        return None;
    }
    // SAFETY: `info` is a non-null dictionary returned under the create rule.
    let dict: CFDictionary<CFString, CFType> =
        unsafe { CFDictionary::wrap_under_create_rule(info) };
    // SAFETY: a framework constant, valid for the life of the process.
    let key = unsafe { CFString::wrap_under_get_rule(kSecCodeInfoEntitlementsDict) };
    let ents = dict.find(&key)?.downcast::<CFDictionary>()?;
    let groups_key = CFString::new(GROUPS_KEY);
    // Anything but an array of strings is not read (a malformed signature).
    let value = ents.find(groups_key.as_concrete_TypeRef() as *const c_void)?;
    // SAFETY: the dictionary holds live CF objects; the get rule retains it.
    let value = unsafe { CFType::wrap_under_get_rule(*value) };
    let array = value.downcast::<CFArray>()?;
    let mut names = Vec::new();
    for ptr in array.iter() {
        // SAFETY: the array holds live CF objects; the get rule retains each
        // for the time we look at it.
        let item = unsafe { CFType::wrap_under_get_rule(*ptr) };
        if let Some(s) = item.downcast::<CFString>() {
            names.push(s.to_string());
        }
    }
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_groups_drops_what_cannot_be_a_folder_name() {
        let raw = [
            "ABCDE12345.com.foo",
            "group.com.foo",
            "group.com.foo",
            "",
            "a/b",
            "..",
            "x..y",
            ".",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(clean_groups(raw), ["ABCDE12345.com.foo", "group.com.foo"]);
    }

    /// Needs macOS's own Notes app: run with `--ignored` on a real Mac.
    #[test]
    #[ignore = "reads a real app's signature"]
    fn a_real_signed_app_lists_its_groups() {
        let g = app_groups(Path::new("/System/Applications/Notes.app")).expect("signed app");
        assert!(g.iter().any(|n| n == "group.com.apple.notes"), "{g:?}");
    }

    #[test]
    fn a_folder_without_a_signature_gives_none() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(app_groups(d.path()), None, "a plain folder");
        assert_eq!(app_groups(&d.path().join("Missing.app")), None);
        let app = d.path().join("Unsigned.app/Contents/MacOS");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("x"), b"#!/bin/sh\n").unwrap();
        assert_eq!(app_groups(&d.path().join("Unsigned.app")), None);
        let damaged = d.path().join("Damaged.app/Contents");
        std::fs::create_dir_all(&damaged).unwrap();
        std::fs::write(damaged.join("Info.plist"), b"").unwrap();
        assert_eq!(app_groups(&d.path().join("Damaged.app")), None);
    }
}
