# How Windows reads HLAE's ffmpeg.ini

HLAE reads `ffmpeg.ini` with `GetPrivateProfileStringW("Ffmpeg", "Path")`. Studio's HLAE FFmpeg row (`native/src/shared/hlae_ffmpeg.rs`, `decode_ini` and `parse_ini_path`) has to give the answer HLAE will get, or the row says Linked for a file HLAE reads no path from (or Missing for one it runs). #1572 and #1622.

Measured on Windows 11 (build 26300) by writing about 250 small ini files and comparing Windows' answer with the reader. The Rust test `the_reader_agrees_with_windows_on_every_measured_case` (`#[ignore]`d, Windows only) repeats the main cases against Windows itself.

## Decoding

- An odd number of bytes is never Unicode, with a byte-order mark or without: Windows reads no path. `IsTextUnicode` agrees (it returns false with the odd-length flag).
- Even length, UTF-16 LE with a byte-order mark: Unicode.
- Even length, UTF-16 LE without one: Unicode when `IsTextUnicode` says so. It agreed with Windows in every case measured, including a first line of 40 Cyrillic letters or 80 or 600 CJK characters, which a "most of the first 32 units are ASCII" rule misses. Off Windows the reader falls back to that rule.
- Anything else is the system ANSI code page. A UTF-8 byte-order mark is not dropped (it spoils a `[Ffmpeg]` on the first line, and nothing after a comment or blank line). UTF-16 BE reads as no path.

## Lines, keys and values

- A lone CR ends a line, as CR LF and LF do. A CR inside a value ends the value.
- A NUL ends the value; a NUL in the key means no path; a NUL on an earlier line changes nothing.
- U+0001 to U+0020 are trimmed around the key, the value and a line, before `[` and inside the brackets. Nothing else is: U+007F, U+0085, a no-break space (U+00A0) and U+3000 stay, so `[Ffmpeg<NBSP>]` is not the Ffmpeg section and a path ending in a no-break space is a different file.
- One oddity not copied: an ANSI file that starts with NUL bytes reads its path on Windows and none here.
