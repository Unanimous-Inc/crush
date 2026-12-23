//! The `.cr` container.
//!
//! ```text
//! header   "CRUSH" 0x01 | flags u8 | log2_block u8 | crc32c of those 8 bytes
//! blocks   record, record, ...   (each self-describing; see `record_len`)
//! index    file table, block table, directory table, symlink table
//! trailer  "CRZE" | index offset u64 | index length u32 | index crc32c u32
//!                 | content length u64 | content crc32c u32
//! ```
//!
//! Every block carries the CRC-32C of its *original* bytes, the index carries its
//! own checksum, and the trailer carries the checksum of the whole content, so a
//! damaged archive is reported rather than extracted. The index sits at the end
//! so listing and selective extraction read kilobytes instead of gigabytes.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use crate::cdc::Splitter;
use crate::crc::{crc32c, Crc32c};
use crate::engine::{self, Engine};
use crate::fstime;
use crate::hash::{fingerprint, Fingerprint};
use crate::progress::{human, Progress};
use crate::varint::{self, Reader};
use crate::walk;

pub const MAGIC: [u8; 6] = *b"CRUSH\x01";
const TRAILER_MAGIC: [u8; 4] = *b"CRZE";
const TRAILER_LEN: u64 = 32;

#[allow(dead_code)]
pub const KIND_END: u8 = 0;
pub const KIND_REF: u8 = 4;

#[derive(Clone, Debug)]
pub struct Options {
    pub block_shift: u8,
    pub level: u8,
    pub engine: Engine,
    pub dedup: bool,
    pub follow: bool,
    pub threads: usize,
    pub memory: u64,
    pub force: bool,
    pub progress: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            block_shift: 21,
            level: 6,
            engine: Engine::Auto,
            dedup: true,
            follow: false,
            threads: 0,
            memory: 0,
            force: false,
            progress: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub files: u64,
    pub blocks: u64,
    pub dup_blocks: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub elapsed: f64,
    pub peak_rss: u64,
}

#[derive(Clone, Debug)]
struct BlockEnt {
    off: u64,
    rec_len: u32,
    raw_len: u32,
    kind: u8,
    target: u32,
    crc: u32,
}

#[derive(Clone, Debug)]
pub struct FileEnt {
    pub path: String,
    pub mode: u32,
    pub secs: i64,
    pub nanos: u32,
    pub size: u64,
    blocks: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct DirEnt {
    pub path: String,
    pub mode: u32,
    pub secs: i64,
    pub nanos: u32,
}

#[derive(Clone, Debug)]
pub struct LinkEnt {
    pub path: String,
    pub target: String,
    pub secs: i64,
    pub nanos: u32,
}

pub struct Index {
    pub files: Vec<FileEnt>,
    pub dirs: Vec<DirEnt>,
    pub links: Vec<LinkEnt>,
    blocks: Vec<BlockEnt>,
    pub content_len: u64,
    pub content_crc: u32,
    /// Bytes of archive this index describes, for a ratio in `crush l`.
    pub archive_len: u64,
}

fn zz(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn unzz(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

/// One block record: kind, original length, coded length, CRC of the original,
/// and (for a reference) the block it duplicates. The payload follows.
fn make_record(kind: u8, raw_len: usize, crc: u32, target: Option<u32>, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 24);
    out.push(kind);
    varint::put(&mut out, raw_len as u64);
    varint::put(&mut out, payload.len() as u64);
    out.extend_from_slice(&crc.to_le_bytes());
    if let Some(t) = target {
        varint::put(&mut out, t as u64);
    }
    out.extend_from_slice(payload);
    out
}

struct Rec<'a> {
    kind: u8,
    raw_len: usize,
    crc: u32,
    target: u32,
    payload: &'a [u8],
}

fn parse_record(buf: &[u8]) -> io::Result<Rec<'_>> {
    let mut r = Reader::new(buf);
    let kind = r.u8()?;
    let raw_len = r.usize()?;
    let enc_len = r.usize()?;
    let crc = r.u32le()?;
    let target = if kind == KIND_REF { r.usize()? as u32 } else { 0 };
    let payload = r.take(enc_len)?;
    Ok(Rec { kind, raw_len, crc, target, payload })
}


struct Job {
    id: u32,
    raw: Vec<u8>,
}

struct Outcome {
    id: u32,
    kind: u8,
    payload: Vec<u8>,
}

/// Writer with a worker pool in front of it. Blocks are handed to the pool in
/// order and written in that order, so the archive is byte-identical whatever
/// the thread count; the number of blocks allowed in flight at once is what the
/// memory budget controls.
struct Packer<W: Write> {
    w: W,
    pos: u64,
    opts: Options,
    blocks: Vec<BlockEnt>,
    seen: HashMap<Fingerprint, u32>,
    files: Vec<FileEnt>,
    content: Crc32c,
    content_len: u64,
    raw_in: u64,
    dup_blocks: u64,
    progress: Progress,
    job_tx: Option<std::sync::mpsc::Sender<Job>>,
    done_rx: std::sync::mpsc::Receiver<Outcome>,
    ready: HashMap<u32, (u8, Vec<u8>)>,
    meta: HashMap<u32, (usize, u32)>,
    next_id: u32,
    written: u32,
    in_flight_max: usize,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl<W: Write> Packer<W> {
    fn new(w: W, pos: u64, opts: Options, threads: usize, budget: u64, progress: Progress) -> Packer<W> {
        let (job_tx, job_rx) = std::sync::mpsc::channel::<Job>();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<Outcome>();
        let job_rx = std::sync::Arc::new(std::sync::Mutex::new(job_rx));
        let mut workers = Vec::new();
        for i in 0..threads.max(1) {
            let rx = std::sync::Arc::clone(&job_rx);
            let tx = done_tx.clone();
            let engine = opts.engine;
            let level = opts.level;
            workers.push(
                std::thread::Builder::new()
                    .name(format!("crush-block-{i}"))
                    .spawn(move || {
                        loop {
                            let job = {
                                let guard = match rx.lock() {
                                    Ok(g) => g,
                                    Err(_) => break,
                                };
                                match guard.recv() {
                                    Ok(j) => j,
                                    Err(_) => break,
                                }
                            };
                            let coded = engine::compress(engine, &job.raw, level);
                            // A payload that did not get smaller is stored raw:
                            // the container never pays more than the input.
                            let (kind, payload) = if coded.kind != engine::KIND_STORED
                                && coded.payload.len() < job.raw.len()
                            {
                                (coded.kind, coded.payload)
                            } else {
                                (engine::KIND_STORED, job.raw)
                            };
                            if tx.send(Outcome { id: job.id, kind, payload }).is_err() {
                                break;
                            }
                        }
                    })
                    .expect("spawn block worker"),
            );
        }
        drop(done_tx);
        let per_block = ((1u64 << opts.block_shift) * 4).max(1 << 20);
        let in_flight_max = ((budget / per_block) as usize).clamp(1, threads.max(1) * 2);
        Packer {
            w,
            pos,
            opts,
            blocks: Vec::new(),
            seen: HashMap::new(),
            files: Vec::new(),
            content: Crc32c::new(),
            content_len: 0,
            raw_in: 0,
            dup_blocks: 0,
            progress,
            job_tx: Some(job_tx),
            done_rx,
            ready: HashMap::new(),
            meta: HashMap::new(),
            next_id: 0,
            written: 0,
            in_flight_max,
            workers,
        }
    }

    fn put(&mut self, buf: &[u8]) -> io::Result<()> {
        self.w.write_all(buf)?;
        self.pos += buf.len() as u64;
        Ok(())
    }

    fn emit(&mut self, id: u32, kind: u8, raw_len: usize, crc: u32, target: Option<u32>, payload: &[u8]) -> io::Result<()> {
        let rec = make_record(kind, raw_len, crc, target, payload);
        let off = self.pos;
        self.put(&rec)?;
        self.blocks.push(BlockEnt {
            off,
            rec_len: rec.len() as u32,
            raw_len: raw_len as u32,
            kind,
            target: target.unwrap_or(0),
            crc,
        });
        debug_assert_eq!(self.blocks.len() as u32, id + 1);
        Ok(())
    }

    /// Write every block below `limit`, waiting for the pool as required.
    fn drain_until(&mut self, limit: u32) -> io::Result<()> {
        while self.written < limit {
            let id = self.written;
            let (kind, payload) = match self.ready.remove(&id) {
                Some(c) => c,
                None => loop {
                    match self.done_rx.recv() {
                        Ok(o) => {
                            if o.id == id {
                                break (o.kind, o.payload);
                            }
                            self.ready.insert(o.id, (o.kind, o.payload));
                        }
                        Err(_) => {
                            return Err(io::Error::new(
                                io::ErrorKind::Other,
                                "a block worker stopped early",
                            ));
                        }
                    }
                },
            };
            let (raw_len, crc) = self
                .meta
                .remove(&id)
                .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "bookkeeping lost a block"))?;
            self.emit(id, kind, raw_len, crc, None, &payload)?;
            self.written += 1;
        }
        Ok(())
    }

    /// Hand one block over. Returns its id.
    fn submit(&mut self, raw: Vec<u8>) -> io::Result<u32> {
        let id = self.next_id;
        let crc = crc32c(&raw);
        self.content.update(&raw);
        self.content_len += raw.len() as u64;
        self.raw_in += raw.len() as u64;
        self.next_id += 1;
        let fp = fingerprint(&raw);
        if self.opts.dedup {
            if let Some(&target) = self.seen.get(&fp) {
                self.drain_until(id)?;
                self.emit(id, KIND_REF, raw.len(), crc, Some(target), &[])?;
                self.dup_blocks += 1;
                self.written += 1;
                return Ok(id);
            }
            self.seen.insert(fp, id);
        }
        self.meta.insert(id, (raw.len(), crc));
        if self.job_tx.as_ref().unwrap().send(Job { id, raw }).is_err() {
            return Err(io::Error::new(io::ErrorKind::Other, "block workers are gone"));
        }
        if self.meta.len() > self.in_flight_max * 4 {
            let target = id.saturating_sub(self.in_flight_max as u32);
            self.drain_until(target)?;
        }
        Ok(id)
    }

    fn add_file(&mut self, item: &walk::FileItem) -> io::Result<()> {
        let splitter = Splitter::new(self.opts.block_shift);
        let max = splitter.max_block();
        let mut buf = vec![0u8; max];
        let mut have = 0usize;
        let mut eof = false;
        let mut ids: Vec<u32> = Vec::new();
        if item.size > 0 {
            let f = File::open(&item.abs)
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", item.abs.display())))?;
            let mut r = BufReader::with_capacity(1 << 20, f);
            loop {
                while !eof && have < max {
                    match r.read(&mut buf[have..]) {
                        Ok(0) => eof = true,
                        Ok(n) => have += n,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e),
                    }
                }
                let mut start = 0usize;
                while start < have {
                    match splitter.boundary(&buf[start..have]) {
                        Some(n) => {
                            let block = buf[start..start + n].to_vec();
                            ids.push(self.submit(block)?);
                            self.progress.add(n as u64);
                            start += n;
                        }
                        None => break,
                    }
                }
                if eof && start < have {
                    let block = buf[start..have].to_vec();
                    ids.push(self.submit(block)?);
                    self.progress.add((have - start) as u64);
                    start = have;
                }
                if start > 0 {
                    buf.copy_within(start..have, 0);
                    have -= start;
                }
                if eof && have == 0 {
                    break;
                }
            }
        }
        self.files.push(FileEnt {
            path: item.rel.to_string_lossy().to_string(),
            mode: item.mode,
            secs: item.secs,
            nanos: item.nanos,
            size: item.size,
            blocks: ids,
        });
        Ok(())
    }

    fn build_index(&self, dirs: &[walk::DirItem], links: &[walk::LinkItem]) -> Vec<u8> {
        let mut out = Vec::new();
        out.push(1);
        varint::put(&mut out, self.files.len() as u64);
        for f in &self.files {
            varint::put_bytes(&mut out, f.path.as_bytes());
            varint::put(&mut out, f.mode as u64);
            varint::put(&mut out, zz(f.secs));
            varint::put(&mut out, f.nanos as u64);
            varint::put(&mut out, f.size);
            varint::put(&mut out, f.blocks.len() as u64);
            let mut prev = 0u32;
            for &b in &f.blocks {
                put_delta(&mut out, b, prev);
                prev = b;
            }
        }
        varint::put(&mut out, self.blocks.len() as u64);
        let mut prev_off = 0u64;
        for b in &self.blocks {
            varint::put(&mut out, b.off - prev_off);
            varint::put(&mut out, b.rec_len as u64);
            varint::put(&mut out, b.raw_len as u64);
            out.push(b.kind);
            if b.kind == KIND_REF {
                varint::put(&mut out, b.target as u64);
            }
            prev_off = b.off;
        }
        varint::put(&mut out, dirs.len() as u64);
        for d in dirs {
            varint::put_bytes(&mut out, d.rel.to_string_lossy().as_bytes());
            varint::put(&mut out, d.mode as u64);
            varint::put(&mut out, zz(d.secs));
            varint::put(&mut out, d.nanos as u64);
        }
        varint::put(&mut out, links.len() as u64);
        for l in links {
            varint::put_bytes(&mut out, l.rel.to_string_lossy().as_bytes());
            varint::put_bytes(&mut out, l.target.to_string_lossy().as_bytes());
            varint::put(&mut out, zz(l.secs));
            varint::put(&mut out, l.nanos as u64);
        }
        out
    }

    fn finish(mut self) -> io::Result<(W, u64)> {
        let n = self.next_id;
        self.drain_until(n)?;
        self.job_tx = None;
        for h in self.workers.drain(..) {
            let _ = h.join();
        }
        self.w.flush()?;
        Ok((self.w, self.pos))
    }
}

/// A block id in a file's span list is written as a signed difference from the
/// previous id, zigzagged so that both forward and backward jumps stay small.
fn put_delta(out: &mut Vec<u8>, cur: u32, prev: u32) {
    varint::put(out, zz(cur as i64 - prev as i64));
}

fn take_delta(r: &mut Reader<'_>, prev: u32) -> io::Result<u32> {
    let v = unzz(r.varint()?);
    let n = prev as i64 + v;
    if n < 0 || n > u32::MAX as i64 {
        return Err(varint::bad("block id out of range"));
    }
    Ok(n as u32)
}

/// Whether a file is one of ours, judged by its content rather than its name.
pub fn is_archive(p: &Path) -> bool {
    let Ok(mut f) = File::open(p) else {
        return false;
    };
    let mut m = [0u8; 6];
    f.read_exact(&mut m).is_ok() && m == MAGIC
}

pub fn create(inputs: &[PathBuf], out: Option<&Path>, opts: &Options) -> io::Result<Stats> {
    let started = std::time::Instant::now();
    if inputs.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no input given"));
    }
    let source = walk::scan(inputs, opts.follow)?;
    let out_path = match out {
        Some(p) => p.to_path_buf(),
        None => {
            let base = inputs[0].to_string_lossy().trim_end_matches('/').to_string();
            PathBuf::from(format!("{base}.cr"))
        }
    };
    if out_path.exists() && !opts.force {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} exists (use -f to overwrite)", out_path.display()),
        ));
    }
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&out_path)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", out_path.display())))?;
    let mut w = BufWriter::with_capacity(1 << 22, file);

    let mut header = Vec::with_capacity(12);
    header.extend_from_slice(&MAGIC);
    header.push(if opts.dedup { 1 } else { 0 });
    header.push(opts.block_shift);
    let hc = crc32c(&header);
    header.extend_from_slice(&hc.to_le_bytes());
    w.write_all(&header)?;

    let threads = opts.threads.max(1);
    let budget = if opts.memory > 0 { opts.memory } else { crate::sys::memory_budget() * 3 / 4 };
    let mut packer = Packer::new(
        w,
        header.len() as u64,
        opts.clone(),
        threads,
        budget,
        Progress::new(opts.progress, source.total_bytes()),
    );

    for item in &source.files {
        packer.add_file(item)?;
    }
    packer.progress.finish();

    let bytes_in = packer.raw_in;
    let dup_blocks = packer.dup_blocks;
    let index = packer.build_index(&source.dirs, &source.links);
    let index_off = packer.pos;
    let content_len = packer.content_len;
    let content_crc = packer.content.finish();
    packer.put(&index)?;
    let mut trailer = Vec::with_capacity(TRAILER_LEN as usize);
    trailer.extend_from_slice(&TRAILER_MAGIC);
    trailer.extend_from_slice(&index_off.to_le_bytes());
    trailer.extend_from_slice(&(index.len() as u32).to_le_bytes());
    trailer.extend_from_slice(&crc32c(&index).to_le_bytes());
    trailer.extend_from_slice(&content_len.to_le_bytes());
    trailer.extend_from_slice(&content_crc.to_le_bytes());
    packer.put(&trailer)?;

    let (mut w, pos) = packer.finish()?;
    w.flush()?;
    let f = w.into_inner().map_err(|e| e.into_error())?;
    f.sync_all()?;
    drop(f);

    Ok(Stats {
        files: source.files.len() as u64,
        blocks: 0,
        dup_blocks,
        bytes_in,
        bytes_out: pos,
        elapsed: started.elapsed().as_secs_f64(),
        peak_rss: crate::sys::peak_rss(),
    })
}

fn read_trailer(f: &mut File) -> io::Result<(u64, u32, u32, u64, u32)> {
    let len = f.metadata()?.len();
    if len < TRAILER_LEN {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a crush archive: too short"));
    }
    f.seek(SeekFrom::End(-(TRAILER_LEN as i64)))?;
    let mut t = [0u8; TRAILER_LEN as usize];
    f.read_exact(&mut t)?;
    if t[..4] != TRAILER_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a crush archive: no trailer",
        ));
    }
    let off = u64::from_le_bytes(t[4..12].try_into().unwrap());
    let len = u32::from_le_bytes(t[12..16].try_into().unwrap());
    let crc = u32::from_le_bytes(t[16..20].try_into().unwrap());
    let content_len = u64::from_le_bytes(t[20..28].try_into().unwrap());
    let content_crc = u32::from_le_bytes(t[28..32].try_into().unwrap());
    Ok((off, len, crc, content_len, content_crc))
}

pub fn open(archive: &Path) -> io::Result<(Index, File)> {
    let mut f = File::open(archive)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", archive.display())))?;
    let archive_len = f.metadata()?.len();
    let mut hdr = [0u8; 12];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut hdr)?;
    if hdr[..6] != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: not a crush archive", archive.display()),
        ));
    }
    if crc32c(&hdr[..8]) != u32::from_le_bytes(hdr[8..12].try_into().unwrap()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: header checksum does not match", archive.display()),
        ));
    }
    let (off, len, crc, content_len, content_crc) = read_trailer(&mut f)?;
    const MAX_INDEX: u32 = 1 << 30;
    if len > MAX_INDEX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "index is implausibly large"));
    }
    f.seek(SeekFrom::Start(off))?;
    let mut buf = vec![0u8; len as usize];
    f.read_exact(&mut buf)?;
    if crc32c(&buf) != crc {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: index checksum does not match", archive.display()),
        ));
    }
    let index = parse_index(&buf, content_len, content_crc, archive_len)?;
    Ok((index, f))
}

fn parse_index(buf: &[u8], content_len: u64, content_crc: u32, archive_len: u64) -> io::Result<Index> {
    let mut r = Reader::new(buf);
    let version = r.u8()?;
    if version != 1 {
        return Err(varint::bad(&format!("unsupported index version {version}")));
    }
    let nfiles = r.usize()?;
    let mut files = Vec::with_capacity(nfiles.min(1 << 20));
    for _ in 0..nfiles {
        let path = r.put_str()?.to_string();
        let mode = r.varint()? as u32;
        let secs = unzz(r.varint()?);
        let nanos = r.varint()? as u32;
        let size = r.varint()?;
        let nblocks = r.usize()?;
        let mut blocks = Vec::with_capacity(nblocks.min(1 << 24));
        let mut prev = 0u32;
        for _ in 0..nblocks {
            let b = take_delta(&mut r, prev)?;
            blocks.push(b);
            prev = b;
        }
        files.push(FileEnt { path, mode, secs, nanos, size, blocks });
    }
    let nblocks = r.usize()?;
    let mut blocks = Vec::with_capacity(nblocks.min(1 << 26));
    let mut prev_off = 0u64;
    for _ in 0..nblocks {
        let off = prev_off + r.varint()?;
        let rec_len = r.usize()?;
        let raw_len = r.usize()?;
        let kind = r.u8()?;
        let target = if kind == KIND_REF { r.usize()? as u32 } else { 0 };
        blocks.push(BlockEnt {
            off,
            rec_len: u32::try_from(rec_len).map_err(|_| varint::bad("block record too long"))?,
            raw_len: u32::try_from(raw_len).map_err(|_| varint::bad("block too long"))?,
            kind,
            target,
            crc: 0,
        });
        prev_off = off;
    }
    let ndirs = r.usize()?;
    let mut dirs = Vec::with_capacity(ndirs.min(1 << 20));
    for _ in 0..ndirs {
        let path = r.put_str()?.to_string();
        let mode = r.varint()? as u32;
        let secs = unzz(r.varint()?);
        let nanos = r.varint()? as u32;
        dirs.push(DirEnt { path, mode, secs, nanos });
    }
    let nlinks = r.usize()?;
    let mut links = Vec::with_capacity(nlinks.min(1 << 20));
    for _ in 0..nlinks {
        let path = r.put_str()?.to_string();
        let target = r.put_str()?.to_string();
        let secs = unzz(r.varint()?);
        let nanos = r.varint()? as u32;
        links.push(LinkEnt { path, target, secs, nanos });
    }
    Ok(Index {
        files,
        dirs,
        links,
        blocks,
        content_len,
        content_crc,
        archive_len,
    })
}

fn read_block(f: &mut File, index: &Index, id: u32) -> io::Result<Vec<u8>> {
    let mut cur = id;
    for _ in 0..8 {
        let ent = index
            .blocks
            .get(cur as usize)
            .ok_or_else(|| varint::bad("block id outside the index"))?;
        f.seek(SeekFrom::Start(ent.off))?;
        let mut rec = vec![0u8; ent.rec_len as usize];
        f.read_exact(&mut rec)?;
        let r = parse_record(&rec)?;
        if r.kind == KIND_REF {
            cur = r.target;
            continue;
        }
        let raw = engine::decompress(r.kind, r.payload, r.raw_len)?;
        if raw.len() != r.raw_len {
            return Err(varint::bad("block decoded to the wrong length"));
        }
        if crc32c(&raw) != r.crc {
            return Err(varint::bad("block checksum does not match"));
        }
        return Ok(raw);
    }
    Err(varint::bad("reference chain runs too deep"))
}

fn matches(include: &[String], path: &str) -> bool {
    if include.is_empty() {
        return true;
    }
    include.iter().any(|p| {
        let p = p.trim_end_matches('/');
        path == p || path.starts_with(&format!("{p}/")) || format!("{path}/").starts_with(&format!("{p}/"))
    })
}

/// A stored path is only ever written below the output directory: absolute
/// paths and `..` are refused rather than normalised into something else.
fn safe_rel(p: &str) -> io::Result<PathBuf> {
    let path = Path::new(p);
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => {
                return Err(varint::bad(&format!("refusing unsafe path in archive: {p}")));
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(varint::bad(&format!("empty path in archive: {p}")));
    }
    Ok(out)
}

pub fn list(archive: &Path, include: &[String], verbose: bool) -> io::Result<u64> {
    let (index, _f) = open(archive)?;
    let mut out = io::stdout().lock();
    let mut total = 0u64;
    for f in &index.files {
        if !matches(include, &f.path) {
            continue;
        }
        total += f.size;
        writeln!(out, "{:>14}  {}", f.size, f.path)?;
    }
    if verbose {
        let mut engines: HashMap<&'static str, u64> = HashMap::new();
        for b in &index.blocks {
            *engines.entry(engine::kind_name(b.kind)).or_default() += 1;
        }
        let mut names: Vec<_> = engines.into_iter().collect();
        names.sort();
        let ratio = if index.content_len > 0 {
            index.content_len as f64 / index.archive_len as f64
        } else {
            0.0
        };
        writeln!(
            out,
            "{} files, {} blocks ({}), {} -> {} ({:.2}x)",
            index.files.len(),
            index.blocks.len(),
            names
                .iter()
                .map(|(k, v)| format!("{k} {v}"))
                .collect::<Vec<_>>()
                .join(", "),
            human(index.content_len),
            human(index.archive_len),
            ratio
        )?;
    }
    Ok(total)
}

pub fn test(archive: &Path, opts: &Options) -> io::Result<Stats> {
    let started = std::time::Instant::now();
    let (index, mut f) = open(archive)?;
    let mut progress = Progress::new(opts.progress, index.content_len);
    let mut content = Crc32c::new();
    let mut len = 0u64;
    for id in 0..index.blocks.len() as u32 {
        let raw = read_block(&mut f, &index, id)?;
        content.update(&raw);
        len += raw.len() as u64;
        progress.add(raw.len() as u64);
    }
    progress.finish();
    if len != index.content_len {
        return Err(varint::bad("archive content length does not match its trailer"));
    }
    if content.finish() != index.content_crc {
        return Err(varint::bad("archive content checksum does not match its trailer"));
    }
    Ok(Stats {
        files: index.files.len() as u64,
        blocks: index.blocks.len() as u64,
        dup_blocks: index.blocks.iter().filter(|b| b.kind == KIND_REF).count() as u64,
        bytes_in: index.content_len,
        bytes_out: index.archive_len,
        elapsed: started.elapsed().as_secs_f64(),
        peak_rss: crate::sys::peak_rss(),
    })
}

pub fn extract(archive: &Path, out: Option<&Path>, include: &[String], opts: &Options) -> io::Result<Stats> {
    let started = std::time::Instant::now();
    let (index, mut f) = open(archive)?;
    let root = out.unwrap_or(Path::new(".")).to_path_buf();
    fs::create_dir_all(&root)?;
    let mut progress = Progress::new(opts.progress, index.content_len);
    let mut written = 0u64;
    let mut files = 0u64;

    for d in &index.dirs {
        if !matches(include, &d.path) {
            continue;
        }
        let rel = safe_rel(&d.path)?;
        fs::create_dir_all(root.join(&rel))?;
    }

    for e in &index.files {
        if !matches(include, &e.path) {
            continue;
        }
        let rel = safe_rel(&e.path)?;
        let dest = root.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut w = BufWriter::with_capacity(1 << 20, File::create(&dest)?);
        let mut have = 0u64;
        for &id in &e.blocks {
            let raw = read_block(&mut f, &index, id)?;
            w.write_all(&raw)?;
            have += raw.len() as u64;
            progress.add(raw.len() as u64);
        }
        w.flush()?;
        drop(w);
        if have != e.size {
            return Err(varint::bad(&format!(
                "{} came out {} bytes, the index says {}",
                e.path, have, e.size
            )));
        }
        fs::set_permissions(&dest, fs::Permissions::from_mode(e.mode))?;
        let _ = fstime::set_mtime(&dest, e.secs, e.nanos, false);
        written += have;
        files += 1;
    }

    for l in &index.links {
        if !matches(include, &l.path) {
            continue;
        }
        let rel = safe_rel(&l.path)?;
        let dest = root.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let _ = fs::remove_file(&dest);
        std::os::unix::fs::symlink(&l.target, &dest)?;
        let _ = fstime::set_mtime(&dest, l.secs, l.nanos, true);
    }

    // Directory modes and times last: writing a file inside a directory changes
    // its modification time, and a read-only directory cannot receive one.
    let mut dirs: Vec<&DirEnt> = index
        .dirs
        .iter()
        .filter(|d| matches(include, &d.path))
        .collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.path.matches('/').count()));
    for d in dirs {
        let rel = safe_rel(&d.path)?;
        let p = root.join(&rel);
        fs::set_permissions(&p, fs::Permissions::from_mode(d.mode))?;
        let _ = fstime::set_mtime(&p, d.secs, d.nanos, false);
    }
    progress.finish();

    Ok(Stats {
        files,
        blocks: index.blocks.len() as u64,
        dup_blocks: index.blocks.iter().filter(|b| b.kind == KIND_REF).count() as u64,
        bytes_in: index.archive_len,
        bytes_out: written,
        elapsed: started.elapsed().as_secs_f64(),
        peak_rss: crate::sys::peak_rss(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuse_unsafe_paths() {
        assert!(safe_rel("../etc/passwd").is_err());
        assert!(safe_rel("/etc/passwd").is_err());
        assert_eq!(safe_rel("a/b").unwrap(), PathBuf::from("a/b"));
    }

    #[test]
    fn include_matching_respects_component_boundaries() {
        let inc = vec!["photos".to_string()];
        assert!(matches(&inc, "photos/a.jpg"));
        assert!(matches(&inc, "photos"));
        assert!(!matches(&inc, "photos2/a.jpg"));
    }
}
