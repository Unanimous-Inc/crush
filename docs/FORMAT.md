# The crush container (`.cr`), version 1

A `.cr` file is a header, a run of self-describing block records, an index, and a
fixed trailer. All integers are little-endian; "varint" is unsigned LEB128.

```
+----------------+---------------------+-------------------+--------------+
| header (12 B)  | block record, ...   | index             | trailer (32) |
+----------------+---------------------+-------------------+--------------+
```

## Header

| bytes | field | meaning |
|---|---|---|
| 0..6 | magic | `43 52 55 53 48 01` = `CRUSH` + container version 1 |
| 6 | flags | bit 0: blocks may reference earlier identical blocks (dedup on) |
| 7 | log2_block | log2 of the average content-defined block size, 16..28 (19 by default) |
| 8..12 | header CRC | CRC-32C of bytes 0..8 |

A reader rejects a header whose checksum does not match, and judges a file to be
a crush archive by this magic rather than by its name.

## Block record

Each record describes one block of original content:

| field | type | meaning |
|---|---|---|
| kind | u8 | 0 unused, 1 stored, 2 LZ, 3 BWT, 4 reference |
| raw_len | varint | length of the block before compression |
| enc_len | varint | length of the payload that follows |
| crc | u32 | CRC-32C of the *original* bytes of this block |
| target | varint | only when kind = 4: the id of the block this one duplicates |
| payload | enc_len bytes | the coded block (empty for a reference) |

Block ids are sequential from 0 in file order. A reference always points at an
earlier block that is not itself a reference, so resolution is one step.

A block whose coded form is not smaller than its input is stored (kind 1), so an
archive is never larger than its content plus records and index.

## Index

The index is written after the blocks and before the trailer. It carries its own
CRC-32C in the trailer.

| field | type | meaning |
|---|---|---|
| index version | u8 | 2 (1 is read too: no ownership, no hard links) |
| file count | varint | |
| per file: path | string | varint length + UTF-8 bytes, relative, `/` separated |
| mode | varint | permission bits |
| uid | varint | owner id + 1; 0 means the archive does not say |
| gid | varint | group id + 1; 0 means the archive does not say |
| mtime seconds | varint | zigzag-encoded i64 since the Unix epoch |
| mtime nanoseconds | varint | |
| size | varint | original length in bytes |
| block count | varint | |
| block ids | varint × n | zigzag delta from the previous id, first from 0 |
| block count | varint | |
| per block: offset | varint | delta from the previous record's offset |
| record length | varint | bytes of the whole record including its header |
| raw length | varint | |
| kind | u8 | as in the record |
| target | varint | only when kind = 4 |
| directory count | varint | |
| per directory: path, mode, uid, gid, mtime seconds, mtime nanoseconds | as above | |
| symlink count | varint | |
| per symlink: path, target, uid, gid, mtime seconds, mtime nanoseconds | strings as above | |
| hard link count | varint | |
| per hard link: path, target | strings as above | |

A hard link is a second name for a file stored under `target`; its bytes are
not stored again. Extraction makes it with `link(2)` after the target is
written, so the two names share one inode. Ownership is stored for every entry
(uid and gid as a varint of the id plus one, so zero means "not stored") and
restored on extraction: `chown` before `chmod`, because changing the owner
clears the set-user-id and set-group-id bits, and `chown` failures (a process
that may not give a file away) are ignored, as tar does.

Files, directories and symlinks are sorted by (extension, path) so that similar
content sits near itself and two runs over the same tree give the same index.
The extension is the part after the last dot of the file's name, lowercased,
empty when there is none; directories and symlinks sort by path alone.

The tandem build writes this layout field for field: the mode is the
permission bits (`st_mode & 0o7777`), the mtime is the file's modification
time split into whole seconds (zigzagged, so a time before 1970 stays one
varint) and nanoseconds, and a file's block ids are zigzag deltas from the
previous id, the first from 0. A reference block's id is a real block id, so
the delta can step backwards. Paths are UTF-8 bytes; the reader decodes them
back to code points, so a non-ASCII name survives the round trip.

### Stored paths

A stored path is relative and `/`-separated. A relative input keeps its shape
minus a leading `./` and a trailing `/`; an absolute input is stored by its
last component only (`/tmp/foo/bar` becomes `bar`), so an archive never
carries an absolute path. `.` stores its children at the top level with no
entry for the directory itself. Symlinks are stored as links with their
target string and never followed, so a link to a directory does not pull the
directory in twice. Sockets, fifos and devices are left out and counted as
skipped.

Extraction refuses an entry whose path is absolute or has a `..` component,
before writing anything, so a hostile archive cannot write outside the output
directory.

A selective extractor (`extractSelected`, `crush x -i PATH`) reads the index,
keeps the files whose path matches a filter, and decodes only those files'
blocks; a block shared by a matching and a non-matching file is decoded once,
for the matching file. A filter names a file exactly or a folder by its path
prefix: `dir` or `dir/` matches `dir/a` and `dir/sub/b`, never `dir2/a`. The
same filter set drives `listSelected` and `crush l -i`.

## Trailer

The last 32 bytes of the file:

| bytes | field |
|---|---|
| 0..4 | `CRZE` |
| 4..12 | offset of the index (u64) |
| 12..16 | length of the index (u32) |
| 16..20 | CRC-32C of the index (u32) |
| 20..28 | total length of the original content (u64) |
| 28..32 | CRC-32C of the original content, in archive order (u32) |

Reading the trailer is the only seek a lister or a selective extractor needs: it
then reads the index and the blocks it was asked for, and nothing else.

## Integrity

* Every block: CRC-32C of its original bytes, checked on extraction.
* The index: CRC-32C, checked when the archive is opened.
* The header: CRC-32C.
* The whole content: CRC-32C and total length in the trailer, checked by `crush t`
  (`verify` in the library) over the decoded blocks in archive order.
* Each file's size: the sum of the block lengths it names in the index,
  checked by `checkArchive`.

A mismatch is reported and stops extraction; a corrupt archive is never unpacked
silently. `crush t` (`checkArchive` in the library) names the first entry that
fails: `block 3 (src/a.txt): crc mismatch`, `file x: 12 bytes of blocks where the
index says 20`, `trailer: content checksum does not match`, or `index: ...` when
the index itself does not read.

## Blocks

Block boundaries are content-defined: a gear rolling hash over the bytes triggers
a cut when its low bits are zero, with a minimum of a quarter of the average and a
maximum of four times. Two identical subtrees therefore cut at the same places and
their blocks deduplicate; a byte inserted at the front of a file moves no boundary
past the first data-defined cut.

The tandem build (`src/cdc.tdm`) uses a 32-bit gear hash: a 256-entry table
seeded with xorshift32 from `0x2545F491`, and `h = (h << 1) + table[byte]`
modulo 2^32. For a shift `s` the average is `2^s`, the mask is `avg / 4 - 1`,
the minimum is `max(avg / 4, 1024)` and the maximum is `4 * avg`. The first
`min` bytes of a block are hashed without testing, then a cut fires at the
first byte where `h & mask == 0`; a block with no trigger is cut at the
maximum, and a tail shorter than the minimum is one block. The header's
`log2_block` byte is the shift, 19 in the tandem build: average 512 KiB,
expected block 256 KiB, bounded to 128 KiB..2 MiB.

A block is a duplicate when its CRC-32C, a second 32-bit hash (FNV-style,
`h = (h ^ byte) * 65599 mod 2^32`) and its length all match a block already
stored; one 32-bit checksum alone would collide once in 2^32 pairs. The
deduplicator's table is shared by every file in the archive, so a repeated
file or a shifted copy of one costs a reference record per block. Dedup can
be turned off (`--no-dedup`, or `dedup: false` in the library's `Options`):
no reference record is then written and every block is coded and stored.

The block shift is an option too (`--block-shift N`, or `blockShift` in
`Options`), clamped to 16..28 and recorded in the header; the default is 19.

The LZ parse effort is an option as well (`--level N`, or `level` in
`Options`), clamped to 1..9 with 3 by default. It is not recorded in the
archive: the stream is self-describing, so a reader decodes any level without
knowing it. Levels 1-3 parse greedily over at most 8, 16 and 32 hash-chain
links, stopping at a match of 48, 64 and 96 bytes; levels 4-9 walk at most 48,
64, 96, 128, 192 and 256 links, stop at 96, 128, 128, 192, 256 and 273 bytes,
and add lazy matching: when the next position has a match more than one byte
longer, a literal is coded here and the longer match is taken there. Level 3
is the parse the engine started with, so it is the default and gives the
archives earlier builds produced.

## Engine ids

| id | engine |
|---|---|
| 1 | stored: the payload is the original bytes |
| 2 | LZ: hash-chain match finder, four repeat distances, adaptive binary range coder (`src/crush.tdm`) |
| 3 | BWT: suffix sort, move-to-front, zero-run coding, four-context rANS (`src/bwt.tdm`) |

With the default engine (`auto`), each block is coded with both LZ and BWT
and the smaller payload is kept; if neither is smaller than the original, the
block is stored. A named engine (`--engine lz`, `bwt` or `store`, or the
`engine` field of the library's `Options`) runs only itself, and a block that
does not shrink under it is stored. The engine that coded each block is
recorded per block, so the choice is visible (`crush l -v`) and a reader needs
no options to decode the archive.

## BWT payload

A BWT payload is a sequence of pieces, each at most 1 MiB of original bytes:

| field | type | meaning |
|---|---|---|
| piece_len | u32 | original bytes in this piece |
| primary | u32 | row of the original string in the sorted rotations |
| nsyms | u32 | symbols in the rANS stream |
| freq | u16 × 4 × 259 | frequency table per context, little-endian |
| stream | bytes | rANS state (4 bytes little-endian) then renormalisation bytes |

The transform maps every data byte to `byte + 1` and appends a sentinel `0`,
so the sentinel is strictly smaller than every data symbol even when the data
contains zero bytes. It sorts the suffixes of that mapped string by prefix
doubling, Manber-Myers: the suffixes ordered by their second half are the last
`k` positions followed by `sa[j] - k` for every `sa[j] >= k`, and one stable
counting sort of that list by the first half's rank gives the order by `2k`
symbols. It writes the last column of all `piece_len + 1` rotations, sentinel
row included. `primary` is the row of the original string, where the sentinel
sits in the last column.

Move-to-front runs over the 257-symbol alphabet (0..256) and turns runs of
equal symbols into runs of zeroes; a run of `z` zeroes becomes RUNA (257) and
RUNB (258) pairs in bijective base 2, and every other MTF index passes through
as itself.

The rANS coder uses four contexts chosen by the previous symbol: 0, 1..3,
4..15, and 16..258. Frequencies are scaled to 4096 and every context's table
sums to 4096, including an empty context (which gives symbol 0 the whole
scale). The encoder runs backwards from the last symbol and the decoder reads
forward, so the stream starts with the 4-byte state.

## Deflate recompression

`crush z` rewrites the deflate streams inside an existing gzip or zip file
smaller. It is not a container format of its own: the output is a valid gzip
or zip whose decompressed bytes are identical to the input's.

### gzip

A gzip member is a 10-byte header, optional fields, the deflate body, and an
8-byte trailer (CRC-32 IEEE and the original size, both little-endian). The
header is parsed for the optional fields in order: FEXTRA (a u16 length then
that many bytes), FNAME and FCOMMENT (zero-terminated), and FHCRC (two bytes).
The header bytes and the trailer are copied unchanged. The body is inflated
and checked against the trailer's size and CRC-32; the deflate stream must
consume the whole body.

A gzip file may be several members concatenated. Each member is parsed on its
own: the deflate body ends where inflate stops, the 8-byte trailer follows it,
and the next member starts right after. Every member's body is re-deflated and
kept only when the new stream is strictly smaller than the old one; the file
is rewritten only when the whole result is smaller than the input. Bytes after
the last member that do not start another member are refused.

### zip

The end-of-central-directory record is found by scanning backwards for its
signature, then the central directory is parsed entry by entry. When the end
record's entry count, central-directory size or central-directory offset is
the 0xFFFF/0xFFFFFFFF marker, the zip64 end-of-central-directory locator (20
bytes immediately before the end record) gives the offset of the zip64 end
record, which carries the 64-bit entry count, central-directory size and
offset. A central-directory entry whose compressed size, uncompressed size or
local header offset is 0xFFFFFFFF takes the real value from its zip64 extra
field (header id 1), in the fixed order uncompressed size, compressed size,
local header offset, disk start; only the fields that carry the marker are
present. Encrypted entries are copied through unchanged.

For each entry the local header gives the data offset; a deflated entry
(method 8, not encrypted) is inflated, checked against the central
directory's size and CRC-32, re-deflated, and the new body is kept only when
it is smaller than the old one and inflates back to the same bytes. Every
entry is then written out with a fresh local header (sizes written in the
header, so the data-descriptor flag bit 3 is cleared), followed by the
central directory and the end record with the new offsets and sizes. Stored
entries, names, extra fields, comments, times, dates and attributes pass
through unchanged, except that a zip64 extra field is dropped from the copied
extra bytes and a fresh one is written when the new sizes or offset need it.

The rewritten archive is written as zip64 when the entry count, a size or an
offset needs it: the end record carries the markers, a zip64 end record and
locator precede it, and the entry gets a fresh zip64 extra field in its local
header and central-directory entry. A small archive that was zip64 on input
is written back as a plain zip, because nothing in it needs the 64-bit
fields any more.

### The deflate encoder

The encoder parses LZ77 tokens with a 32 KiB hash chain (three-byte hash,
64 chain steps, 258-byte maximum match) and one step of lazy matching: a
match at the next byte that is more than one byte longer wins and the current
byte is emitted as a literal. The tokens are coded as one dynamic-Huffman
block: literal/length and distance code lengths are built by package-merge
limited to 15 bits, the code-length code to 7 bits, and the code lengths are
run-length coded with symbols 16, 17 and 18. When the coded block is not
smaller than the input, the data is written as stored blocks of at most 65535
bytes each.

The decoder accepts stored, fixed-Huffman and dynamic-Huffman blocks and
rejects reserved block types, over-subscribed codes, lengths past the end of
the input and distances that reach before the start of the output.
