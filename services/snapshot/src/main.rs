//! Homelab snapshot: back up and restore the docker volumes that hold the
//! homelab container data (LiteLLM's postgres database, hermes, and friends).
//!
//! This is a host-side CLI. It shells out to `docker`, so Docker must be
//! running and the user must be able to reach the daemon. A snapshot creates a
//! timestamped parent folder `homelab_bk_<UTC timestamp>` containing one
//! `.tar.gz` archive per volume, archives that parent folder into
//! `homelab_bk_<UTC timestamp>.tar.gz` in the destination directory, and
//! removes the temporary folder. Volumes are archived live: if a container is
//! using a volume while it is being snapshotted, the tool warns and continues.
//!
//! ```text
//! homelab-snapshot snapshot [--dest DIR] [VOLUME ...]   take snapshots
//! homelab-snapshot restore [--dest DIR] ARCHIVE VOLUME  restore one snapshot
//! ```

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Tiny helper image used only to mount a volume and run tar inside it.
const TAR_IMAGE: &str = "alpine:3.20";

/// Prefix for the parent folder and bundled archive created by `snapshot`.
const BUNDLE_PREFIX: &str = "homelab_bk_";

/// The volumes snapshotted when none are named on the command line. These are
/// the pinned compose volumes; host bind mounts under `./data/` are files on
/// disk, not volumes, and are out of scope for this tool.
const DEFAULT_VOLUMES: [&str; 4] = [
    "homelab-pgdata",
    "homelab-caddy-data",
    "homelab-hermes-data",
    "homelab-honcho-pgdata",
];

const USAGE: &str = "\
homelab-snapshot: back up and restore the homelab docker volumes.

Usage:
  homelab-snapshot snapshot [--dest DIR] [VOLUME ...]
      Archive each named volume (or all four default homelab volumes) as
      <volume>-<UTC timestamp>.tar.gz inside a parent folder
      DIR/homelab_bk_<UTC timestamp>/, then archive that folder into
      DIR/homelab_bk_<UTC timestamp>.tar.gz and remove the uncompressed folder.
      DIR defaults to $SNAPSHOT_DIR and is created if missing.

  homelab-snapshot restore [--dest DIR] ARCHIVE.tar.gz VOLUME
      Replace the contents of VOLUME with the contents of ARCHIVE. ARCHIVE may
      be either a bundled snapshot (homelab_bk_<UTC timestamp>.tar.gz, from
      which the matching volume archive is extracted) or an individual volume
      archive (<volume>-<UTC timestamp>.tar.gz). The archive is looked up in
      DIR by basename when it is not a path that already exists. Asks for
      confirmation before overwriting anything.

Environment:
  SNAPSHOT_DIR   Default destination folder for snapshots and restores.
";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match run(&args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    };
    std::process::exit(code);
}

fn run(args: &[String]) -> Result<(), String> {
    let mut dest: Option<String> = None;
    let mut assume_yes = false;
    let mut rest: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dest" => {
                let v = args
                    .get(i + 1)
                    .ok_or("--dest needs a folder argument")?
                    .clone();
                dest = Some(v);
                i += 2;
            }
            a if a.starts_with("--dest=") => {
                dest = Some(a["--dest=".len()..].to_string());
                i += 1;
            }
            "--yes" | "-y" => {
                assume_yes = true;
                i += 1;
            }
            "--help" | "-h" => {
                print!("{USAGE}");
                return Ok(());
            }
            a if a.starts_with('-') => return Err(format!("unknown option '{a}'\n\n{USAGE}")),
            _ => {
                rest.push(args[i].clone());
                i += 1;
            }
        }
    }

    match rest.first().map(|s| s.as_str()) {
        Some("snapshot") | Some("restore") => {}
        Some(other) => return Err(format!("unknown command '{other}'\n\n{USAGE}")),
        None => return Err(format!("no command given\n\n{USAGE}")),
    }
    let dir = match dest.or_else(|| env::var("SNAPSHOT_DIR").ok()) {
        Some(d) => expand_dir(&d)?,
        None => {
            return Err(format!(
                "no destination folder given; pass --dest or set SNAPSHOT_DIR\n\n{USAGE}"
            ))
        }
    };

    if rest[0] == "snapshot" {
        let volumes: Vec<String> = if rest.len() > 1 {
            rest[1..].to_vec()
        } else {
            DEFAULT_VOLUMES.iter().map(|s| s.to_string()).collect()
        };
        for v in &volumes {
            validate_name(v, "volume name")?;
        }
        snapshot_all(&dir, &volumes)
    } else {
        if rest.len() < 3 {
            return Err(format!("restore needs an archive and a volume name\n\n{USAGE}"));
        }
        validate_name(&rest[2], "volume name")?;
        restore(&dir, &rest[1], &rest[2], assume_yes)
    }
}

/// Resolve the destination folder to an absolute path, creating it if needed.
fn expand_dir(d: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(d);
    if !p.exists() {
        fs::create_dir_all(&p)
            .map_err(|e| format!("cannot create destination folder {}: {e}", p.display()))?;
    }
    if !p.is_dir() {
        return Err(format!("destination {} is not a directory", p.display()));
    }
    p.canonicalize()
        .map_err(|e| format!("cannot resolve {}: {e}", p.display()))
}

fn validate_name(name: &str, what: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
    {
        return Err(format!("invalid {what} '{name}'"));
    }
    Ok(())
}

fn docker(args: &[&str]) -> Result<String, String> {
    let out = Command::new("docker")
        .args(args)
        .output()
        .map_err(|e| format!("failed to run docker (is Docker installed and running?): {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "docker {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn volume_exists(volume: &str) -> bool {
    docker(&["volume", "inspect", volume]).is_ok()
}

/// Containers currently mounting the volume. A non-empty result means the
/// snapshot will be taken live, which is allowed but can capture a
/// mid-write state.
fn containers_using(volume: &str) -> Vec<String> {
    docker(&[
        "ps",
        "--filter",
        &format!("volume={volume}"),
        "--format",
        "{{.Names}}",
    ])
    .unwrap_or_default()
    .lines()
    .filter(|l| !l.trim().is_empty())
    .map(|l| l.trim().to_string())
    .collect()
}

fn utc_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, mo, d) = civil_from_days((secs / 86400) as i64);
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}")
}

/// Days since 1970-01-01 to a (year, month, day) tuple (Howard Hinnant's
/// civil_from_days algorithm; avoids pulling in a date crate).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (y + i64::from(m <= 2), m, d)
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

fn bundle_dir_name(stamp: &str) -> String {
    format!("{BUNDLE_PREFIX}{stamp}")
}

fn is_utc_stamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 15
        && b[8] == b'-'
        && b[..8].iter().all(|c| c.is_ascii_digit())
        && b[9..].iter().all(|c| c.is_ascii_digit())
}

fn tar_is_bsdtar() -> bool {
    Command::new("tar")
        .arg("--version")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("bsdtar"))
        .unwrap_or(false)
}

/// Archive `dest_dir/<folder_name>` into `dest_dir/<folder_name>.tar.gz`.
fn bundle_dir(dest_dir: &Path, folder_name: &str) -> Result<PathBuf, String> {
    let bundle_path = dest_dir.join(format!("{folder_name}.tar.gz"));
    let mut cmd = Command::new("tar");
    // Suppress macOS AppleDouble (`._*`) and extended attribute PAX headers so
    // the bundle extracts cleanly on Linux / BusyBox tar without warnings.
    cmd.env("COPYFILE_DISABLE", "1");
    if tar_is_bsdtar() {
        cmd.arg("--no-xattrs");
        if cfg!(target_os = "macos") {
            cmd.arg("--no-mac-metadata");
        }
    }
    let out = cmd
        .arg("-czf")
        .arg(&bundle_path)
        .arg("-C")
        .arg(dest_dir)
        .arg(folder_name)
        .output()
        .map_err(|e| format!("failed to run tar: {e}"))?;
    if !out.status.success() {
        let _ = fs::remove_file(&bundle_path);
        return Err(format!(
            "failed to archive {folder_name}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(bundle_path)
}

fn list_archive_entries(archive_path: &Path) -> Result<Vec<String>, String> {
    let out = Command::new("tar")
        .arg("-tzf")
        .arg(archive_path)
        .output()
        .map_err(|e| format!("failed to run tar: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "failed to inspect archive {}: {}",
            archive_path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.to_string())
        .collect())
}

#[derive(Debug, PartialEq, Eq)]
enum ArchiveKind {
    SingleVolume,
    Bundle(Vec<(String, String)>),
}

#[derive(Debug, PartialEq, Eq)]
enum RestoreSource {
    SingleVolume,
    BundleMember(String),
}

fn volume_name_from_member_file(file: &str) -> Option<&str> {
    let stem = file.strip_suffix(".tar.gz")?;
    if stem.is_empty() {
        return None;
    }
    if stem.len() > 16 {
        let sep_idx = stem.len() - 16;
        if stem.as_bytes()[sep_idx] == b'-' && is_utc_stamp(&stem[sep_idx + 1..]) {
            return Some(&stem[..sep_idx]);
        }
    }
    Some(stem)
}

fn classify_archive(entries: &[String]) -> ArchiveKind {
    let mut root: Option<&str> = None;
    let mut members: Vec<(String, String)> = Vec::new();

    for raw in entries {
        let trimmed = raw.strip_prefix("./").unwrap_or(raw.as_str());
        if trimmed.is_empty() || trimmed == "." {
            continue;
        }
        let is_dir = trimmed.ends_with('/');
        let clean = trimmed.trim_end_matches('/');
        if clean.is_empty() {
            continue;
        }
        match clean.split_once('/') {
            None => {
                if !clean.starts_with(BUNDLE_PREFIX) {
                    return ArchiveKind::SingleVolume;
                }
                match root {
                    None => root = Some(clean),
                    Some(r) if r == clean => {}
                    Some(_) => return ArchiveKind::SingleVolume,
                }
            }
            Some((dir, rest)) => {
                if is_dir || rest.contains('/') || !dir.starts_with(BUNDLE_PREFIX) {
                    return ArchiveKind::SingleVolume;
                }
                match root {
                    None => root = Some(dir),
                    Some(r) if r == dir => {}
                    Some(_) => return ArchiveKind::SingleVolume,
                }
                let Some(vol) = volume_name_from_member_file(rest) else {
                    return ArchiveKind::SingleVolume;
                };
                members.push((vol.to_string(), raw.clone()));
            }
        }
    }

    if members.is_empty() {
        ArchiveKind::SingleVolume
    } else {
        ArchiveKind::Bundle(members)
    }
}

fn select_restore_source(
    entries: &[String],
    archive_path: &Path,
    volume: &str,
) -> Result<RestoreSource, String> {
    match classify_archive(entries) {
        ArchiveKind::SingleVolume => Ok(RestoreSource::SingleVolume),
        ArchiveKind::Bundle(members) => {
            let mut matches: Vec<String> = members
                .iter()
                .filter(|(v, _)| v == volume)
                .map(|(_, path)| path.clone())
                .collect();
            match matches.len() {
                1 => Ok(RestoreSource::BundleMember(matches.remove(0))),
                0 => {
                    let mut available: Vec<&str> =
                        members.iter().map(|(v, _)| v.as_str()).collect();
                    available.sort_unstable();
                    Err(format!(
                        "volume '{volume}' not found in bundle {} (available: {})",
                        archive_path.display(),
                        available.join(", ")
                    ))
                }
                _ => Err(format!(
                    "multiple archives for volume '{volume}' found in bundle {}",
                    archive_path.display()
                )),
            }
        }
    }
}

fn resolve_restore_source(archive_path: &Path, volume: &str) -> Result<RestoreSource, String> {
    let entries = list_archive_entries(archive_path)?;
    select_restore_source(&entries, archive_path, volume)
}

fn snapshot_all(dir: &Path, volumes: &[String]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
    let stamp = utc_stamp();
    let bundle_name = bundle_dir_name(&stamp);
    let staging_dir = dir.join(&bundle_name);
    fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("cannot create staging folder {}: {e}", staging_dir.display()))?;

    let mut succeeded = 0;
    let mut failures = 0;

    for volume in volumes {
        if !volume_exists(volume) {
            eprintln!("skip {volume}: no such volume");
            failures += 1;
            continue;
        }
        let users = containers_using(volume);
        if !users.is_empty() {
            println!(
                "warning: {volume} is in use by {}; the snapshot is taken live and may \
                 capture a mid-write state",
                users.join(", ")
            );
        }
        let file = format!("{volume}-{stamp}.tar.gz");
        let out = staging_dir.join(&file);
        println!("snapshotting {volume} -> {}", out.display());
        // The staging folder is mounted read-write and the volume read-only, so
        // each volume archive lands inside the timestamped parent folder without
        // the container being able to touch the volume data.
        let r = Command::new("docker")
            .args([
                "run",
                "--rm",
                "-v",
                &format!("{volume}:/data:ro"),
                "-v",
                &format!("{}:/dest", staging_dir.display()),
                TAR_IMAGE,
                "tar",
                "czf",
                &format!("/dest/{file}"),
                "-C",
                "/data",
                ".",
            ])
            .status();
        match r {
            Ok(st) if st.success() => {
                let size = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
                println!("  done ({})", human_size(size));
                succeeded += 1;
            }
            _ => {
                eprintln!("  FAILED to snapshot {volume}");
                let _ = fs::remove_file(&out);
                failures += 1;
            }
        }
    }

    if succeeded == 0 {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(format!("{failures} of {} volume(s) failed", volumes.len()));
    }

    let bundle_out = dir.join(format!("{bundle_name}.tar.gz"));
    println!("bundling {} -> {}", staging_dir.display(), bundle_out.display());
    let bundle_path = bundle_dir(dir, &bundle_name).map_err(|e| {
        format!(
            "{e} (unbundled snapshots kept in {})",
            staging_dir.display()
        )
    })?;
    let size = fs::metadata(&bundle_path).map(|m| m.len()).unwrap_or(0);
    if let Err(e) = fs::remove_dir_all(&staging_dir) {
        eprintln!(
            "warning: created {} ({}) but could not remove temporary folder {}: {e}",
            bundle_path.display(),
            human_size(size),
            staging_dir.display()
        );
    } else {
        println!("  done ({})", human_size(size));
    }

    if failures > 0 {
        Err(format!("{failures} of {} volume(s) failed", volumes.len()))
    } else {
        Ok(())
    }
}

fn restore(dir: &Path, archive: &str, volume: &str, assume_yes: bool) -> Result<(), String> {
    // Accept an absolute path, a relative path, or just the archive filename
    // inside the destination folder.
    let archive_path = {
        let direct = PathBuf::from(archive);
        if direct.exists() {
            direct.canonicalize().map_err(|e| e.to_string())?
        } else {
            let candidate = dir.join(archive);
            if candidate.exists() {
                candidate.canonicalize().map_err(|e| e.to_string())?
            } else {
                return Err(format!("archive not found: {archive} (looked in {})", dir.display()));
            }
        }
    };
    if !archive_path.is_file() {
        return Err(format!("{} is not a file", archive_path.display()));
    }

    if !volume_exists(volume) {
        return Err(format!("no such docker volume: {volume}"));
    }

    let source = resolve_restore_source(&archive_path, volume)?;

    if !assume_yes {
        match &source {
            RestoreSource::SingleVolume => print!(
                "This will ERASE the current contents of volume '{volume}' and replace them \
                 with '{}'. Continue? [y/N] ",
                archive_path.display()
            ),
            RestoreSource::BundleMember(member) => print!(
                "This will ERASE the current contents of volume '{volume}' and replace them \
                 with '{member}' from '{}'. Continue? [y/N] ",
                archive_path.display()
            ),
        }
        io::stdout().flush().ok();
        let mut answer = String::new();
        io::stdin()
            .read_line(&mut answer)
            .map_err(|e| format!("cannot read confirmation: {e}"))?;
        let a = answer.trim().to_ascii_lowercase();
        if a != "y" && a != "yes" {
            println!("aborted; nothing was changed");
            return Ok(());
        }
    }

    let users = containers_using(volume);
    if !users.is_empty() {
        println!(
            "warning: {volume} is in use by {}; restoring under a running container may \
             corrupt it. Consider stopping those services first (docker compose stop).",
            users.join(", ")
        );
    }

    let parent = archive_path
        .parent()
        .ok_or("archive has no parent directory")?;
    let name = archive_path
        .file_name()
        .ok_or("archive has no file name")?
        .to_string_lossy()
        .into_owned();

    match &source {
        RestoreSource::SingleVolume => println!("restoring {volume} from {name}"),
        RestoreSource::BundleMember(member) => println!("restoring {volume} from {name} ({member})"),
    }
    // Empty the volume first so deleted-since-snapshot files do not linger,
    // then untar on top. lost+found is kept because docker creates it and
    // some tools expect it.
    let wipe = Command::new("docker")
        .args([
            "run",
            "--rm",
            "-v",
            &format!("{volume}:/data"),
            TAR_IMAGE,
            "sh",
            "-c",
            "find /data -mindepth 1 -maxdepth 1 ! -name lost+found -exec rm -rf {} +",
        ])
        .status()
        .map_err(|e| format!("failed to run docker: {e}"))?;
    if !wipe.success() {
        return Err(format!("failed to empty volume {volume}"));
    }

    let st = match &source {
        RestoreSource::SingleVolume => Command::new("docker")
            .args([
                "run",
                "--rm",
                "-v",
                &format!("{volume}:/data"),
                "-v",
                &format!("{}:/src:ro", parent.display()),
                TAR_IMAGE,
                "tar",
                "xzf",
                &format!("/src/{name}"),
                "-C",
                "/data",
            ])
            .status(),
        RestoreSource::BundleMember(member) => Command::new("docker")
            .args([
                "run",
                "--rm",
                "-v",
                &format!("{volume}:/data"),
                "-v",
                &format!("{}:/src:ro", parent.display()),
                TAR_IMAGE,
                "sh",
                "-o",
                "pipefail",
                "-c",
                "tar -xzO -f \"$1\" \"$2\" | tar -xz -f - -C /data",
                "_",
                &format!("/src/{name}"),
                member,
            ])
            .status(),
    }
    .map_err(|e| format!("failed to run docker: {e}"))?;
    if !st.success() {
        return Err(format!("failed to extract archive into {volume}"));
    }

    println!("restored {volume}. Restart the services that use it (docker compose up -d) so they pick the data back up.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        // 2024-01-01 and the leap day that follows it.
        assert_eq!(civil_from_days(19723), (2024, 1, 1));
        assert_eq!(civil_from_days(19782), (2024, 2, 29));
        // 2026-12-07 (today's date at time of writing).
        assert_eq!(civil_from_days(20794), (2026, 12, 7));
    }

    #[test]
    fn stamp_shape() {
        let s = utc_stamp();
        assert_eq!(s.len(), 15, "expected YYYYMMDD-HHMMSS, got {s}");
        assert_eq!(s.as_bytes()[8], b'-');
    }

    #[test]
    fn sizes_read_ok() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(2048), "2.0 KiB");
        assert_eq!(human_size(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }

    #[test]
    fn names_are_validated() {
        assert!(validate_name("homelab-pgdata", "volume name").is_ok());
        assert!(validate_name("bad name", "volume name").is_err());
        assert!(validate_name("", "volume name").is_err());
        assert!(validate_name("a;b", "volume name").is_err());
    }

    #[test]
    fn run_rejects_missing_dest() {
        // Make sure the error names the fix rather than panicking.
        let saved = env::var("SNAPSHOT_DIR").ok();
        env::remove_var("SNAPSHOT_DIR");
        let args: Vec<String> = ["snapshot"].iter().map(|s| s.to_string()).collect();
        let err = run(&args).unwrap_err();
        assert!(err.contains("SNAPSHOT_DIR"), "unhelpful error: {err}");
        if let Some(v) = saved {
            env::set_var("SNAPSHOT_DIR", v);
        }
    }

    #[test]
    fn run_rejects_unknown_command() {
        let args: Vec<String> = ["frobnicate"].iter().map(|s| s.to_string()).collect();
        let err = run(&args).unwrap_err();
        assert!(err.contains("unknown command"));
    }

    #[test]
    fn bundle_naming_and_stamp_validation() {
        assert_eq!(
            bundle_dir_name("20261214-082500"),
            "homelab_bk_20261214-082500"
        );
        assert!(is_utc_stamp("20261214-082500"));
        assert!(!is_utc_stamp("20261214_082500"));
        assert!(!is_utc_stamp("20261214-08250"));
        assert!(!is_utc_stamp("2026121a-082500"));
    }

    #[test]
    fn classify_bundle_vs_single_volume() {
        let bundle_entries: Vec<String> = [
            "homelab_bk_20261214-082500/",
            "homelab_bk_20261214-082500/homelab-pgdata-20261214-082500.tar.gz",
            "homelab_bk_20261214-082500/homelab-pgdata-extra-20261214-082500.tar.gz",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();

        assert_eq!(
            classify_archive(&bundle_entries),
            ArchiveKind::Bundle(vec![
                (
                    "homelab-pgdata".to_string(),
                    "homelab_bk_20261214-082500/homelab-pgdata-20261214-082500.tar.gz".to_string()
                ),
                (
                    "homelab-pgdata-extra".to_string(),
                    "homelab_bk_20261214-082500/homelab-pgdata-extra-20261214-082500.tar.gz"
                        .to_string()
                ),
            ])
        );

        let dotted_bundle: Vec<String> = [
            "./",
            "./homelab_bk_20261214-082500/",
            "./homelab_bk_20261214-082500/homelab-hermes-data-20261214-082500.tar.gz",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            classify_archive(&dotted_bundle),
            ArchiveKind::Bundle(vec![(
                "homelab-hermes-data".to_string(),
                "./homelab_bk_20261214-082500/homelab-hermes-data-20261214-082500.tar.gz"
                    .to_string()
            )])
        );

        let single_entries: Vec<String> = ["./", "./PG_VERSION", "./base/1/1259"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(classify_archive(&single_entries), ArchiveKind::SingleVolume);

        // A volume archive that happens to contain a homelab_bk_ dir plus other
        // files must not be misclassified as a bundle.
        let mixed_entries: Vec<String> = [
            "./homelab_bk_old/",
            "./homelab_bk_old/homelab-pgdata-20261214-082500.tar.gz",
            "./config.yaml",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(classify_archive(&mixed_entries), ArchiveKind::SingleVolume);

        assert_eq!(classify_archive(&[]), ArchiveKind::SingleVolume);
    }

    #[test]
    fn select_restore_source_handles_found_and_missing_volumes() {
        let entries: Vec<String> = [
            "homelab_bk_20261214-082500/",
            "homelab_bk_20261214-082500/homelab-pgdata-20261214-082500.tar.gz",
            "homelab_bk_20261214-082500/homelab-pgdata-extra-20261214-082500.tar.gz",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let path = Path::new("/tmp/homelab_bk_20261214-082500.tar.gz");

        assert_eq!(
            select_restore_source(&entries, path, "homelab-pgdata").unwrap(),
            RestoreSource::BundleMember(
                "homelab_bk_20261214-082500/homelab-pgdata-20261214-082500.tar.gz".to_string()
            )
        );
        assert_eq!(
            select_restore_source(&entries, path, "homelab-pgdata-extra").unwrap(),
            RestoreSource::BundleMember(
                "homelab_bk_20261214-082500/homelab-pgdata-extra-20261214-082500.tar.gz".to_string()
            )
        );

        let err = select_restore_source(&entries, path, "homelab-caddy-data").unwrap_err();
        assert!(err.contains("homelab-caddy-data"), "unexpected error: {err}");
        assert!(err.contains("homelab-pgdata"), "missing available list: {err}");
        assert!(
            err.contains("homelab-pgdata-extra"),
            "missing available list: {err}"
        );
    }

    #[test]
    fn bundle_roundtrip_and_streaming_extract() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!(
            "homelab-snapshot-test-{}-{uniq}",
            std::process::id()
        ));
        let dest = root.join("dest");
        let stamp = "20261214-082500";
        let folder_name = bundle_dir_name(stamp);
        let staging = dest.join(&folder_name);
        let vol_a_src = root.join("vol_a");
        let vol_b_src = root.join("vol_b");
        let vol_restore_dst = root.join("vol_restored");

        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&vol_a_src).unwrap();
        fs::create_dir_all(&vol_b_src).unwrap();
        fs::create_dir_all(&vol_restore_dst).unwrap();

        fs::write(vol_a_src.join("PG_VERSION"), "16\n").unwrap();
        fs::write(vol_b_src.join("config.yaml"), "ok: true\n").unwrap();

        let inner_a = staging.join(format!("homelab-pgdata-{stamp}.tar.gz"));
        let inner_b = staging.join(format!("homelab-hermes-data-{stamp}.tar.gz"));
        for (src, out) in [(&vol_a_src, &inner_a), (&vol_b_src, &inner_b)] {
            let st = Command::new("tar")
                .arg("-czf")
                .arg(out)
                .arg("-C")
                .arg(src)
                .arg(".")
                .status()
                .unwrap();
            assert!(st.success());
        }

        // Single volume archive is detected as SingleVolume.
        assert_eq!(
            resolve_restore_source(&inner_a, "homelab-pgdata").unwrap(),
            RestoreSource::SingleVolume
        );

        // Bundle the parent folder and remove the staging directory.
        let bundle_path = bundle_dir(&dest, &folder_name).unwrap();
        fs::remove_dir_all(&staging).unwrap();

        assert!(bundle_path.is_file());
        assert!(!staging.exists());
        assert_eq!(
            bundle_path.file_name().unwrap().to_string_lossy(),
            format!("homelab_bk_{stamp}.tar.gz")
        );

        let member = match resolve_restore_source(&bundle_path, "homelab-pgdata").unwrap() {
            RestoreSource::BundleMember(m) => m,
            other => panic!("expected BundleMember, got {other:?}"),
        };
        assert_eq!(
            member,
            format!("homelab_bk_{stamp}/homelab-pgdata-{stamp}.tar.gz")
        );

        // Verify the streaming extraction pipeline used by restore.
        let st = Command::new("sh")
            .args([
                "-o",
                "pipefail",
                "-c",
                "tar -xzO -f \"$1\" \"$2\" | tar -xz -f - -C \"$3\"",
                "_",
            ])
            .arg(&bundle_path)
            .arg(&member)
            .arg(&vol_restore_dst)
            .status()
            .unwrap();
        assert!(st.success());
        assert_eq!(
            fs::read_to_string(vol_restore_dst.join("PG_VERSION")).unwrap(),
            "16\n"
        );

        let _ = fs::remove_dir_all(&root);
    }
}