//! Exact candidate input collection.
//!
//! Shipping catalogs, parsed trees, timestamps and cached verdicts grant no authority.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use faro_syntax::diag::{SourceMap, Span, Utf16Position, Utf16Range};

use super::{
    discover_core::candidate_directory,
    manifest::{candidate_root, sha256_hex},
    overlay::{Changes, ManifestChange},
};

/// An original UTF-8 input. Paths use forward slashes.
#[derive(Debug, Clone)]
pub struct Source {
    /// Relative to the catalog directory for managed changes, otherwise
    /// relative to the synthetic source root.
    pub path: String,
    /// Exact authored bytes, without newline normalization.
    pub text: String,
}

/// One edit in a read-only revision. Closing an edit reveals the underlying
/// disk (or synthetic) input. Deleting a file removes it from membership.
#[derive(Debug, Clone)]
pub enum Change {
    /// Replace the managed manifest, or remove it with `None`.
    Manifest(Option<String>),
    /// Restore the underlying managed manifest.
    CloseManifest,
    /// Add or replace one buffer.
    Put(Source),
    /// Hide one underlying file.
    Delete(String),
    /// Remove one buffer or deletion.
    Close(String),
}

/// Failure to obtain a complete, confined inventory. No partial revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadError {
    /// No managed manifest, including explicit removal.
    Missing,
    /// An unreadable manifest or inaccessible inventory.
    Unreadable,
    /// An escape, ambiguous path, or unsupported input kind.
    Path,
    /// Invalid or conflicting catalog root metadata.
    Manifest,
}

impl From<io::Error> for LoadError {
    fn from(_: io::Error) -> Self {
        Self::Unreadable
    }
}

impl LoadError {
    /// Stable load failure code, without disclosing inaccessible locations.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Missing => "E_NO_CATALOG",
            Self::Unreadable | Self::Manifest => "E_CATALOG_LOAD",
            Self::Path => "E_OUTSIDE_ROOTS",
        }
    }
}

/// A source and its inseparable conversion table.
#[derive(Debug, Clone)]
pub(crate) struct Input {
    /// Exact, unformatted text.
    pub text: String,
    /// Byte, line and UTF-16 conversions for this text only.
    pub map: SourceMap,
    // At each non-ASCII scalar end, cumulative bytes minus UTF-16 units.
    corrections: Vec<(usize, usize)>,
}

impl Input {
    fn new(text: String) -> Self {
        let map = SourceMap::new(&text);
        let mut delta = 0;
        let mut corrections = Vec::new();
        for (byte, ch) in text.char_indices().filter(|(_, c)| !c.is_ascii()) {
            delta += ch.len_utf8() - ch.len_utf16();
            corrections.push((byte + ch.len_utf8(), delta));
        }
        Self {
            text,
            map,
            corrections,
        }
    }

    fn position(&self, byte: usize) -> Utf16Position {
        let byte = self.text.floor_char_boundary(byte);
        let point = self.map.line_col(byte);
        let column = point.col - 1;
        let correction = |at| {
            let count = self.corrections.partition_point(|(end, _)| *end <= at);
            count.checked_sub(1).map_or(0, |i| self.corrections[i].1)
        };
        let units = column - (correction(byte) - correction(byte - column));
        Utf16Position::new(
            u32::try_from(point.line - 1).unwrap_or(u32::MAX),
            u32::try_from(units).unwrap_or(u32::MAX),
        )
    }

    /// Indexed UTF-16 conversion without rescanning a long diagnostic line.
    pub(crate) fn utf16(&self, span: Span) -> Utf16Range {
        Utf16Range::new(
            self.position(span.start),
            self.position(span.end.max(span.start)),
        )
    }
}

impl PartialEq for Input {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for Input {}

/// Provenance is part of revision equality even when all bytes agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Managed disk revision.
    Disk,
    /// Managed working copy with an active overlay.
    Overlay,
    /// In-memory copy retaining its managed authority.
    Scratch,
    /// An explicit standalone file outside any catalog.
    Standalone,
    /// A genuinely synthetic catalog.
    Synthetic,
}

/// Exact comparison context. The fingerprint is only a fast negative check.
/// Shared by locations so a span can never resolve against newer bytes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Revision {
    /// Full SHA-256 over framed, ordered inputs.
    pub digest: String,
    /// Managed catalog authority if present.
    pub catalog: Option<PathBuf>,
    /// Actual selected source root.
    pub root: PathBuf,
    /// Origin of the selected inputs.
    pub origin: Origin,
    /// Actual manifest, absent only under the synthetic pair.
    pub manifest: Option<Input>,
    /// All sources including those which will fail parsing.
    pub files: BTreeMap<String, Input>,
}

/// A complete immutable input. Its analysis can be invalid even after a
/// successful load.
#[derive(Clone)]
pub struct Snapshot {
    /// Exact bytes and context for analysis.
    pub(crate) revision: Arc<Revision>,
    changes: Changes,
    base: Option<Arc<BTreeMap<String, Input>>>,
}

fn frame(data: &mut Vec<u8>, kind: u8, path: &str, text: &str) {
    data.push(kind);
    for value in [path, text] {
        data.extend_from_slice(&(value.len() as u64).to_be_bytes());
        data.extend_from_slice(value.as_bytes());
    }
}

impl Snapshot {
    fn assemble(
        catalog: Option<PathBuf>,
        root: PathBuf,
        origin: Origin,
        manifest: Option<Input>,
        files: BTreeMap<String, Input>,
        changes: Changes,
        base: Option<Arc<BTreeMap<String, Input>>>,
    ) -> Self {
        let mut bytes = b"faro-source\0\x01".to_vec();
        if let Some(input) = &manifest {
            frame(&mut bytes, 1, "faro.toml", &input.text);
        }
        for (path, input) in &files {
            frame(&mut bytes, 2, path, &input.text);
        }
        Self {
            revision: Arc::new(Revision {
                digest: sha256_hex(&bytes),
                catalog,
                root,
                origin,
                manifest,
                files,
            }),
            changes,
            base,
        }
    }

    /// Discover a managed catalog from a directory or member path.
    ///
    /// # Errors
    /// Rejects missing or unreadable inputs and any escape from the catalog.
    pub fn load(start: &Path) -> Result<Self, LoadError> {
        Self::managed(&candidate_directory(start)?, Changes::default(), false)
    }

    /// Resolve a new inventory with edits, keeping the old snapshot intact.
    /// Managed inputs always revalidate the original authority and current
    /// disk inventory. An empty change batch requests a managed scratch copy.
    ///
    /// # Errors
    /// Rejects missing managed manifests, inaccessible files and invalid paths.
    pub fn with_changes(&self, changes: &[Change]) -> Result<Self, LoadError> {
        let mut next = self.changes.clone();
        next.apply(changes);
        if let Some(dir) = &self.revision.catalog {
            return Self::managed(dir, next, changes.is_empty());
        }
        if !matches!(next.manifest, ManifestChange::Disk) {
            return Err(LoadError::Manifest);
        }
        let mut base = self.base.clone().ok_or(LoadError::Path)?;
        if self.revision.origin == Origin::Standalone {
            let (path, _) = base.first_key_value().ok_or(LoadError::Path)?;
            let refreshed = Self::standalone(&self.revision.root.join(path))?;
            if refreshed.revision.root != self.revision.root {
                return Err(LoadError::Path);
            }
            base = refreshed.base.ok_or(LoadError::Path)?;
        }
        let mut files = (*base).clone();
        for (path, text) in &next.files {
            check_name(path)?;
            if self.revision.origin == Origin::Standalone && !base.contains_key(path) {
                return Err(LoadError::Path);
            }
            apply_file(&mut files, path, text.as_ref());
        }
        Ok(Self::assemble(
            None,
            self.revision.root.clone(),
            self.revision.origin,
            None,
            files,
            next,
            Some(base),
        ))
    }

    /// Create a genuine in-memory catalog with the staged synthetic pair.
    ///
    /// # Errors
    /// Rejects invalid, non-relative or repeated source paths.
    pub fn synthetic(sources: &[Source]) -> Result<Self, LoadError> {
        let mut files = BTreeMap::new();
        for source in sources {
            check_name(&source.path)?;
            if files
                .insert(source.path.clone(), Input::new(source.text.clone()))
                .is_some()
            {
                return Err(LoadError::Path);
            }
        }
        Ok(Self::memory(PathBuf::new(), Origin::Synthetic, files))
    }

    /// Explicitly load an existing standalone source outside a catalog.
    ///
    /// # Errors
    /// Rejects managed paths and inaccessible inputs.
    pub fn standalone(path: &Path) -> Result<Self, LoadError> {
        if fs::symlink_metadata(path)?.is_symlink() {
            return Err(LoadError::Path);
        }
        match candidate_directory(path) {
            Err(LoadError::Missing) => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(LoadError::Path),
        }
        let path = fs::canonicalize(path)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(LoadError::Path)?;
        check_name(name)?;
        let input = Input::new(read_regular(&path)?);
        Ok(Self::memory(
            path.parent().ok_or(LoadError::Path)?.to_path_buf(),
            Origin::Standalone,
            BTreeMap::from([(name.to_owned(), input)]),
        ))
    }

    fn memory(root: PathBuf, origin: Origin, files: BTreeMap<String, Input>) -> Self {
        Self::assemble(
            None,
            root,
            origin,
            None,
            files.clone(),
            Changes::default(),
            Some(Arc::new(files)),
        )
    }

    /// Reload an already established authority, without upward rediscovery.
    ///
    /// # Errors
    /// Rejects a removed authority or incomplete inventory.
    pub(crate) fn managed(dir: &Path, changes: Changes, scratch: bool) -> Result<Self, LoadError> {
        if fs::canonicalize(dir)? != dir {
            return Err(LoadError::Path);
        }
        let manifest_path = dir.join("faro.toml");
        match fs::symlink_metadata(&manifest_path) {
            Ok(meta) if !meta.is_file() => return Err(LoadError::Path),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(LoadError::Missing);
            }
            Err(error) => return Err(error.into()),
        }
        let disk = read_regular(&manifest_path)?;
        let manifest = match &changes.manifest {
            ManifestChange::Disk => disk,
            ManifestChange::Replace(Some(text)) => text.clone(),
            ManifestChange::Replace(None) => return Err(LoadError::Missing),
        };
        let (root, metadata_valid) = candidate_root(dir, &manifest)?;
        let files = inventory(dir, &root, &changes)?;
        let origin = if scratch {
            Origin::Scratch
        } else if !matches!(changes.manifest, ManifestChange::Disk) || !changes.files.is_empty() {
            Origin::Overlay
        } else {
            Origin::Disk
        };
        let snapshot = Self::assemble(
            Some(dir.to_owned()),
            root,
            origin,
            Some(Input::new(manifest)),
            files,
            changes,
            None,
        );
        if !metadata_valid && super::versions::manifest_checks(&snapshot).is_ok() {
            return Err(LoadError::Manifest);
        }
        Ok(snapshot)
    }
}

fn read_regular(path: &Path) -> Result<String, LoadError> {
    if !fs::metadata(path)?.is_file() {
        return Err(LoadError::Path);
    }
    Ok(fs::read_to_string(path)?)
}

fn check_name(name: &str) -> Result<(), LoadError> {
    if name.contains(['\\', '\0'])
        || name.split('/').any(|p| matches!(p, "." | ".." | ""))
        || !Path::new(name)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        || Path::new(name).extension().and_then(|s| s.to_str()) != Some("faro")
    {
        Err(LoadError::Path)
    } else {
        Ok(())
    }
}

fn apply_file(files: &mut BTreeMap<String, Input>, path: &str, text: Option<&String>) {
    if let Some(source) = text {
        files.insert(path.to_owned(), Input::new(source.clone()));
    } else {
        files.remove(path);
    }
}

fn relative(path: &Path, base: &Path) -> Result<String, LoadError> {
    let path = path.strip_prefix(base).map_err(|_| LoadError::Path)?;
    let name = path
        .to_str()
        .ok_or(LoadError::Path)?
        .replace(std::path::MAIN_SEPARATOR, "/");
    check_name(&name)?;
    Ok(name)
}

fn inventory(
    dir: &Path,
    root: &Path,
    changes: &Changes,
) -> Result<BTreeMap<String, Input>, LoadError> {
    let mut files = BTreeMap::new();
    let mut visited = BTreeSet::new();
    let mut paths = Vec::new();
    super::manifest::collect_candidate_paths(root, dir, &mut visited, &mut paths)?;
    for path in paths {
        let name = relative(&path, root)?;
        let absolute = relative(&path, dir)?;
        if !changes.files.contains_key(&absolute) {
            files.insert(name, Input::new(read_regular(&path)?));
        }
    }
    for (name, text) in &changes.files {
        check_name(name)?;
        let path = dir.join(name);
        if !path.starts_with(root) || super::manifest::reserved(dir, &path) {
            continue;
        }
        // Validate existing ancestors before accepting a new unsaved buffer.
        let mut current = dir.to_owned();
        for part in Path::new(name).components() {
            current.push(part);
            match fs::symlink_metadata(&current) {
                Ok(meta)
                    if meta.is_symlink()
                        || (current != path && !meta.is_dir())
                        || (current == path && !meta.is_file()) =>
                {
                    return Err(LoadError::Path);
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => break,
                Err(error) => return Err(error.into()),
            }
        }
        apply_file(&mut files, &relative(&path, root)?, text.as_ref());
    }
    Ok(files)
}
