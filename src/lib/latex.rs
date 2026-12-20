// Copyright (C) 2016-2026 Lizzie Crowdagger
//
// This file is part of Crowbook.
//
// Crowbook is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published
// by the Free Software Foundation, either version 2.1 of the License, or
// (at your option) any later version.
//
// Caribon is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with Crowbook.  If not, see <http://www.gnu.org/licenses/>.

use crate::book::Book;
use crate::book_renderer::BookRenderer;
use crate::error::{Error, Result, Source};
use crate::number::Number;
use crate::parser::Parser;
use crate::renderer::Renderer;
use crate::resource_handler::ResourceHandler;
use crate::resource_handler;
use crate::syntax::Syntax;
use crate::token::{TableAlignment, Token};
use crate::zipper::Zipper;


use crowbook_text_processing::escape;

use std::borrow::Cow;
use std::fmt::Write;
use std::fs;
use std::fs::File;
use std::io;
use std::io::Read;
use std::iter::Iterator;
use rust_i18n::t;
use std::path::Path;

/// LaTeX renderer
pub struct LatexRenderer<'a> {
    book: &'a Book<'a>,
    engine: upon::Engine<'a>,
    current_chapter: Number,
    handler: ResourceHandler,
    source: Source,
    escape: bool,
    first_letter: bool,
    first_paragraph: bool,
    is_short: bool,
    syntax: Option<Syntax>,
    hyperref: bool,
    enum_level: usize,
}

impl<'a> LatexRenderer<'a> {
    /// Creates new LatexRenderer
    pub fn new(book: &'a Book) -> Result<LatexRenderer<'a>> {
        let mut handler = ResourceHandler::new();
        handler.set_images_mapping(true);
        let syntax = if book.options.get_str("rendering.highlight").unwrap() == "syntect"
            && book.features.codeblock
        {
            Some(Syntax::new(
                book.options
                    .get_str("tex.highlight.theme")
                    .unwrap_or_else(|_| book.options.get_str("rendering.highlight.theme").unwrap()),
            ))
        } else {
            None
        };

        // We have to use a different template engine because we need different syntax
        let template_src = book.get_template("tex.template")?;
        let engine_syntax = upon::Syntax::builder()
            .expr("<<", ">>")
            .block("<#", "#>")
            .comment("<%", "%>")
            .build(); 
        let mut engine = upon::Engine::with_syntax(engine_syntax);
        engine.add_template("tex.template", template_src)?;
        engine.add_template("tex.pageref_template",
                            book.options.get_str("tex.pageref_template").unwrap())?;
        Ok(LatexRenderer {
            book,
            current_chapter: Number::Default,
            handler,
            source: Source::empty(),
            escape: true,
            first_letter: false,
            first_paragraph: true,
            is_short: book.options.get_str("tex.class").unwrap() == "article",
            syntax,
            hyperref: book.options.get_bool("tex.hyperref").unwrap(),
            enum_level: 0,
            engine: engine,
        })
    }

    /// Get latex equivalent for HN:
    ///
    /// * 1 -> chapter
    /// * 2 -> section
    /// ...
    fn get_header(&self, n: i32) -> &'static str {
        match n {
            1 => {
                if !self.is_short {
                    if self.current_chapter.is_part() {
                        "part"
                    } else {
                        "chapter"
                    }
                } else {
                    "section"
                }
            },
            2 => "section",
            3 => "subsection",
            4 => "subsubsection",
            _ => "paragraoh"
        }
    }

    /// Render pdf to a file
    pub fn render_pdf(&mut self, to: &mut dyn io::Write) -> Result<String> {
        let content = self.render_book()?;
        debug!("{}", t!("latex.attempting"));
        let mut zipper = Zipper::new(&self.book.options.get_path("crowbook.temp_dir").unwrap())?;
        zipper.write("result.tex", content.as_bytes(), false)?;

        // write image files
        for (source, dest) in self.handler.images_mapping() {
            let mut f = fs::canonicalize(source).and_then(File::open).map_err(|_| {
                Error::file_not_found(&self.source, t!("format.image"), source.to_owned())
            })?;
            let mut content = vec![];
            f.read_to_end(&mut content).map_err(|e| {
                Error::render(
                    &self.source,
                    t!("latex.image_error", error = e),
                )
            })?;
            zipper.write(dest, &content, true)?;
        }

        // TODO: This code is very similar to html_dir or epub's one, factorize?
        if let Ok(list) = self.book.options.get_str_vec("resources.files") {
            let base_path_files = self
                .book
                .options
                .get_path("resources.base_path.files")
                .unwrap();
            let list = resource_handler::get_files(list, &base_path_files)?;
            let data_path = Path::new(
                self.book
                    .options
                    .get_relative_path("resources.out_path")?,
            );
            for path in list {
                let abs_path = Path::new(&base_path_files).join(&path);
                let mut f = fs::canonicalize(&abs_path)
                    .and_then(File::open)
                    .map_err(|_| {
                        Error::file_not_found(
                            &self.book.source,
                            t!("latex.resources"),
                            abs_path.to_string_lossy().into_owned(),
                        )
                    })?;
                let mut content = vec![];
                f.read_to_end(&mut content).map_err(|e| {
                    Error::render(
                        &self.book.source,
                        t!("latex.resource_error", error = e),
                    )
                })?;
                zipper.write(data_path.join(&path).to_str().unwrap(), &content, true)?;
            }
        }

        
        zipper.generate_pdf(
            self.book.options.get_str("tex.command").unwrap(),
            "result.tex",
            to,
        )
    }

    /// Render latex in a string
    pub fn render_book(&mut self) -> Result<String> {
        let mut content = String::new();

        // set tex numbering and toc display to book's parameters
        let numbering = self.book.options.get_i32("rendering.num_depth").unwrap() - 1;

        for (i, chapter) in self.book.chapters.iter().enumerate() {
            self.handler
                .add_link(chapter.filename.as_str(), format!("chapter-{i}"));
        }

        for (i, chapter) in self.book.chapters.iter().enumerate() {
            let n = chapter.number;
            self.current_chapter = n;
            let v = &chapter.content;
            self.source = Source::new(chapter.filename.as_str());
            let mut offset = 0;
            if !v.is_empty() && v[0].is_header() {
                content.push_str(&self.render_token(&v[0])?);
                offset = 1;
            }
            writeln!(content, "\\label{{chapter-{i}}}")?;
            content.push_str(&self.render_vec(&v[offset..])?);
        }
        self.source = Source::empty();

        let tex_lang = String::from(match self.book.options.get_str("lang").unwrap() {
            "af" => "afrikaans",
            "sq" => "albanian",
            "eu" => "basque",
            "bg" => "bulgarian",
            "ca" => "catalan",
            "hr" => "croatian",
            "cs" => "czech",
            "da" => "danish",
            "nl" => "dutch",
            "en" => "english",
            "eo" => "esperanto",
            "et" => "estonian",
            "fi" => "finnish",
            "fr" => "francais",
            "gl" => "galician",
            "el" => "greek",
            "de" => "ngerman",
            "he" => "hebrew",
            "hu" => "hungarian",
            "it" => "italian",
            "is" => "icelandic",
            "id" => "indonesian",
            "ga" => "irish",
            "la" => "latin",
            "ms" => "malay",
            "nn" => "norsk",
            "pl" => "polish",
            "pt" => "portuguese",
            "ro" => "romanian",
            "ru" => "russian",
            "gd" => "scottish",
            "sr" => "serbian",
            "sk" => "slovak",
            "sl" => "slovene",
            "es" => "spanish",
            "sw" => "swedish",
            "tr" => "turkish",
            "uk" => "ukrainian",
            "cy" => "welsh",
            _ => {
                warn!(
                    "{}",
                    t!("latex.lang_error",
                       lang = self.book.options.get_str("lang").unwrap()
                    )
                );
                "english"
            }
        });



        let mut data = self
            .book
            .get_metadata(|s| self.render_vec(&Parser::new().parse_inline(s)?))?;        
        let template = self.engine.get_template("tex.template").unwrap();

        data.insert("numbering".into(), numbering.into());
        data.insert("inline_toc".into(),
                    self.book
                    .options
                    .get_bool("rendering.inline_toc")
                    .unwrap()
                    .into());
        data.insert("content".into(), content.into());
        data.insert("class".into(), self.book.options.get_str("tex.class").unwrap().into());
        data.insert("tex_title".into(), self.book.options.get_bool("tex.title").unwrap().into());
        data.insert("papersize".into(), self.book.options.get_str("tex.paper.size").unwrap().into());
        data.insert("stdpage".into(), self.book.options.get_bool("tex.stdpage").unwrap().into());

        data.insert("use_url".into(), self.book.features.url.into());
        data.insert("use_taskitem".into(), self.book.features.taskitem.into());
        data.insert("use_tables".into(), self.book.features.table.into());
        data.insert("use_codeblocks".into(), self.book.features.codeblock.into());
        data.insert("use_images".into(), self.book.features.image.into());
        data.insert("use_strikethrough".into(), self.book.features.strikethrough.into());
        data.insert("tex_lang".into(), tex_lang.into());
        let tex_tmpl_add = self.book.options.get_str("tex.template.add").unwrap_or("".into());
        data.insert("additional_code".into(), tex_tmpl_add.into());
        let mut use_cover = false;
        if self.book.options.get_bool("tex.cover").unwrap() {
            if let Ok(cover_path) = self.book.options.get_path("cover") {
                if !cover_path.is_empty() {
                    use_cover = true;
                    let img = self.handler.map_image(&self.source, cover_path.as_str())?;
                    data.insert("cover_path".into(), img.into());
                }
            }
        }
        data.insert("use_cover".into(), use_cover.into());


        if let Ok(tex_font_size) = self.book.options.get_i32("tex.font.size") {
            data.insert("has_tex_size".into(), true.into());
            data.insert("tex_size".into(), format!("{tex_font_size}").into());
        } else {
            data.insert("has_tex_size".into(), false.into());
        }

        // If class isn't book, set open_any to true, so margins are symmetric.
        let mut book = false;
        if self.book.options.get_str("tex.class").unwrap() == "book" {
            book = true;
        }
        data.insert("book".into(), book.into());
        data.insert(
                "margin_left".into(),
                self.book
                    .options
                    .get_str("tex.margin.left")
                    .unwrap_or(if book { "2.5cm" } else { "2cm" }).into(),
        );
        data.insert(
                "margin_right".into(),
                self.book
                    .options
                    .get_str("tex.margin.right")
                    .unwrap_or(if book { "1.5cm" } else { "2cm" }).into(),
        );
        data.insert(
                "margin_bottom".into(),
                self.book.options.get_str("tex.margin.bottom").unwrap().into(),
        );
        data.insert(
                "margin_top".into(),
                self.book.options.get_str("tex.margin.top").unwrap().into(),
        );

        let chapter_name = self.book.options.get_str("rendering.chapter").unwrap_or("".into());
        data.insert("chapter_name".into(), chapter_name.into());
        
        let part_name = self.book.options.get_str("rendering.part").unwrap_or("".into());
        data.insert("part_name".into(), part_name.into());
        data.insert("initials".into(), self.book.options.get_bool("rendering.initials").unwrap().into());
        // Insert xelatex if tex.command is set to xelatex or tectonic
        if (self.book.options.get_str("tex.command") == Ok("xelatex"))
            | (self.book.options.get_str("tex.command") == Ok("tectonic"))
        {
            data.insert("xelatex".into(), true.into());
        } else 
        { 
            data.insert("xelatex".into(), false.into());
        }
        Ok(template.render(&data).to_string()?)
    }
}

impl<'a> Renderer for LatexRenderer<'a> {
    fn render_token(&mut self, token: &Token) -> Result<String> {
        match *token {
            Token::Str(ref text) => {
                let content = if self.escape {
                    let mut escaped = escape::tex(self.book.clean(text.as_str()));
                    if self.book.options.get_bool("tex.escape_nb_spaces").unwrap() {
                        escaped = escape::nb_spaces_tex(escaped)
                    }
                    escaped
                } else {
                    Cow::Borrowed(text.as_str())
                };
                if self.first_letter {
                    self.first_letter = false;
                    if self.book.options.get_bool("rendering.initials").unwrap() {
                        let mut chars = content.chars().peekable();
                        let initial = chars.next().ok_or_else(|| {
                            Error::parser(
                                &self.book.source,
                                t!("error.initial"),
                            )
                        })?;
                        let mut first_word = String::new();
                        while let Some(next_char) = chars.peek() {
                            let c = *next_char;
                            if !c.is_whitespace() {
                                first_word.push(c);
                                chars.next();
                            } else {
                                break;
                            }
                        }

                        let rest = chars.collect::<String>();

                        if initial.is_alphanumeric() {
                            Ok(format!("\\lettrine{{{initial}}}{{{first_word}}}{rest}"))
                        } else {
                            Ok(format!("{initial}{first_word}{rest}"))
                        }
                    } else {
                        Ok(content.into_owned())
                    }
                } else {
                    Ok(content.into_owned())
                }
            }
            Token::Paragraph(ref vec) => {
                if self.first_paragraph {
                    self.first_paragraph = false;
                    if !vec.is_empty() && vec[0].is_str() {
                        // Only use initials if first element is a Token::str
                        self.first_letter = true;
                    }
                }
                Ok(format!("{}\n\n", self.render_vec(vec)?))
            }
            Token::Header(n, ref vec) => {
                let mut content = String::new();
                let tex_header = self.get_header(n);
                let title = self.render_vec(vec)?;
                // Handle special cases
                if n == 1 {
                    self.first_paragraph = true;
                    if self.current_chapter == Number::Hidden {
                        if !self.is_short {
                            return Ok(r#"\chapter*{}"#.to_owned());
                        } else {
                            return Ok(r#"\section*{}"#.to_owned());
                        }
                    } else if let Number::Specified(n) = self.current_chapter {
                        content.push_str(r"\setcounter{chapter}{");
                        write!(content, "{}", n - 1)?;
                        content.push_str("}\n");
                    }
                    if self.current_chapter.is_part() {
                        if self
                            .book
                            .options
                            .get_bool("rendering.part.reset_counter")
                            .unwrap()
                        {
                            content.push_str(r"\setcounter{chapter}{0}");
                        }
                    }
                }
                // Add header command
                content.push_str(&format!("\\{tex_header}"));
                if !self.current_chapter.is_numbered() {
                    content.push('*');
                }
                content.push('{');
                content.push_str(&title);
                content.push_str("}\n");
                // Mhen using eg \chapter*, latex doesn't add it to the toc,
                // but we want it so be add it back manually
                if !self.current_chapter.is_numbered() && !self.current_chapter.is_hidden() {
                    content.push_str(&format!("\\addcontentsline{{toc}}{{{tex_header}}}{{{title}}}\n"))
                }
                Ok(content)
            }
            Token::TaskItem(checked, ref vec) => Ok(format!(
                "[{}] {}",
                if checked {
                    r"$\boxtimes$"
                } else {
                    r"$\square$"
                },
                self.render_vec(vec)?
            )),
            Token::Emphasis(ref vec) => Ok(format!("\\emph{{{}}}", self.render_vec(vec)?)),
            Token::Strong(ref vec) => Ok(format!("\\mdstrong{{{}}}", self.render_vec(vec)?)),
            Token::Strikethrough(ref vec) => Ok(format!("\\sout{{{}}}", self.render_vec(vec)?)),
            Token::Code(ref s) => Ok(format!("\\mdcode{{{}}}", insert_breaks(&escape::tex(s)))),
            Token::Superscript(ref vec) => {
                Ok(format!("\\textsuperscript{{{}}}", self.render_vec(vec)?))
            }
            Token::Subscript(ref vec) => {
                Ok(format!("\\textsubscript{{{}}}", self.render_vec(vec)?))
            }
            Token::BlockQuote(ref vec) => Ok(format!(
                "\\begin{{mdblockquote}}\n{}\n\\end{{mdblockquote}}\n",
                self.render_vec(vec)?
            )),
            Token::CodeBlock(ref language, ref code) => {
                let mut res: String = if let Some(ref syntax) = self.syntax {
                    syntax.to_tex(code, language)?
                } else {
                    format!(
                        "\\begin{{spverbatim}}
{code}
\\end{{spverbatim}}"
                    )
                };
                res = format!(
                    "\\begin{{mdcodeblock}}
{res}
\\end{{mdcodeblock}}"
                );
                Ok(res)
            }
            Token::Rule => Ok(String::from("\\mdrule\n")),
            Token::SoftBreak => Ok(String::from(" ")),
            Token::HardBreak => Ok(String::from("\\mdhardbreak\n")),
            Token::DescriptionList(ref v) => Ok(format!(
                "\\begin{{description}}[style=nextline, labelwidth=0pt]
{}
\\end{{description}}",
                self.render_vec(v)?
            )),
            Token::DescriptionItem(ref v) => Ok(self.render_vec(v)?),
            Token::DescriptionTerm(ref v) => Ok(format!(
                "\\item[{}]\n",
                self.render_vec(v)?.replace('\n', " ")
            )),
            Token::DescriptionDetails(ref v) => Ok(self.render_vec(v)?),
            Token::List(ref vec) => Ok(format!(
                "\\begin{{itemize}}\n{}\\end{{itemize}}",
                self.render_vec(vec)?
            )),
            Token::OrderedList(n, ref vec) => {
                self.enum_level += 1;
                let n = n as i32;
                let set_counter = if n == 1 {
                    String::new()
                } else {
                    let counter = match self.enum_level {
                        1 => "enumi",
                        2 => "enumii",
                        3 => "enumiii",
                        4 => "enumiv",
                        _ => {
                            return Err(Error::render(
                                &self.source,
                                t!("latex.lists",
                                    n = self.enum_level
                                ),
                            ))
                        }
                    };
                    format!("\\setcounter{{{counter}}}{{{n}}}\n", n = n - 1)
                };
                let result = format!(
                    "\\begin{{enumerate}}
{number}{inner}
\\end{{enumerate}}\n",
                    number = set_counter,
                    inner = self.render_vec(vec)?
                );
                self.enum_level -= 1;
                Ok(result)
            }
            Token::Item(ref vec) => Ok(format!("\\item {}\n", self.render_vec(vec)?)),
            Token::Link(ref url, _, ref vec) => {
                let content = self.render_vec(vec)?;
                let tex_links_footnotes = self
                        .book
                        .options
                        .get_bool("tex.links_as_footnotes")
                        .unwrap();

                if self.hyperref && self.handler.contains_link(url) {
                    let key = escape::tex(self.handler.get_link(url));

                    let template = self.engine.get_template("tex.pageref_template").unwrap();
                    let data = upon::value!{
                        key: &key
                    };
                    
                    let footnote = if tex_links_footnotes {
                        template.render(&data).to_string()?
//                        format!("\\footnote{{p\\pageref{{{key}}}}}")
                    } else {
                        String::new()
                    };
                    Ok(format!(
                        "\\hyperref[{key}]{{{content}}}{footnote}",
                    ))
                } else {
                    let url = escape::tex(url.as_str());
                    if content == url {
                        Ok(format!("\\url{{{content}}}"))
                    } else if tex_links_footnotes
                    {
                        Ok(format!(
                            "\\href{{{url}}}{{{content}}}\\protect\\footnote{{\\url{{{url}}}}}"
                        ))
                    } else {
                        Ok(format!("\\href{{{url}}}{{{content}}}"))
                    }
                }
            }
            Token::StandaloneImage(ref url, _, _) => {
                if ResourceHandler::is_local(url) {
                    let img = self.handler.map_image(&self.source, url.as_str())?;
                    Ok(format!("\\mdstandaloneimage{{{img}}}\n"))
                } else {
                    debug!(
                        "{}",
                        t!("latex.remote_image",
                            source = self.source,
                            url = url
                        )
                    );
                    Ok(String::new())
                }
            }
            Token::Image(ref url, _, _) => {
                if ResourceHandler::is_local(url) {
                    Ok(format!(
                        "\\mdimage{{{}}}",
                        self.handler.map_image(&self.source, url.as_str())?
                    ))
                } else {
                    debug!(
                        "{}",
                        t!("latex.remote_image",
                            source = self.source,
                            url = url
                        )
                    );
                    Ok(String::new())
                }
            }
            Token::FootnoteReference(ref reference) => Ok(format!("\\footnotemark[{reference}]")),
            Token::FootnoteDefinition(ref reference, ref v) => Ok(format!(
                "\\footnotetext[{}]{{{}}}",
                reference,
                self.render_vec(v)?
            )),
            Token::Table(n, ref vec) => {
                let mut cols = String::new();
                let header = match vec.first() {
                    Some(Token::TableHead(cells)) => cells.as_slice(),
                    _ => &[],
                };
                for i in 0..n {
                    cols.push_str(match header.get(i as usize) {
                        Some(Token::AlignedTableCell(TableAlignment::Left, _)) => r"|>{\raggedright\arraybackslash}X",
                        Some(Token::AlignedTableCell(TableAlignment::Center, _)) => r"|>{\centering\arraybackslash}X",
                        Some(Token::AlignedTableCell(TableAlignment::Right, _)) => r"|>{\raggedleft\arraybackslash}X",
                        _ => "|X",
                    });
                }
                cols.push('|');
                Ok(format!(
                    "\\begin{{mdtable}}{{{}}}
\\hline
{}
\\hline
\\end{{mdtable}}\n\n",
                    cols,
                    self.render_vec(vec)?
                ))
            }
            Token::TableRow(ref vec) | Token::TableHead(ref vec) => {
                let mut res: String = vec
                    .iter()
                    .map(|v| self.render_token(v))
                    .collect::<Result<Vec<_>>>()?
                    .join(" & ");
                res.push_str("\\\\ \n");
                if let Token::TableHead(_) = *token {
                    res.push_str("\\hline\n");
                }
                Ok(res)
            }
            Token::TableCell(ref vec) | Token::AlignedTableCell(_, ref vec) => self.render_vec(vec),
        }
    }
}

pub struct Latex;
pub struct Pdf;

impl BookRenderer for Latex {
    fn auto_path(&self, book_name: &str) -> Result<String> {
        Ok(format!("{book_name}.tex"))
    }

    fn render(&self, book: &Book, to: &mut dyn io::Write) -> Result<()> {
        let mut latex = LatexRenderer::new(book)?;
        let result = latex.render_book()?;
        to.write_all(result.as_bytes()).map_err(|e| {
            Error::render(
                &book.source,
                t!("latex.write_error", error = e),
            )
        })?;
        Ok(())
    }
}

impl BookRenderer for Pdf {
    fn auto_path(&self, book_name: &str) -> Result<String> {
        Ok(format!("{book_name}.pdf"))
    }

    fn render(&self, book: &Book, to: &mut dyn io::Write) -> Result<()> {
        LatexRenderer::new(book)?.render_pdf(to)?;
        Ok(())
    }
}


/// Insert possible breaks after characters '-', '/', '_', '.', ... to avoid code exploding
/// the page
pub fn insert_breaks(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '.' | '_' | ')' | '(' | '-' | '/' | ':' => {
                result.push(c);
                result.push_str("\\allowbreak{}");
            }
            _ => result.push(c),
        }
    }
    result
}
