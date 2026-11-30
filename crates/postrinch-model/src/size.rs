//! Sizes, as people read them.

/// A size as people read one: 84 KB, 4.6 MB.
pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} bytes")
    } else if b < KB * KB {
        format!("{:.0} KB", (b / KB).max(1.0))
    } else if b < KB * KB * KB {
        format!("{} MB", one_place(b / KB / KB))
    } else {
        format!("{} GB", one_place(b / KB / KB / KB))
    }
}

/// A number to one decimal place, without a trailing `.0`.
fn one_place(n: f64) -> String {
    let text = format!("{n:.1}");
    text.strip_suffix(".0").map(str::to_owned).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_people_say_them() {
        assert_eq!(size_text(86_016), "84 KB");
        assert_eq!(size_text(4_823_449), "4.6 MB");
        assert_eq!(size_text(25 * 1024 * 1024), "25 MB");
    }
}
