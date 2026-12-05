//! R.11: the app version is the same in the Cargo workspace, `tauri.conf.json` and
//! `package.json`. The About pane, the File page and the installers each read one of them.

// Test code (rust.md): unwrap is fine.
#![allow(clippy::unwrap_used)]

use std::path::Path;

fn version_in(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    json["version"].as_str().unwrap().to_owned()
}

#[test]
fn workspace_tauri_and_package_versions_agree() {
    let cargo = env!("CARGO_PKG_VERSION");
    assert_eq!(version_in("tauri.conf.json"), cargo, "tauri.conf.json");
    assert_eq!(
        version_in("../package.json"),
        cargo,
        "apps/desktop/package.json"
    );
}

/// The MSI version that `version` needs in `tauri.release.windows.json`, the same rule as in
/// `scripts/check-version.sh`. Windows Installer takes numbers only, so the bundler refuses a
/// pre-release such as `0.2.0-alpha.1` for the MSI, and it compares only the first three fields
/// when it replaces an installed version. A pre-release `X.Y.0-alpha.N` is therefore
/// `X.Y.(1000+N)`, a beta `X.Y.(2000+N)`, a release candidate `X.Y.(3000+N)`. A full release
/// sets no MSI version: the bundler takes `X.Y.Z`.
fn msi_version(version: &semver::Version) -> Option<String> {
    if version.pre.is_empty() {
        return None;
    }
    let (stage, number) = version.pre.as_str().split_once('.').unwrap();
    let stage = match stage {
        "alpha" => 1000,
        "beta" => 2000,
        "rc" => 3000,
        other => panic!("pre-release {other:?} is not alpha, beta or rc"),
    };
    let number: u64 = number.parse().unwrap();
    assert!((1..1000).contains(&number), "{version}");
    assert_eq!(version.patch, 0, "{version}: a pre-release is X.Y.0");
    Some(format!(
        "{}.{}.{}",
        version.major,
        version.minor,
        stage + number
    ))
}

/// A.43: a pre-release version has its numeric MSI version, a full release has none.
#[test]
fn the_msi_version_fits_the_app_version() {
    let v = |text: &str| semver::Version::parse(text).unwrap();
    assert_eq!(msi_version(&v("0.2.0")), None);
    assert_eq!(msi_version(&v("0.2.0-alpha.1")).unwrap(), "0.2.1001");
    assert_eq!(msi_version(&v("0.2.0-alpha.12")).unwrap(), "0.2.1012");
    assert_eq!(msi_version(&v("0.2.0-beta.1")).unwrap(), "0.2.2001");
    assert_eq!(msi_version(&v("1.3.0-rc.2")).unwrap(), "1.3.3002");

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.release.windows.json");
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let configured = json["bundle"]["windows"]["wix"]["version"].as_str();
    assert_eq!(
        configured.map(str::to_owned),
        msi_version(&v(env!("CARGO_PKG_VERSION"))),
        "bundle.windows.wix.version in tauri.release.windows.json"
    );
}
