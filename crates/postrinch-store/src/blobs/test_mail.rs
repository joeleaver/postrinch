//! Mail with big attachments, for the tests of skeletons.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// `n` bytes that do not repeat in any simple way, as a picture's.
pub(crate) fn picture(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).max(1);
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

/// `bytes` in base64, in lines of `len` ended by `eol` (the last one not).
pub(crate) fn lines(bytes: &[u8], len: usize, eol: &str) -> String {
    let text = STANDARD.encode(bytes);
    let lines: Vec<&str> = text
        .as_bytes()
        .chunks(len)
        .map(|c| std::str::from_utf8(c).expect("base64 is ASCII"))
        .collect();
    lines.join(eol)
}

/// A message with `subject`, a line of text and `body` as a picture's
/// base64 body, its lines ended by `eol`.
pub(crate) fn message(eol: &str, subject: &str, body: &str) -> String {
    [
        "From: ada@example.org",
        &format!("Subject: {subject}"),
        "Content-Type: multipart/mixed; boundary=\"b\"",
        "",
        "--b",
        "Content-Type: text/plain",
        "",
        "see attached",
        "--b",
        "Content-Type: image/png",
        "Content-Transfer-Encoding: base64",
        "",
        body,
        "--b--",
        "",
    ]
    .join(eol)
}

/// A message carrying `picture` as an attachment, laid out as most mail is.
pub(crate) fn mail_with(picture: &[u8], subject: &str) -> Vec<u8> {
    message("\r\n", subject, &lines(picture, 76, "\r\n")).into_bytes()
}
