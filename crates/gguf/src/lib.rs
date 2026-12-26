//! GGUF model file parser.
//!
//! This crate is a from-scratch re-implementation of the *public* GGUF file
//! format specification published in the ggml repository
//! (`docs/gguf.md`, https://github.com/ggml-org/ggml). The ggml project is
//! MIT licensed; we are re-implementing its public format description, not
//! copying any code from it. Every public item below cites the section of
//! `gguf.md` it implements.
//!
//! The crate is `#![no_std]` (with `alloc`) so it can later be reused by a
//! bare-metal UEFI application. It has no external dependencies.
//!
//! Only little-endian files are accepted. `gguf.md` ("File Structure") says
//! big-endian files exist but "there is no way to determine if a model is
//! big-endian" and instructs readers to "assume the model is little-endian".
//!
//! See `specs/090-inference.md` in the repository for the project-level
//! interface contract this crate fulfils.
//!
//! The crate is `#![no_std]` on stable Rust (1.98.1). The [`Read`] trait
//! below mirrors `core::io::Read`, which is still an unstable feature on
//! stable toolchains; once `core_io` stabilises, [`Read`] can become an
//! alias of it without changing this crate's public surface.

#![no_std]

extern crate alloc;

use alloc::{string::String, vec::Vec};
use core::fmt;
use core::result::Result;

/// A minimal input trait mirroring `core::io::Read` (still the unstable
/// `core_io` feature on stable Rust 1.98.1). Implementations fill `buf`
/// and return the number of bytes read; `Ok(0)` means end of input.
/// Errors are reported as the crate's single [`GgufError`] enum, which
/// covers both I/O and format failures. When `core_io` stabilises on
/// stable, this trait becomes an alias of `core::io::Read`.
pub trait Read {
    /// Read up to `buf.len()` bytes into `buf`.
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, GgufError>;
}

impl Read for &[u8] {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, GgufError> {
        let n = core::cmp::min(buf.len(), self.len());
        buf[..n].copy_from_slice(&self[..n]);
        *self = &self[n..];
        Ok(n)
    }
}

/// The magic number that must start every GGUF file: the ASCII bytes
/// `G G U F` (`0x47 0x47 0x55 0x46`), checked byte-by-byte to be explicit
/// about byte order, as `gguf.md` ("File Structure", `gguf_header_t`)
/// instructs.
const MAGIC: &[u8; 4] = b"GGUF";

/// The only accepted format version. `gguf.md` (`gguf_header_t`): the
/// version "Must be `3` for version described in this spec". Version 1 and 2
/// (see "Version History": v2 widened counts to u64) predate the layout
/// documented here and are rejected.
const SUPPORTED_VERSION: u32 = 3;

/// The alignment assumed when `general.alignment` is not present in the
/// metadata. `gguf.md` ("Standardized key-value pairs" → "General" →
/// "Required"): "If the alignment is **not** specified, assume it is `32`."
const DEFAULT_ALIGNMENT: u64 = 32;

/// Errors produced while parsing a GGUF file.
#[derive(Debug)]
pub enum GgufError {
    /// The first four bytes are not `GGUF` (`gguf.md`, `gguf_header_t`).
    BadMagic,
    /// The header version is not the version this parser implements
    /// (`gguf.md`, `gguf_header_t` / "Version History"). Carries the
    /// version found in the file.
    UnsupportedVersion(u32),
    /// The input ended in the middle of a field (`gguf.md`, "File
    /// Structure").
    Truncated,
    /// A metadata value type tag outside the 0..=12 range of
    /// `gguf_metadata_value_type` (`gguf.md`). We error rather than skip:
    /// an unknown tag has no defined width, so it cannot be safely skipped.
    UnknownValueType(u32),
    /// A `BOOL` byte that is neither 0 nor 1. `gguf.md`
    /// (`gguf_metadata_value_type`) says anything else "should be treated
    /// as either the model being invalid or the reader being buggy".
    InvalidBool,
    /// `general.alignment` is not a multiple of 8 (`gguf.md`, "General" →
    /// "Required": the alignment "must be a multiple of 8").
    InvalidAlignment(u64),
    /// A GGUF string was not valid UTF-8 (`gguf.md`, `gguf_string_t`:
    /// "The string as a UTF-8 non-null-terminated string").
    InvalidUtf8,
    /// A tensor `offset` points outside the file buffer. Offsets are
    /// relative to the start of the tensor data section (`gguf.md`,
    /// `gguf_tensor_info_t`); a file that declares such an offset is
    /// truncated or malformed.
    OffsetOutOfRange,
    /// An I/O error from the underlying [`Read`] implementation. Readers
    /// that surface their own failures map them into this variant (the
    /// trait mirrors `core::io::Read` until `core_io` stabilises).
    Io,
}

impl fmt::Display for GgufError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GgufError::BadMagic => f.write_str("not a GGUF file: bad magic"),
            GgufError::UnsupportedVersion(v) => {
                write!(f, "unsupported GGUF version {v} (only 3 is supported)")
            }
            GgufError::Truncated => f.write_str("unexpected end of input"),
            GgufError::UnknownValueType(t) => write!(f, "unknown metadata value type {t}"),
            GgufError::InvalidBool => f.write_str("invalid BOOL value (not 0 or 1)"),
            GgufError::InvalidAlignment(a) => write!(f, "invalid alignment {a} (not a multiple of 8)"),
            GgufError::InvalidUtf8 => f.write_str("string is not valid UTF-8"),
            GgufError::OffsetOutOfRange => f.write_str("tensor offset outside the file"),
            GgufError::Io => f.write_str("io error"),
        }
    }
}

/// A metadata value, mirroring `gguf_metadata_value_t` from `gguf.md`
/// ("File Structure"). Arrays may nest ("Any value type is valid, including
/// arrays").
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `GGUF_METADATA_VALUE_TYPE_UINT8` = 0.
    U8(u8),
    /// `GGUF_METADATA_VALUE_TYPE_INT8` = 1.
    I8(i8),
    /// `GGUF_METADATA_VALUE_TYPE_UINT16` = 2.
    U16(u16),
    /// `GGUF_METADATA_VALUE_TYPE_INT16` = 3.
    I16(i16),
    /// `GGUF_METADATA_VALUE_TYPE_UINT32` = 4.
    U32(u32),
    /// `GGUF_METADATA_VALUE_TYPE_INT32` = 5.
    I32(i32),
    /// `GGUF_METADATA_VALUE_TYPE_FLOAT32` = 6.
    F32(f32),
    /// `GGUF_METADATA_VALUE_TYPE_BOOL` = 7.
    Bool(bool),
    /// `GGUF_METADATA_VALUE_TYPE_STRING` = 8.
    Str(String),
    /// `GGUF_METADATA_VALUE_TYPE_ARRAY` = 9.
    Array(Vec<Value>),
    /// `GGUF_METADATA_VALUE_TYPE_UINT64` = 10.
    U64(u64),
    /// `GGUF_METADATA_VALUE_TYPE_INT64` = 11.
    I64(i64),
    /// `GGUF_METADATA_VALUE_TYPE_FLOAT64` = 12.
    F64(f64),
}

/// The value type tag stored before every metadata value
/// (`gguf.md`, `gguf_metadata_value_type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    /// `GGUF_METADATA_VALUE_TYPE_UINT8` = 0.
    U8 = 0,
    /// `GGUF_METADATA_VALUE_TYPE_INT8` = 1.
    I8 = 1,
    /// `GGUF_METADATA_VALUE_TYPE_UINT16` = 2.
    U16 = 2,
    /// `GGUF_METADATA_VALUE_TYPE_INT16` = 3.
    I16 = 3,
    /// `GGUF_METADATA_VALUE_TYPE_UINT32` = 4.
    U32 = 4,
    /// `GGUF_METADATA_VALUE_TYPE_INT32` = 5.
    I32 = 5,
    /// `GGUF_METADATA_VALUE_TYPE_FLOAT32` = 6.
    F32 = 6,
    /// `GGUF_METADATA_VALUE_TYPE_BOOL` = 7.
    Bool = 7,
    /// `GGUF_METADATA_VALUE_TYPE_STRING` = 8.
    Str = 8,
    /// `GGUF_METADATA_VALUE_TYPE_ARRAY` = 9.
    Array = 9,
    /// `GGUF_METADATA_VALUE_TYPE_UINT64` = 10.
    U64 = 10,
    /// `GGUF_METADATA_VALUE_TYPE_INT64` = 11.
    I64 = 11,
    /// `GGUF_METADATA_VALUE_TYPE_FLOAT64` = 12.
    F64 = 12,
}

impl TryFrom<u32> for ValueType {
    type Error = GgufError;

    /// Map a raw tag to a `ValueType`; anything outside 0..=12 yields
    /// `GgufError::UnknownValueType` (we error rather than skip — an unknown
    /// tag has no defined width, so it cannot be skipped).
    fn try_from(tag: u32) -> Result<Self, GgufError> {
        match tag {
            0 => Ok(ValueType::U8),
            1 => Ok(ValueType::I8),
            2 => Ok(ValueType::U16),
            3 => Ok(ValueType::I16),
            4 => Ok(ValueType::U32),
            5 => Ok(ValueType::I32),
            6 => Ok(ValueType::F32),
            7 => Ok(ValueType::Bool),
            8 => Ok(ValueType::Str),
            9 => Ok(ValueType::Array),
            10 => Ok(ValueType::U64),
            11 => Ok(ValueType::I64),
            12 => Ok(ValueType::F64),
            other => Err(GgufError::UnknownValueType(other)),
        }
    }
}

/// The metadata key/value pairs of a file (`gguf.md`, `gguf_metadata_kv_t`).
/// Keys are length-prefixed UTF-8 strings; the spec recommends
/// `lower_snake_case` hierarchical keys ("Standardized key-value pairs"),
/// but this parser does not enforce key syntax.
#[derive(Debug, Clone, Default)]
pub struct Metadata {
    entries: Vec<(String, Value)>,
}

impl Metadata {
    /// Look up a value by exact key (`gguf.md`, `gguf_metadata_kv_t`).
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    /// Iterate over all `(key, value)` pairs in file order.
    pub fn iter(&self) -> core::slice::Iter<'_, (String, Value)> {
        self.entries.iter()
    }

    /// Number of metadata pairs.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the file carried no metadata pairs.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// One tensor description, mirroring `gguf_tensor_info_t` from `gguf.md`
/// ("File Structure"). The offset is relative to the start of the tensor
/// data section, not to the start of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct TensorInfo {
    /// The tensor name (a GGUF string; the spec recommends at most 64
    /// bytes but does not require enforcement at parse time).
    pub name: String,
    /// Number of dimensions (`n_dimensions`, currently at most 4 per
    /// `gguf.md`, but the parser accepts any count).
    pub n_dimensions: u32,
    /// The dimension sizes, each a u64.
    pub dimensions: Vec<u64>,
    /// The `ggml_type` code of the tensor data (`gguf.md`, `ggml_type`).
    /// Accepted as an opaque u32: the spec says that enum "gains new values
    /// over time", so unknown codes are kept, not rejected.
    pub tensor_type: u32,
    /// Byte offset of the tensor data relative to the start of the tensor
    /// data section; must be a multiple of the global alignment
    /// (`gguf.md`, `gguf_tensor_info_t`).
    pub offset: u64,
}

/// A parsed GGUF file. Owns the whole file buffer so `tensor_data` can
/// return `&[u8]` slices without copying (`specs/090-inference.md`
/// interface contract).
#[derive(Debug)]
pub struct GgufFile {
    /// The whole file, kept for zero-copy tensor data access.
    data: Vec<u8>,
    /// The format version from the header (always 3 on success).
    version: u32,
    /// The global alignment in bytes, from `general.alignment` or the
    /// default of 32 (`gguf.md`, "General" → "Required").
    alignment: u64,
    /// The metadata key/value pairs.
    metadata: Metadata,
    /// The tensor info records, in file order.
    tensors: Vec<TensorInfo>,
    /// Absolute byte offset in `data` where the tensor data section starts
    /// (i.e. after the header, metadata, tensor infos, and the padding to
    /// the alignment boundary — `gguf.md`, `gguf_file_t`).
    data_start: u64,
}

impl GgufFile {
    /// Parse a GGUF file from any reader: header, metadata, tensor infos,
    /// and the alignment padding before the tensor data section
    /// (`gguf.md`, `gguf_file_t`).
    ///
    /// The reader is drained fully into memory; the resulting slices of
    /// tensor data then need no further I/O. Little-endian files only
    /// (`gguf.md`, "File Structure").
    pub fn open<R: Read>(mut reader: R) -> Result<Self, GgufError> {
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n]);
        }
        Self::from_bytes(data)
    }

    /// Parse a GGUF file from an owned byte buffer. Same rules and errors
    /// as `open`.
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, GgufError> {
        let mut p = Parser::new(&data);

        // Header: magic, version, tensor_count, metadata_kv_count
        // (`gguf.md`, `gguf_header_t`).
        let magic = p.take(4)?;
        if magic != MAGIC {
            return Err(GgufError::BadMagic);
        }
        let version = p.u32()?;
        if version != SUPPORTED_VERSION {
            return Err(GgufError::UnsupportedVersion(version));
        }
        let tensor_count = p.u64()?;
        let metadata_kv_count = p.u64()?;

        // Metadata key/value pairs (`gguf.md`, `gguf_metadata_kv_t`).
        let mut entries = Vec::new();
        for _ in 0..metadata_kv_count {
            let key = p.string()?;
            let tag = p.u32()?;
            let value = p.value(ValueType::try_from(tag)?)?;
            entries.push((key, value));
        }
        let metadata = Metadata { entries };

        // Tensor info records (`gguf.md`, `gguf_tensor_info_t`).
        let mut tensors = Vec::new();
        for _ in 0..tensor_count {
            let name = p.string()?;
            let n_dimensions = p.u32()?;
            let mut dimensions = Vec::new();
            for _ in 0..n_dimensions {
                dimensions.push(p.u64()?);
            }
            let tensor_type = p.u32()?;
            let offset = p.u64()?;
            tensors.push(TensorInfo {
                name,
                n_dimensions,
                dimensions,
                tensor_type,
                offset,
            });
        }

        // Global alignment (`gguf.md`, "General" → "Required"). Readers
        // should accept u32 or u64 ("Some models may use uint32 ... it is
        // recommended that readers support both").
        let alignment = match metadata.get("general.alignment") {
            Some(Value::U32(a)) => *a as u64,
            Some(Value::U64(a)) => *a,
            Some(_) => return Err(GgufError::InvalidAlignment(0)),
            None => DEFAULT_ALIGNMENT,
        };
        if alignment == 0 || alignment % 8 != 0 {
            return Err(GgufError::InvalidAlignment(alignment));
        }

        // Padding to the nearest multiple of the alignment; the tensor data
        // section starts there (`gguf.md`, `gguf_file_t`). A file that ends
        // exactly at the end of the tensor infos carries no padding, so the
        // start is clamped to the buffer length.
        let data_start = align_offset(p.pos() as u64, alignment).min(data.len() as u64);

        Ok(GgufFile {
            data,
            version,
            alignment,
            metadata,
            tensors,
            data_start,
        })
    }

    /// The format version (`gguf.md`, `gguf_header_t`). Always 3 on a
    /// successfully parsed file.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The global alignment in bytes (`gguf.md`, "General" → "Required").
    pub fn alignment(&self) -> u64 {
        self.alignment
    }

    /// The metadata key/value pairs (`gguf.md`, `gguf_metadata_kv_t`).
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// All tensor info records in file order (`gguf.md`,
    /// `gguf_tensor_info_t`).
    pub fn tensors(&self) -> &[TensorInfo] {
        &self.tensors
    }

    /// Number of tensors declared in the header (`gguf.md`,
    /// `gguf_header_t`).
    pub fn tensor_count(&self) -> u64 {
        self.tensors.len() as u64
    }

    /// Find a tensor by name (`gguf.md`, `gguf_tensor_info_t`). Returns
    /// `None` if no tensor carries that name.
    pub fn tensor_info(&self, name: &str) -> Option<&TensorInfo> {
        self.tensors.iter().find(|t| t.name == name)
    }

    /// Absolute byte offset in the file where the tensor data section
    /// starts (`gguf.md`, `gguf_file_t`).
    pub fn data_section_start(&self) -> u64 {
        self.data_start
    }

    /// Raw tensor data bytes for `info`, without copying
    /// (`specs/090-inference.md` interface contract).
    ///
    /// The offset stored in `info` is relative to the start of the tensor
    /// data section and must be a multiple of the global alignment
    /// (`gguf.md`, `gguf_tensor_info_t`). The format does not record a
    /// per-tensor length, so the returned slice runs from the tensor's
    /// offset to the end of the file.
    pub fn tensor_data(&self, info: &TensorInfo) -> Result<&[u8], GgufError> {
        let start = info
            .offset
            .checked_add(self.data_start)
            .ok_or(GgufError::OffsetOutOfRange)?;
        let end = self.data.len() as u64;
        if start > end {
            return Err(GgufError::OffsetOutOfRange);
        }
        Ok(&self.data[start as usize..])
    }
}

/// Round an offset up to the next multiple of `alignment`, exactly as
/// `align_offset` in `gguf.md` ("File Structure"):
/// `offset + (ALIGNMENT - (offset % ALIGNMENT)) % ALIGNMENT`.
fn align_offset(offset: u64, alignment: u64) -> u64 {
    offset + (alignment - (offset % alignment)) % alignment
}

/// Sequential little-endian reader over the file buffer.
struct Parser<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Parser { buf, pos: 0 }
    }

    /// Current read position (`gguf.md` positions are byte offsets).
    fn pos(&self) -> usize {
        self.pos
    }

    /// Take the next `n` bytes or fail with `Truncated`.
    fn take(&mut self, n: usize) -> Result<&'a [u8], GgufError> {
        let end = self.pos.checked_add(n).ok_or(GgufError::Truncated)?;
        if end > self.buf.len() {
            return Err(GgufError::Truncated);
        }
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, GgufError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, GgufError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, GgufError> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_le_bytes(a))
    }

    fn i32(&mut self) -> Result<i32, GgufError> {
        Ok(self.u32()? as i32)
    }

    fn i64(&mut self) -> Result<i64, GgufError> {
        Ok(self.u64()? as i64)
    }

    fn f32(&mut self) -> Result<f32, GgufError> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn f64(&mut self) -> Result<f64, GgufError> {
        Ok(f64::from_bits(self.u64()?))
    }

    /// A `BOOL`: one byte, 0 false, 1 true, anything else invalid
    /// (`gguf.md`, `gguf_metadata_value_type`).
    fn bool(&mut self) -> Result<bool, GgufError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(GgufError::InvalidBool),
        }
    }

    /// A GGUF string: u64 length prefix + UTF-8 bytes
    /// (`gguf.md`, `gguf_string_t`).
    fn string(&mut self) -> Result<String, GgufError> {
        let len = self.u64()?;
        let len = usize::try_from(len).map_err(|_| GgufError::Truncated)?;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| GgufError::InvalidUtf8)
    }

    /// One typed metadata value (`gguf.md`, `gguf_metadata_value_t`).
    fn value(&mut self, t: ValueType) -> Result<Value, GgufError> {
        Ok(match t {
            ValueType::U8 => Value::U8(self.u8()?),
            ValueType::I8 => Value::I8(self.u8()? as i8),
            ValueType::U16 => {
                let b = self.take(2)?;
                Value::U16(u16::from_le_bytes([b[0], b[1]]))
            }
            ValueType::I16 => {
                let b = self.take(2)?;
                Value::I16(i16::from_le_bytes([b[0], b[1]]))
            }
            ValueType::U32 => Value::U32(self.u32()?),
            ValueType::I32 => Value::I32(self.i32()?),
            ValueType::F32 => Value::F32(self.f32()?),
            ValueType::Bool => Value::Bool(self.bool()?),
            ValueType::Str => Value::Str(self.string()?),
            // Arrays nest: "Any value type is valid, including arrays" and
            // the length is the element count, not bytes (`gguf.md`,
            // `gguf_metadata_value_t`).
            ValueType::Array => {
                let tag = self.u32()?;
                let elem = ValueType::try_from(tag)?;
                let count = self.u64()?;
                let mut items = Vec::new();
                for _ in 0..count {
                    items.push(self.value(elem)?);
                }
                Value::Array(items)
            }
            ValueType::U64 => Value::U64(self.u64()?),
            ValueType::I64 => Value::I64(self.i64()?),
            ValueType::F64 => Value::F64(self.f64()?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal in-memory writer used to build synthetic GGUF files. No real
    /// model file is needed or allowed in the repository.
    struct W {
        b: Vec<u8>,
    }

    impl W {
        fn new() -> Self {
            W { b: Vec::new() }
        }
        fn u8(&mut self, v: u8) -> &mut Self {
            self.b.push(v);
            self
        }
        fn u32(&mut self, v: u32) -> &mut Self {
            self.b.extend_from_slice(&v.to_le_bytes());
            self
        }
        fn u64(&mut self, v: u64) -> &mut Self {
            self.b.extend_from_slice(&v.to_le_bytes());
            self
        }
        fn f32(&mut self, v: f32) -> &mut Self {
            self.u32(v.to_bits())
        }
        fn f64(&mut self, v: f64) -> &mut Self {
            self.u64(v.to_bits())
        }
        fn str(&mut self, s: &str) -> &mut Self {
            self.u64(s.len() as u64);
            self.b.extend_from_slice(s.as_bytes());
            self
        }
        /// `gguf_metadata_kv_t`: string key, u32 type tag, value.
        fn kv(&mut self, key: &str, tag: u32) -> &mut Self {
            self.str(key).u32(tag)
        }
        /// `gguf_header_t`: magic, version, tensor_count, kv_count.
        fn header(&mut self, version: u32, tensors: u64, kvs: u64) -> &mut Self {
            self.b.extend_from_slice(MAGIC);
            self.u32(version).u64(tensors).u64(kvs)
        }
        /// `gguf_tensor_info_t` record with no data appended.
        fn tensor(&mut self, name: &str, dims: &[u64], ttype: u32, offset: u64) -> &mut Self {
            self.str(name);
            self.u32(dims.len() as u32);
            for d in dims {
                self.u64(*d);
            }
            self.u32(ttype).u64(offset)
        }
        /// Pad with 0x00 up to `align` (`gguf.md`, `gguf_file_t`).
        fn pad(&mut self, align: u64) {
            let off = self.b.len() as u64;
            let target = align_offset(off, align);
            self.b.resize(target as usize, 0);
        }
        fn finish(self) -> Vec<u8> {
            self.b
        }
    }

    #[test]
    fn header_roundtrip() {
        // Hand-built file so counts are explicit (gguf.md, gguf_header_t).
        let mut w = W::new();
        w.header(3, 0, 0);
        let file = GgufFile::from_bytes(w.finish()).unwrap();
        assert_eq!(file.version(), 3);
        assert_eq!(file.tensor_count(), 0);
        assert!(file.metadata().is_empty());
        assert_eq!(file.alignment(), DEFAULT_ALIGNMENT);
        assert_eq!(file.data_section_start(), 24); // 4+4+8+8, already aligned
    }

    #[test]
    fn scalar_metadata_types() {
        // Every scalar variant of gguf_metadata_value_type (gguf.md).
        let mut w = W::new();
        w.header(3, 0, 12);
        w.kv("a.u8", 0).u8(255);
        w.kv("a.i8", 1).u8(255); // -1 as i8
        w.kv("a.u16", 2).b.extend_from_slice(&0xABCDu16.to_le_bytes());
        w.kv("a.i16", 3).b.extend_from_slice(&0xABCDu16.to_le_bytes());
        w.kv("a.u32", 4).u32(0xDEAD_BEEF);
        w.kv("a.i32", 5).u32(0xFFFF_FFFF);
        w.kv("a.f32", 6).f32(1.5);
        w.kv("a.bool.t", 7).u8(1);
        w.kv("a.bool.f", 7).u8(0);
        w.kv("a.u64", 10).u64(0x1234_5678_9ABC_DEF0);
        w.kv("a.i64", 11).u64(i64::MIN as u64);
        w.kv("a.f64", 12).f64(-2.25);
        let file = GgufFile::from_bytes(w.finish()).unwrap();
        let m = file.metadata();
        assert_eq!(m.get("a.u8"), Some(&Value::U8(255)));
        assert_eq!(m.get("a.i8"), Some(&Value::I8(-1)));
        assert_eq!(m.get("a.u16"), Some(&Value::U16(0xABCD)));
        assert_eq!(m.get("a.i16"), Some(&Value::I16(-21555)));
        assert_eq!(m.get("a.u32"), Some(&Value::U32(0xDEAD_BEEF)));
        assert_eq!(m.get("a.i32"), Some(&Value::I32(-1)));
        assert_eq!(m.get("a.f32"), Some(&Value::F32(1.5)));
        assert_eq!(m.get("a.bool.t"), Some(&Value::Bool(true)));
        assert_eq!(m.get("a.bool.f"), Some(&Value::Bool(false)));
        assert_eq!(m.get("a.u64"), Some(&Value::U64(0x1234_5678_9ABC_DEF0)));
        assert_eq!(m.get("a.i64"), Some(&Value::I64(i64::MIN)));
        assert_eq!(m.get("a.f64"), Some(&Value::F64(-2.25)));
        assert_eq!(m.len(), 12);
    }

    #[test]
    fn string_metadata_value() {
        // gguf.md, gguf_string_t / GGUF_METADATA_VALUE_TYPE_STRING.
        let mut w = W::new();
        w.header(3, 0, 2);
        w.kv("general.architecture", 8).str("qwen");
        w.kv("tokenizer.chat_template", 8).str("{{ user }}");
        let file = GgufFile::from_bytes(w.finish()).unwrap();
        let m = file.metadata();
        assert_eq!(
            m.get("general.architecture"),
            Some(&Value::Str("qwen".into()))
        );
        assert_eq!(
            m.get("tokenizer.chat_template"),
            Some(&Value::Str("{{ user }}".into()))
        );
        assert_eq!(m.get("missing"), None);
    }

    #[test]
    fn array_metadata_value() {
        // Array of strings and a nested array (gguf.md,
        // GGUF_METADATA_VALUE_TYPE_ARRAY: length is element count, arrays
        // can nest).
        let mut w = W::new();
        w.header(3, 0, 2);
        w.kv("tokenizer.ggml.tokens", 9); // tag
        w.u32(8); // element type = string
        w.u64(2); // two elements
        w.str("hello").str("world");
        w.kv("nested", 9);
        w.u32(9); // element type = array
        w.u64(1); // one outer element
        w.u32(0); // inner array element type = u8
        w.u64(2); // two inner elements
        w.u8(1).u8(2);
        let file = GgufFile::from_bytes(w.finish()).unwrap();
        let m = file.metadata();
        assert_eq!(
            m.get("tokenizer.ggml.tokens"),
            Some(&Value::Array(alloc::vec![
                Value::Str("hello".into()),
                Value::Str("world".into())
            ]))
        );
        assert_eq!(
            m.get("nested"),
            Some(&Value::Array(alloc::vec![Value::Array(alloc::vec![
                Value::U8(1),
                Value::U8(2)
            ])]))
        );
    }

    /// Build a file with one alignment-sensitive layout and return it.
    /// Alignment 32; the tensor info record ends mid-alignment so the
    /// padding rule (gguf.md, gguf_file_t) is exercised.
    fn aligned_file() -> Vec<u8> {
        let mut w = W::new();
        w.header(3, 2, 1);
        w.kv("general.alignment", 4).u32(32);
        // Offset 32 into the data section; two tensors, second one padded.
        w.tensor("blk.0.weight", &[64, 64], 12, 0);
        w.tensor("blk.0.bias", &[64], 0, 256);
        let end = w.b.len() as u64;
        w.pad(32);
        assert!(w.b.len() as u64 > end, "test expects unaligned tensor-info end");
        // Tensor data: 256 bytes zeroed then 0xAA.. pattern.
        let mut data = alloc::vec![0u8; 512];
        data[256..].fill(0xAA);
        w.b.extend_from_slice(&data);
        w.finish()
    }

    #[test]
    fn alignment_padding_between_tensor_info_and_data() {
        // gguf.md, gguf_file_t: padding to the nearest multiple of ALIGNMENT
        // after the tensor infos; tensor data section starts there.
        let bytes = aligned_file();
        let file = GgufFile::from_bytes(bytes).unwrap();
        assert_eq!(file.alignment(), 32);
        assert_eq!(file.data_section_start() % 32, 0);
        // The padding region (tensor-info end .. data_section_start) is all
        // 0x00 by construction of W::pad.
        assert!(file.data_section_start() as usize > 0);
    }

    #[test]
    fn tensor_offset_arithmetic() {
        // Offsets are relative to the tensor data section start
        // (gguf.md, gguf_tensor_info_t).
        let bytes = aligned_file();
        let file = GgufFile::from_bytes(bytes).unwrap();
        let t0 = file.tensor_info("blk.0.weight").unwrap();
        assert_eq!(t0.n_dimensions, 2);
        assert_eq!(t0.dimensions, alloc::vec![64, 64]);
        assert_eq!(t0.tensor_type, 12); // GGML_TYPE_Q4_K
        assert_eq!(t0.offset, 0);
        let d0 = file.tensor_data(t0).unwrap();
        assert_eq!(d0[0], 0);

        let t1 = file.tensor_info("blk.0.bias").unwrap();
        assert_eq!(t1.offset, 256);
        let d1 = file.tensor_data(t1).unwrap();
        assert_eq!(d1[0], 0xAA);

        // Offset beyond the file is rejected.
        let bogus = TensorInfo {
            name: "x".into(),
            n_dimensions: 1,
            dimensions: alloc::vec![1],
            tensor_type: 0,
            offset: u64::MAX,
        };
        assert!(matches!(
            file.tensor_data(&bogus),
            Err(GgufError::OffsetOutOfRange)
        ));
        assert!(file.tensor_info("nope").is_none());
    }

    #[test]
    fn default_alignment_when_metadata_omits_it() {
        // gguf.md, "General" → "Required": assume 32 when unspecified.
        let mut w = W::new();
        w.header(3, 0, 0);
        w.pad(32); // land unaligned on purpose? 24 -> pad to 32
        let file = GgufFile::from_bytes(w.finish()).unwrap();
        assert_eq!(file.alignment(), 32);
        assert_eq!(file.data_section_start(), 32);
    }

    #[test]
    fn bad_magic_rejected() {
        let mut w = W::new();
        w.b.extend_from_slice(b"GGUx");
        w.u32(3).u64(0).u64(0);
        assert!(matches!(
            GgufFile::from_bytes(w.finish()),
            Err(GgufError::BadMagic)
        ));
    }

    #[test]
    fn unsupported_version_rejected() {
        // Only version 3 is described by the spec this parser follows
        // (gguf.md, gguf_header_t / "Version History").
        for v in [1u32, 2, 4, u32::MAX] {
            let mut w = W::new();
            w.header(v, 0, 0);
            assert!(
                matches!(
                    GgufFile::from_bytes(w.finish()),
                    Err(GgufError::UnsupportedVersion(x)) if x == v
                ),
                "version {v} should be rejected"
            );
        }
    }

    #[test]
    fn truncated_input_rejected() {
        let full = aligned_file();
        // Cuts inside the header/metadata/tensor-info region must fail.
        // (Layout: header 24 + kv 33 = 57; tensor infos end at 151; the
        // data section starts at 160 after padding.)
        for cut in [0usize, 4, 12, 24, 40, 57, 108, 149, 150] {
            let truncated = full[..cut].to_vec();
            assert!(
                GgufFile::from_bytes(truncated).is_err(),
                "truncation at {cut} should fail"
            );
        }
        // Empty input.
        assert!(GgufFile::from_bytes(Vec::new()).is_err());
    }

    #[test]
    fn unknown_value_type_rejected() {
        // Tags above 12 are not in gguf_metadata_value_type (gguf.md).
        let mut w = W::new();
        w.header(3, 0, 1);
        w.kv("bad", 13);
        assert!(matches!(
            GgufFile::from_bytes(w.finish()),
            Err(GgufError::UnknownValueType(13))
        ));
        // Also inside a nested array.
        let mut w = W::new();
        w.header(3, 0, 1);
        w.kv("bad", 9).u32(14).u64(1);
        assert!(matches!(
            GgufFile::from_bytes(w.finish()),
            Err(GgufError::UnknownValueType(14))
        ));
    }

    #[test]
    fn invalid_bool_rejected() {
        // gguf.md, GGUF_METADATA_VALUE_TYPE_BOOL: anything but 0/1 is invalid.
        let mut w = W::new();
        w.header(3, 0, 1);
        w.kv("b", 7).u8(2);
        assert!(matches!(
            GgufFile::from_bytes(w.finish()),
            Err(GgufError::InvalidBool)
        ));
    }

    #[test]
    fn invalid_alignment_rejected() {
        // general.alignment must be a multiple of 8 (gguf.md, "General").
        let mut w = W::new();
        w.header(3, 0, 1);
        w.kv("general.alignment", 4).u32(7);
        assert!(matches!(
            GgufFile::from_bytes(w.finish()),
            Err(GgufError::InvalidAlignment(7))
        ));
    }

    #[test]
    fn reader_based_open_matches_from_bytes() {
        // GgufFile::open takes a crate Read (specs/090-inference.md).
        let bytes = aligned_file();
        let file = GgufFile::open(&bytes[..]).unwrap();
        assert_eq!(file.tensor_count(), 2);
        assert_eq!(file.tensor_data(file.tensor_info("blk.0.bias").unwrap()).unwrap()[0], 0xAA);
    }

    #[test]
    fn align_offset_helper() {
        // gguf.md, align_offset().
        assert_eq!(align_offset(0, 32), 0);
        assert_eq!(align_offset(24, 32), 32);
        assert_eq!(align_offset(32, 32), 32);
        assert_eq!(align_offset(33, 32), 64);
    }
}