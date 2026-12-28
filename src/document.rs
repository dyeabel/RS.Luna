//! Text z dokumentů, které uživatel pošle z telefonu.
//!
//! Soubor je cizí: čte se jen v paměti, nic se z něj nespouští a poškozený nesmí Lunu shodit.

use std::io::{Cursor, Read};

use anyhow::{Context, Result, bail, ensure};
use calamine::Reader;

use crate::chart::data::{Cell, Table};

/// Kolik stran bez textu (třeba naskenovaných) se ukáže modelu jako obrázky.
pub const MOST_PAGES: usize = 4;
/// Dokument Office je zabalený, rozbalený může být mnohonásobně větší.
const LARGEST_UNPACKED: u64 = 200 * 1024 * 1024;

const TEXTS: &[&str] = &[
    "txt", "md", "csv", "tsv", "log", "json", "xml", "yaml", "yml", "toml", "ini", "srt", "ics",
    "vcf", "eml", "html", "htm", "rs", "py", "js", "ts", "kt", "java", "c", "cpp", "cs", "sql",
    "ps1", "sh", "bat", "css",
];
const PICTURES: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "tif", "tiff",
];
const TABLES: &[&str] = &["xlsx", "xlsm", "xls", "ods"];

#[derive(Debug, Default, PartialEq)]
pub struct Document {
    pub text: String,
    /// Strany, ze kterých text získat nejde, jako PNG.
    pub pages: Vec<Vec<u8>>,
    /// Kolik stran má dokument celkem, když se všechny nevešly.
    pub all_pages: Option<usize>,
}

fn extension(name: &str) -> String {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end);
    end.to_lowercase()
}

/// Umí z toho Luna něco vyčíst?
pub fn is_readable(name: &str) -> bool {
    let end = extension(name);
    let end = end.as_str();
    [TEXTS, PICTURES, TABLES].iter().any(|k| k.contains(&end))
        || ["pdf", "docx", "pptx", "odt", "odp"].contains(&end)
}

/// Přečte soubor podle přípony. Trvá i sekundy, nepouštět v hlavní smyčce.
pub fn read(name: &str, data: &[u8]) -> Result<Document> {
    let text = |text: String| Document {
        text,
        ..Document::default()
    };
    match extension(name).as_str() {
        "pdf" => pdf(data),
        "docx" => Ok(text(marked(data, |f| f == "word/document.xml")?)),
        "pptx" => Ok(text(marked(data, |f| {
            f.starts_with("ppt/slides/slide") && f.ends_with(".xml")
        })?)),
        "odt" | "odp" => Ok(text(marked(data, |f| f == "content.xml")?)),
        end if TABLES.contains(&end) => Ok(text(table(data)?)),
        end if PICTURES.contains(&end) => Ok(Document {
            pages: vec![crate::sight::decode(data)?.png],
            ..Document::default()
        }),
        "html" | "htm" => Ok(text(crate::attached::readable(&plain(data)?))),
        _ => Ok(text(plain(data)?)),
    }
}

fn plain(data: &[u8]) -> Result<String> {
    let (text, _, _) = match std::str::from_utf8(data) {
        // Značka UTF-16 na začátku má přednost i tady.
        Ok(_) => encoding_rs::UTF_8.decode(data),
        // Starší české soubory.
        Err(_) => encoding_rs::WINDOWS_1250.decode(data),
    };
    ensure!(
        !text.contains('\0'),
        crate::reply::Text("tenhle soubor číst neumím", "I cannot read this file").now()
    );
    Ok(text.into_owned())
}

fn pdf(data: &[u8]) -> Result<Document> {
    // Knihovna na neobvyklých souborech panikaří, pak zbývají obrázky stran.
    let read = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem_by_pages(data));
    let pages = match read {
        Ok(Ok(pages)) => pages,
        _ => Vec::new(),
    };
    let text = tidy(&pages.join("\n"));
    let letters = text.chars().filter(|c| c.is_alphanumeric()).count();
    // Sken mívá v textu nanejvýš číslo strany, špatně čitelné písmo samé náhradní znaky.
    let broken = text.matches('\u{fffd}').count() * 10 > letters;
    if letters >= 40 * pages.len().max(1) && !broken {
        return Ok(Document {
            text,
            ..Document::default()
        });
    }
    let (pages, all) = drawn(data)?;
    Ok(Document {
        text: String::new(),
        all_pages: (all > pages.len()).then_some(all),
        pages,
    })
}

/// Nakreslí první strany PDF. Vrátí i jejich celkový počet.
#[cfg(windows)]
fn drawn(data: &[u8]) -> Result<(Vec<Vec<u8>>, usize)> {
    use windows::{
        Data::Pdf::PdfDocument,
        Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };
    // SAFETY: běžná příprava COM na tomto vlákně.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(data)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let document = PdfDocument::LoadFromStreamAsync(&stream)?.join().context(
        crate::reply::Text(
            "PDF je poškozené nebo na heslo",
            "the PDF is damaged or password protected",
        )
        .now(),
    )?;
    let all = document.PageCount()? as usize;
    let mut pages = Vec::new();
    for at in 0..all.min(MOST_PAGES) {
        let page = document.GetPage(at as u32)?;
        let drawn = InMemoryRandomAccessStream::new()?;
        page.RenderToStreamAsync(&drawn)?.join()?;
        let size = u32::try_from(drawn.Size()?)?;
        let reader = DataReader::CreateDataReader(&drawn.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.join()?;
        let mut png = vec![0; size as usize];
        reader.ReadBytes(&mut png)?;
        pages.push(crate::sight::decode(&png)?.png);
    }
    ensure!(
        !pages.is_empty(),
        crate::reply::Text("PDF nemá žádnou stranu", "the PDF has no pages").now()
    );
    Ok((pages, all))
}

#[cfg(not(windows))]
fn drawn(_: &[u8]) -> Result<(Vec<Vec<u8>>, usize)> {
    bail!(
        crate::reply::Text(
            "PDF bez textu umím číst jen ve Windows",
            "I can read a PDF without text only on Windows"
        )
        .now()
    )
}

/// Text ze souborů XML uvnitř dokumentu Office nebo LibreOffice.
fn marked(data: &[u8], wanted: impl Fn(&str) -> bool) -> Result<String> {
    let mut archive = unpack(data)?;
    let mut names: Vec<String> = archive
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| wanted(n))
        .collect();
    // „slide10“ patří až za „slide9“.
    names.sort_by_key(|n| (n.len(), n.clone()));
    ensure!(
        !names.is_empty(),
        crate::reply::Text("dokument je poškozený", "the document is damaged").now()
    );
    let mut text = String::new();
    for name in names {
        let mut xml = String::new();
        archive
            .by_name(&name)?
            .take(LARGEST_UNPACKED)
            .read_to_string(&mut xml)?;
        text += &words(&xml)?;
        text.push('\n');
    }
    Ok(tidy(&text))
}

fn unpack(data: &[u8]) -> Result<zip::ZipArchive<Cursor<&[u8]>>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data))
        .context(crate::reply::Text("dokument je poškozený", "the document is damaged").now())?;
    let mut size = 0;
    for at in 0..archive.len() {
        size += archive.by_index_raw(at)?.size();
    }
    ensure!(
        size < LARGEST_UNPACKED,
        crate::reply::Text("dokument je moc velký", "the document is too big").now()
    );
    Ok(archive)
}

fn words(xml: &str) -> Result<String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = String::new();
    // Word a PowerPoint mají text jen ve značce „t“, LibreOffice přímo v odstavci.
    let (mut inside, mut paragraphs) = (false, 0);
    loop {
        match reader.read_event()? {
            Event::Start(tag) => match tag.name().as_ref() {
                "w:t" | "a:t" => inside = true,
                "text:p" | "text:h" => paragraphs += 1,
                _ => {}
            },
            Event::End(tag) => match tag.name().as_ref() {
                "w:t" | "a:t" => inside = false,
                "text:p" | "text:h" => {
                    paragraphs -= 1;
                    out.push('\n');
                }
                "w:p" | "a:p" => out.push('\n'),
                "w:tc" | "a:tc" | "table:table-cell" => {
                    out.truncate(out.trim_end_matches('\n').len());
                    out += " | ";
                }
                "w:tr" | "a:tr" | "table:table-row" => out.push('\n'),
                _ => {}
            },
            Event::Empty(tag) => match tag.name().as_ref() {
                "w:tab" | "text:tab" | "text:s" => out.push(' '),
                "w:br" | "a:br" | "text:line-break" => out.push('\n'),
                _ => {}
            },
            Event::Text(text) if inside || paragraphs > 0 => out += &text,
            Event::GeneralRef(name) if inside || paragraphs > 0 => {
                let name: &str = &name;
                out += &crate::attached::entities(&format!("&{name};"));
            }
            Event::Eof => return Ok(out),
            _ => {}
        }
    }
}

fn table(data: &[u8]) -> Result<String> {
    if data.starts_with(b"PK") {
        unpack(data)?;
    }
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(data)).map_err(|_| {
        anyhow::anyhow!(
            crate::reply::Text("tabulka je poškozená", "the spreadsheet is damaged").now()
        )
    })?;
    let mut out = String::new();
    for name in book.sheet_names() {
        let Ok(sheet) = book.worksheet_range(&name) else {
            continue;
        };
        if sheet.is_empty() {
            continue;
        }
        out += &format!("List {name}:\n");
        for row in sheet.rows() {
            let cells: Vec<String> = row.iter().map(cell).collect();
            if cells.iter().any(|c| !c.is_empty()) {
                out += cells.join(" | ").trim_end_matches([' ', '|']);
                out.push('\n');
            }
            if out.len() > crate::attached::LONGEST_TEXT * 2 {
                return Ok(out);
            }
        }
    }
    if out.is_empty() {
        bail!(crate::reply::Text("tabulka je prázdná", "the spreadsheet is empty").now());
    }
    Ok(out)
}

/// Buňky první neprázdné tabulky, pro graf.
pub fn cells(name: &str, data: &[u8]) -> Result<Table> {
    let end = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    if matches!(end.as_str(), "csv" | "tsv") {
        return Table::from_text(&plain(data)?)
            .context(crate::reply::Text("tabulka je prázdná", "the spreadsheet is empty").now());
    }
    ensure!(
        TABLES.contains(&end.as_str()),
        crate::reply::Text("to není tabulka", "this is not a spreadsheet").now()
    );
    if data.starts_with(b"PK") {
        unpack(data)?;
    }
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(data)).map_err(|_| {
        anyhow::anyhow!(
            crate::reply::Text("tabulka je poškozená", "the spreadsheet is damaged").now()
        )
    })?;
    for name in book.sheet_names() {
        let Ok(sheet) = book.worksheet_range(&name) else {
            continue;
        };
        if sheet.is_empty() {
            continue;
        }
        let read = |value: &calamine::Data| match value {
            calamine::Data::Empty => Cell::Empty,
            calamine::Data::Int(number) => Cell::Number(*number as f64),
            calamine::Data::Float(number) => Cell::Number(*number),
            calamine::Data::String(text) => Cell::read(text),
            other => Cell::Text(cell(other)),
        };
        let rows = sheet.rows().map(|row| row.iter().map(read).collect());
        return Ok(Table::new(rows.collect()));
    }
    bail!(crate::reply::Text("tabulka je prázdná", "the spreadsheet is empty").now())
}

fn cell(value: &calamine::Data) -> String {
    match value {
        calamine::Data::DateTime(at) if at.is_datetime() => {
            let (year, month, day, hour, minute, ..) = at.to_ymd_hms_milli();
            match (hour, minute) {
                (0, 0) => format!("{day}. {month}. {year}"),
                _ => format!("{day}. {month}. {year} {hour}:{minute:02}"),
            }
        }
        value => value.to_string().trim().into(),
    }
}

/// Zbytečné mezery a prázdné řádky by modelu jen zabíraly místo.
fn tidy(text: &str) -> String {
    let lines = text.lines().map(|l| {
        let words: Vec<_> = l.split_whitespace().collect();
        words.join(" ")
    });
    let lines: Vec<_> = lines.filter(|l| !l.is_empty()).collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn office_documents_are_read() {
        let word = packed(&[(
            "word/document.xml",
            "<w:document><w:body><w:p><w:r><w:t>Smlouva o</w:t></w:r><w:r><w:t xml:space=\"preserve\"> dílo &amp; dodatek</w:t></w:r></w:p>\
             <w:p><w:r><w:delText>smazané</w:delText><w:instrText>PAGE</w:instrText></w:r></w:p>\
             <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Cena</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>5 Kč</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>",
        )]);
        let read = |name: &str, data: &[u8]| super::read(name, data).unwrap().text;
        assert_eq!(
            read("a.DOCX", &word),
            "Smlouva o dílo & dodatek\nCena | 5 Kč |"
        );
        let slide = |text: &str| format!("<p:sld><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:sld>");
        let slides = packed(&[
            ("ppt/slides/slide10.xml", &slide("Konec")),
            ("ppt/slides/slide2.xml", &slide("Začátek")),
        ]);
        assert_eq!(read("a.pptx", &slides), "Začátek\nKonec");
        let odt = packed(&[(
            "content.xml",
            "<office:text><text:h>Nadpis</text:h><text:p>První <text:span>tučná</text:span> věta</text:p></office:text>",
        )]);
        assert_eq!(read("a.odt", &odt), "Nadpis\nPrvní tučná věta");
    }

    #[test]
    fn old_czech_texts_are_read() {
        let read = |data: &[u8]| super::read("a.txt", data).map(|d| d.text);
        assert_eq!(read("Žluťoučký kůň".as_bytes()).unwrap(), "Žluťoučký kůň");
        assert_eq!(
            read(b"\x8elu\x9dou\xe8k\xfd k\xf9\xf2").unwrap(),
            "Žluťoučký kůň"
        );
        assert_eq!(read(b"\xff\xfeA\x00h\x00o\x00j\x00").unwrap(), "Ahoj");
        assert!(read(b"MZ\x90\x00\x03\x00").is_err());
    }

    #[test]
    fn damaged_files_are_only_refused() {
        for name in [
            "a.pdf", "a.docx", "a.xlsx", "a.xls", "a.pptx", "a.odt", "a.png",
        ] {
            for data in [&b"nesmysl"[..], b"", b"%PDF-1.7\n1 0 obj", b"PK\x03\x04"] {
                assert!(read(name, data).is_err(), "{name}");
            }
        }
        assert!(is_readable("Smlouva.PDF") && !is_readable("hra.exe") && !is_readable("README"));
    }

    /// `LUNA_SOUBOR=C:/a.pdf cargo test real_document -- --ignored --nocapture`
    #[test]
    #[ignore = "čte zadaný soubor"]
    fn real_document_is_readable() {
        for path in std::env::var("LUNA_SOUBOR").unwrap().split(';') {
            let start = std::time::Instant::now();
            match read(path, &std::fs::read(path).unwrap()) {
                Ok(found) => {
                    let begin: String = found.text.chars().take(700).collect();
                    let (pages, all) = (found.pages.len(), found.all_pages);
                    println!(
                        "== {path}: {:?}, {} znaků, {pages} stran jako obrázek z {all:?}\n{begin}",
                        start.elapsed(),
                        found.text.chars().count()
                    );
                }
                Err(e) => println!("== {path}: {e:#}"),
            }
        }
    }
}
