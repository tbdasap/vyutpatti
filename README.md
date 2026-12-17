# Vishnu Sahasranama derivations

A site with the names of the Vishnu Sahasranama, Shankara's bhashya (public domain), and the
derivation of each word with [vidyut-prakriya](https://github.com/ambuda-org/vidyut).

`data/vishnu.csv` is the only file of content that is edited by hand. It has the columns
`BASya comments`, `Devanagari`, `SLP1` and `Lisp`; other columns are ignored.

## Preview

You need Rust and [mdBook](https://github.com/rust-lang/mdBook) 0.5.4.

```sh
cargo run --release --manifest-path tools/make-pages/Cargo.toml
mdbook serve site --open
```

The first command derives every row that has an expression. It prints a warning for each row whose
derivation does not give its `SLP1` word, and still writes the pages.

The derivation widget is loaded from <https://ambuda-org.github.io/vidyullekha/>, so it follows
that site's version of the engine, while the check uses the commit pinned in
`tools/make-pages/Cargo.toml`. `tools/make-pages/dhatupatha.tsv` is copied from that commit.

## Publishing

A push to `main` builds and publishes the site (`.github/workflows/pages.yml`). The repository's
Pages source, under Settings → Pages, must be "GitHub Actions". A pull request is built but not
published.
