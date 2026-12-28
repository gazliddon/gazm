//! Text-level rmac macro expansion for the JRISC backend.
//!
//! rmac's GPU assembler uses classic text macros:
//!
//! ```text
//!         MACRO sdiv                 ; Divide, keeping sign
//!         move \2,r27
//!         abs \2
//!         div \1,\2
//!         btst #31,r27
//!         jr z,\~sdtt
//!         nop
//!         neg \2
//! \~sdtt:
//!         ENDM
//! ```
//!
//! `\N` substitutes the N-th invocation argument (comma-separated);
//! `\~name` expands to a per-invocation unique label so repeated
//! invocations don't collide. The whole source text is expanded before
//! lexing, so the rest of the pipeline never sees a backslash.

/// Expand every `MACRO` definition and invocation in `text`.
/// Definitions are collected first (order-independent), then every
/// top-level invocation line is replaced by its substituted body.
pub fn expand_jrisc_macros(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();

    // Keep names and bodies borrowed, including forward and duplicate
    // definitions. The first matching definition wins.
    let mut defs = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if !first_word(line).is_some_and(|w| w.eq_ignore_ascii_case("macro")) {
            continue;
        }
        let start = i;
        while i < lines.len()
            && !first_word(lines[i]).is_some_and(|w| w.eq_ignore_ascii_case("endm"))
        {
            i += 1;
        }
        if let Some(name) = second_word(line) {
            defs.push((name, &lines[start..i]));
        }
        i += 1;
    }

    if defs.is_empty() {
        return text.to_string();
    }

    // Pass 2: expand invocations, skipping macro-definition regions.
    let mut uniq = 0usize;
    let mut in_def = false;
    let mut out = String::with_capacity(text.len());
    for line in &lines {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('*') {
            if in_def {
                continue;
            }
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let (label, rest_of_line) = strip_label_prefix(trimmed);
        let word = first_word(rest_of_line).unwrap_or_default();
        if in_def {
            if word.eq_ignore_ascii_case("endm") {
                in_def = false;
            }
            continue;
        }
        if word.eq_ignore_ascii_case("macro") {
            in_def = true;
            continue;
        }
        let Some((_, body)) = defs.iter().find(|(n, _)| n.eq_ignore_ascii_case(word)) else {
            out.push_str(line);
            out.push('\n');
            continue;
        };

        // Parse the invocation arguments: everything after the name,
        // split on commas, with any trailing comment stripped.
        let rest_trimmed = rest_of_line.trim_start();
        let rest = &rest_trimmed[word.len()..];
        let rest = rest.split(';').next().unwrap_or("");
        let args: smallvec::SmallVec<[&str; 4]> = rest.split(',').map(|a| a.trim()).collect();

        let uniq_id = uniq;
        uniq += 1;

        for (i, body_line) in body.iter().enumerate() {
            if i == 0 {
                if let Some(lbl) = label {
                    out.push_str(lbl);
                    out.push_str(": ");
                }
            }
            expand_body_line(&mut out, body_line, &args, uniq_id);
            out.push('\n');
        }
    }
    // Match lines().join("\n"), including any final empty line.
    out.pop();
    out
}

/// Append a macro line, borrowing literal runs between substitutions.
fn expand_body_line(out: &mut String, mut line: &str, args: &[&str], uniq: usize) {
    use std::fmt::Write;
    while let Some((literal, tail)) = line.split_once('\\') {
        out.push_str(literal);
        if let Some(label) = tail.strip_prefix('~') {
            line = label.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_');
            out.push_str(&label[..label.len() - line.len()]);
            let _ = write!(out, "__u{uniq}");
        } else {
            line = tail.trim_start_matches(|c: char| c.is_ascii_digit());
            let digits = &tail[..tail.len() - line.len()];
            if digits.is_empty() {
                out.push('\\');
            } else if let Some(arg) = digits
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .and_then(|i| args.get(i))
            {
                out.push_str(arg);
            }
        }
    }
    out.push_str(line);
}

/// Split `label: rest` off a line (an optional identifier followed by a
/// colon at the start). Returns the label (without the colon) and the rest.
fn strip_label_prefix(line: &str) -> (Option<&str>, &str) {
    if let Some(colon) = line.find(':') {
        let head = &line[..colon];
        if !head.is_empty()
            && head
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        {
            return (Some(head), &line[colon + 1..]);
        }
    }
    (None, line)
}

/// The first whitespace-delimited word of a line (comments not stripped).
fn first_word(line: &str) -> Option<&str> {
    line.split_whitespace().next()
}

/// The second whitespace-delimited word of a line.
fn second_word(line: &str) -> Option<&str> {
    line.split_whitespace().nth(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_basic_macro() {
        let src = "\
        MACRO foo
        move \\1,r27
        jr z,\\~here
        nop
\\~here:
        ENDM
        foo r5
        foo r6
";
        let out = expand_jrisc_macros(src);
        assert!(out.contains("move r5,r27"));
        assert!(out.contains("move r6,r27"));
        assert!(out.contains("jr z,here__u0"));
        assert!(out.contains("jr z,here__u1"));
        assert!(out.contains("here__u0:"));
        assert!(out.contains("here__u1:"));
        assert!(!out.contains("MACRO"));
        assert!(!out.contains("ENDM"));
        assert!(!out.contains('\\'), "output: {out}");
    }

    #[test]
    fn multiple_args() {
        let src = "\
        MACRO fmult
        mult \\1,\\2
        ENDM
        fmult x1_n,x2_n
";
        let out = expand_jrisc_macros(src);
        assert!(out.contains("mult x1_n,x2_n"));
    }

    #[test]
    fn leaves_plain_lines_alone() {
        let src = "move r1,r0\nload (r0),r1\n";
        assert_eq!(expand_jrisc_macros(src), src);
    }
}

#[test]
fn labelled_forward_call_and_multidigit_arguments() {
    let source = "start: Foo a,b,c,d,e,f,g,h,i,j ; comment\r\nmacro FOO\r\n\\~α_1: move \\10,\\1 ; \\0\\11\\?\r\nendm\r\n";
    assert_eq!(
        expand_jrisc_macros(source),
        "start: α_1__u0: move j,a ; \\?"
    );
}
