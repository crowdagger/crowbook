use crowbook::Book;
use std::io;

#[test]
fn test_book() {
    let mut book = Book::new();
    book.load_file(&format!(
        "{}/{}",
        env!("CARGO_MANIFEST_DIR"),
        "tests/test.book"
    ))
    .unwrap();
    book.render_format_to("html", &mut io::sink()).unwrap();
    book.render_format_to("tex", &mut io::sink()).unwrap();
}

#[test]
fn book_example() {
    let mut book = Book::new();
    book.load_file(&format!("{}/{}", env!("CARGO_MANIFEST_DIR"), "guide.book"))
        .unwrap();
    book.render_format_to("html", &mut io::sink()).unwrap();
    book.render_format_to("tex", &mut io::sink()).unwrap();
}

#[test]
fn table_column_alignment() {
    let mut book = Book::new();
    let markdown = "\
| Left | Middle | Right | Default |
| :--- | :----: | ----: | ------- |
| *a*  | b      |    42 | d       |

| Unrelated |
| --------- |
| Control   |
";
    book.add_chapter_from_source(crowbook::Number::Unnumbered, markdown.as_bytes(), false)
        .unwrap();
    let mut html = Vec::new();
    book.render_format_to("html", &mut html).unwrap();
    let html = String::from_utf8(html).unwrap();
    for cell in [
        r#"<th style="text-align: left">Left</th>"#,
        r#"<th style="text-align: center">Middle</th>"#,
        r#"<th style="text-align: right">Right</th>"#,
        "<th>Default</th>",
        r#"<td style="text-align: left"><em>a</em></td>"#,
        r#"<td style="text-align: center">b</td>"#,
        r#"<td style="text-align: right">42</td>"#,
        "<td>d</td>",
        "<th>Unrelated</th>",
        "<td>Control</td>",
    ] {
        assert!(html.contains(cell), "Missing {cell}");
    }

    let mut tex = Vec::new();
    book.render_format_to("tex", &mut tex).unwrap();
    let tex = String::from_utf8(tex).unwrap();
    assert!(tex.contains(concat!(
        r"\begin{mdtable}{|>{\raggedright\arraybackslash}X",
        r"|>{\centering\arraybackslash}X|>{\raggedleft\arraybackslash}X|X|}"
    )));
    assert!(tex.contains(r"\begin{mdtable}{|X|}"));
}
