//! Turning the paths a person names into a deterministic list of what goes into
//! an archive: files, directories and symlinks, sorted so that similar content
//! sits together (extension first, then path) and so two runs over the same tree
//! produce the same archive.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug)]
pub struct FileItem {
    pub rel: PathBuf,
    pub abs: PathBuf,
    pub size: u64,
    pub mode: u32,
    pub secs: i64,
    pub nanos: u32,
}

#[derive(Clone, Debug)]
pub struct DirItem {
    pub rel: PathBuf,
    pub mode: u32,
    pub secs: i64,
    pub nanos: u32,
}

#[derive(Clone, Debug)]
pub struct LinkItem {
    pub rel: PathBuf,
    pub target: PathBuf,
    pub secs: i64,
    pub nanos: u32,
}

#[derive(Default, Debug)]
pub struct Source {
    pub files: Vec<FileItem>,
    pub dirs: Vec<DirItem>,
    pub links: Vec<LinkItem>,
    /// Paths left out because they are not regular files, directories or
    /// symlinks (sockets, fifos, devices) or because the name is not UTF-8.
    pub skipped: Vec<(PathBuf, &'static str)>,
}

impl Source {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

fn split_time(t: std::time::SystemTime) -> (i64, u32) {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
        Err(e) => (-(e.duration().as_secs() as i64), 0),
    }
}

/// Normalise a path for storage: no leading `./`, no `..`, no root.
fn clean(rel: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in rel.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            Component::ParentDir => out.push(".."),
            Component::RootDir | Component::Prefix(_) => {}
        }
    }
    out
}

/// The name a file or directory gets inside the archive. An absolute input is
/// stored by its last component only, never by an absolute path, so extracting
/// an archive cannot write outside the output directory.
fn stored_root(input: &Path) -> PathBuf {
    if input.is_absolute() {
        input
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("archive"))
    } else {
        clean(input)
    }
}

fn push_meta(source: &mut Source, rel: PathBuf, abs: PathBuf, md: &fs::Metadata, follow: bool) {
    let (secs, nanos) = md.modified().map(split_time).unwrap_or((0, 0));
    let mode = md.permissions().mode() & 0o7777;
    let kind = if follow { fs::metadata(&abs).map(|m| m.file_type()).unwrap_or_else(|_| md.file_type()) } else { md.file_type() };
    if kind.is_symlink() {
        match fs::read_link(&abs) {
            Ok(target) => source.links.push(LinkItem { rel, target, secs, nanos }),
            Err(e) => source.skipped.push((abs, reason(&e))),
        }
    } else if md.is_dir() {
        source.dirs.push(DirItem { rel, mode, secs, nanos });
    } else if md.is_file() {
        source.files.push(FileItem {
            rel,
            abs,
            size: md.len(),
            mode,
            secs,
            nanos,
        });
    } else {
        source.skipped.push((abs, "not a regular file"));
    }
}

fn reason(e: &io::Error) -> &'static str {
    match e.kind() {
        io::ErrorKind::PermissionDenied => "permission denied",
        _ => "cannot be read",
    }
}

fn walk_dir(source: &mut Source, abs: &Path, rel: &Path, follow: bool) -> io::Result<()> {
    let mut names: Vec<_> = fs::read_dir(abs)?.collect::<Result<Vec<_>, _>>()?;
    names.sort_by_key(|e| e.file_name());
    for e in names {
        let name = e.file_name();
        if name.to_str().is_none() {
            source.skipped.push((e.path(), "name is not valid UTF-8"));
            continue;
        }
        let child_rel = rel.join(&name);
        let md = match e.metadata() {
            Ok(md) => md,
            Err(_) => {
                source.skipped.push((e.path(), "cannot be read"));
                continue;
            }
        };
        let is_dir = if follow {
            fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false)
        } else {
            md.is_dir()
        };
        if is_dir {
            push_meta(source, clean(&child_rel), e.path(), &md, follow);
            walk_dir(source, &e.path(), &child_rel, follow)?;
        } else {
            push_meta(source, clean(&child_rel), e.path(), &md, follow);
        }
    }
    Ok(())
}

pub fn scan(inputs: &[PathBuf], follow: bool) -> io::Result<Source> {
    let mut source = Source::default();
    for input in inputs {
        let md = if follow {
            fs::metadata(input)
        } else {
            fs::symlink_metadata(input)
        }
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", input.display())))?;
        let root = stored_root(input);
        push_meta(&mut source, root.clone(), input.clone(), &md, follow);
        if md.is_dir() {
            walk_dir(&mut source, input, &root, follow)?;
        }
    }
    sort_source(&mut source);
    Ok(source)
}

fn sort_source(source: &mut Source) {
    let key = |p: &Path| -> (String, Vec<u8>) {
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        (ext, p.as_os_str().as_encoded_bytes().to_vec())
    };
    source.files.sort_by_key(|f| key(&f.rel));
    source.dirs.sort_by(|a, b| a.rel.cmp(&b.rel));
    source.links.sort_by(|a, b| a.rel.cmp(&b.rel));
    source.skipped.sort_by(|a, b| a.0.cmp(&b.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("crush-walk-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn walk_collects_files_dirs_and_links() {
        let root = tmpdir("basic");
        fs::create_dir_all(root.join("tree/sub")).unwrap();
        fs::write(root.join("tree/a.txt"), b"aaa").unwrap();
        fs::write(root.join("tree/sub/b.rs"), b"bbb").unwrap();
        std::os::unix::fs::symlink("a.txt", root.join("tree/link")).unwrap();
        let src = scan(&[root.join("tree")], false).unwrap();
        let names: Vec<String> = src
            .files
            .iter()
            .map(|f| f.rel.to_string_lossy().replace('\\', "/"))
            .collect();
        // Sorted by extension first, then path: ".rs" before ".txt".
        assert_eq!(names, vec!["tree/sub/b.rs", "tree/a.txt"]);
        assert_eq!(src.dirs.len(), 2, "tree and tree/sub");
        assert_eq!(src.links.len(), 1);
        assert_eq!(src.total_bytes(), 6);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn ordering_is_deterministic_and_extension_clustered() {
        let root = tmpdir("order");
        fs::create_dir_all(root.join("d")).unwrap();
        for n in ["b.zip", "a.txt", "c.zip", "d.txt"] {
            fs::write(root.join("d").join(n), b"x").unwrap();
        }
        let a = scan(&[root.join("d")], false).unwrap();
        let b = scan(&[root.join("d")], false).unwrap();
        let na: Vec<_> = a.files.iter().map(|f| f.rel.clone()).collect();
        let nb: Vec<_> = b.files.iter().map(|f| f.rel.clone()).collect();
        assert_eq!(na, nb);
        assert!(na[0].to_string_lossy().ends_with("a.txt"));
        assert!(na[2].to_string_lossy().ends_with("b.zip"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn absolute_input_is_stored_under_its_own_name() {
        let root = tmpdir("abs");
        fs::create_dir_all(root.join("pkg")).unwrap();
        fs::write(root.join("pkg/f"), b"1").unwrap();
        let src = scan(&[root.join("pkg")], false).unwrap();
        assert_eq!(src.files[0].rel, Path::new("pkg/f"));
        assert_eq!(src.dirs[0].rel, Path::new("pkg"));
        fs::remove_dir_all(&root).ok();
    }
}
