//! Generates the Markdown pages of the Vishnu Sahasranama book from its `data/vishnu.csv`.
//!
//! The CSV needs a header row with these columns, in any order (other columns are ignored):
//!
//! - `Sankara BAzya`: free text, shown as is. Use `--` for no comment.
//! - `Devanagari`: the word. The page shows it as `ॐ <word> नमः`.
//! - `SLP1`: the word in SLP1.
//! - `Lisp`: the expression, in Devanagari or SLP1. It may be empty.
//!
//! Every row with an expression is derived. A row whose derivation does not give its `SLP1` word
//! is listed as a warning, and the pages are still written.
//!
//! Usage (from the repository root):
//!
//! ```text
//! cargo run --release --manifest-path tools/make-pages/Cargo.toml
//! ```
//!
//! It writes `names-NNNN.md` (100 rows each) and `SUMMARY.md` into the book's `src/`.
//!
//! With `-- --format-csv`, it instead rewrites the `Lisp` column of the CSV, laying out each
//! expression as the pages show it. Nothing else in the file changes, and a second run changes
//! nothing.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::exit;

use vidyut_lipi::{Lipika, Scheme};
use vidyut_prakriya::vyakarana_lisp_codec::encode_expression;
use vidyut_prakriya::vyakarana_lisp_wrap::{Evaluation, LispEvaluator, SectionBody};
use vidyut_prakriya::{Dhatupatha, Vyakarana};

const INPUT: &str = "books/vishnu-sahasranama/data/vishnu.csv";
const OUTPUT: &str = "books/vishnu-sahasranama/src";
const DEMO: &str = "https://ambuda-org.github.io/vidyullekha/index.html";
const ROWS_PER_PAGE: usize = 100;

/// Splits CSV text into records of fields. A quoted field may contain commas and newlines, and a
/// `""` inside it is a quote.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' => in_quotes = true,
                ',' => record.push(std::mem::take(&mut field)),
                '\r' => {}
                '\n' => {
                    record.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut record));
                }
                _ => field.push(c),
            }
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    records
}

/// Escapes text for HTML, as Python's `html.escape` does.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

fn is_devanagari(c: char) -> bool {
    ('\u{0900}'..='\u{097F}').contains(&c)
}

/// Converts the Devanagari in `input` to SLP1 and leaves other text as it is. This is
/// `lispToSlp1` of the web app.
fn lisp_to_slp1(lipika: &mut Lipika, input: &str) -> String {
    let mut prepared = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '\u{0966}'..='\u{096F}' => prepared.push((b'0' + (c as u32 - 0x0966) as u8) as char),
            '\u{0952}' => prepared.push('\\'),
            '\u{0951}' | '\u{1CE1}' => prepared.push('^'),
            _ => prepared.push(c),
        }
    }

    let mut out = String::with_capacity(prepared.len());
    let mut run = String::new();
    let flush = |lipika: &mut Lipika, run: &mut String, out: &mut String| {
        if !run.is_empty() {
            out.push_str(&lipika.transliterate(run.as_str(), Scheme::Devanagari, Scheme::Slp1));
            run.clear();
        }
    };
    for c in prepared.chars() {
        if is_devanagari(c) {
            run.push(c);
        } else {
            flush(lipika, &mut run, &mut out);
            out.push(c);
        }
    }
    flush(lipika, &mut run, &mut out);
    out
}

/// The line width at which an expression is broken. This is `FORMAT_WIDTH` of the web app.
const FORMAT_WIDTH: usize = 72;

/// How much one level of nesting is indented.
const INDENT: &str = "  ";

/// A parsed expression: an atom, with its width, or a list.
enum Node {
    Atom { text: String, width: usize },
    List(Vec<Node>),
}

impl Node {
    /// The node on one line, with its width.
    fn flat(&self) -> (String, usize) {
        match self {
            Node::Atom { text, width } => (text.clone(), *width),
            Node::List(items) => {
                let parts: Vec<(String, usize)> = items.iter().map(Node::flat).collect();
                let text = parts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ");
                let width = parts.iter().map(|(_, w)| w).sum::<usize>()
                    + parts.len().saturating_sub(1)
                    + 2;
                (format!("({text})"), width)
            }
        }
    }
}

/// Whether `c` separates atoms. This is `\s` of JavaScript, as the web app uses.
fn is_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// Parses `text` into nodes, or returns None if its parentheses do not balance. `width` gives the
/// width of an atom.
fn parse_nodes(text: &str, width: &mut dyn FnMut(&str) -> usize) -> Option<Vec<Node>> {
    fn flush(token: &mut String, stack: &mut [Vec<Node>], width: &mut dyn FnMut(&str) -> usize) {
        if !token.is_empty() {
            let w = width(token);
            let text = std::mem::take(token);
            stack.last_mut().expect("the stack is never empty").push(Node::Atom { text, width: w });
        }
    }
    let mut stack: Vec<Vec<Node>> = vec![Vec::new()];
    let mut token = String::new();
    for c in text.chars() {
        if c == '(' {
            flush(&mut token, &mut stack, width);
            stack.push(Vec::new());
        } else if c == ')' {
            flush(&mut token, &mut stack, width);
            if stack.len() == 1 {
                return None;
            }
            let list = stack.pop().expect("checked above");
            stack.last_mut().expect("the root is left").push(Node::List(list));
        } else if is_space(c) {
            flush(&mut token, &mut stack, width);
        } else {
            token.push(c);
        }
    }
    flush(&mut token, &mut stack, width);
    if stack.len() == 1 {
        stack.pop()
    } else {
        None
    }
}

fn atom_text(node: &Node) -> &str {
    match node {
        Node::Atom { text, .. } => text,
        Node::List(_) => unreachable!("only atoms are joined"),
    }
}

fn layout(node: &Node, indent: usize, width: usize) -> String {
    let (flat, flat_width) = node.flat();
    let Node::List(items) = node else { return flat };
    if indent + flat_width <= width {
        return flat;
    }
    let pad = " ".repeat(indent + INDENT.len());
    let atoms_from = |start: usize| {
        items[start..]
            .iter()
            .take_while(|n| matches!(n, Node::Atom { .. }))
            .count()
    };
    let mut lines = Vec::new();
    let mut i = 0;
    let mut first = "(".to_string();
    match items.first() {
        // The head and the atoms that directly follow it stay on the first line.
        Some(Node::Atom { .. }) => {
            let j = atoms_from(0);
            first.push_str(&items[..j].iter().map(atom_text).collect::<Vec<_>>().join(" "));
            i = j;
        }
        Some(list) => {
            first.push_str(&layout(list, indent + 1, width));
            i = 1;
        }
        None => {}
    }
    lines.push(first);
    while i < items.len() {
        if let Node::Atom { .. } = items[i] {
            // A run of atoms shares a line.
            let j = i + atoms_from(i);
            let run = items[i..j].iter().map(atom_text).collect::<Vec<_>>().join(" ");
            lines.push(format!("{pad}{run}"));
            i = j;
        } else {
            lines.push(format!("{pad}{}", layout(&items[i], indent + INDENT.len(), width)));
            i += 1;
        }
    }
    format!("{})", lines.join("\n"))
}

/// Lays out the expression or expressions in `text` as the Format button of the web app does: a
/// list that fits in `FORMAT_WIDTH` columns stays on one line, and a longer one keeps its head on
/// the first line, with each sublist on a line of its own, indented by two spaces. The text of an
/// atom is kept as it is, and `atom_width` gives the width that counts. The web app measures its
/// text in SLP1, so the breaks come out the same for Devanagari. Returns None if the parentheses
/// do not balance.
fn format_lisp(text: &str, atom_width: &mut dyn FnMut(&str) -> usize) -> Option<String> {
    let nodes = parse_nodes(text, atom_width)?;
    Some(
        nodes
            .iter()
            .map(|n| layout(n, 0, FORMAT_WIDTH))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// Escapes a CSV field for a cell of an HTML table inside Markdown. A blank line would end the
/// HTML block, so line breaks become character references, and `{{` must not reach mdBook.
fn cell(s: &str) -> String {
    escape(s)
        .replace('\r', "")
        .replace('\n', "&#10;")
        .replace("{{", "&#123;&#123;")
}

/// All forms that an evaluation derived.
fn forms(e: &Evaluation) -> Vec<&str> {
    let mut out = Vec::new();
    for section in e.blocks.iter().flat_map(|b| &b.sections) {
        match &section.body {
            SectionBody::Derivations(ds) => out.extend(ds.iter().map(|d| d.text.as_str())),
            SectionBody::Table(t) => {
                out.extend(t.cells.iter().flatten().flatten().map(String::as_str))
            }
        }
    }
    out
}

/// Checks that `expression` derives `word`.
fn check(evaluator: &LispEvaluator, expression: &str, word: &str) -> Result<(), String> {
    let result = catch_unwind(AssertUnwindSafe(|| evaluator.evaluate_str(expression)))
        .map_err(|_| "the engine panicked".to_string())??;
    let got = forms(&result);
    if got.contains(&word) {
        Ok(())
    } else {
        Err(format!("derived {got:?}"))
    }
}

/// Writes `records` as CSV: a field is quoted only if it has a comma, a quote or a line break.
fn write_csv(records: &[Vec<String>]) -> String {
    let mut out = String::new();
    for record in records {
        let fields: Vec<String> = record
            .iter()
            .map(|f| {
                if f.contains([',', '"', '\n', '\r']) || (record.len() == 1 && f.is_empty()) {
                    format!("\"{}\"", f.replace('"', "\"\""))
                } else {
                    f.clone()
                }
            })
            .collect();
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

fn fail(message: String) -> ! {
    eprintln!("{message}");
    exit(1);
}

fn main() {
    let text = fs::read_to_string(INPUT)
        .unwrap_or_else(|e| fail(format!("cannot read {INPUT}: {e}")));
    let records = parse_csv(text.trim_start_matches('\u{feff}'));
    let Some((header, records)) = records.split_first() else {
        fail(format!("{INPUT} is empty"));
    };
    let column = |name: &str| {
        header
            .iter()
            .position(|h| h.trim() == name)
            .unwrap_or_else(|| fail(format!("{INPUT} has no `{name}` column")))
    };
    let (c_comment, c_dev, c_slp, c_lisp) = (
        column("Sankara BAzya"),
        column("Devanagari"),
        column("SLP1"),
        column("Lisp"),
    );

    if std::env::args().skip(1).any(|a| a == "--format-csv") {
        let mut lipika = Lipika::new();
        let mut all = vec![header.clone()];
        let (mut changed, mut unbalanced) = (0, 0);
        for (i, record) in records.iter().enumerate() {
            let mut record = record.clone();
            record.resize(record.len().max(c_lisp + 1), String::new());
            let lisp = record[c_lisp].trim().to_string();
            if !lisp.is_empty() {
                let laid_out = format_lisp(&lisp, &mut |atom| {
                    lisp_to_slp1(&mut lipika, atom).chars().count()
                });
                match laid_out {
                    Some(l) if l != record[c_lisp] => {
                        record[c_lisp] = l;
                        changed += 1;
                    }
                    Some(_) => {}
                    None => {
                        eprintln!("row {}: the parentheses do not balance; left as it is", i + 1);
                        unbalanced += 1;
                    }
                }
            }
            all.push(record);
        }
        fs::write(INPUT, write_csv(&all))
            .unwrap_or_else(|e| fail(format!("cannot write {INPUT}: {e}")));
        println!("laid out {changed} expressions, {unbalanced} left as they were");
        return;
    }

    let vyakarana = Vyakarana::new();
    // An empty dhatupatha would turn off the lookup of dhatus written without their markers.
    let dhatupatha = Dhatupatha::from_text(include_str!("../dhatupatha.tsv"))
        .unwrap_or_else(|e| fail(format!("bad dhatupatha: {e}")));
    let evaluator = LispEvaluator::new(&vyakarana, &dhatupatha);

    let mut lipika = Lipika::new();
    let mut rows = Vec::new();
    let mut warnings = Vec::new();
    let mut checked = 0;
    for (i, record) in records.iter().enumerate() {
        let n = i + 1;
        let get = |c: usize| record.get(c).map(String::as_str).unwrap_or("");
        let (comment, dev, slp, lisp) =
            (get(c_comment), get(c_dev), get(c_slp), get(c_lisp));

        // A word with no expression has no link.
        let href = if lisp.trim().is_empty() {
            None
        } else {
            let expression = lisp_to_slp1(&mut lipika, lisp.trim());
            checked += 1;
            if let Err(e) = check(&evaluator, &expression, slp.trim()) {
                warnings.push(format!("row {n} ({slp}): {e}"));
            }
            match encode_expression(&expression) {
                Ok(z) => Some(format!("{DEMO}?tab=advanced&amp;lispz={z}")),
                Err(e) => {
                    warnings.push(format!("row {n} ({slp}): cannot encode: {e}"));
                    None
                }
            }
        };
        let link = |text: String| match &href {
            Some(href) => format!("<a class=\"word\" href=\"{href}\">{text}</a>"),
            None => text,
        };
        let comment = if comment.trim().is_empty() { "--" } else { comment };
        // The expression is shown laid out as the Format button of the web app does.
        let shown = match format_lisp(lisp.trim(), &mut |atom| {
            lisp_to_slp1(&mut lipika, atom).chars().count()
        }) {
            Some(laid_out) => laid_out,
            None => {
                warnings.push(format!("row {n} ({slp}): the parentheses do not balance"));
                lisp.trim().to_string()
            }
        };
        rows.push(format!(
            "<tr><td class=\"n\">{n}</td>\
             <td class=\"dev\">{dev}</td>\
             <td class=\"slp\">{slp}</td>\
             <td class=\"bhasya\">{comment}</td>\
             <td><pre class=\"lisp\">{lisp}</pre></td></tr>",
            dev = link(format!("ॐ {} नमः", cell(dev))),
            slp = link(cell(slp)),
            comment = cell(comment),
            lisp = cell(&shown),
        ));
    }

    println!("checked {checked} of {} rows, {} warnings", rows.len(), warnings.len());
    for warning in &warnings {
        eprintln!("warning: {warning}");
    }

    let mut summary = "# Summary\n\n[Introduction](index.md)\n\n".to_string();
    for (page, chunk) in rows.chunks(ROWS_PER_PAGE).enumerate() {
        let first = page * ROWS_PER_PAGE + 1;
        let last = first + chunk.len() - 1;
        let name = format!("names-{first:04}.md");
        let body = format!(
            "# Names {first}–{last}\n\n\
             <table class=\"words\">\n<thead><tr><th>#</th><th>Devanagari</th><th>SLP1</th>\
             <th>Sankara BAzya</th><th>Lisp expression</th></tr></thead>\n<tbody>\n\
             {}\n</tbody>\n</table>\n",
            chunk.join("\n")
        );
        summary.push_str(&format!("- [Names {first}–{last}]({name})\n"));
        let path = format!("{OUTPUT}/{name}");
        fs::write(&path, body).unwrap_or_else(|e| fail(format!("cannot write {path}: {e}")));
    }
    let path = format!("{OUTPUT}/SUMMARY.md");
    fs::write(&path, summary).unwrap_or_else(|e| fail(format!("cannot write {path}: {e}")));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Formats SLP1 text, where an atom is as wide as it is long.
    fn format(text: &str) -> Option<String> {
        format_lisp(text, &mut |atom| atom.chars().count())
    }

    // These are the tests of `formatLisp` in the web app (tests/js/LispComplete.test.js).

    #[test]
    fn a_short_expression_stays_on_one_line_and_spaces_are_normalized() {
        assert_eq!(
            format("(sup  (:prAtipadika rAma)\n puM  tftIyA eka)").unwrap(),
            "(sup (:prAtipadika rAma) puM tftIyA eka)"
        );
    }

    #[test]
    fn a_long_expression_breaks_by_nesting() {
        let text = "(sup (:samAsa tatpuruza (:sup (:prAtipadika yogin) puM zazWI eka) \
                    (:sup (:prAtipadika ISvara) puM praTamA eka)) puM praTamA eka)";
        let expected = [
            "(sup",
            "  (:samAsa tatpuruza",
            "    (:sup (:prAtipadika yogin) puM zazWI eka)",
            "    (:sup (:prAtipadika ISvara) puM praTamA eka))",
            "  puM praTamA eka)",
        ]
        .join("\n");
        assert_eq!(format(text).unwrap(), expected);
        // Formatting again changes nothing.
        assert_eq!(format(&expected).unwrap(), expected);
    }

    #[test]
    fn each_top_level_expression_has_its_own_line() {
        assert_eq!(format("(a b)   (c d)").unwrap(), "(a b)\n(c d)");
    }

    #[test]
    fn unbalanced_parentheses_give_none_and_empty_text_gives_empty_text() {
        assert_eq!(format("(a (b)"), None);
        assert_eq!(format("a b)"), None);
        assert_eq!(format("").unwrap(), "");
    }

    #[test]
    fn a_csv_is_written_with_the_quotes_it_needs_and_read_back_the_same() {
        let records = vec![
            vec!["a,b".to_string(), "say \"hi\"".to_string(), "two\nlines".to_string(), "plain".to_string()],
            vec!["".to_string(), "x".to_string()],
        ];
        let text = write_csv(&records);
        assert_eq!(text, "\"a,b\",\"say \"\"hi\"\"\",\"two\nlines\",plain\n,x\n");
        assert_eq!(parse_csv(&text), records);
    }

    #[test]
    fn the_width_of_an_atom_is_not_the_length_of_its_text() {
        // Both atoms are 40 wide, so the list is 83 wide and breaks, though its text is short.
        let text = "(a b)";
        let out = format_lisp(text, &mut |_| 40).unwrap();
        assert_eq!(out, "(a b)", "a list whose head and atoms are all atoms stays whole");
        let nested = "(a (b c))";
        assert_eq!(format_lisp(nested, &mut |_| 40).unwrap(), "(a\n  (b c))");
        assert_eq!(format_lisp(nested, &mut |_| 1).unwrap(), "(a (b c))");
    }
}
