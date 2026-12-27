/**
 * مستندات PDF و DOCX.
 * PDF: خط نسخ عربي/لاتيني مضمّن كاملاً، تشكيل OpenType بـ rustybuzz، وترتيب الاتجاهين بـ unicode-bidi.
 * الأسطر تُكسر على النص المنطقي أولاً ثم يُرتَّب كل سطر بصرياً، والصفحات تُضاف حسب الحاجة.
 */
use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::ops::Range;

use rustybuzz::{BufferClusterLevel, Direction, Face, UnicodeBuffer};
use unicode_bidi::{BidiInfo, Level, ParagraphInfo};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/NotoNaskhArabic-Regular.ttf");

/// صفحة A4 بالنقاط.
const PAGE: (f32, f32) = (595.0, 842.0);
const MARGIN: f32 = 56.0;
const TITLE_SIZE: f32 = 18.0;
const BODY_SIZE: f32 = 12.0;
/// ارتفاع السطر نسبةً إلى حجم الخط (الخط العربي أعمق نزولاً من اللاتيني).
const LEADING: f32 = 1.7;

pub fn build_pdf(title: &str, body: &str) -> Result<Vec<u8>, String> {
    let face = Face::from_slice(FONT, 0).ok_or("The embedded PDF font could not be read.")?;
    let mut writer = Writer { scale: 1.0 / face.units_per_em() as f32, face, cids: HashMap::new(), glyphs: Vec::new(), pages: vec![String::new()], y: PAGE.1 - MARGIN };
    writer.paragraph(title, TITLE_SIZE)?;
    writer.y -= BODY_SIZE;
    for line in body.lines() {
        writer.paragraph(line, BODY_SIZE)?;
    }
    writer.finish(title)
}

/// الاتجاه من أول حرف قوي في النص.
fn is_rtl(text: &str) -> bool {
    BidiInfo::new(text, None).paragraphs.first().is_some_and(|p| p.level.is_rtl())
}

/// رمز في الملف: محرف الخط ونصه الأصلي. الزوج (لا المحرف وحده) هو المفتاح،
/// لأن الشكل الواحد قد يمثل حروفاً مختلفة، فيبقى النسخ والبحث صحيحين.
struct Glyph {
    id: u16,
    text: String,
    advance: f32,
}

struct Writer<'a> {
    face: Face<'a>,
    scale: f32,
    cids: HashMap<(u16, String), u16>,
    glyphs: Vec<Glyph>,
    pages: Vec<String>,
    y: f32,
}

impl Writer<'_> {
    fn paragraph(&mut self, raw: &str, size: f32) -> Result<(), String> {
        let text = self.drawable(raw)?;
        if text.trim().is_empty() {
            self.y -= size * LEADING;
            return Ok(());
        }
        let bidi = BidiInfo::new(&text, None);
        for paragraph in &bidi.paragraphs {
            for line in self.wrap(&text, paragraph.range.clone(), size) {
                self.line(&bidi, paragraph, line, size);
            }
        }
        Ok(())
    }

    /// النص بما يستطيع الخط رسمه. حرف كتابة غير مدعوم خطأ صريح لا مربعات فارغة؛ والرموز (إيموجي) تُستبدل بـ «?».
    fn drawable(&self, raw: &str) -> Result<String, String> {
        let mut out = String::with_capacity(raw.len());
        for ch in raw.chars() {
            match ch {
                '\t' => out.push_str("    "),
                c if c.is_control() || ('\u{FE00}'..='\u{FE0F}').contains(&c) => {}
                c if self.face.glyph_index(c).is_some() || is_format(c) => out.push(c),
                c if c.is_alphabetic() => {
                    return Err(format!("The PDF font covers Arabic and Latin text only and cannot draw \"{c}\". Use format docx or md for this text."));
                }
                c if c.is_whitespace() => out.push(' '),
                _ => out.push('?'),
            }
        }
        Ok(out)
    }

    fn shape(&self, text: &str, rtl: bool) -> rustybuzz::GlyphBuffer {
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.set_cluster_level(BufferClusterLevel::MonotoneCharacters);
        buffer.guess_segment_properties();
        buffer.set_direction(if rtl { Direction::RightToLeft } else { Direction::LeftToRight });
        rustybuzz::shape(&self.face, &[], buffer)
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let units: i32 = self.shape(text, is_rtl(text)).glyph_positions().iter().map(|p| p.x_advance).sum();
        units as f32 * self.scale * size
    }

    /// يكسر الفقرة (بالترتيب المنطقي) عند المسافات، وكلمة أطول من السطر عند الحروف.
    fn wrap(&self, text: &str, range: Range<usize>, size: f32) -> Vec<Range<usize>> {
        let limit = PAGE.0 - 2.0 * MARGIN;
        let mut lines = Vec::new();
        let (mut start, mut used, mut at) = (range.start, 0.0, range.start);
        for word in text[range.clone()].split_inclusive(' ') {
            let end = at + word.len();
            let bare = self.width(word.trim_end(), size);
            if used > 0.0 && used + bare > limit {
                lines.push(start..at);
                (start, used) = (at, 0.0);
            }
            if bare > limit {
                for (i, ch) in word.char_indices() {
                    let here = at + i;
                    if here > start && self.width(&text[start..here + ch.len_utf8()], size) > limit {
                        lines.push(start..here);
                        start = here;
                    }
                }
                used = self.width(&text[start..end], size);
            } else {
                used += self.width(word, size);
            }
            at = end;
        }
        if start < range.end {
            lines.push(start..range.end);
        }
        lines
    }

    /// يرسم سطراً: مقاطعه بالترتيب البصري، ومحاذاة اليمين للفقرة العربية.
    fn line(&mut self, bidi: &BidiInfo, paragraph: &ParagraphInfo, range: Range<usize>, size: f32) {
        // المسافات الطرفية لا تُزيح المحاذاة
        let trimmed = bidi.text[range.clone()].trim_end().len();
        let range = range.start..range.start + trimmed;
        self.y -= size * LEADING;
        if self.y < MARGIN {
            self.pages.push(String::new());
            self.y = PAGE.1 - MARGIN - size;
        }
        if range.is_empty() {
            return;
        }
        let (levels, runs): (Vec<Level>, Vec<Range<usize>>) = bidi.visual_runs(paragraph, range);
        let shaped: Vec<(Range<usize>, rustybuzz::GlyphBuffer)> = runs.into_iter().map(|run| {
            let buffer = self.shape(&bidi.text[run.clone()], levels[run.start].is_rtl());
            (run, buffer)
        }).collect();
        let units: i32 = shaped.iter().flat_map(|(_, b)| b.glyph_positions()).map(|p| p.x_advance).sum();
        let mut x = if paragraph.level.is_rtl() { PAGE.0 - MARGIN - units as f32 * self.scale * size } else { MARGIN };
        for (run, buffer) in shaped {
            x = self.run(&bidi.text[run], &buffer, x, size);
        }
    }

    fn run(&mut self, text: &str, buffer: &rustybuzz::GlyphBuffer, mut x: f32, size: f32) -> f32 {
        let infos = buffer.glyph_infos();
        // نص العنقود: من بدايته إلى بداية العنقود التالي منطقياً
        let mut starts: Vec<usize> = infos.iter().map(|g| g.cluster as usize).collect();
        starts.sort_unstable();
        starts.dedup();
        // الخط يفكك الحرف إلى جسم ونقاط: النص مع الجسم (الأعرض) وحده، فلا يتكرر ولا تنفصل الحروف عند النسخ
        let mut body: HashMap<usize, (usize, i32)> = HashMap::new();
        for (i, (info, pos)) in infos.iter().zip(buffer.glyph_positions()).enumerate() {
            let best = body.entry(info.cluster as usize).or_insert((i, pos.x_advance));
            if pos.x_advance > best.1 {
                *best = (i, pos.x_advance);
            }
        }
        for (i, (info, pos)) in infos.iter().zip(buffer.glyph_positions()).enumerate() {
            let from = info.cluster as usize;
            let to = starts.iter().copied().find(|s| *s > from).unwrap_or(text.len());
            let source = if body[&from].0 == i { &text[from..to] } else { "" };
            let cid = self.cid(info.glyph_id as u16, source);
            let unit = self.scale * size;
            let page = self.pages.last_mut().expect("a page always exists");
            page.push_str(&format!("1 0 0 1 {:.2} {:.2} Tm /F1 {size} Tf {:.2} Ts <{cid:04X}> Tj\n", x + pos.x_offset as f32 * unit, self.y, pos.y_offset as f32 * unit));
            x += pos.x_advance as f32 * unit;
        }
        x
    }

    fn cid(&mut self, id: u16, text: &str) -> u16 {
        if let Some(cid) = self.cids.get(&(id, text.to_string())) {
            return *cid;
        }
        self.glyphs.push(Glyph { id, text: text.to_string(), advance: self.face.glyph_hor_advance(rustybuzz::ttf_parser::GlyphId(id)).unwrap_or(0) as f32 * self.scale * 1000.0 });
        // CID 0 محجوز لـ ‎.notdef
        let cid = self.glyphs.len() as u16;
        self.cids.insert((id, text.to_string()), cid);
        cid
    }

    fn finish(self, title: &str) -> Result<Vec<u8>, String> {
        if self.glyphs.len() >= usize::from(u16::MAX) {
            return Err("This text uses too many different characters for one PDF.".into());
        }
        const FIRST_PAGE: usize = 9;
        let unit = self.scale * 1000.0;
        let bbox = self.face.global_bounding_box();
        let widths: String = self.glyphs.iter().map(|g| format!("{:.0} ", g.advance)).collect();
        let mut gids = vec![0u8, 0];
        gids.extend(self.glyphs.iter().flat_map(|g| g.id.to_be_bytes()));
        let kids: String = (0..self.pages.len()).map(|i| format!("{} 0 R ", FIRST_PAGE + i * 2)).collect();
        let mut objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", self.pages.len()).into_bytes(),
            format!("<< /Title <FEFF{}> /Producer (NETRON) >>", utf16_hex(title)).into_bytes(),
            b"<< /Type /Font /Subtype /Type0 /BaseFont /NotoNaskhArabic-Regular /Encoding /Identity-H /DescendantFonts [5 0 R] /ToUnicode 8 0 R >>".to_vec(),
            format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /NotoNaskhArabic-Regular /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 6 0 R /DW 0 /W [1 [{widths}]] /CIDToGIDMap {} 0 R >>", FIRST_PAGE + self.pages.len() * 2).into_bytes(),
            format!(
                "<< /Type /FontDescriptor /FontName /NotoNaskhArabic-Regular /Flags 4 /FontBBox [{:.0} {:.0} {:.0} {:.0}] /ItalicAngle 0 /Ascent {:.0} /Descent {:.0} /CapHeight {:.0} /StemV 80 /FontFile2 7 0 R >>",
                bbox.x_min as f32 * unit, bbox.y_min as f32 * unit, bbox.x_max as f32 * unit, bbox.y_max as f32 * unit,
                self.face.ascender() as f32 * unit, self.face.descender() as f32 * unit, self.face.capital_height().unwrap_or(714) as f32 * unit
            ).into_bytes(),
            stream(FONT, &format!("/Length1 {} ", FONT.len()))?,
            stream(to_unicode(&self.glyphs).as_bytes(), "")?,
        ];
        for (i, page) in self.pages.iter().enumerate() {
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents {} 0 R /Resources << /Font << /F1 4 0 R >> >> >>", PAGE.0, PAGE.1, FIRST_PAGE + i * 2 + 1).into_bytes());
            objects.push(stream(format!("BT\n{page}ET").as_bytes(), "")?);
        }
        objects.push(stream(&gids, "")?);
        Ok(assemble_pdf(&objects))
    }
}

/// محارف تنسيق تُشكّل النص ولا تُرسم (واصل/فاصل صفري وعلامات الاتجاه).
fn is_format(ch: char) -> bool {
    matches!(ch, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

fn utf16_hex(text: &str) -> String {
    text.encode_utf16().map(|unit| format!("{unit:04X}")).collect()
}

/// جدول ToUnicode: النسخ والبحث يعيدان الحروف الأصلية لا أشكالها.
fn to_unicode(glyphs: &[Glyph]) -> String {
    let mut out = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    let entries: Vec<String> = glyphs.iter().enumerate().map(|(i, g)| format!("<{:04X}> <{}>\n", i + 1, utf16_hex(&g.text))).collect();
    for chunk in entries.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n{}endbfchar\n", chunk.len(), chunk.concat()));
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend");
    out
}

pub fn build_docx(title: &str, body: &str) -> Result<Vec<u8>, String> {
    let mut cursor = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut cursor);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("[Content_Types].xml", opts).map_err(|err| err.to_string())?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#).map_err(|err| err.to_string())?;
    zip.start_file("_rels/.rels", opts).map_err(|err| err.to_string())?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#).map_err(|err| err.to_string())?;
    let mut paragraphs = String::new();
    for line in std::iter::once(title).chain(body.split('\n')) {
        // فقرة تبدأ بالعربية تُعلَّم RTL حتى يحاذيها Word إلى اليمين
        let (paragraph, run) = if is_rtl(line) { ("<w:pPr><w:bidi/></w:pPr>", "<w:rPr><w:rtl/></w:rPr>") } else { ("", "") };
        paragraphs.push_str(&format!("<w:p>{paragraph}<w:r>{run}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", escape_xml(line)));
    }
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{paragraphs}</w:body></w:document>"
    );
    zip.start_file("word/document.xml", opts).map_err(|err| err.to_string())?;
    zip.write_all(document.as_bytes()).map_err(|err| err.to_string())?;
    zip.finish().map_err(|err| err.to_string())?;
    Ok(cursor.into_inner())
}

fn escape_xml(value: &str) -> String {
    // محارف التحكم غير صالحة في XML فيرفض Word الملف كله
    value.chars().filter(|c| !c.is_control() || *c == '\t').collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn stream(data: &[u8], extra: &str) -> Result<Vec<u8>, String> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).map_err(|err| err.to_string())?;
    let packed = encoder.finish().map_err(|err| err.to_string())?;
    let mut body = format!("<< /Filter /FlateDecode {extra}/Length {} >>\nstream\n", packed.len()).into_bytes();
    body.extend_from_slice(&packed);
    body.extend_from_slice(b"\nendstream");
    Ok(body)
}

fn assemble_pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF", objects.len() + 1).as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// قارئ PDF صغير: يتبع xref إلى الكائنات، ثم الصفحات ← الخط ← ToUnicode، ويعيد نص كل سطر كما رُسم (يسار ← يمين).
    struct Parsed {
        objects: Vec<Vec<u8>>,
    }

    impl Parsed {
        fn open(pdf: &[u8]) -> Self {
            let text = String::from_utf8_lossy(&pdf[pdf.len() - 40..]).to_string();
            let xref: usize = text.split("startxref").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
            assert!(pdf[xref..].starts_with(b"xref"), "startxref points at the table");
            let table = String::from_utf8_lossy(&pdf[xref..]).to_string();
            let offsets: Vec<usize> = table.lines().filter(|l| l.ends_with("00000 n ")).map(|l| l[..10].parse().unwrap()).collect();
            let objects = offsets.iter().enumerate().map(|(i, at)| {
                let head = format!("{} 0 obj\n", i + 1);
                assert!(pdf[*at..].starts_with(head.as_bytes()), "xref entry {} is exact", i + 1);
                let body = &pdf[at + head.len()..];
                let end = offsets.get(i + 1).map_or(xref, |next| *next) - at - head.len();
                body[..end].to_vec()
            }).collect();
            Self { objects }
        }

        fn dict(&self, id: usize) -> String {
            let raw = &self.objects[id - 1];
            let end = raw.windows(7).position(|w| w == b"stream\n").unwrap_or(raw.len());
            String::from_utf8_lossy(&raw[..end]).to_string()
        }

        fn reference(&self, id: usize, key: &str) -> usize {
            let dict = self.dict(id);
            let rest = dict.split(key).nth(1).unwrap_or_else(|| panic!("{key} missing in {dict}"));
            rest.trim_start_matches([' ', '[']).split(' ').next().unwrap().parse().unwrap()
        }

        fn stream(&self, id: usize) -> Vec<u8> {
            use std::io::Read;
            let raw = &self.objects[id - 1];
            let at = raw.windows(7).position(|w| w == b"stream\n").unwrap() + 7;
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(&raw[at..]).read_to_end(&mut out).unwrap();
            out
        }

        /// (رقم الصفحة، y، النص بالترتيب البصري، أقصى x)
        fn lines(&self) -> Vec<(usize, String, String, f32)> {
            let pages = self.dict(self.reference(1, "/Pages"));
            let kids: Vec<usize> = pages.split(['[', ']']).nth(1).unwrap().split(" 0 R").filter_map(|k| k.trim().parse().ok()).collect();
            let mut out: Vec<(usize, String, String, f32)> = Vec::new();
            for (number, page) in kids.iter().enumerate() {
                let font = self.reference(*page, "/F1");
                let cmap = String::from_utf8(self.stream(self.reference(font, "/ToUnicode"))).unwrap();
                let map: HashMap<String, String> = cmap.lines().filter_map(|l| l.strip_prefix('<')?.strip_suffix('>')?.split_once("> <")).filter(|(cid, _)| *cid != "0000").map(|(cid, hex)| {
                    let units: Vec<u16> = hex.as_bytes().chunks(4).map(|c| u16::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
                    (cid.to_string(), String::from_utf16(&units).unwrap())
                }).collect();
                for op in String::from_utf8(self.stream(self.reference(*page, "/Contents"))).unwrap().lines().filter(|l| l.ends_with("Tj")) {
                    let parts: Vec<&str> = op.split(' ').collect();
                    let text = map[parts[12].trim_matches(['<', '>'])].clone();
                    let x: f32 = parts[4].parse().unwrap();
                    match out.last_mut() {
                        Some((p, y, line, max)) if *p == number && y == parts[5] => { line.push_str(&text); *max = max.max(x); }
                        _ => out.push((number, parts[5].to_string(), text, x)),
                    }
                }
            }
            out
        }
    }

    fn reversed(text: &str) -> String {
        text.chars().rev().collect()
    }

    #[test]
    fn the_font_is_really_embedded_and_every_reference_resolves() {
        let pdf = Parsed::open(&build_pdf("Report", "Hello").unwrap());
        let font = pdf.reference(pdf.reference(pdf.reference(1, "/Pages"), "/Kids"), "/F1");
        assert!(pdf.dict(font).contains("/Type0") && pdf.dict(font).contains("/Identity-H"));
        let cid_font = pdf.reference(font, "/DescendantFonts");
        assert!(pdf.dict(cid_font).contains("/CIDFontType2"));
        let file = pdf.stream(pdf.reference(pdf.reference(cid_font, "/FontDescriptor"), "/FontFile2"));
        assert_eq!(file, FONT);
        // كل رمز يشير إلى محرف موجود في الخط
        let face = Face::from_slice(FONT, 0).unwrap();
        let gids = pdf.stream(pdf.reference(cid_font, "/CIDToGIDMap"));
        assert!(gids.chunks(2).skip(1).all(|g| { let id = u16::from_be_bytes([g[0], g[1]]); id > 0 && id < face.number_of_glyphs() }));
    }

    #[test]
    fn latin_text_can_be_read_back() {
        let lines = Parsed::open(&build_pdf("Résumé", "line one (a) \\ 50%\n\nline two").unwrap()).lines();
        let text: Vec<&str> = lines.iter().map(|l| l.2.as_str()).collect();
        assert_eq!(text, ["Résumé", "line one (a) \\ 50%", "line two"]);
    }

    /// العربية تُرسم بصرياً من اليمين، والأرقام والكلمات اللاتينية داخلها تبقى من اليسار.
    #[test]
    fn arabic_is_shaped_reordered_and_right_aligned() {
        let lines = Parsed::open(&build_pdf("ملاحظة", "مرحبا NETRON 25 يوما").unwrap()).lines();
        assert_eq!(lines[0].2, reversed("ملاحظة"));
        assert_eq!(lines[1].2, format!("{} NETRON 25 {}", reversed("يوما"), reversed("مرحبا")));
        assert!(lines.iter().all(|l| l.3 > PAGE.0 / 2.0), "right aligned");
        // «لا» رابط واحد في الخط: نصه الحرفان معاً، وشكل الباء في الوسط غيره منفصلة
        let face = Face::from_slice(FONT, 0).unwrap();
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str("مرحبا");
        buffer.guess_segment_properties();
        let shaped = rustybuzz::shape(&face, &[], buffer);
        assert!(shaped.glyph_infos().iter().all(|g| Some(g.glyph_id as u16) != face.glyph_index('ح').map(|i| i.0)), "joined forms, not isolated letters");
    }

    /// السطر الأول يحمل أول الكلام: الكسر قبل الترتيب البصري لا بعده.
    #[test]
    fn long_arabic_wraps_in_reading_order() {
        let words: Vec<String> = (0..60).map(|i| format!("كلمة{i}")).collect();
        let lines = Parsed::open(&build_pdf("ت", &words.join(" ")).unwrap()).lines();
        assert!(lines.len() > 3);
        assert!(lines[1].2.contains('0') && !lines[1].2.contains("59"));
        assert!(lines.last().unwrap().2.contains("59"));
    }

    #[test]
    fn nothing_is_cut_and_pages_are_added() {
        let body = (0..200).map(|i| format!("row {i}")).collect::<Vec<_>>().join("\n");
        let lines = Parsed::open(&build_pdf("Long", &body).unwrap()).lines();
        assert_eq!(lines.len(), 201);
        assert_eq!(lines.last().unwrap().2, "row 199");
        assert!(lines.last().unwrap().0 >= 4, "several pages");
        // كلمة أطول من السطر تُكسر ولا تخرج من الصفحة
        let long = Parsed::open(&build_pdf("u", &"x".repeat(400)).unwrap()).lines();
        assert_eq!(long[1..].iter().map(|l| l.2.len()).sum::<usize>(), 400);
        assert!(long.iter().all(|l| l.3 < PAGE.0 - MARGIN));
    }

    #[test]
    fn unsupported_scripts_are_an_error_not_empty_boxes() {
        assert!(build_pdf("t", "日本語").unwrap_err().contains("docx"));
        let lines = Parsed::open(&build_pdf("t", "done 🎉").unwrap()).lines();
        assert_eq!(lines[1].2, "done ?");
    }

    /// `NETRON_PDF_OUT=dir cargo test --lib write_pdf_samples -- --ignored`
    #[test]
    #[ignore = "writes samples for a visual check"]
    fn write_pdf_samples() {
        let dir = std::path::PathBuf::from(std::env::var("NETRON_PDF_OUT").expect("NETRON_PDF_OUT"));
        let arabic = "هذا نص عربي للتجربة، فيه أرقام 2026 و٪50 وكلمة NETRON (بين قوسين) والآن «لا» و«الله» بلا مشاكل. ".repeat(4);
        std::fs::write(dir.join("ar.pdf"), build_pdf("تقرير المشروع", &format!("{arabic}\n\nالنص المشكّل: بِسْمِ اللَّهِ\nEnglish line inside.")).unwrap()).unwrap();
        std::fs::write(dir.join("en.pdf"), build_pdf("Project report", &format!("{}\n\nRésumé — “quotes”, 50% (a) & عربي inside.\n{}", "The quick brown fox jumps over the lazy dog. ".repeat(6), (0..60).map(|i| format!("row {i}")).collect::<Vec<_>>().join("\n"))).unwrap()).unwrap();
    }

    #[test]
    fn docx_keeps_unicode_marks_rtl_and_drops_control_characters() {
        let docx = build_docx("ملاحظة", "نص عربي\nplain \u{1} <b>").unwrap();
        assert_eq!(&docx[..2], b"PK");
        let text = String::from_utf8_lossy(&docx);
        assert!(text.contains("نص عربي") && text.contains("<w:bidi/>"));
        assert!(text.contains("plain  &lt;b&gt;"));
    }
}
