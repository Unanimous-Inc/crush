# crush

A lossless compressor, written in tandem: its own container, an LZ engine, a
BWT engine, a per-block chooser, content-defined blocks deduplicated across
files, multi-file archives with directories, symlinks, modes and times,
deflate recompression for gzip and zip archives, and a command line. The
roadmap (rANS literals, parallel block workers) is on `ref/rust-reference`,
which holds the Rust implementation the port started from — a reference to
port from, never an alternative build.
That branch does not build as committed; the tandem BWT stream is pinned
against an independent Python port instead (see
[docs/FORMAT.md](docs/FORMAT.md#bwt-payload)).

Version 0.3.1.

## Install

crush installs from its release, in one line, into `~/.local/bin`:

```sh
curl -fsSL https://raw.githubusercontent.com/Unanimous-Inc/crush/main/install.sh | sh
```

The script reads the machine (Linux x86-64, macOS arm64, macOS x86-64; there is
no Windows build), downloads that release tarball, checks it against the
release's `SHA256SUMS`, puts `crush` in `$CRUSH_PREFIX/bin` (default
`~/.local/bin`), prints the version and names the PATH line to add when the
prefix is not on it. A named release and a system-wide prefix:

```sh
curl -fsSL https://raw.githubusercontent.com/Unanimous-Inc/crush/main/install.sh | CRUSH_VERSION=0.3.1 sh
curl -fsSL https://raw.githubusercontent.com/Unanimous-Inc/crush/main/install.sh | CRUSH_PREFIX=/usr/local sh
```

The same script travels with each release, so a pinned release can be installed
from its own copy:
`https://github.com/Unanimous-Inc/crush/releases/download/v0.3.1/install.sh`.

By hand: download the tarball for the machine (os `linux` or `macos`, arch
`x86_64` or `arm64`) and `SHA256SUMS` from the release, check the tarball
against the sums, untar it and put the `crush` inside on the PATH.

```sh
base=https://github.com/Unanimous-Inc/crush/releases/download/v0.3.1
curl -fsSL -O "$base/crush-0.3.1-linux-x86_64.tar.gz" -O "$base/SHA256SUMS"
sha256sum -c SHA256SUMS --ignore-missing
tar -xzf crush-0.3.1-linux-x86_64.tar.gz
install -m 755 crush ~/.local/bin/crush
crush --version    # crush 0.3.1
```

`CRUSH_TARBALL=/path/to/crush-0.3.1-linux-x86_64.tar.gz CRUSH_SUMS=/path/to/SHA256SUMS sh install.sh`
installs from a tarball already on disk, checking it against the sums when they
are given.

### With loki

crush is also a [loki](https://github.com/Unanimous-Inc/loki) package, so it can
be installed from the catalog and built by the project's own compiler:

```sh
loki install crush              # the library: import { compress, extract } from "crush"
loki install --global crush     # the same, plus crush on $LOKI_PREFIX/bin
```

The package's `loki.toon` names the binary target as well (`bin`, the artefact
loki builds `src/main.tdm` to), which is what puts `crush` on the PATH.

### How the release is cut

`make package` (or `packaging/package.sh <binary> [outdir]`) makes the platform
tarball `crush-<VERSION>-<os>-<arch>.tar.gz` in `dist/`, and
`packaging/loki-package.sh` makes the loki package `crush-<VERSION>.tar.gz`
(`package.tdm`, `loki.toon`, `src/`, `tests/`). `.github/workflows/release.yml`
builds it all from a `vX.Y.Z` tag whose `VERSION` file says `X.Y.Z`: it checks
the tag is on `main` and unreleased, builds the three binaries, checks each one
answers `--version`, `--help` and `info` and round-trips a file before
packaging, and publishes the tarballs with `SHA256SUMS` and `install.sh`.
`tests/install.sh` runs the packaging and the installer into a temporary prefix,
`tests/loki-package.sh` checks the package layout and manifest, and
`tests/workflow.sh` checks the release workflow itself (three platforms, no
Windows, the compiler version `package.tdm` names). Each build
job prints the tandem commit it built the compiler from (and the Linux job
attaches it beside the artifacts), so the release notes name the compiler commit
too.

## Build and run

A Tandem compiler: the tree is written in the 4.13.0 dialect (`number`, `this`
as the receiver, no explicit receiver parameter), so the released Tandem 4.13.0
builds it and `package.tdm` names `compiler = "4.13.0"`. The compiler installs
in one line (`curl -fsSL
https://raw.githubusercontent.com/Unanimous-Inc/tandem/main/install.sh | sh`)
or from the [tandem 4.13.0 release](https://github.com/Unanimous-Inc/tandem/releases/tag/v4.13.0);
tandem main builds the same tree.

```sh
make            # tandem build src/main.tdm -o bin/crush
make test       # the CLI round trip and tree test, the library test, the install, package and workflow tests, the rANS, BWT, splitter and deflate tests
```

```
crush a <path>... [-o out.cr]    archive files and directories (default output: <path>.cr for one path, out.cr for several)
crush x <archive.cr> [-o dir] [-i path]...   extract (with -i: only the matching files)
crush l [-v] [-i path]... <archive.cr>        list what an archive holds (-v: each block's engine)
crush t <archive.cr>             test an archive's integrity, naming the first bad entry
crush z <file> [-o out]          recompress the deflate streams in a gzip or zip (default output: <file>.crush)
crush info                       show the machine and the engines
crush --version                  print the version
```

Flags:

| flag | meaning |
|---|---|
| `-o PATH` | output path |
| `-i PATH` | with `x` or `l`: only entries matching PATH (a file exactly, or a folder and everything under it); repeatable |
| `-f` | overwrite an existing output archive (`a`, `z`) or existing files on extraction (`x`) |
| `-q` | print no summary lines |
| `-p`, `--progress` | with `a`: a progress line on stderr (rewritten on a terminal, one line every 5 s on a pipe) |
| `-h`, `--help` | print the usage |
| `--version` | print the version (`crush 0.3.1`) |
| `-` | as a path: the standard input for `a`, `x`, `l`, `t`, `z`; `-o -` writes to the standard output |
| `--` | the rest of the arguments are paths, even if they start with `-` |
| `--engine NAME` | `auto` (default: the smaller of LZ and BWT per block), `lz`, `bwt` or `store` |
| `--block-shift N` | log2 of the average block size, clamped to 16..28 (default 19) |
| `--level N` | LZ parse effort 1..9 (default 3; 4 and up add lazy matching) |
| `--no-dedup` | store repeated blocks again instead of referencing them |

Single-letter flags combine, as in `-pf` or `-qp`; `-o` and `-i` take the rest
of the word (`-ofoo.cr`) or the next argument (`-o foo.cr`) as their value.

## Use it as a library

`src/crush.tdm` is the package entry (`loki.toon` names it), so a project
that resolves the loki catalog entry can import it by name:

```tandem
import { compress, extract, list, verify } from "crush";
```

| call | answers |
|---|---|
| `compress(data: number[], name: string): number[]` | a `.cr` archive holding one file called `name` |
| `compressFiles(files: FileSpec[]): number[]` | one archive holding several files, each `{ path, data, mode, mtime }` |
| `compressTree(tree: TreeSpec): number[]` | one archive holding `{ files, dirs, links }` with modes and times |
| `compressTreeOpts(tree: TreeSpec, opts: Options): number[]` | the same with `{ blockShift, engine, dedup, level }`; `compressFilesOpts` is the files-only form |
| `compressTreeProgress(tree: TreeSpec, opts: Options, tick: (done: number, total: number) => void): number[]` | the same, calling `tick(codedBytes, totalBytes)` after every block; the archive is byte-identical |
| `defaultOptions(): Options` | `{ blockShift: 19, engine: ENGINE_AUTO, dedup: true, level: 3 }`; the engine ids are `ENGINE_AUTO`, `ENGINE_STORE`, `ENGINE_LZ`, `ENGINE_BWT` |
| `extract(blob: number[]): Entry[]` | `{ path, data, mode, mtime, uid, gid }` for every file, checksums and sizes verified |
| `list(blob: number[]): FileInfo[]` | `{ path, size, mode, mtime, uid, gid }` for every file, without decoding a block |
| `matches(path: string, filters: string[]): boolean` | whether a path matches a filter: the same path, or a folder prefix (`dir` or `dir/` matches `dir/a` and `dir/sub/b`, not `dir2/a`); `.` or `""` matches everything |
| `listSelected(blob: number[], filters: string[]): FileInfo[]` | the files matching the filters, without decoding a block |
| `extractSelected(blob: number[], filters: string[]): Entry[]` | the files matching the filters, decoding only their blocks |
| `dirs(blob: number[]): DirInfo[]` | `{ path, mode, mtime, uid, gid }` for every directory |
| `links(blob: number[]): LinkInfo[]` | `{ path, target, mtime, uid, gid }` for every symlink |
| `hardLinks(blob: number[]): HardInfo[]` | `{ path, target }` for every hard link: a second name for the file stored under `target` |
| `verify(blob: number[]): boolean` | decodes every block, checks each CRC and the trailer's content length and CRC; throws on a damaged archive |
| `checkArchive(blob: number[]): Check` | `{ ok, files, blocks, fault }` without extracting: every block's CRC and length, each file's size against its blocks, the trailer; `fault` names the first bad entry (`block 3 (src/a.txt): crc mismatch`, `trailer: ...`, `index: ...`) |
| `blocks(blob: number[]): BlockInfo[]` | `{ kind, rawSize, encSize, target }` for every block record, in file order |
| `kindName(kind: number): string` | the engine name for a block kind: `store`, `lz`, `bwt`, `dup` |

`mtime` is a double in seconds since the Unix epoch; `mode` is the permission
bits (`st_mode & 0o7777`); `uid` and `gid` are -1 when the archive does not
record them. A `FileSpec`, `DirSpec` or `LinkSpec` may carry `uid` and `gid`
to store an owner, and `TreeSpec.hard` lists `{ path, target }` hard links. `src/walk.tdm` is the directory walker the command
line uses: `collect(paths: string[]): WalkResult` turns paths on disk into a
`TreeSpec` plus a count of skipped entries.

`src/main.tdm` is the command line and only wraps those.

## What works today

* `.cr` container v1: header, self-describing block records with CRC-32C, an
  index at the end, and a trailer carrying the index offset, its CRC, and the
  whole-archive length and CRC. Spec: [docs/FORMAT.md](docs/FORMAT.md).
* LZ engine: hash-chain match finder, four repeat distances, an adaptive binary
  range coder over the token grammar the Rust oracle also uses.
* BWT engine (`src/bwt.tdm`): suffix sort by prefix doubling, Manber-Myers
  (one counting sort per round), move-to-front, zero-run coding in bijective
  base 2, and a four-context rANS coder. The stream layout is in
  [docs/FORMAT.md](docs/FORMAT.md#bwt-payload).
* Per-block chooser: each block is coded with both LZ and BWT and the smaller
  payload is kept; a block that does not shrink is stored. `crush l -v` shows
  the engine and sizes of every block.
* Content-defined blocks (`src/cdc.tdm`): a 32-bit gear rolling hash cuts at
  an average of 512 KiB (expected block 256 KiB, bounded to 128 KiB..2 MiB),
  so a shifted copy of a file cuts at the same places. A block is stored once
  and referenced when its CRC-32C, a second 32-bit hash and its length all
  match a block already stored; the table is shared by every file in the
  archive.
* Multi-file archives: `crush a <path>...` walks files, directories and
  symlinks (never following a link), stores paths, modes, times and owners,
  keeps a second name for one inode as a hard link (the bytes are stored
  once), and
  sorts the index by (extension, path) so two runs over the same tree give
  the same archive. `crush x` recreates the directories, files, modes, times
  and symlinks, and refuses an entry whose path is absolute or has a `..`
  component. Paths are UTF-8 bytes in the index.
* Options: `--engine auto|lz|bwt|store` picks the coder (a named engine that
  does not shrink a block stores it), `--block-shift N` sets the average
  block size (clamped 16..28, recorded in the header), `--no-dedup` stores
  repeated blocks again, and `--level N` (1..9, default 3) sets the LZ parse
  effort: the chain depth and match length the search stops at, and from
  level 4 a lazy match. The library takes the same four in `Options`.
* Integrity and streams: `crush t` checks the header, index, every block's CRC
  and length, each file's size and the trailer, and names the first entry that
  fails (`block 3 (src/a.txt): crc mismatch`). `-` is the standard input for
  `a`, `x`, `l`, `t` and `z`, and `-o -` the standard output, so
  `crush a - -o - | crush x - -o dir` works; a streamed archive holds one file
  called `stdin`.
* The command line reports on itself: `crush --version` prints the version,
  `crush info` the cpu, memory, engines and format, `--help` the usage; short
  flags combine (`-pf`), `-o` and `-i` take attached values (`-ofoo.cr`), and
  `-p` prints a progress line on stderr while `crush a` codes a block.
* Selective extraction and listing: `crush l -i PATH` and `crush x -i PATH`
  take a file or a folder (repeatable), decode only the matching files' blocks
  and write nothing else. `crush a`, `crush x` and `crush z` refuse to
  overwrite an existing output without `-f`, `-q` silences the summary lines,
  and `--` ends the flags.
* Deflate recompression (`crush z`, `src/deflate.tdm`, `src/gzip.tdm`,
  `src/zip.tdm`): a gzip member's deflate body or a zip entry's deflate body
  is inflated, re-deflated smaller (hash-chain LZ77 with lazy matching and
  package-merge Huffman codes), and kept only when the new stream is smaller
  and inflates back to the same bytes. A multi-member gzip is rewritten member
  by member, and a zip64 archive is read through its zip64 end record and
  zip64 extra fields and written back as zip64 when the result needs it. The
  gzip header and CRC/length trailer and the zip names, extra fields,
  comments, times and attributes are kept, so the rewritten archive still
  unpacks to the same files. Spec:
  [docs/FORMAT.md](docs/FORMAT.md#deflate-recompression).

* Install and release: `packaging/package.sh` packs a built binary as
  `crush-<VERSION>-<os>-<arch>.tar.gz` (Linux x86-64, macOS arm64 and Intel),
  `packaging/loki-package.sh` packs the loki package `crush-<VERSION>.tar.gz`,
  `install.sh` downloads the tarball for the machine and checks it against the
  release's `SHA256SUMS` before installing `crush` into `$CRUSH_PREFIX/bin`, and
  `.github/workflows/release.yml` builds, smoke-tests and publishes all of it
  from a `vX.Y.Z` tag with the installer attached. The package manifest
  (`package.tdm`, `loki.toon`) also names the binary target, so a loki install
  puts `crush` on the PATH.

## What is not there yet

* Deflate recompression covers gzip (single- or multi-member) and zip
  archives, including zip64 archives; encrypted zip entries are copied through
  unchanged. A zip64 entry whose size or offset is past 4 GiB is written with
  zip64 extra fields but has not been exercised at that size (the rewrite
  holds the archive in memory).
* Worker threads: the tandem build is single-threaded and has no `-j`, so a
  block never codes in parallel (`-p` shows how far a single thread has got).
* Windows: the release carries Linux x86-64 and macOS (arm64, x86_64) binaries
  only; `install.sh` refuses any other system.
* Hard links are records in the index and come back as links; ownership
  (uid/gid) is stored for every entry and restored when the process may set
  it. A symlink's own mtime is not restored on extraction.

## Measured

The BWT stage bench (`bench/bwt-stages.tdm`) times each stage on one 256 KiB
block of generated text; `bench/bwt-compare.sh <before> <after> 3` runs two
builds interleaved and prints the load beside each run. On the same block,
before and after the Manber-Myers suffix sort, at load 47-51 (3 interleaved
reps, medians):

| stage | before | after |
|---|---|---|
| suffix sort | 876 ms | 505 ms (1.73x) |
| `bwtCompress` (sort, transform, MTF, runs, rANS) | 921 ms | 495 ms (1.86x) |
| `bwtDecompress` | 89 ms | 68 ms (unchanged code, noise) |

The archive bytes are identical before and after: the stream format did not
change. 1 MiB of `/usr/share/doc` text (the first 1,048,576 bytes of the
corpus `bench/corpora.sh` builds), single-threaded, at load 60-74 (3
interleaved reps, medians):

| build | archive | ratio | compress |
|---|---|---|---|
| before (two counting sorts per round) | 190,626 | 5.50x | 12.6 s |
| after (Manber-Myers, one counting sort per round) | 190,626 | 5.50x | 10.0 s (1.26x) |

All four 256 KiB blocks chose BWT. The archive time is now mostly the LZ pass
the chooser runs on every block; the BWT pass is about 0.5 s per 256 KiB
block. A 1.33 MB corpus from the same tree gave 259,896 bytes (5.13x) in
16.9 s before and 14.0 s after (load 59 and 56): five blocks BWT, the last
22.5 KB block LZ. `bench/engines.sh <file>` prints the same per-block table
for any file.

Historical rows, before the BWT engine and while the reference branch still
built: LZ alone gave 217,666 bytes (4.82x) in 1.62 s on the same recipe, and
the Rust oracle at level 1 gave 178,137 bytes (5.89x) in 0.050 s.

Deflate recompression (`crush z`) on the same 1 MiB slice, single-threaded,
load 12-13, outputs checked with Python's `gzip` and `zipfile`:

| input | before | after | time |
|---|---|---|---|
| gzip, zlib level 1 | 342,608 | 223,753 (1.53x smaller) | 1.47 s |
| gzip, zlib level 6 | 222,758 | refused: no smaller rewrite | 1.11 s |
| zip, one level-1 and one level-6 entry | 565,536 | 446,679 (1 of 2 entries rewritten) | 2.63 s |

The level-6 gzip is refused because the encoder does not beat zlib's level 6
on this text; the level-1 stream is what recompression is for.

Multi-member gzip and zip64 archives through `crush z` on the same 1 MiB
slice, single-threaded, 3 reps, load 13-14 (user time is the median; wall
time moved between 1.6 s and 3.2 s with the load), outputs checked with
Python's `gzip` and `zipfile`:

| input | before | after | user time |
|---|---|---|---|
| gzip, two level-1 members | 343,356 | 224,669 (1.53x smaller) | 1.59 s |
| zip64, one level-1 entry | 342,728 | 223,851 (1.53x smaller) | 1.54 s |
| zip, 65,536 stored entries (zip64 end record) | 5,745,046 | 5,745,046 (0 rewritten) | 0.43 s |

The 65,536-entry archive has nothing to recompress; the rewrite is measured
because its end record needs the zip64 form, and the output is a zip64
archive Python's `zipfile` reads back with every entry.

Engine, block shift and dedup options on the same 1 MiB slice and tree,
single-threaded, 3 reps, load 8.7-19.7 (user time is the median; wall time
moved between 4.5 s and 14.4 s with the load):

| run | archive | user time |
|---|---|---|
| `--engine auto` (default, shift 19) | 193,561 | 6.74 s |
| `--engine lz` | 218,382 | 3.60 s |
| `--engine bwt` | 193,561 | 2.86 s |
| `--engine store` | 1,048,765 | 0.59 s |
| `--block-shift 16` (auto) | 256,671 | 6.68 s |
| `--block-shift 21` (auto) | 173,327 | 6.96 s |
| tree, `--no-dedup` | 580,709 | 16.56 s |

Every block of the slice chose BWT, so `--engine bwt` gives the same archive
as the chooser in 2.4x less user time; `--engine lz` is faster still but 13%
larger. Shift 21 (average 2 MiB) is 10% smaller than the default 19 on this
text at the same user time; shift 16 is 33% larger. The tree without dedup is
580,709 bytes in 16.56 s user time against 235,051 bytes in 8.94 s with it.

Content-defined blocks and multi-file archives, on the same 1 MiB slice and a
tree built from it, single-threaded, 3 interleaved reps, load 17-22 (user time
is the median of the three; wall time moved between 7.6 s and 15.1 s with the
load):

| run | archive | user time |
|---|---|---|
| one file, fixed 256 KiB cuts (before) | 190,626 | 6.31 s |
| one file, content-defined cuts (after) | 193,561 | 6.85 s |
| four files, 3,146,734 bytes, one archive (after) | 235,051 | 8.94 s |

The single file is 1.5% larger and 8% slower in user time with content-defined
cuts: the cuts land at less convenient places for BWT on this text. The tree
is `a.txt` (the slice), `sub/b.txt` (a copy of it), `sub/c.txt` (a 1000-byte
prefix followed by the slice) and `note.txt`; 10 of its 16 blocks are
references, so the 3.15 MB tree is 235,051 bytes (13.4x) in 8.94 s. The same
four files as separate archives with the fixed-cut build are 572,326 bytes
(190,626 + 190,626 + 190,989 + 85), 2.43x larger.

Selective extraction on the same four-file tree (a 235,118-byte archive),
single-threaded, 3 reps, load 1.4-2.8 (user time is the median):

| run | bytes written | user time |
|---|---|---|
| `crush x tree.cr -o dir` (whole archive) | 3,146,734 | 0.348 s |
| `crush x tree.cr -o dir -i tree/a.txt` | 1,048,576 | 0.115 s |
| `crush x tree.cr -o dir -i tree/sub` | 2,098,152 | 0.221 s |

`-i` decodes only the blocks of the files it was asked for: one file comes out
in a third of the time and the two-file folder in two thirds, and nothing else
is written. `crush l -i tree/a.txt` lists one line in 2 ms without decoding a
block.

LZ level (`--engine lz --level N`) on the same 1 MiB slice,
single-threaded, 3 reps, load 3.9-10.4 (user time is the median; `bench/levels.sh`
prints the size of every level):

| level | archive | user time |
|---|---|---|
| 1 (8 links, nice 48) | 229,663 | 2.73 s |
| 3 (default: 32 links, nice 96) | 218,376 | 3.16 s |
| 6 (96 links, lazy) | 209,182 | 3.48 s |
| 9 (256 links, lazy) | 207,864 | 4.84 s |

Level 9 is 9.5% smaller than level 1 and 4.8% smaller than the default level 3
at 1.5x the user time of the default; the lazy match is what most of the step
from 3 to 4 buys, and each further level adds a few hundred bytes. Level 3
gives the same parse the engine had before the flag existed.

`crush info` on the build box, and `-p` on the same 1 MiB slice, single-threaded,
3 reps, load 7.9-9.3 (user time is the median):

```
crush 0.3.1
cpu        Intel(R) Core(TM) i7-7600U CPU @ 2.80GHz
cores      4
memory     16.5 GB total, 3.6 GB free
engines    store, lz, bwt (chosen per block by size)
format     crush container v1, crc-32c per block and over the whole archive
options    block shift 19 (average 512 KiB), LZ level 3, dedup on
```

| run | archive | user time |
|---|---|---|
| `crush a slice.bin -o out.cr -q` | 193,555 | 5.83 s |
| the same with `-p` (stderr to /dev/null) | 193,555 | 5.48 s |

The progress line costs nothing measurable, and the archive with `-p` is the
same bytes as without: on a pipe it prints `crush: 12.3%  1.0 MB / 8.0 MB
12.3 MB/s` as blocks finish (the first tick at once, then at most one every
5 s; on a terminal the line is rewritten in place).

Hard links and ownership on a tree of a 1 MiB slice `src/a.txt`, a hard link
`src/hard.txt` to it and an ordinary copy `src/copy.txt`, single-threaded,
load 5-9:

| run | archive | user time |
|---|---|---|
| `crush a src -o tree.cr` (a.txt, hard.txt, copy.txt) | 193,725 | 7.71 s |
| `crush x tree.cr -o out` | 2,098,152 bytes written | 0.39 s |

The hard link is a 20-byte record (`hard  src/hard.txt -> src/a.txt`) and the
copy is a block reference, so the 3.1 MB tree is 193,725 bytes. Extraction
writes two files and links them: both come back with link count 2 on one
inode, and the owner recorded in the index is restored to each entry.

Integrity on the same 1 MiB slice (`sl.cr`, 193,560 bytes), single-threaded,
3 reps, load 8.9-14.9 (user time is the median):

| run | user time |
|---|---|
| `crush t sl.cr` | 0.61 s |
| `crush x sl.cr -o dir` | 0.20 s |

`crush t` decodes every block and checks two CRCs over the content (the block's
own and the whole-archive one), so it costs about three times the extraction of
the same archive.

Streams: `crush a slice.bin -o - -q | crush x - -o dir -q` on the same 1 MiB
file, 3 reps, load 8.9-14.9: 6.64 s user (one compress and one extract with
nothing on disk in between), and the file that comes out is byte-identical to
the input. Archiving from `-` stores one file called `stdin`; archiving a path
keeps the path's name.
