//! MD5 (RFC 1321), the checksum Google Drive keeps with each file (#1331): a
//! demo whose own MD5 is that one has every byte of the file in the cloud, and
//! nothing had to be downloaded to know. It says that two files are the same,
//! never that nobody made them look so: MD5 is no protection against someone
//! who builds a file to match.

use std::fmt;
use std::io::{self, Read};
use std::str::FromStr;

/// A file's MD5. Its text form is 32 hex digits.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Md5([u8; 16]);

impl fmt::Display for Md5 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Md5 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Md5({self})")
    }
}

/// A text that is no MD5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAnMd5;

impl fmt::Display for NotAnMd5 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not 32 hex digits")
    }
}

impl std::error::Error for NotAnMd5 {}

impl FromStr for Md5 {
    type Err = NotAnMd5;

    fn from_str(text: &str) -> Result<Self, NotAnMd5> {
        // `from_str_radix` alone takes a sign too.
        if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(NotAnMd5);
        }
        let bits = u128::from_str_radix(text, 16).map_err(|_| NotAnMd5)?;
        Ok(Self(bits.to_be_bytes()))
    }
}

impl TryFrom<String> for Md5 {
    type Error = NotAnMd5;

    fn try_from(text: String) -> Result<Self, NotAnMd5> {
        text.parse()
    }
}

impl From<Md5> for String {
    fn from(md5: Md5) -> Self {
        md5.to_string()
    }
}

/// Works out the MD5 of everything read through it.
pub struct Md5Reader<R> {
    inner: R,
    state: [u32; 4],
    /// The start of a block that isn't full yet.
    waiting: [u8; BLOCK],
    /// Everything read so far, in bytes.
    length: u64,
}

const BLOCK: usize = 64;

impl<R> Md5Reader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            waiting: [0; BLOCK],
            length: 0,
        }
    }

    /// The MD5 of what was read.
    pub fn finish(mut self) -> Md5 {
        let bits = self.length.wrapping_mul(8);
        let used = self.used();
        // A one bit, then zeros, so that the length ends a block.
        let zeros = (BLOCK + BLOCK - 9 - used) % BLOCK;
        let mut end = vec![0; 1 + zeros];
        end[0] = 0x80;
        end.extend(bits.to_le_bytes());
        self.add(&end);
        let mut bytes = [0; 16];
        for (to, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *to = word.to_le_bytes();
        }
        Md5(bytes)
    }

    /// How much of `waiting` is filled.
    fn used(&self) -> usize {
        (self.length % BLOCK as u64) as usize
    }

    fn add(&mut self, mut data: &[u8]) {
        let used = self.used();
        self.length += data.len() as u64;
        if used > 0 {
            let (now, rest) = data.split_at(data.len().min(BLOCK - used));
            self.waiting[used..used + now.len()].copy_from_slice(now);
            if used + now.len() < BLOCK {
                return;
            }
            mix(&mut self.state, &self.waiting);
            data = rest;
        }
        let (blocks, rest) = data.as_chunks::<BLOCK>();
        for block in blocks {
            mix(&mut self.state, block);
        }
        self.waiting[..rest.len()].copy_from_slice(rest);
    }
}

impl<R: Read> Read for Md5Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.add(&buf[..n]);
        Ok(n)
    }
}

/// RFC 1321's shifts, four for each round.
const SHIFTS: [[u32; 4]; 4] = [
    [7, 12, 17, 22],
    [5, 9, 14, 20],
    [4, 11, 16, 23],
    [6, 10, 15, 21],
];

/// RFC 1321's table: 2^32 times the sine of 1, 2, 3 and so on, without its sign.
const SINES: [u32; 64] = [
    0xd76a_a478,
    0xe8c7_b756,
    0x2420_70db,
    0xc1bd_ceee,
    0xf57c_0faf,
    0x4787_c62a,
    0xa830_4613,
    0xfd46_9501,
    0x6980_98d8,
    0x8b44_f7af,
    0xffff_5bb1,
    0x895c_d7be,
    0x6b90_1122,
    0xfd98_7193,
    0xa679_438e,
    0x49b4_0821,
    0xf61e_2562,
    0xc040_b340,
    0x265e_5a51,
    0xe9b6_c7aa,
    0xd62f_105d,
    0x0244_1453,
    0xd8a1_e681,
    0xe7d3_fbc8,
    0x21e1_cde6,
    0xc337_07d6,
    0xf4d5_0d87,
    0x455a_14ed,
    0xa9e3_e905,
    0xfcef_a3f8,
    0x676f_02d9,
    0x8d2a_4c8a,
    0xfffa_3942,
    0x8771_f681,
    0x6d9d_6122,
    0xfde5_380c,
    0xa4be_ea44,
    0x4bde_cfa9,
    0xf6bb_4b60,
    0xbebf_bc70,
    0x289b_7ec6,
    0xeaa1_27fa,
    0xd4ef_3085,
    0x0488_1d05,
    0xd9d4_d039,
    0xe6db_99e5,
    0x1fa2_7cf8,
    0xc4ac_5665,
    0xf429_2244,
    0x432a_ff97,
    0xab94_23a7,
    0xfc93_a039,
    0x655b_59c3,
    0x8f0c_cc92,
    0xffef_f47d,
    0x8584_5dd1,
    0x6fa8_7e4f,
    0xfe2c_e6e0,
    0xa301_4314,
    0x4e08_11a1,
    0xf753_7e82,
    0xbd3a_f235,
    0x2ad7_d2bb,
    0xeb86_d391,
];

/// RFC 1321's step for one block.
fn mix(state: &mut [u32; 4], block: &[u8; BLOCK]) {
    let mut words = [0u32; 16];
    for (word, bytes) in words.iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_le_bytes(*bytes);
    }
    let mut turned = *state;
    round(
        &mut turned,
        &words,
        0,
        |i| i,
        |[_, b, c, d]| d ^ (b & (c ^ d)),
    );
    round(
        &mut turned,
        &words,
        1,
        |i| 5 * i + 1,
        |[_, b, c, d]| c ^ (d & (b ^ c)),
    );
    round(
        &mut turned,
        &words,
        2,
        |i| 3 * i + 5,
        |[_, b, c, d]| b ^ c ^ d,
    );
    round(
        &mut turned,
        &words,
        3,
        |i| 7 * i,
        |[_, b, c, d]| c ^ (b | !d),
    );
    for (kept, new) in state.iter_mut().zip(turned) {
        *kept = kept.wrapping_add(new);
    }
}

/// The 16 steps of round `number`: which word each takes, and how it mixes.
#[inline(always)]
fn round(
    state: &mut [u32; 4],
    words: &[u32; 16],
    number: usize,
    word: impl Fn(usize) -> usize,
    mixed: impl Fn([u32; 4]) -> u32,
) {
    for i in 0..16 {
        let [a, b, c, d] = *state;
        let sum = a
            .wrapping_add(mixed(*state))
            .wrapping_add(SINES[16 * number + i])
            .wrapping_add(words[word(i) % 16]);
        let turned = sum.rotate_left(SHIFTS[number][i % 4]);
        *state = [d, b.wrapping_add(turned), b, c];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read `at_once` bytes at a time.
    fn md5_of(data: &[u8], at_once: usize) -> String {
        let mut reader = Md5Reader::new(data);
        let mut buf = vec![0; at_once];
        while reader.read(&mut buf).unwrap() > 0 {}
        reader.finish().to_string()
    }

    /// RFC 1321, appendix A.5.
    #[test]
    fn the_rfcs_own_examples_come_out() {
        for (text, md5) in [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("a", "0cc175b9c0f1b6a831c399e269772661"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            (
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                "d174ab98d277d9f5a5611c2c9f419d9f",
            ),
            (
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
                "57edf4a22be3c955ac49da2e2107b67a",
            ),
        ] {
            assert_eq!(md5_of(text.as_bytes(), 1024), md5, "{text}");
        }
    }

    /// Around a block's end the padding takes one block more, and a drive gives
    /// a file in pieces of any size. Answers from another program (`md5sum`).
    #[test]
    fn any_length_in_any_pieces_comes_out_the_same() {
        let data: Vec<u8> = (0..200u32).map(|i| (i * 7 % 251) as u8).collect();
        for (length, md5) in LENGTHS {
            for at_once in [1, 3, 63, 64, 65, 200] {
                assert_eq!(
                    md5_of(&data[..length], at_once),
                    md5,
                    "{length} by {at_once}"
                );
            }
        }
    }

    /// A demo can be longer than the 512 MB whose bits fill 32 bits.
    #[test]
    fn the_length_is_kept_whole() {
        // As if 4 GB of whole blocks had left the state it starts with.
        let ended = |length: u64| {
            let mut reader = Md5Reader::new(std::io::empty());
            reader.length = length;
            reader.finish()
        };
        assert_ne!(ended(1 << 29), ended(0));
        assert_ne!(ended(1 << 32), ended(0));
    }

    const LENGTHS: [(usize, &str); 7] = [
        (55, "a3c81137436036ad8b477da25301a150"),
        (56, "64c7901679c62fee89dae9fdc90f6cdc"),
        (57, "de3640741df50a25ebfbf7bfad1df856"),
        (63, "ca2a2c51613f550d77bfa700fa71b2f3"),
        (64, "c1e181645d10867b9810b9ab454f39fd"),
        (65, "8ce7034cd47c2e5766f920d9f6cd25b2"),
        (200, "54d1434448caf5a019be2b09287f3949"),
    ];

    #[test]
    fn only_32_hex_digits_are_a_checksum() {
        let md5: Md5 = "D41D8CD98F00B204E9800998ECF8427E".parse().unwrap();
        assert_eq!(md5.to_string(), "d41d8cd98f00b204e9800998ecf8427e");
        for text in [
            "",
            "d41d8cd98f00b204e9800998ecf8427",
            "+41d8cd98f00b204e9800998ecf8427e",
            "d41d8cd98f00b204e9800998ecf8427g",
            "d41d8cd98f00b204e9800998ecf8427e0",
        ] {
            assert_eq!(text.parse::<Md5>(), Err(NotAnMd5), "{text}");
        }
    }
}
