//! Restoring modification times. `std` can read them and cannot set them, so the
//! two syscalls needed are declared here; there is no other reason this crate
//! would touch FFI.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

unsafe extern "C" {
    fn utimensat(dirfd: i32, path: *const std::ffi::c_char, times: *const Timespec, flags: i32) -> i32;
}

const AT_FDCWD: i32 = -100;
const AT_SYMLINK_NOFOLLOW: i32 = 0x100;

/// Set the access and modification time of `path`. Follows symlinks unless
/// `nofollow` is set, which is what extracting a symlink needs.
pub fn set_mtime(path: &Path, secs: i64, nanos: u32, nofollow: bool) -> io::Result<()> {
    let c = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))?;
    let times = [
        Timespec { tv_sec: secs, tv_nsec: nanos as i64 },
        Timespec { tv_sec: secs, tv_nsec: nanos as i64 },
    ];
    // UTIME_OMIT is 1<<30 - 1 in tv_nsec, which would skip the field instead.
    let flags = if nofollow { AT_SYMLINK_NOFOLLOW } else { 0 };
    let rc = unsafe { utimensat(AT_FDCWD, c.as_ptr(), times.as_ptr(), flags) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_a_time_it_can_read_back() {
        let dir = std::env::temp_dir().join(format!("crush-time-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("f");
        std::fs::write(&p, b"x").unwrap();
        set_mtime(&p, 1_600_000_000, 0, false).unwrap();
        let md = std::fs::metadata(&p).unwrap();
        let secs = md
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert_eq!(secs, 1_600_000_000);
        std::fs::remove_dir_all(&dir).ok();
    }
}
