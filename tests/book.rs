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
fn quotes_around_emphasis() {
    let mut book = Book::new();
    book.set_options(&[("lang", "en")]);
    let markdown = br#"# Quotes

"*One*" and "**two**" and '*Jo's **book***'.

Literal `"code"`, two 3" pins, and a writer's notes.
"#;
    book.read_markdown_config(markdown.as_slice()).unwrap();

    for (format, smart, straight, code) in [
        (
            "html",
            "“<em>One</em>” and “<b>two</b>” and ‘<em>Jo’s <b>book</b></em>’.",
            r#""<em>One</em>" and "<b>two</b>""#,
            r#"<code>"code"</code>"#,
        ),
        (
            "tex",
            "“\\emph{One}” and “\\mdstrong{two}” and ‘\\emph{Jo’s \\mdstrong{book}}’.",
            r#""\emph{One}" and "\mdstrong{two}""#,
            r#"\mdcode{"code"}"#,
        ),
    ] {
        for (enabled, expected) in [("true", smart), ("false", straight)] {
            book.set_options(&[("input.clean.smart_quotes", enabled)]);
            let mut output = Vec::new();
            book.render_format_to(format, &mut output).unwrap();
            let output = String::from_utf8(output).unwrap();
            assert!(output.contains(expected), "{format}: {expected}");
            assert!(output.contains("two 3\" pins"));
            assert!(output.contains(code));
        }
    }
}
