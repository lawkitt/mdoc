//! macOS install steps: who may update, staging a release's
//! `.app` out of its disk image, the Developer ID gates, and the quit-time
//! swap. Stage-and-rename with rollback follows gpui-updater; the gates follow
//! OxiMux. Everything here is blocking and runs off the UI thread, except the
//! swap, which runs while mdoc quits.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::Ineligible;
use crate::app::text;

/// The designated requirement every mdoc bundle must satisfy: an Apple-rooted
/// Developer ID Application certificate for this team, and our bundle id.
const REQUIREMENT: &str = concat!(
    "=anchor apple generic",
    " and identifier \"io.github.lawkitt.mdoc\"",
    // Developer ID Application leaf certificate.
    " and certificate leaf[field.1.2.840.113635.100.6.1.13]",
    " and certificate leaf[subject.OU] = \"F33DLM8K53\"",
);

/// The `.app` bundle enclosing `exe`.
pub fn bundle_root(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

/// Whether the running copy at `exe` may replace itself. Runs `codesign` once
/// and probes the parent directory for writes; call off the UI thread.
pub fn eligibility(exe: &Path) -> Result<PathBuf, Ineligible> {
    let bundle = bundle_root(exe).ok_or(Ineligible::NotABundle)?;
    // Gatekeeper runs quarantined apps that were never moved from a read-only
    // randomized mirror; replacing that mirror would change nothing.
    if bundle.to_string_lossy().contains("/AppTranslocation/") {
        return Err(Ineligible::Translocated);
    }
    let parent = bundle.parent().ok_or(Ineligible::NotWritable)?;
    if tempfile::Builder::new()
        .prefix(".mdoc-update-probe")
        .tempfile_in(parent)
        .is_err()
    {
        return Err(if bundle.starts_with("/Volumes") {
            Ineligible::DiskImage
        } else {
            Ineligible::NotWritable
        });
    }
    // Pin updates to the publisher of the running copy: an ad-hoc or foreign
    // signature has no identity worth pinning to.
    codesign_requirement(&bundle, false).map_err(|_| Ineligible::NotSigned)?;
    Ok(bundle)
}

/// Copy `mdoc.app` out of `dmg` to `dest`, replacing anything there.
pub fn stage(dmg: &Path, dest: &Path) -> Result<(), String> {
    let mount = Mount::attach(dmg)?;
    let app = mount.dir.path().join("mdoc.app");
    if !app.is_dir() {
        return Err(text::NO_APP_IN_IMAGE.into());
    }
    remove(dest);
    ditto(&app, dest)
}

/// The gates a bundle must pass before it may replace the installed app:
/// code signature with our team and bundle id, Gatekeeper (the only check
/// that knows about revoked certificates and notarization) and the version
/// the release claims. The feed's tag is a claim; the bundle is the fact.
pub fn verify(app: &Path, version: &str, gatekeeper: bool) -> Result<(), String> {
    codesign_requirement(app, true).map_err(text::not_signed)?;
    if gatekeeper {
        run(Command::new("/usr/sbin/spctl")
            .args(["--assess", "--type", "execute"])
            .arg(app))
        .map_err(text::gatekeeper_rejected)?;
    }
    let found = bundle_version(app)?;
    if found != version {
        return Err(text::wrong_version(&found, version));
    }
    Ok(())
}

/// Replace `installed` with `staged`, which must contain `version`. The copy is
/// made beside the installed bundle so the swap is two renames on one volume,
/// verified again there, and the old bundle is restored on any failure.
pub fn swap(staged: &Path, installed: &Path, version: &str) -> Result<(), String> {
    swap_with(staged, installed, version, true)
}

fn swap_with(
    staged: &Path,
    installed: &Path,
    version: &str,
    gatekeeper: bool,
) -> Result<(), String> {
    let parent = installed.parent().ok_or(text::NO_PARENT_FOLDER)?;
    let name = installed
        .file_name()
        .ok_or(text::NO_NAME)?
        .to_string_lossy();
    let incoming = parent.join(format!(".{name}.update"));
    let backup = parent.join(format!(".{name}.old"));
    // A swap that couldn't roll back left only the backup: restore it rather
    // than delete the last intact copy.
    if backup.exists() && !installed.exists() {
        fs::rename(&backup, installed).map_err(|e| text::not_restored(backup.display(), e))?;
    }
    remove(&incoming);
    remove(&backup);
    if let Err(e) = ditto(staged, &incoming).and_then(|()| verify(&incoming, version, gatekeeper)) {
        remove(&incoming);
        return Err(e);
    }
    if let Err(e) = fs::rename(installed, &backup) {
        remove(&incoming);
        return Err(text::not_moved_aside(e));
    }
    if let Err(e) = fs::rename(&incoming, installed) {
        // Never leave the app missing: the backup goes only once it is back.
        return match fs::rename(&backup, installed) {
            Ok(()) => {
                remove(&incoming);
                Err(text::not_moved_into_place(e))
            }
            Err(restore) => Err(text::not_moved_nor_restored(e, restore, backup.display())),
        };
    }
    remove(&backup);
    Ok(())
}

fn codesign_requirement(app: &Path, deep: bool) -> Result<(), String> {
    let mut command = Command::new("/usr/bin/codesign");
    command.args(["--verify", "--strict"]);
    if deep {
        command.arg("--deep");
    }
    run(command
        .arg(text::requirement_argument(REQUIREMENT))
        .arg(app))
}

fn bundle_version(app: &Path) -> Result<String, String> {
    let output = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(text::NO_READABLE_VERSION.into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn ditto(from: &Path, to: &Path) -> Result<(), String> {
    run(Command::new("/usr/bin/ditto").arg(from).arg(to)).map_err(text::not_copied)
}

fn remove(path: &Path) {
    let _ = fs::remove_dir_all(path);
}

/// Run a tool; its stderr becomes the error.
fn run(command: &mut Command) -> Result<(), String> {
    let output = command.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

/// A read-only disk image mount, detached on drop.
struct Mount {
    dir: tempfile::TempDir,
}

impl Mount {
    fn attach(dmg: &Path) -> Result<Self, String> {
        let dir = tempfile::Builder::new()
            .prefix("mdoc-update-mount")
            .tempdir()
            .map_err(|e| e.to_string())?;
        run(Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(dir.path())
            .arg(dmg))
        .map_err(text::image_not_opened)?;
        Ok(Self { dir })
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(self.dir.path())
            .output();
    }
}
