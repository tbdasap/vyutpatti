# Vyutpatti

Sanskrit texts with the derivation of their words by
[vidyut-prakriya](https://github.com/ambuda-org/vidyut). Each text is an
[mdBook](https://github.com/rust-lang/mdBook) of its own, and all of them are published as one site.

## Layout

- `books/<name>/`: one book. It is published at `<site>/<name>/`.
- `shared/`: the widget script and styles, which each book links to.
- `tools/make-pages/`: writes the pages of the Vishnu Sahasranama from its CSV.
- `index.html`: the front page, which lists the books.

## Vishnu Sahasranama

The names with Shankara's bhashya (public domain).
`books/vishnu-sahasranama/data/vishnu.csv` is the only file of content that is edited by hand. It
has the columns `Sankara BAzya`, `Devanagari`, `SLP1` and `Lisp`; other columns are ignored.

## Preview

You need Rust and mdBook 0.5.4.

```sh
cargo run --release --manifest-path tools/make-pages/Cargo.toml
mdbook serve books/vishnu-sahasranama --open
```

The first command derives every row that has an expression. It prints a warning for each row whose
derivation does not give its `SLP1` word, and still writes the pages.

The expressions are shown laid out as the Format button of the Vidyut demo does (lines of up to 72
columns, each sublist of a long list on its own line). The pages do not change the CSV. To lay out
the expressions in the CSV itself, for example after adding rows, run

```sh
cargo run --release --manifest-path tools/make-pages/Cargo.toml -- --format-csv
```

Nothing else in the file changes, and running it again changes nothing.

The derivation widget is loaded from <https://ambuda-org.github.io/vidyullekha/>, so it follows
that site's version of the engine, while the check uses the commit pinned in
`tools/make-pages/Cargo.toml`. `tools/make-pages/dhatupatha.tsv` is copied from that commit.

## Adding a book

1. Make `books/<name>/` with a `book.toml` and `src/`, and link `widget.js` and `theme.css` from
   `shared/`.
2. Add it to `index.html`.

If its pages are generated, give it a generator and a step in `.github/workflows/pages.yml`.

## Publishing

A push to `main` builds and publishes the site (`.github/workflows/pages.yml`). The repository's
Pages source, under Settings → Pages, must be "GitHub Actions". A pull request is built but not
published.
