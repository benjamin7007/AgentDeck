use anyhow::{bail, Result};
use sha2::{Digest, Sha256};

pub const BEGIN: &str = "<!-- agentdeck:personal-context:begin v1 -->";
pub const END: &str = "<!-- agentdeck:personal-context:end -->";
pub const LIMIT: usize = 256 * 1024;

pub fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn validate_text(text: &str) -> Result<()> {
    if text.len() > LIMIT || text.contains('\0') {
        bail!("PROFILE_INVALID: expected UTF-8 text no larger than 256 KiB");
    }
    Ok(())
}

pub fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn validate_body(body: &str) -> Result<String> {
    validate_text(body)?;
    if body.contains("<!-- agentdeck:personal-context:") {
        bail!("PROFILE_MARKERS: shared text contains a reserved marker");
    }
    Ok(normalize(body))
}

fn block_range(text: &str) -> Result<Option<(usize, usize, usize)>> {
    validate_text(text)?;
    let starts: Vec<_> = text.match_indices(BEGIN).map(|(p, _)| p).collect();
    let ends: Vec<_> = text.match_indices(END).map(|(p, _)| p).collect();
    if starts.is_empty() && ends.is_empty() {
        if text.contains("<!-- agentdeck:personal-context:") {
            bail!("PROFILE_MARKERS: unrecognized shared block marker");
        }
        return Ok(None);
    }
    if starts.len() != 1 || ends.len() != 1 || starts[0] >= ends[0] {
        bail!("PROFILE_MARKERS: missing, duplicated or nested shared block");
    }
    let (start, end) = (starts[0], ends[0]);
    let is_line_start = |p: usize| p == 0 || text.as_bytes()[p - 1] == b'\n';
    let after_begin = &text[start + BEGIN.len()..];
    let newline = if after_begin.starts_with("\r\n") {
        2
    } else if after_begin.starts_with('\n') {
        1
    } else {
        0
    };
    let tail = &text[end + END.len()..];
    if !is_line_start(start)
        || !is_line_start(end)
        || newline == 0
        || !(tail.is_empty() || tail.starts_with('\n') || tail.starts_with("\r\n"))
        || text.matches("<!-- agentdeck:personal-context:").count() != 2
    {
        bail!("PROFILE_MARKERS: markers must be unique complete lines");
    }
    Ok(Some((start, start + BEGIN.len() + newline, end)))
}

pub fn managed_body(text: &str) -> Result<Option<String>> {
    let Some((_, body_start, end)) = block_range(text)? else {
        return Ok(None);
    };
    let body = &text[body_start..end];
    let body = body
        .strip_suffix("\r\n")
        .or_else(|| body.strip_suffix('\n'))
        .unwrap_or(body);
    Ok(Some(validate_body(body)?))
}

pub fn render_target(original: &str, body: &str) -> Result<String> {
    let body = validate_body(body)?;
    let range = block_range(original)?;
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let block = format!(
        "{BEGIN}{newline}{}{newline}{END}",
        body.replace('\n', newline)
    );
    let rendered = if let Some((start, _, end)) = range {
        format!(
            "{}{}{}",
            &original[..start],
            block,
            &original[end + END.len()..]
        )
    } else {
        let separator = if original.is_empty() || original.ends_with(&format!("{newline}{newline}"))
        {
            String::new()
        } else if original.ends_with('\n') {
            newline.into()
        } else {
            format!("{newline}{newline}")
        };
        format!("{original}{separator}{block}{newline}")
    };
    validate_text(&rendered)?;
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_crlf_and_unmanaged_bytes() {
        let original =
            format!("\u{feff}# Claude only\r\nkeep\r\n{BEGIN}\r\nold\r\n{END}\r\n# Tail\r\nlast");
        let expected = format!(
            "\u{feff}# Claude only\r\nkeep\r\n{BEGIN}\r\nnew\r\nbody\r\n{END}\r\n# Tail\r\nlast"
        );
        let rendered = render_target(&original, "new\nbody").unwrap();
        assert_eq!(rendered, expected);
        assert_eq!(managed_body(&rendered).unwrap(), Some("new\nbody".into()));
    }

    #[test]
    fn adds_one_block_to_an_unmanaged_file_without_deleting_existing_text() {
        assert_eq!(managed_body("specific rules").unwrap(), None);
        let rendered = render_target("specific rules", "shared").unwrap();
        assert_eq!(
            rendered,
            format!("specific rules\n\n{BEGIN}\nshared\n{END}\n")
        );
        assert_eq!(render_target(&rendered, "shared").unwrap(), rendered);
    }

    #[test]
    fn rejects_broken_duplicate_nested_or_inline_markers() {
        for input in [
            BEGIN.to_string(),
            END.to_string(),
            format!("{END}\n{BEGIN}"),
            format!("{BEGIN}\n{BEGIN}\n{END}\n{END}"),
            format!("{BEGIN}\na\n{END}\n{BEGIN}\nb\n{END}"),
            format!("prefix{BEGIN}\nx\n{END}"),
        ] {
            assert!(managed_body(&input).is_err(), "accepted {input}");
            assert!(render_target(&input, "new").is_err(), "overwrote {input}");
        }
    }

    #[test]
    fn rejects_reserved_markers_binary_and_oversize_instead_of_truncating() {
        assert!(validate_body(BEGIN).is_err());
        assert!(validate_body(END).is_err());
        assert!(validate_body("a\0b").is_err());
        assert!(validate_body(&"x".repeat(LIMIT + 1)).is_err());
        assert_eq!(validate_body("a\r\nb\r\n").unwrap(), "a\nb\n");
    }

    #[test]
    fn roundtrips_trailing_blank_lines_and_empty_body() {
        for body in ["", "x\n", "x\n\n", "\n", "one\ntwo"] {
            let rendered = render_target("", body).unwrap();
            assert_eq!(managed_body(&rendered).unwrap().as_deref(), Some(body));
        }
    }
}
