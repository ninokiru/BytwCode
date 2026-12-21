fn main() {
    // Build identity for the updater: the exact release tag (e.g.
    // v0.0.1-B211226-2-beta) and the UTC build date. CI passes BYTW_BUILD_TAG;
    // local builds fall back to v<semver>-dev so two local builds with the
    // same tag never offer themselves an update.
    let tag = std::env::var("BYTW_BUILD_TAG")
        .ok()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| format!("v{}-dev", std::env::var("CARGO_PKG_VERSION").unwrap_or_default()));
    println!("cargo:rustc-env=BYTW_BUILD_TAG={tag}");
    println!("cargo:rustc-env=BYTW_BUILD_DATE={}", utc_now_rfc3339());
    println!("cargo:rerun-if-env-changed=BYTW_BUILD_TAG");

    tauri_build::build()
}

/// RFC3339 UTC timestamp without a date crate (days-from-epoch → civil date,
/// Howard Hinnant's algorithm).
fn utc_now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let (hh, mm, ss) = (
        secs_of_day / 3600,
        (secs_of_day % 3600) / 60,
        secs_of_day % 60,
    );
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// Converts days since 1970-01-01 to (year, month, day).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}
