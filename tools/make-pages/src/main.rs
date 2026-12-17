//! Generates the Markdown pages of the Vishnu Sahasranama book from its `data/vishnu.csv`.
//!
//! The CSV needs a header row with these columns, in any order (other columns are ignored):
//!
//! - `BASya comments`: free text, shown as is. Use `--` for no comment.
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
        column("BASya comments"),
        column("Devanagari"),
        column("SLP1"),
        column("Lisp"),
    );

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
        rows.push(format!(
            "<tr><td class=\"n\">{n}</td>\
             <td class=\"dev\">{dev}</td>\
             <td class=\"slp\">{slp}</td>\
             <td class=\"bhasya\">{comment}</td>\
             <td><pre class=\"lisp\">{lisp}</pre></td></tr>",
            dev = link(format!("ॐ {} नमः", cell(dev))),
            slp = link(cell(slp)),
            comment = cell(comment),
            lisp = cell(lisp),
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
             <th>BASya comments</th><th>Lisp expression</th></tr></thead>\n<tbody>\n\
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
