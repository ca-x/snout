//! Verified application updates for portable desktop distributions, never system packages.

use crate::i18n::message;
use anyhow::{bail, ensure, Context, Result};
use nsh_updater::{Available, Download};
use snout::i18n::Lang;
use snout::types::{CancelSignal, Config};
use snout::updater::{UpdateComponent, UpdateEvent, UpdatePhase};
use std::fs;
use std::future::Future;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const APP_ID: &str = "io.github.snout.desktop";
const REPOSITORY: &str = "ca-x/snout";
const MANAGED: &str = "package-managed";
const MAX_MANIFEST: u64 = 1024 * 1024;
const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;
const STAGING_PREFIX: &str = ".snout-update-";
const STAGING_MARKER: &str = ".snout-update-staging";
const STAGING_MARKER_CONTENT: &[u8] = b"snout-desktop\n";
static RESTART: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateBlock {
    Preview,
    Managed,
    PortableRequired,
    ReadOnly,
}

impl UpdateBlock {
    pub fn key(self) -> &'static str {
        match self {
            Self::Preview => "update.preview",
            Self::Managed => "update.managed",
            Self::PortableRequired => "update.portable",
            Self::ReadOnly => "update.readonly",
        }
    }
}

impl std::fmt::Display for UpdateBlock {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.key())
    }
}

impl std::error::Error for UpdateBlock {}

/// Observable update state, separate from input-method data updates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Why checks and installation are disabled for this distribution.
    pub disabled: Option<UpdateBlock>,
    /// Whether a check completed successfully.
    pub checked: bool,
    /// A newer release offered by the official manifest.
    pub available: Option<Available>,
    /// The installed release needs a normal window close and process restart.
    pub installed: bool,
}

#[derive(Clone)]
pub(crate) struct Updater {
    pub state: State,
    executable: Option<PathBuf>,
}

/// Paths a portable package owns in its installation root.
///
/// An update replaces only these paths; other files and directories that share
/// the installation root are never moved, overwritten, or deleted.
struct Owned {
    /// Directories replaced as whole subtrees, relative to the root.
    subtrees: &'static [&'static str],
    /// Regular files replaced individually, relative to the root.
    files: &'static [&'static str],
}

const OWNED: Owned = if cfg!(target_os = "windows") {
    Owned {
        subtrees: &["nsh"],
        files: &["snout-desktop.exe"],
    }
} else if cfg!(target_os = "macos") {
    // The `.app` bundle is the installation unit and is replaced as a whole.
    Owned {
        subtrees: &[],
        files: &[],
    }
} else {
    Owned {
        subtrees: &["nsh"],
        files: &[
            "bin/snout-desktop",
            "share/applications/io.github.snout.desktop.desktop",
            "share/icons/hicolor/256x256/apps/io.github.snout.desktop.png",
            "share/icons/hicolor/512x512/apps/io.github.snout.desktop.png",
        ],
    }
};

fn check_manifest(config: &nsh_updater::Config, bytes: &[u8]) -> Result<Option<Available>> {
    let manifest: nsh_updater::Manifest = serde_json::from_slice(bytes)?;
    ensure!(manifest.id == APP_ID, "Unexpected desktop application ID");
    Ok(config.check(bytes, None, &nsh_updater::platform())?)
}

fn update_config() -> nsh_updater::Config {
    let mut config = nsh_updater::Config::default();
    config.id = APP_ID.into();
    config.version = env!("CARGO_PKG_VERSION").into();
    config.github = Some(REPOSITORY.into());
    config
}

fn protected_path(path: &Path) -> bool {
    [
        "/usr",
        "/bin",
        "/sbin",
        "/opt",
        "/nix",
        "/snap",
        "/app",
        "/var/lib",
        "/home/linuxbrew",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix))
        || path.components().any(|part| {
            matches!(
                part.as_os_str().to_str(),
                Some("Cellar" | "Caskroom" | "scoop" | "WindowsApps" | "chocolatey")
            )
        })
}

fn package_executable() -> &'static str {
    if cfg!(target_os = "macos") {
        "Contents/MacOS/snout-desktop"
    } else if cfg!(windows) {
        "snout-desktop.exe"
    } else {
        "bin/snout-desktop"
    }
}

fn package_resources() -> &'static str {
    if cfg!(target_os = "macos") {
        "Contents/Resources/nsh"
    } else {
        "nsh"
    }
}

fn portable_root(executable: &Path) -> Result<PathBuf> {
    ensure!(!protected_path(executable), UpdateBlock::Managed);
    let parent = executable.parent().context("executable has no parent")?;
    let root = if cfg!(target_os = "macos") {
        parent
            .parent()
            .and_then(Path::parent)
            .context("invalid app bundle")?
    } else if cfg!(target_os = "linux") {
        parent.parent().context("invalid portable directory")?
    } else {
        parent
    };
    if cfg!(target_os = "macos") {
        ensure!(
            root.extension().is_some_and(|extension| extension == "app"),
            UpdateBlock::PortableRequired
        );
    }
    ensure!(
        !root.join(MANAGED).exists() && !parent.join(MANAGED).exists(),
        UpdateBlock::Managed
    );
    ensure!(
        !root.join("share/snout-desktop").join(MANAGED).exists(),
        UpdateBlock::Managed
    );
    let resources = root.join(package_resources());
    ensure!(!resources.join(MANAGED).exists(), UpdateBlock::Managed);
    let metadata: serde_json::Value = serde_json::from_slice(
        &fs::read(resources.join("app.json")).context(UpdateBlock::PortableRequired)?,
    )?;
    ensure!(metadata["id"] == APP_ID, "Not a snout portable package");
    ensure!(
        root.join(package_executable()) == executable,
        "Unexpected portable executable layout"
    );
    Ok(root.to_owned())
}

fn writable(root: &Path) -> bool {
    let parent = root.parent().unwrap_or(root);
    let Ok(_parent_probe) = tempfile::Builder::new()
        .prefix(".snout-write-probe-")
        .tempfile_in(parent)
    else {
        return false;
    };
    tempfile::Builder::new()
        .prefix(".snout-write-probe-")
        .tempfile_in(root)
        .is_ok()
}

fn installation_root(executable: &Path) -> Result<PathBuf> {
    let root = portable_root(executable)?;
    ensure!(writable(&root), UpdateBlock::ReadOnly);
    Ok(root)
}

/// Whether `path` lists only components that stay inside its base directory.
fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

/// Whether a package entry is a path the updater is allowed to replace.
fn path_is_owned(relative: &Path, directory: bool) -> bool {
    if cfg!(target_os = "macos") {
        return relative.starts_with(Path::new("Contents"));
    }
    for subtree in OWNED.subtrees {
        if relative.starts_with(Path::new(subtree)) {
            return true;
        }
    }
    for file in OWNED.files {
        let owned = Path::new(file);
        if directory {
            if owned.starts_with(relative) && owned != relative {
                return true;
            }
        } else if owned == relative {
            return true;
        }
    }
    false
}

/// Returns the single top-level directory an archive unpacked into `directory`.
fn single_entry(directory: &Path) -> Result<PathBuf> {
    let mut entries = fs::read_dir(directory).context("read staging directory")?;
    let Some(entry) = entries
        .next()
        .transpose()
        .context("read staging directory")?
    else {
        bail!("update archive is empty");
    };
    ensure!(
        entries.next().transpose()?.is_none(),
        "update archive must contain one top-level directory"
    );
    let path = entry.path();
    let metadata = fs::symlink_metadata(&path)?;
    ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "update archive must contain one top-level directory"
    );
    Ok(path)
}

fn is_tar(file: &mut fs::File) -> Result<bool> {
    use std::io::{Read, Seek};
    let mut header = [0u8; 512];
    let read = file.read(&mut header)?;
    file.rewind()?;
    Ok(read == header.len() && &header[257..262] == b"ustar")
}

fn unpack_tar<R: std::io::Read>(tar: &mut tar::Archive<R>, into: &Path) -> Result<()> {
    let mut entries = 0_usize;
    for entry in tar.entries().context("read update archive")? {
        let mut entry = entry.context("read update archive entry")?;
        let path = entry.path().context("read archive path")?.into_owned();
        ensure!(
            safe_relative(&path),
            "archive entry escapes the staging directory: {}",
            path.display()
        );
        let kind = entry.header().entry_type();
        ensure!(
            kind.is_file() || kind.is_dir(),
            "archive entry is not a regular file or directory: {}",
            path.display()
        );
        ensure!(
            entry
                .unpack_in(into)
                .context("unpack update archive entry")?,
            "archive entry escapes the staging directory: {}",
            path.display()
        );
        entries += 1;
    }
    ensure!(entries > 0, "update archive is empty");
    Ok(())
}

fn unpack_zip(file: fs::File, into: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(file).context("invalid update archive")?;
    ensure!(!archive.is_empty(), "update archive is empty");
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .context("read update archive entry")?;
        let Some(path) = entry.enclosed_name() else {
            bail!("archive entry escapes the staging directory");
        };
        ensure!(
            safe_relative(&path),
            "archive entry escapes the staging directory: {}",
            path.display()
        );
        #[cfg(unix)]
        {
            if entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
            {
                bail!("archive entry is a symbolic link: {}", path.display());
            }
        }
    }
    archive.extract(into).context("unpack update archive")?;
    Ok(())
}

/// Unpacks a `.tar.gz`, `.tar`, or `.zip` update and returns its single top directory.
fn unpack(archive: &Path, into: &Path) -> Result<PathBuf> {
    let mut file = fs::File::open(archive).context("open update archive")?;
    let mut magic = [0u8; 2];
    std::io::Read::read_exact(&mut file, &mut magic)?;
    std::io::Seek::rewind(&mut file)?;
    match &magic {
        [0x1f, 0x8b] => {
            let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
            tar.set_preserve_permissions(true);
            unpack_tar(&mut tar, into)?;
        }
        _ if is_tar(&mut file)? => {
            let mut tar = tar::Archive::new(file);
            tar.set_preserve_permissions(true);
            unpack_tar(&mut tar, into)?;
        }
        b"PK" => unpack_zip(file, into)?,
        _ => bail!("unsupported update archive format"),
    }
    single_entry(into)
}

fn validate_tree(package: &Path) -> Result<()> {
    let mut pending = vec![package.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).context("read update archive tree")? {
            let entry = entry.context("read update archive tree")?;
            let path = entry.path();
            let relative = path
                .strip_prefix(package)
                .context("archive path escaped its package")?;
            let metadata = fs::symlink_metadata(&path)?;
            ensure!(
                !metadata.file_type().is_symlink(),
                "update contains a symbolic link: {}",
                relative.display()
            );
            let is_dir = metadata.is_dir();
            ensure!(
                is_dir || metadata.is_file(),
                "update contains an unsupported entry: {}",
                relative.display()
            );
            ensure!(
                path_is_owned(relative, is_dir),
                "update contains a path snout does not own: {}",
                relative.display()
            );
            if is_dir {
                pending.push(path);
            }
        }
    }
    Ok(())
}

fn check_package(package: &Path, version: &str) -> Result<()> {
    if cfg!(target_os = "macos") {
        ensure!(
            package
                .extension()
                .is_some_and(|extension| extension == "app"),
            "update is not a macOS app bundle"
        );
        ensure!(
            package.join("Contents/Info.plist").is_file(),
            "update has no Info.plist"
        );
    }
    let metadata: serde_json::Value = serde_json::from_slice(
        &fs::read(package.join(package_resources()).join("app.json"))
            .context("update has no portable metadata")?,
    )
    .context("invalid portable metadata")?;
    ensure!(
        metadata["id"] == APP_ID,
        "update is not a snout desktop package"
    );
    ensure!(
        metadata["version"] == version,
        "update version does not match the manifest"
    );
    let executable = package.join(package_executable());
    let executable_metadata =
        fs::symlink_metadata(&executable).context("update has no executable")?;
    ensure!(
        executable_metadata.is_file() && !executable_metadata.file_type().is_symlink(),
        "update executable is not a regular file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        ensure!(
            executable_metadata.permissions().mode() & 0o111 != 0,
            "update executable is not executable"
        );
    }
    validate_tree(package)
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            fs::remove_dir_all(path)
        }
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn ensure_no_symlink_ancestors(root: &Path, relative: &Path) -> Result<()> {
    let mut path = root.to_owned();
    for component in relative.components() {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                bail!(
                    "refusing to replace through a symbolic link: {}",
                    path.display()
                )
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Replaces the files and subtrees listed in [`OWNED`], rolling back on failure.
fn replace_owned(root: &Path, package: &Path, backup: &Path) -> Result<()> {
    let mut entries: Vec<PathBuf> = OWNED
        .subtrees
        .iter()
        .chain(OWNED.files.iter())
        .map(PathBuf::from)
        .collect();
    entries.sort();
    replace_paths(root, package, backup, &entries)
}

fn replace_paths(root: &Path, package: &Path, backup: &Path, entries: &[PathBuf]) -> Result<()> {
    let mut applied: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let result = (|| -> Result<()> {
        for (index, relative) in entries.iter().enumerate() {
            ensure_no_symlink_ancestors(root, relative)?;
            let source = package.join(relative);
            let destination = root.join(relative);
            let old_exists = destination.symlink_metadata().is_ok();
            let new_exists = source.symlink_metadata().is_ok();
            if !old_exists && !new_exists {
                continue;
            }
            let saved = if old_exists {
                let saved = backup.join(index.to_string());
                fs::rename(&destination, &saved)
                    .with_context(|| format!("move aside {}", relative.display()))?;
                Some(saved)
            } else {
                None
            };
            applied.push((destination.clone(), saved));
            if new_exists {
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)
                        .with_context(|| format!("create {}", parent.display()))?;
                }
                fs::rename(&source, &destination)
                    .with_context(|| format!("install {}", relative.display()))?;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        for (destination, saved) in applied.into_iter().rev() {
            let _ = remove_path(&destination);
            if let Some(saved) = saved {
                if let Some(parent) = destination.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::rename(&saved, &destination);
            }
        }
        return Err(error);
    }
    Ok(())
}

fn swap_bundle(root: &Path, package: &Path, backup: &Path) -> Result<()> {
    let old = backup.join("old");
    fs::rename(root, &old).context("move the installed app bundle aside")?;
    if let Err(error) = fs::rename(package, root) {
        let _ = fs::rename(&old, root);
        return Err(error).context("install the updated app bundle");
    }
    Ok(())
}

/// Installs a verified archive, replacing only paths snout owns in `root`.
fn install_archive(root: &Path, archive: &Path, version: &str) -> Result<()> {
    let parent = root
        .parent()
        .context("installation root has no parent directory")?;
    let staging = tempfile::Builder::new()
        .prefix(&format!("{STAGING_PREFIX}{}-", std::process::id()))
        .tempdir_in(parent)
        .context("create update staging directory")?;
    fs::write(staging.path().join(STAGING_MARKER), STAGING_MARKER_CONTENT)
        .context("mark update staging directory")?;
    let unpacked = staging.path().join("package");
    fs::create_dir(&unpacked).context("create update package directory")?;
    let package = unpack(archive, &unpacked)?;
    check_package(&package, version)?;
    let backup = staging.path().join("backup");
    fs::create_dir(&backup)?;
    if cfg!(target_os = "macos") {
        swap_bundle(root, &package, &backup)?;
    } else {
        replace_owned(root, &package, &backup)?;
    }
    Ok(())
}

/// Whether `pid` still refers to a live process; unreadable probes assume it is live.
#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    const EPERM: i32 = 1;
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    // SAFETY: kill(pid, 0) sends no signal and only probes whether the process exists.
    let result = unsafe { kill(pid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(EPERM)
}

/// Whether `pid` still refers to a live process; unreadable probes assume it is live.
#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    use std::ffi::c_void;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const ERROR_INVALID_PARAMETER: i32 = 87;
    const STILL_ACTIVE: u32 = 259;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(handle: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    if pid == 0 {
        return false;
    }
    // SAFETY: null handles are checked and every opened handle is closed before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            // ERROR_INVALID_PARAMETER for a nonzero PID means no such process;
            // access-denied and other failures keep the staging directory.
            return std::io::Error::last_os_error().raw_os_error() != Some(ERROR_INVALID_PARAMETER);
        }
        let mut code = 0;
        let ok = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        ok != 0 && code == STILL_ACTIVE
    }
}

/// Removes staging directories left by updates whose process exited.
fn remove_stale_staging(root: &Path) {
    let Some(parent) = root.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let own_pid = std::process::id();
    for entry in entries.flatten() {
        if !entry
            .file_type()
            .is_ok_and(|file_type| file_type.is_dir() && !file_type.is_symlink())
        {
            continue;
        }
        let name = entry.file_name();
        let Some(rest) = name
            .to_str()
            .and_then(|name| name.strip_prefix(STAGING_PREFIX))
        else {
            continue;
        };
        let Some(pid) = rest
            .split('-')
            .next()
            .and_then(|pid| pid.parse::<u32>().ok())
        else {
            continue;
        };
        let marker = entry.path().join(STAGING_MARKER);
        let marked = fs::symlink_metadata(&marker)
            .is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
            && fs::read(&marker).is_ok_and(|content| content == STAGING_MARKER_CONTENT);
        if marked && pid != own_pid && !process_alive(pid) {
            let _ = remove_path(&entry.path());
        }
    }
}

impl Updater {
    pub fn new(live: bool) -> Self {
        let executable = std::env::current_exe().and_then(std::fs::canonicalize).ok();
        let result = if live {
            executable
                .as_deref()
                .context("Cannot locate running executable")
                .and_then(installation_root)
        } else {
            Err(UpdateBlock::Preview.into())
        };
        if let Ok(root) = &result {
            remove_stale_staging(root);
        }
        Self {
            state: State {
                disabled: result.err().map(|error| {
                    error
                        .downcast_ref::<UpdateBlock>()
                        .copied()
                        .unwrap_or(UpdateBlock::PortableRequired)
                }),
                ..State::default()
            },
            executable,
        }
    }

    fn allowed(&self, lang: Lang) -> Result<PathBuf> {
        if let Some(reason) = &self.state.disabled {
            bail!(message(lang, reason.key()));
        }
        installation_root(self.executable.as_deref().context("missing executable")?)
    }

    pub async fn check(&mut self, settings: &Config, cancel: &CancelSignal) -> Result<()> {
        self.allowed(Lang::from_str(&settings.language))?;
        let config = update_config();
        let client = http_client(settings)?;
        let bytes = fetch(&client, &config.manifest_url(), MAX_MANIFEST, cancel).await?;
        self.state.available = check_manifest(&config, &bytes)?;
        self.state.checked = true;
        Ok(())
    }

    pub async fn install(
        &mut self,
        settings: &Config,
        cancel: &CancelSignal,
        progress: impl Fn(UpdateEvent),
    ) -> Result<()> {
        let lang = Lang::from_str(&settings.language);
        self.allowed(lang)?;
        let emit = |phase, progress_value, detail: String| {
            progress(UpdateEvent {
                component: UpdateComponent::Update,
                phase,
                progress: progress_value,
                detail,
            })
        };
        emit(UpdatePhase::Checking, 0.0, message(lang, "update.checking"));
        self.check(settings, cancel).await?;
        let update = self
            .state
            .available
            .as_ref()
            .with_context(|| message(lang, "update.current"))?;
        let digest = update.sha256.as_deref().context("Release has no SHA-256")?;
        let size = update.size.context("Release has no download size")?;
        ensure!(size > 0 && size <= MAX_ARCHIVE, "Invalid archive size");
        ensure!(
            update
                .url
                .starts_with("https://github.com/ca-x/snout/releases/download/"),
            "Not an official snout release asset"
        );
        let client = http_client(settings)?;
        let mut response = cancellable(client.get(&update.url).send(), cancel)
            .await?
            .error_for_status()?;
        let suffix = if cfg!(windows) { ".zip" } else { ".tar.gz" };
        let mut archive = tempfile::Builder::new()
            .prefix("snout-update-")
            .suffix(suffix)
            .tempfile()?;
        let mut download = Download::new(digest, Some(size));
        loop {
            cancel.checkpoint()?;
            let Some(chunk) = cancellable(response.chunk(), cancel).await? else {
                break;
            };
            let received = download.update(&chunk)?;
            archive.write_all(&chunk)?;
            emit(
                UpdatePhase::Downloading,
                received as f64 / size as f64 * 0.85,
                format!("{received} / {size}"),
            );
        }
        emit(UpdatePhase::Verifying, 0.9, message(lang, "update.verify"));
        download.finish()?;
        archive.flush()?;
        cancel.checkpoint()?;
        emit(UpdatePhase::Applying, 0.95, message(lang, "update.install"));
        let root = self.allowed(lang)?;
        install_archive(&root, archive.path(), &update.version)?;
        self.state.installed = true;
        emit(
            UpdatePhase::Finished,
            1.0,
            message(lang, "update.installed"),
        );
        RESTART.store(true, Ordering::Release);
        Ok(())
    }
}

fn http_client(config: &Config) -> Result<reqwest::Client> {
    let mut client = reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("snout-desktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180));
    if let Some(proxy) = snout::api::effective_proxy(config)? {
        client = client.proxy(reqwest::Proxy::all(proxy.url)?);
    }
    Ok(client.build()?)
}

async fn cancellable<Value>(
    future: impl Future<Output = reqwest::Result<Value>>,
    cancel: &CancelSignal,
) -> Result<Value> {
    tokio::pin!(future);
    loop {
        cancel.checkpoint()?;
        tokio::select! {
            result = &mut future => return Ok(result?),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {},
        }
    }
}

async fn fetch(
    client: &reqwest::Client,
    url: &str,
    limit: u64,
    cancel: &CancelSignal,
) -> Result<Vec<u8>> {
    let mut response = cancellable(
        client.get(url).timeout(Duration::from_secs(20)).send(),
        cancel,
    )
    .await?
    .error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = cancellable(response.chunk(), cancel).await? {
        cancel.checkpoint()?;
        ensure!(
            (bytes.len() as u64).saturating_add(chunk.len() as u64) <= limit,
            "Update response exceeds size limit"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Starts the replacement only after the native event loop and all workers have stopped.
///
/// # Errors
/// Returns an error if the operating system cannot start the updated executable.
pub fn restart_if_requested(executable: &Path) -> Result<()> {
    if RESTART.swap(false, Ordering::AcqRel) {
        std::process::Command::new(executable)
            .current_dir(
                executable
                    .parent()
                    .context("missing executable directory")?,
            )
            .spawn()
            .context("restart updated snout desktop")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_paths_are_blocked_even_when_writable() {
        for path in [
            "/usr/bin/snout-desktop",
            "/usr/local/bin/snout-desktop",
            "/opt/snout/bin/snout-desktop",
            "/nix/store/snout/bin/snout-desktop",
            "/home/me/scoop/apps/snout/snout-desktop.exe",
        ] {
            assert!(protected_path(Path::new(path)), "{path}");
            assert!(portable_root(Path::new(path)).is_err(), "{path}");
        }
    }

    #[test]
    fn preview_never_checks_or_installs() {
        let updater = Updater::new(false);
        assert!(updater.allowed(Lang::En).is_err());
        assert_eq!(updater.state.disabled, Some(UpdateBlock::Preview));
    }

    fn portable_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let directory = tempfile::tempdir().unwrap();
        let root = if cfg!(target_os = "macos") {
            directory.path().join("snout.app")
        } else {
            directory.path().join("snout")
        };
        let executable = root.join(package_executable());
        let resources = root.join(package_resources());
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(&executable, b"fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        (directory, executable, resources)
    }

    fn write_metadata(resources: &Path, id: &str, version: &str) {
        std::fs::write(
            resources.join("app.json"),
            serde_json::to_vec(&serde_json::json!({"id": id, "version": version})).unwrap(),
        )
        .unwrap();
    }

    fn archive_with_id(
        id: &str,
        version: &str,
        extra: &[(&str, &[u8])],
    ) -> tempfile::NamedTempFile {
        let top = if cfg!(target_os = "macos") {
            "snout.app"
        } else {
            "snout-v99"
        };
        let payload = b"replacement executable";
        let mut entries: Vec<(String, Vec<u8>, u32)> = vec![
            (
                format!("{top}/{}", package_executable()),
                payload.to_vec(),
                0o755,
            ),
            (
                format!("{top}/{}/app.json", package_resources()),
                serde_json::to_vec(&serde_json::json!({"id": id, "version": version})).unwrap(),
                0o644,
            ),
        ];
        if cfg!(target_os = "macos") {
            entries.push((
                format!("{top}/Contents/Info.plist"),
                b"<plist version=\"1.0\"><dict/></plist>".to_vec(),
                0o644,
            ));
        }
        if cfg!(target_os = "linux") {
            for (relative, data) in [
                (
                    "share/applications/io.github.snout.desktop.desktop",
                    &b"[Desktop Entry]\n"[..],
                ),
                (
                    "share/icons/hicolor/256x256/apps/io.github.snout.desktop.png",
                    &b"icon-256"[..],
                ),
                (
                    "share/icons/hicolor/512x512/apps/io.github.snout.desktop.png",
                    &b"icon-512"[..],
                ),
            ] {
                entries.push((format!("{top}/{relative}"), data.to_vec(), 0o644));
            }
        }
        for (relative, data) in extra {
            entries.push((format!("{top}/{relative}"), data.to_vec(), 0o644));
        }
        let file = tempfile::Builder::new()
            .suffix(".tar.gz")
            .tempfile()
            .unwrap();
        let encoder =
            flate2::write::GzEncoder::new(file.reopen().unwrap(), flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        for (path, data, mode) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(mode);
            header.set_cksum();
            builder.append_data(&mut header, &path, &data[..]).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap();
        file
    }

    fn archive(version: &str, extra: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
        archive_with_id(APP_ID, version, extra)
    }

    #[test]
    fn portable_identity_is_required_and_managed_marker_overrides_it() {
        let (_directory, executable, resources) = portable_fixture();
        write_metadata(&resources, APP_ID, "99.0.0");
        assert!(portable_root(&executable).is_ok());
        std::fs::write(resources.join(MANAGED), "pacman\n").unwrap();
        assert!(portable_root(&executable).is_err());
        assert!(
            portable_root(&executable)
                .unwrap_err()
                .downcast_ref::<UpdateBlock>()
                == Some(&UpdateBlock::Managed)
        );
    }

    #[test]
    fn non_app_bundle_home_directory_is_rejected_on_macos() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("not-a-bundle");
        let resources = root.join(package_resources());
        let executable = root.join(package_executable());
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&resources).unwrap();
        write_metadata(&resources, APP_ID, "1.0.0");
        std::fs::write(&executable, b"fixture").unwrap();
        assert!(portable_root(&executable).is_err());
    }

    #[tokio::test]
    async fn cancellation_interrupts_a_stalled_network_future() {
        let cancel = CancelSignal::new();
        let future = cancellable(std::future::pending::<reqwest::Result<()>>(), &cancel);
        let cancellation = async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            cancel.cancel();
        };
        let (result, ()) = tokio::join!(future, cancellation);
        assert!(result
            .unwrap_err()
            .downcast_ref::<snout::types::UpdateCancelled>()
            .is_some());
    }

    #[test]
    fn manifest_checks_identity_version_and_digest() {
        let config = update_config();
        let mut manifest = serde_json::json!({"id": APP_ID, "version": "99.0.0", "platforms": {
            nsh_updater::platform(): {"url": "snout.tar.gz", "size": 3, "sha256": nsh_updater::sha256(b"abc")}
        }});
        let available = check_manifest(&config, &serde_json::to_vec(&manifest).unwrap())
            .unwrap()
            .unwrap();
        let mut download = Download::new(available.sha256.as_deref().unwrap(), available.size);
        download.update(b"bad").unwrap();
        assert!(download.finish().is_err());
        manifest["version"] = env!("CARGO_PKG_VERSION").into();
        assert!(
            check_manifest(&config, &serde_json::to_vec(&manifest).unwrap())
                .unwrap()
                .is_none()
        );
        manifest["id"] = "other.app".into();
        assert!(check_manifest(&config, &serde_json::to_vec(&manifest).unwrap()).is_err());
    }

    #[test]
    fn update_replaces_owned_files_and_preserves_unrelated_files() {
        let (directory, executable, resources) = portable_fixture();
        write_metadata(&resources, APP_ID, "1.0.0");
        std::fs::write(resources.join("stale.txt"), "old resource").unwrap();

        let root = portable_root(&executable).unwrap();
        let bin = root.join("bin");
        let other_binary = bin.join("other-tool");
        if !cfg!(target_os = "macos") {
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(&other_binary, "keep me").unwrap();
        }
        let notes = if cfg!(target_os = "macos") {
            directory.path().join("keep.yaml")
        } else {
            root.join("rime-user-data").join("keep.yaml")
        };
        std::fs::create_dir_all(notes.parent().unwrap()).unwrap();
        std::fs::write(&notes, "untouched").unwrap();
        let user_desktop = root.join("share/applications/other.desktop");
        if !cfg!(target_os = "macos") {
            std::fs::create_dir_all(user_desktop.parent().unwrap()).unwrap();
            std::fs::write(&user_desktop, "[Desktop Entry]\n").unwrap();
        }

        let archive = archive("99.0.0", &[]);
        install_archive(&root, archive.path(), "99.0.0").unwrap();

        assert_eq!(
            std::fs::read(&executable).unwrap(),
            b"replacement executable"
        );
        #[cfg(unix)]
        assert_eq!(
            {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::metadata(&executable).unwrap().permissions().mode() & 0o777
            },
            0o755
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &std::fs::read(resources.join("app.json")).unwrap()
            )
            .unwrap()["version"],
            "99.0.0"
        );
        assert!(!resources.join("stale.txt").exists());
        assert_eq!(std::fs::read_to_string(&notes).unwrap(), "untouched");
        if !cfg!(target_os = "macos") {
            assert_eq!(std::fs::read_to_string(&other_binary).unwrap(), "keep me");
            assert_eq!(
                std::fs::read_to_string(&user_desktop).unwrap(),
                "[Desktop Entry]\n"
            );
        }
        assert_eq!(portable_root(&executable).unwrap(), root);
    }

    #[test]
    fn update_rejects_packages_with_unowned_paths_and_changes_nothing() {
        let (_directory, executable, resources) = portable_fixture();
        write_metadata(&resources, APP_ID, "1.0.0");
        let root = portable_root(&executable).unwrap();
        let archive = archive("99.0.0", &[("bin/other-tool", b"unexpected")]);
        assert!(install_archive(&root, archive.path(), "99.0.0").is_err());
        assert_eq!(std::fs::read(&executable).unwrap(), b"fixture");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &std::fs::read(resources.join("app.json")).unwrap()
            )
            .unwrap()["version"],
            "1.0.0"
        );
    }

    #[test]
    fn update_rejects_wrong_identity_or_version_and_changes_nothing() {
        let (_directory, executable, resources) = portable_fixture();
        write_metadata(&resources, APP_ID, "1.0.0");
        let root = portable_root(&executable).unwrap();
        for archive in [
            archive("98.0.0", &[]),
            archive_with_id("other.app", "99.0.0", &[]),
        ] {
            assert!(install_archive(&root, archive.path(), "99.0.0").is_err());
        }
        assert_eq!(std::fs::read(&executable).unwrap(), b"fixture");
    }

    #[test]
    fn update_rejects_symbolic_links_in_the_archive() {
        let (_directory, executable, resources) = portable_fixture();
        write_metadata(&resources, APP_ID, "1.0.0");
        let root = portable_root(&executable).unwrap();
        let file = tempfile::Builder::new()
            .suffix(".tar.gz")
            .tempfile()
            .unwrap();
        let encoder =
            flate2::write::GzEncoder::new(file.reopen().unwrap(), flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Symlink);
        builder
            .append_link(&mut link, "snout-v99/nsh/link", "/etc/passwd")
            .unwrap();
        builder.into_inner().unwrap().finish().unwrap();
        assert!(install_archive(&root, file.path(), "99.0.0").is_err());
        assert_eq!(std::fs::read(&executable).unwrap(), b"fixture");
    }

    #[cfg(unix)]
    #[test]
    fn update_refuses_to_follow_symbolic_links_in_the_installation_root() {
        if !cfg!(target_os = "linux") {
            return;
        }
        let (_directory, executable, resources) = portable_fixture();
        write_metadata(&resources, APP_ID, "1.0.0");
        let root = portable_root(&executable).unwrap();
        let outside = root.parent().unwrap().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let target = outside.join("bin");
        std::fs::rename(root.join("bin"), &target).unwrap();
        std::os::unix::fs::symlink(&target, root.join("bin")).unwrap();
        let archive = archive("99.0.0", &[]);
        assert!(install_archive(&root, archive.path(), "99.0.0").is_err());
        assert_eq!(
            std::fs::read(outside.join(package_executable())).unwrap(),
            b"fixture"
        );
    }

    #[test]
    fn failed_swap_rolls_back_previous_files() {
        let (_directory, executable, resources) = portable_fixture();
        write_metadata(&resources, APP_ID, "1.0.0");
        let root = portable_root(&executable).unwrap();
        let (_package_directory, _package_binary, package_resources) = portable_fixture();
        write_metadata(&package_resources, APP_ID, "99.0.0");
        let package = package_resources.parent().unwrap();
        let backup = tempfile::tempdir().unwrap();
        let blocker = root.join("zz");
        std::fs::write(&blocker, "not a directory").unwrap();
        std::fs::create_dir(package.join("zz")).unwrap();
        std::fs::write(package.join("zz/blocked"), "replacement").unwrap();
        let entries = [
            PathBuf::from("nsh"),
            PathBuf::from(package_executable()),
            PathBuf::from("zz/blocked"),
        ];
        assert!(replace_paths(&root, package, backup.path(), &entries).is_err());
        assert_eq!(std::fs::read(&executable).unwrap(), b"fixture");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &std::fs::read(resources.join("app.json")).unwrap()
            )
            .unwrap()["version"],
            "1.0.0"
        );
        assert_eq!(
            std::fs::read_to_string(&blocker).unwrap(),
            "not a directory"
        );
    }

    #[test]
    fn stale_staging_directories_of_exited_processes_are_removed() {
        let (_directory, executable, resources) = portable_fixture();
        write_metadata(&resources, APP_ID, "1.0.0");
        let root = portable_root(&executable).unwrap();
        let parent = root.parent().unwrap();
        let own = parent.join(format!("{STAGING_PREFIX}{}-x", std::process::id()));
        let unrelated = parent.join(format!("{STAGING_PREFIX}4294967294-x"));
        let stale = parent.join(format!("{STAGING_PREFIX}4294967295-x"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join(STAGING_MARKER), STAGING_MARKER_CONTENT).unwrap();
        std::fs::create_dir_all(&unrelated).unwrap();
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join(STAGING_MARKER), STAGING_MARKER_CONTENT).unwrap();
        remove_stale_staging(&root);
        assert!(own.exists());
        assert!(unrelated.exists());
        assert!(!stale.exists());
    }
}
