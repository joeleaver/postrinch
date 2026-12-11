use sha2::{Digest, Sha256};

use super::*;
use crate::blobs::test_mail::{lines, picture};

fn message(eol: &str, body: &str) -> String {
    crate::blobs::test_mail::message(eol, "the picture", body)
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn round_trip(raw: &[u8]) -> Split {
    let split = split(raw, sha).expect("split");
    let file = encode_file(&split.cuts, &split.skeleton);
    let mut reader = &file[..];
    let cuts = read_cuts(&mut reader).unwrap();
    assert_eq!(cuts, split.cuts);
    let rebuilt = rebuild(&cuts, reader, |i| Ok(split.parts[i].clone())).unwrap();
    assert_eq!(rebuilt, raw);
    split
}

#[test]
fn a_big_attachment_is_cut_out_and_put_back() {
    let png = picture(200_000, 1);
    for eol in ["\r\n", "\n"] {
        for len in [76, 72, 64] {
            let raw = message(eol, &lines(&png, len, eol));
            let split = round_trip(raw.as_bytes());
            assert_eq!(split.parts, std::slice::from_ref(&png));
            assert_eq!(split.cuts[0].sha256, sha(&png));
            assert!(split.skeleton.len() < 400, "{}", split.skeleton.len());
        }
    }
}

#[test]
fn the_same_picture_in_two_messages_is_the_same_part() {
    let png = picture(100_000, 2);
    let one = message("\r\n", &lines(&png, 76, "\r\n"));
    let two = one.replace("the picture", "Re: the picture");
    let (a, b) = (round_trip(one.as_bytes()), round_trip(two.as_bytes()));
    assert_eq!(a.cuts[0].sha256, b.cuts[0].sha256);
}

#[test]
fn a_body_that_ends_without_a_line_ending_or_with_two_rebuilds() {
    let png = picture(90_000, 3);
    let body = lines(&png, 76, "\r\n");
    // The last line runs straight into the boundary's line ending, or a
    // blank line comes before it.
    for raw in [
        message("\r\n", &body),
        message("\r\n", &format!("{body}\r\n")),
        format!("Content-Transfer-Encoding: base64\r\n\r\n{body}"),
        format!("Content-Transfer-Encoding: base64\r\n\r\n{body}\r\n"),
    ] {
        round_trip(raw.as_bytes());
    }
}

#[test]
fn several_attachments_each_get_a_cut() {
    let (a, b) = (picture(70_000, 4), picture(80_000, 5));
    let raw = [
        "Content-Type: multipart/mixed; boundary=x",
        "",
        "--x",
        "Content-Transfer-Encoding: base64",
        "",
        &lines(&a, 76, "\r\n"),
        "--x",
        "Content-Type: text/plain",
        "",
        "between",
        "--x",
        "Content-Transfer-Encoding: base64",
        "",
        &lines(&b, 76, "\r\n"),
        "--x--",
        "",
    ]
    .join("\r\n");
    let split = round_trip(raw.as_bytes());
    assert_eq!(split.parts, [a, b]);
}

#[test]
fn what_would_not_rebuild_exactly_is_kept_whole() {
    let png = picture(100_000, 6);
    // Lines of uneven length, as a careless sender writes them.
    let text = STANDARD.encode(&png);
    let uneven = format!(
        "{}\r\n{}",
        &text[..100],
        lines(&text.as_bytes()[100..], 76, "\r\n")
    );
    assert!(split(message("\r\n", &uneven).as_bytes(), sha).is_none());
    // A small attachment is not worth a file of its own.
    let small = lines(&picture(1_000, 7), 76, "\r\n");
    assert!(split(message("\r\n", &small).as_bytes(), sha).is_none());
    // Nor is mail with no base64 at all.
    assert!(split(b"Subject: hi\r\n\r\nhello\r\n", sha).is_none());
}

#[test]
fn a_damaged_skeleton_is_an_error() {
    let png = picture(100_000, 8);
    let raw = message("\r\n", &lines(&png, 76, "\r\n"));
    let split = split(raw.as_bytes(), sha).unwrap();
    let file = encode_file(&split.cuts, &split.skeleton);
    assert!(read_cuts(&mut &b"not a skeleton at all"[..]).is_err());
    assert!(read_cuts(&mut &file[..30]).is_err(), "cut short");
    let mut far = split.cuts.clone();
    far[0].offset = split.skeleton.len() as u64 + 1;
    assert!(rebuild(&far, &split.skeleton, |_| Ok(png.clone())).is_err());
    let mut flat = split.cuts.clone();
    flat[0].line_len = 0;
    assert!(rebuild(&flat, &split.skeleton, |_| Ok(png.clone())).is_err());
}

#[test]
fn bodies_of_every_length_and_line_length_rebuild() {
    // Decoding goes a few thousand characters at a time: lengths on and
    // around those pieces, each padding, and lines that do and do not
    // divide them.
    for n in [49_152, 49_153, 49_154, 65_535, 65_536, 98_305] {
        let png = picture(n, 9);
        for len in [4, 76, 77, 1000, 4096, 4097] {
            for eol in ["\r\n", "\n"] {
                let raw = message(eol, &lines(&png, len, eol));
                assert_eq!(
                    round_trip(raw.as_bytes()).parts,
                    std::slice::from_ref(&png),
                    "{n}, {len}, {eol:?}"
                );
            }
        }
    }
    // One encoding of 65,532 characters, just short of MIN_CUT, stays.
    let short = message("\r\n", &lines(&picture(49_149, 9), 76, "\r\n"));
    assert!(split(short.as_bytes(), sha).is_none());
}

#[test]
fn padding_inside_a_body_keeps_it_whole() {
    // Two encodings run together, the first padded: every piece of it
    // decodes, but no single encoding gives it back.
    let (a, b) = (picture(3_071, 10), picture(70_000, 11));
    let text = format!("{}{}", STANDARD.encode(&a), STANDARD.encode(&b));
    assert!(text[..4096].ends_with('='), "the padding ends a piece");
    let body: Vec<&str> = text
        .as_bytes()
        .chunks(76)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect();
    let raw = message("\r\n", &body.join("\r\n"));
    assert!(split(raw.as_bytes(), sha).is_none());
}

#[test]
fn a_message_that_goes_on_after_its_last_cut_rebuilds_to_the_end() {
    let png = picture(80_000, 12);
    let raw = format!(
        "{}\r\n--b--\r\nan epilogue that is not base64\r\n",
        message("\r\n", &lines(&png, 76, "\r\n"))
    );
    round_trip(raw.as_bytes());
}
