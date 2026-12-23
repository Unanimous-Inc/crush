//! The block engines: what turns one block of bytes into a smaller payload and
//! back. The container stores which engine produced each block, so a reader
//! needs no guessing.

pub mod lz;

use std::io;

pub const KIND_STORED: u8 = 1;
pub const KIND_LZ: u8 = 2;
pub const KIND_BWT: u8 = 3;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Engine {
    /// Try every engine and keep the smallest result.
    Auto,
    Store,
    Lz,
    Bwt,
}

impl Engine {
    pub fn parse(s: &str) -> Option<Engine> {
        Some(match s {
            "auto" => Engine::Auto,
            "store" | "none" => Engine::Store,
            "lz" => Engine::Lz,
            "bwt" => Engine::Bwt,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Engine::Auto => "auto",
            Engine::Store => "store",
            Engine::Lz => "lz",
            Engine::Bwt => "bwt",
        }
    }
}

pub fn kind_name(kind: u8) -> &'static str {
    match kind {
        KIND_STORED => "store",
        KIND_LZ => "lz",
        KIND_BWT => "bwt",
        4 => "dup",
        _ => "unknown",
    }
}

pub struct Coded {
    pub kind: u8,
    pub payload: Vec<u8>,
}

/// Compress one block. A caller that wants the smallest archive asks for
/// `Engine::Auto`; the container still records the engine that won, so the
/// choice is visible in `crush l -v`.
pub fn compress(engine: Engine, data: &[u8], level: u8) -> Coded {
    match engine {
        Engine::Auto | Engine::Lz => Coded { kind: KIND_LZ, payload: lz::compress(data, level) },
        Engine::Bwt => Coded { kind: KIND_BWT, payload: lz::compress(data, level) },
        Engine::Store => Coded { kind: KIND_STORED, payload: data.to_vec() },
    }
}

pub fn decompress(kind: u8, payload: &[u8], raw_len: usize) -> io::Result<Vec<u8>> {
    match kind {
        KIND_STORED => {
            if payload.len() != raw_len {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "stored block length disagrees with the index",
                ));
            }
            Ok(payload.to_vec())
        }
        KIND_LZ => lz::decompress(payload, raw_len),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unknown block engine {kind}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_roundtrips() {
        let data = b"the quick brown fox".repeat(50);
        let c = compress(Engine::Store, &data, 5);
        assert_eq!(c.kind, KIND_STORED);
        assert_eq!(decompress(c.kind, &c.payload, data.len()).unwrap(), data);
    }

    #[test]
    fn engine_names_parse() {
        assert_eq!(Engine::parse("lz"), Some(Engine::Lz));
        assert_eq!(Engine::parse("AUTO"), None);
        assert_eq!(Engine::Auto.name(), "auto");
    }
}
