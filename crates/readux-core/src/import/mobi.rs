use crate::dictionary::html::HtmlElement;
use crate::import::common::{
    decode_text_bytes, finalize_imported_book, image_media_type_from_bytes, normalize_paragraph,
    normalize_spaced_title, CanonicalBlock, DocumentRole, ImportedEpub, ImportedEpubResource,
    LayoutHints, Metadata,
};
use crate::import::html_doc::{extract_html_sections, image_alt, HtmlSectionInput};
use crate::import::text::import_txt_from_bytes;
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MobiImportError {
    #[error("不是有效的 MOBI / AZW / AZW3 / PalmDOC 文件")]
    InvalidContainer,
    #[error("该书籍受 DRM 加密保护，暂不支持导入")]
    DrmProtected,
    #[error("不支持的 MOBI 压缩格式：{0}")]
    UnsupportedCompression(u16),
    #[error("MOBI 数据记录损坏：{0}")]
    CorruptedRecord(String),
}

/// 从 `.mobi` / `.azw` / `.azw3` / `.prc` 字节流解析电子书（支持 PalmDOC、Huff/CDIC、MOBI6、KF8/AZW3 与复合格式）。
pub fn import_mobi_from_bytes(
    source_name: &str,
    fallback_title: &str,
    bytes: &[u8],
) -> Result<ImportedEpub, MobiImportError> {
    let pdb = PalmDb::parse(bytes)?;
    if pdb.records.is_empty() {
        return Err(MobiImportError::InvalidContainer);
    }

    let boundary_idx = pdb
        .records
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, rec)| *rec == b"BOUNDARY")
        .map(|(idx, _)| idx);

    let mobi6_header = MobiHeader::parse(pdb.records[0], &pdb.type_creator)?;
    let (base_record, active_header, is_combo_kf8) = if let Some(b_idx) = boundary_idx {
        if let Some(rec) = pdb.records.get(b_idx + 1) {
            if let Ok(kf8_hdr) = MobiHeader::parse(rec, &pdb.type_creator) {
                if kf8_hdr.file_version >= 8 {
                    (b_idx + 1, kf8_hdr, true)
                } else {
                    (0, mobi6_header.clone(), false)
                }
            } else {
                (0, mobi6_header.clone(), false)
            }
        } else {
            (0, mobi6_header.clone(), false)
        }
    } else {
        (0, mobi6_header.clone(), false)
    };

    if active_header.encryption_type != 0 {
        return Err(MobiImportError::DrmProtected);
    }

    let text_bytes = decompress_text_records(&pdb, base_record, &active_header)?;

    // 纯 PalmDOC（無 MOBI 头）回退到纯文本导入管线。
    if !active_header.has_mobi_header {
        let mut imported = import_txt_from_bytes(source_name, fallback_title, &text_bytes);
        if imported.title == fallback_title && !pdb.db_name.is_empty() {
            imported.title = pdb.db_name;
        }
        return Ok(imported);
    }

    let encoding_label = encoding_label_for_mobi(active_header.encoding);
    let exth = merge_exth(
        active_header.exth.as_ref(),
        if is_combo_kf8 {
            mobi6_header.exth.as_ref()
        } else {
            None
        },
    );

    let title = exth
        .title
        .clone()
        .or_else(|| active_header.full_name.clone())
        .or_else(|| {
            if pdb.db_name.is_empty() {
                None
            } else {
                Some(pdb.db_name.clone())
            }
        })
        .unwrap_or_else(|| fallback_title.to_string());

    let language = exth
        .language
        .clone()
        .unwrap_or_else(|| language_from_locale(active_header.locale).to_string());

    let metadata = Metadata {
        title: normalize_spaced_title(&title),
        author: exth.author.unwrap_or_else(|| "未知".to_string()),
        date: exth.date.unwrap_or_else(|| "未知".to_string()),
        language,
        description: exth.description,
        publisher: exth.publisher,
    };

    // 在复合文件中，图片通常放在 MOBI6 的 first_image_index 到 BOUNDARY 之间；单一文件中放在 active_header.first_image_index 之后。
    let image_start_record = if is_combo_kf8 {
        mobi6_header.first_image_index
    } else {
        active_header.first_image_index
    };
    let image_end_record = if is_combo_kf8 {
        boundary_idx.unwrap_or(pdb.records.len())
    } else {
        pdb.records.len()
    };

    let (resources, slot_to_href) = extract_mobi_images(
        &pdb,
        image_start_record,
        image_end_record,
        exth.cover_offset,
    );

    let mut warnings = Vec::new();
    let is_kf8 = active_header.file_version >= 8;
    let html_sections = if is_kf8 {
        extract_kf8_sections(&pdb, base_record, &active_header, &text_bytes, encoding_label)
    } else {
        let raw_html = decode_text_bytes(&text_bytes, Some(encoding_label));
        vec![HtmlSectionInput {
            path: "mobi6.html".to_string(),
            html: raw_html,
            role_hint: None,
            heading_hint: None,
        }]
    };

    let extracted = extract_html_sections(
        &html_sections,
        &|el| resolve_mobi_image(el, &slot_to_href),
        &mut warnings,
    );

    let mut final_blocks = Vec::new();
    let mut final_sections = Vec::new();
    // 若存在封面资源但正文中未引用封面，补入前置封面块供阅读器展示。
    if let Some(cover_res) = resources.first().filter(|r| r.href.starts_with("cover.")) {
        let already_has_cover = extracted.blocks.iter().any(|b| match b {
            CanonicalBlock::Image { href, .. } => href.eq_ignore_ascii_case(&cover_res.href),
            _ => false,
        });
        if !already_has_cover {
            let cover_block = CanonicalBlock::Image {
                href: cover_res.href.clone(),
                alt: "封面".to_string(),
            };
            final_blocks.push(cover_block.clone());
            final_sections.push((
                "cover".to_string(),
                DocumentRole::Cover,
                vec![cover_block],
            ));
        }
    }
    final_blocks.extend(extracted.blocks);
    final_sections.extend(extracted.section_blocks);

    // 若未解析出章节标题，尝试从 NCX 索引中补充目录信息（若可用且正文尚无标题）。
    let has_heading = final_blocks
        .iter()
        .any(|b| matches!(b, CanonicalBlock::Heading(_)));
    if !has_heading {
        if let Some(ncx_titles) = extract_ncx_titles(&pdb, base_record, &active_header, encoding_label) {
            if !ncx_titles.is_empty() {
                warnings.push(format!(
                    "原书未提供内嵌章节锚点，已识别 {} 条目录记录",
                    ncx_titles.len()
                ));
            }
        }
    }

    let layout = LayoutHints {
        page_progression: extracted.page_progression,
        rendition_layout: crate::import::rich_ast::RenditionLayout::Reflowable,
        writing_mode: extracted.writing_mode,
    };
    Ok(finalize_imported_book(
        source_name,
        metadata,
        layout,
        &final_sections,
        final_blocks,
        resources,
        warnings,
    ))
}

struct PalmDb<'a> {
    db_name: String,
    type_creator: [u8; 8],
    records: Vec<&'a [u8]>,
}

impl<'a> PalmDb<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, MobiImportError> {
        if bytes.len() < 78 {
            return Err(MobiImportError::InvalidContainer);
        }
        let type_creator: [u8; 8] = bytes[60..68]
            .try_into()
            .map_err(|_| MobiImportError::InvalidContainer)?;
        if &type_creator != b"BOOKMOBI" && &type_creator != b"TEXtREAd" {
            return Err(MobiImportError::InvalidContainer);
        }
        let raw_name = &bytes[0..32];
        let name_end = raw_name.iter().position(|&b| b == 0).unwrap_or(32);
        let db_name = decode_text_bytes(&raw_name[..name_end], Some("utf-8"))
            .trim()
            .to_string();
        let num_records = u16::from_be_bytes([bytes[76], bytes[77]]) as usize;
        let table_end = 78 + num_records * 8;
        if num_records == 0 || table_end > bytes.len() {
            return Err(MobiImportError::InvalidContainer);
        }
        let mut offsets = Vec::with_capacity(num_records);
        for i in 0..num_records {
            let pos = 78 + i * 8;
            let off = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
            if off > bytes.len() {
                return Err(MobiImportError::InvalidContainer);
            }
            offsets.push(off);
        }
        let mut records = Vec::with_capacity(num_records);
        for i in 0..num_records {
            let start = offsets[i];
            let end = if i + 1 < num_records {
                offsets[i + 1]
            } else {
                bytes.len()
            };
            if start > end {
                return Err(MobiImportError::InvalidContainer);
            }
            records.push(&bytes[start..end]);
        }
        Ok(Self {
            db_name,
            type_creator,
            records,
        })
    }
}

#[derive(Debug, Clone)]
struct MobiHeader {
    compression: u16,
    text_record_count: usize,
    encryption_type: u16,
    has_mobi_header: bool,
    encoding: u32,
    file_version: u32,
    full_name: Option<String>,
    locale: u32,
    first_image_index: usize,
    huff_offset: Option<usize>,
    huff_count: usize,
    fdst_index: Option<usize>,
    extra_data_flags: u32,
    indx_offset: Option<usize>,
    frag_index: Option<usize>,
    skel_index: Option<usize>,
    exth: Option<ExthMetadata>,
}

impl MobiHeader {
    fn parse(rec0: &[u8], type_creator: &[u8; 8]) -> Result<Self, MobiImportError> {
        if rec0.len() < 16 {
            return Err(MobiImportError::InvalidContainer);
        }
        let compression = read_u16_be(rec0, 0)?;
        let text_record_count = read_u16_be(rec0, 8)? as usize;
        let encryption_type = if type_creator == b"BOOKMOBI" {
            read_u16_be(rec0, 12)?
        } else {
            0
        };
        let has_mobi_header = rec0.len() >= 24 && &rec0[16..20] == b"MOBI";
        if !has_mobi_header {
            return Ok(Self {
                compression,
                text_record_count,
                encryption_type,
                has_mobi_header: false,
                encoding: 65001,
                file_version: 0,
                full_name: None,
                locale: 0,
                first_image_index: usize::MAX,
                huff_offset: None,
                huff_count: 0,
                fdst_index: None,
                extra_data_flags: 0,
                indx_offset: None,
                frag_index: None,
                skel_index: None,
                exth: None,
            });
        }

        let header_len = read_u32_be(rec0, 20)? as usize;
        let encoding = read_u32_be_opt(rec0, 28).unwrap_or(65001);
        let file_version = read_u32_be_opt(rec0, 36).unwrap_or(6);
        let full_name_offset = read_u32_be_opt(rec0, 84).unwrap_or(0) as usize;
        let full_name_length = read_u32_be_opt(rec0, 88).unwrap_or(0) as usize;
        let full_name = if full_name_length > 0 && full_name_offset + full_name_length <= rec0.len()
        {
            let slice = &rec0[full_name_offset..full_name_offset + full_name_length];
            let s = decode_text_bytes(slice, Some(encoding_label_for_mobi(encoding)))
                .trim()
                .to_string();
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        } else {
            None
        };
        let locale = read_u32_be_opt(rec0, 92).unwrap_or(0);
        let first_image_index = opt_record_index(read_u32_be_opt(rec0, 108)).unwrap_or(usize::MAX);
        let huff_offset = opt_record_index(read_u32_be_opt(rec0, 112));
        let huff_count = read_u32_be_opt(rec0, 116).unwrap_or(0) as usize;
        let exth_flags = read_u32_be_opt(rec0, 128).unwrap_or(0);

        let fdst_index = if file_version >= 8 && header_len >= 184 {
            opt_record_index(read_u32_be_opt(rec0, 192))
        } else {
            None
        };
        let extra_data_flags = if header_len >= 228 {
            read_u32_be_opt(rec0, 240).unwrap_or(0)
        } else {
            0
        };
        let indx_offset = if header_len >= 232 {
            opt_record_index(read_u32_be_opt(rec0, 244))
        } else {
            None
        };
        let frag_index = if file_version >= 8 && header_len >= 240 {
            opt_record_index(read_u32_be_opt(rec0, 252))
        } else {
            None
        };
        let skel_index = if file_version >= 8 && header_len >= 244 {
            opt_record_index(read_u32_be_opt(rec0, 256))
        } else {
            None
        };

        let exth = if (exth_flags & 0x40) != 0 && 16 + header_len + 12 <= rec0.len() {
            ExthMetadata::parse(&rec0[16 + header_len..], encoding_label_for_mobi(encoding))
        } else {
            None
        };

        Ok(Self {
            compression,
            text_record_count,
            encryption_type,
            has_mobi_header: true,
            encoding,
            file_version,
            full_name,
            locale,
            first_image_index,
            huff_offset,
            huff_count,
            fdst_index,
            extra_data_flags,
            indx_offset,
            frag_index,
            skel_index,
            exth,
        })
    }
}

#[derive(Debug, Default, Clone)]
struct ExthMetadata {
    title: Option<String>,
    author: Option<String>,
    publisher: Option<String>,
    description: Option<String>,
    date: Option<String>,
    language: Option<String>,
    cover_offset: Option<usize>,
}

impl ExthMetadata {
    fn parse(data: &[u8], encoding_label: &str) -> Option<Self> {
        if data.len() < 12 || &data[0..4] != b"EXTH" {
            return None;
        }
        let count = read_u32_be_opt(data, 8)? as usize;
        let mut pos = 12usize;
        let mut meta = Self::default();
        let mut authors = Vec::new();
        static TAG_RE: OnceLock<Regex> = OnceLock::new();
        let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());

        for _ in 0..count {
            if pos + 8 > data.len() {
                break;
            }
            let rec_type = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap());
            let rec_len = u32::from_be_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
            if rec_len < 8 || pos + rec_len > data.len() {
                break;
            }
            let val = &data[pos + 8..pos + rec_len];
            match rec_type {
                100 => {
                    let a = decode_text_bytes(val, Some(encoding_label)).trim().to_string();
                    if !a.is_empty() && !authors.contains(&a) {
                        authors.push(a);
                    }
                }
                101 => {
                    let p = decode_text_bytes(val, Some(encoding_label)).trim().to_string();
                    if !p.is_empty() && meta.publisher.is_none() {
                        meta.publisher = Some(p);
                    }
                }
                103 => {
                    let raw = decode_text_bytes(val, Some(encoding_label));
                    let clean = normalize_paragraph(&tag_re.replace_all(&raw, " "));
                    if !clean.is_empty() && meta.description.is_none() {
                        meta.description = Some(clean);
                    }
                }
                106 => {
                    let d = decode_text_bytes(val, Some(encoding_label)).trim().to_string();
                    if !d.is_empty() && meta.date.is_none() {
                        meta.date = Some(d.chars().take(10).collect());
                    }
                }
                201 => {
                    if val.len() >= 4 {
                        let off = u32::from_be_bytes(val[0..4].try_into().unwrap());
                        if off != 0xFFFF_FFFF {
                            meta.cover_offset = Some(off as usize);
                        }
                    }
                }
                503 => {
                    let t = decode_text_bytes(val, Some(encoding_label)).trim().to_string();
                    if !t.is_empty() {
                        meta.title = Some(t);
                    }
                }
                524 => {
                    let l = decode_text_bytes(val, Some(encoding_label)).trim().to_string();
                    if !l.is_empty() && meta.language.is_none() {
                        meta.language = Some(l);
                    }
                }
                _ => {}
            }
            pos += rec_len;
        }
        if !authors.is_empty() {
            meta.author = Some(authors.join(" / "));
        }
        Some(meta)
    }
}

fn merge_exth(primary: Option<&ExthMetadata>, fallback: Option<&ExthMetadata>) -> ExthMetadata {
    let p = primary.cloned().unwrap_or_default();
    let Some(f) = fallback else {
        return p;
    };
    ExthMetadata {
        title: p.title.or_else(|| f.title.clone()),
        author: p.author.or_else(|| f.author.clone()),
        publisher: p.publisher.or_else(|| f.publisher.clone()),
        description: p.description.or_else(|| f.description.clone()),
        date: p.date.or_else(|| f.date.clone()),
        language: p.language.or_else(|| f.language.clone()),
        cover_offset: p.cover_offset.or(f.cover_offset),
    }
}

fn decompress_text_records(
    pdb: &PalmDb<'_>,
    base_record: usize,
    header: &MobiHeader,
) -> Result<Vec<u8>, MobiImportError> {
    let huff = if header.compression == 17480 {
        let huff_idx = resolve_record_index(pdb, base_record, header.huff_offset, b"HUFF")
            .ok_or_else(|| MobiImportError::CorruptedRecord("缺少 HUFF 字典记录".to_string()))?;
        Some(HuffCdicDecoder::from_records(
            pdb,
            huff_idx,
            header.huff_count,
        )?)
    } else {
        None
    };

    let mut out = Vec::new();
    for i in 1..=header.text_record_count {
        let Some(raw) = pdb.records.get(base_record + i) else {
            break;
        };
        let trimmed = strip_trailing_entries(raw, header.extra_data_flags);
        match header.compression {
            1 => out.extend_from_slice(trimmed),
            2 => decompress_palmdoc(trimmed, &mut out)?,
            17480 => {
                let decoder = huff.as_ref().expect("huff initialized");
                decoder.decompress(trimmed, &mut out, 0)?;
            }
            other => return Err(MobiImportError::UnsupportedCompression(other)),
        }
    }
    Ok(out)
}

fn strip_trailing_entries(record: &[u8], extra_flags: u32) -> &[u8] {
    if extra_flags == 0 || record.is_empty() {
        return record;
    }
    let mut size = record.len();
    let mut num = 0usize;
    let mut flags = extra_flags >> 1;
    while flags != 0 {
        if (flags & 1) != 0 {
            if size <= num {
                return &[];
            }
            num += read_trailing_varint(&record[..size - num]);
        }
        flags >>= 1;
    }
    if (extra_flags & 1) != 0 && size > num {
        num += ((record[size - num - 1] & 0x03) as usize) + 1;
    }
    size = size.saturating_sub(num);
    &record[..size]
}

fn read_trailing_varint(slice: &[u8]) -> usize {
    let mut pos = slice.len();
    let mut result = 0usize;
    let mut bitpos = 0usize;
    while pos > 0 {
        pos -= 1;
        let b = slice[pos];
        result |= ((b & 0x7F) as usize) << bitpos;
        bitpos += 7;
        if (b & 0x80) != 0 || bitpos >= 28 {
            break;
        }
    }
    result
}

fn decompress_palmdoc(input: &[u8], out: &mut Vec<u8>) -> Result<(), MobiImportError> {
    let mut i = 0usize;
    while i < input.len() {
        let b = input[i];
        i += 1;
        match b {
            0 => out.push(0),
            1..=8 => {
                let count = b as usize;
                let end = (i + count).min(input.len());
                out.extend_from_slice(&input[i..end]);
                i = end;
            }
            9..=0x7F => out.push(b),
            0x80..=0xBF => {
                if i >= input.len() {
                    break;
                }
                let b2 = input[i];
                i += 1;
                let pair = ((b as u16) << 8) | (b2 as u16);
                let distance = ((pair >> 3) & 0x07FF) as usize;
                let length = ((pair & 0x0007) + 3) as usize;
                if distance == 0 || distance > out.len() {
                    return Err(MobiImportError::CorruptedRecord(
                        "PalmDOC LZ77 回溯距离越界".to_string(),
                    ));
                }
                for _ in 0..length {
                    let ch = out[out.len() - distance];
                    out.push(ch);
                }
            }
            0xC0..=0xFF => {
                out.push(b' ');
                out.push(b ^ 0x80);
            }
        }
    }
    Ok(())
}

struct HuffCdicDecoder<'a> {
    dict1: [(u8, bool, u64); 256],
    mincodes: [u64; 33],
    maxcodes: [u64; 33],
    cdics: Vec<CdicRecord<'a>>,
    bits: usize,
}

struct CdicRecord<'a> {
    data: &'a [u8],
    offsets: Vec<u16>,
}

impl<'a> HuffCdicDecoder<'a> {
    fn from_records(
        pdb: &'a PalmDb<'a>,
        huff_idx: usize,
        huff_count: usize,
    ) -> Result<Self, MobiImportError> {
        let huff = *pdb
            .records
            .get(huff_idx)
            .ok_or_else(|| MobiImportError::CorruptedRecord("HUFF 记录越界".to_string()))?;
        if huff.len() < 24 || &huff[0..4] != b"HUFF" {
            return Err(MobiImportError::CorruptedRecord("HUFF 魔数无效".to_string()));
        }
        let off1 = read_u32_be(huff, 8)? as usize;
        let off2 = read_u32_be(huff, 12)? as usize;
        if off1 + 256 * 4 > huff.len() || off2 + 64 * 4 > huff.len() {
            return Err(MobiImportError::CorruptedRecord("HUFF 表越界".to_string()));
        }

        let mut dict1 = [(0u8, false, 0u64); 256];
        for i in 0..256 {
            let v = u32::from_le_bytes(huff[off1 + i * 4..off1 + i * 4 + 4].try_into().unwrap());
            let codelen = (v & 0x1F) as u8;
            let term = (v & 0x80) != 0;
            let raw_max = (v >> 8) as u64;
            let maxcode = if codelen == 0 {
                0
            } else {
                ((raw_max + 1) << (32 - codelen)) - 1
            };
            dict1[i] = (codelen, term, maxcode);
        }

        let mut mincodes = [0u64; 33];
        let mut maxcodes = [0u64; 33];
        for codelen in 1..=32 {
            let base = off2 + (codelen - 1) * 8;
            let min_raw = u32::from_le_bytes(huff[base..base + 4].try_into().unwrap()) as u64;
            let max_raw = u32::from_le_bytes(huff[base + 4..base + 8].try_into().unwrap()) as u64;
            mincodes[codelen] = min_raw << (32 - codelen);
            maxcodes[codelen] = ((max_raw + 1) << (32 - codelen)) - 1;
        }

        let mut cdics = Vec::new();
        let mut bits = 0usize;
        for idx in 1..huff_count {
            let Some(rec) = pdb.records.get(huff_idx + idx) else {
                break;
            };
            if rec.len() < 16 || &rec[0..4] != b"CDIC" {
                continue;
            }
            let phrases = read_u32_be(rec, 8)? as usize;
            let rec_bits = read_u32_be(rec, 12)? as usize;
            if rec_bits >= 32 {
                return Err(MobiImportError::CorruptedRecord("CDIC bits 无效".to_string()));
            }
            if bits == 0 {
                bits = rec_bits;
            }
            let cap = 1usize << rec_bits;
            let count = phrases.min(cap);
            if 16 + count * 2 > rec.len() {
                return Err(MobiImportError::CorruptedRecord("CDIC 偏移表越界".to_string()));
            }
            let mut offsets = Vec::with_capacity(count);
            for j in 0..count {
                offsets.push(read_u16_be(rec, 16 + j * 2)?);
            }
            cdics.push(CdicRecord {
                data: &rec[16..],
                offsets,
            });
        }
        if cdics.is_empty() || bits == 0 {
            return Err(MobiImportError::CorruptedRecord("缺少 CDIC 短语表".to_string()));
        }

        Ok(Self {
            dict1,
            mincodes,
            maxcodes,
            cdics,
            bits,
        })
    }

    fn decompress(
        &self,
        input: &[u8],
        out: &mut Vec<u8>,
        depth: usize,
    ) -> Result<(), MobiImportError> {
        if depth > 64 {
            return Err(MobiImportError::CorruptedRecord("CDIC 递归层级过深".to_string()));
        }
        let total_bits = input.len() * 8;
        let mut bit_pos = 0usize;
        while bit_pos < total_bits {
            let rem_bits = total_bits - bit_pos;
            let x = peek_u32_bits(input, bit_pos);
            let (mut codelen, term, dict1_max) = self.dict1[(x >> 24) as usize];
            if codelen == 0 {
                return Err(MobiImportError::CorruptedRecord("HUFF 码长为 0".to_string()));
            }
            let mut len = codelen as usize;
            let maxcode = if term {
                dict1_max
            } else {
                while len < 32 && x < self.mincodes[len] {
                    len += 1;
                }
                codelen = len as u8;
                self.maxcodes[len]
            };
            if len > rem_bits {
                break;
            }
            bit_pos += len;
            let r = ((maxcode.saturating_sub(x)) >> (32 - codelen)) as usize;
            let cdic_idx = r >> self.bits;
            let entry_idx = r & ((1usize << self.bits) - 1);
            let cdic = self
                .cdics
                .get(cdic_idx)
                .ok_or_else(|| MobiImportError::CorruptedRecord("CDIC 分片索引越界".to_string()))?;
            let entry_off = *cdic
                .offsets
                .get(entry_idx)
                .ok_or_else(|| MobiImportError::CorruptedRecord("CDIC 条目索引越界".to_string()))?
                as usize;
            if entry_off + 2 > cdic.data.len() {
                return Err(MobiImportError::CorruptedRecord("CDIC 短语越界".to_string()));
            }
            let blen = read_u16_be(cdic.data, entry_off)?;
            let is_decompressed = (blen & 0x8000) != 0;
            let slice_len = (blen & 0x7FFF) as usize;
            let start = entry_off + 2;
            let end = start + slice_len;
            if end > cdic.data.len() {
                return Err(MobiImportError::CorruptedRecord("CDIC 短语长度越界".to_string()));
            }
            let phrase = &cdic.data[start..end];
            if is_decompressed {
                out.extend_from_slice(phrase);
            } else {
                self.decompress(phrase, out, depth + 1)?;
            }
        }
        Ok(())
    }
}

fn peek_u32_bits(input: &[u8], bit_pos: usize) -> u64 {
    let byte_pos = bit_pos / 8;
    let bit_off = bit_pos % 8;
    let mut acc = 0u64;
    for i in 0..5 {
        let b = input.get(byte_pos + i).copied().unwrap_or(0) as u64;
        acc = (acc << 8) | b;
    }
    (acc >> (8 - bit_off)) & 0xFFFF_FFFF
}

fn extract_mobi_images(
    pdb: &PalmDb<'_>,
    start_record: usize,
    end_record: usize,
    cover_offset: Option<usize>,
) -> (Vec<ImportedEpubResource>, HashMap<usize, String>) {
    let mut raw_slots: Vec<(usize, &str, &str, Vec<u8>)> = Vec::new();
    let end = end_record.min(pdb.records.len());
    if start_record < end {
        for (slot, rec) in pdb.records[start_record..end].iter().enumerate() {
            if is_non_image_marker(rec) {
                continue;
            }
            if let Some((media_type, ext)) = image_media_type_from_bytes(rec) {
                raw_slots.push((slot, media_type, ext, rec.to_vec()));
            }
        }
    }

    let mut resources = Vec::with_capacity(raw_slots.len());
    let mut slot_to_href = HashMap::new();
    // 先把封面图放到列表首位，保证默认封面选取与 href 命名一致。
    let mut cover_idx = None;
    for (idx, (slot, media_type, ext, data)) in raw_slots.iter().enumerate() {
        let is_cover = cover_offset == Some(*slot);
        let href = if is_cover {
            cover_idx = Some(idx);
            format!("cover.{ext}")
        } else {
            format!("images/{:04}.{ext}", slot + 1)
        };
        slot_to_href.insert(*slot, href.clone());
        let dims = imagesize::blob_size(data).ok();
        resources.push(ImportedEpubResource {
            href,
            media_type: (*media_type).to_string(),
            width: dims.map(|s| s.width as u32),
            height: dims.map(|s| s.height as u32),
            bytes: data.clone(),
        });
    }
    if let Some(pos) = cover_idx {
        if pos > 0 {
            let cover = resources.remove(pos);
            resources.insert(0, cover);
        }
    }
    (resources, slot_to_href)
}

fn is_non_image_marker(rec: &[u8]) -> bool {
    rec.starts_with(b"FLIS")
        || rec.starts_with(b"FCIS")
        || rec.starts_with(b"FDST")
        || rec.starts_with(b"INDX")
        || rec.starts_with(b"SRCS")
        || rec.starts_with(b"CMET")
        || rec.starts_with(b"BOUNDARY")
        || rec == [0xE9, 0x8E, 0x0D, 0x0A]
}

fn resolve_mobi_image(
    el: &HtmlElement,
    slot_to_href: &HashMap<usize, String>,
) -> Option<(String, String)> {
    let alt = image_alt(el);
    if let Some(recindex) = el.attr("recindex") {
        if let Ok(idx_1based) = recindex.trim().parse::<usize>() {
            if let Some(slot) = idx_1based.checked_sub(1) {
                if let Some(href) = slot_to_href.get(&slot) {
                    return Some((href.clone(), alt));
                }
            }
        }
    }
    let src = el
        .attr("src")
        .or_else(|| el.attr("xlink:href"))
        .or_else(|| el.attr("href"))?;
    let lower = src.trim().to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("kindle:embed:") {
        let id_part = rest.split('?').next().unwrap_or(rest);
        // kindle:embed 常见为 1-based 十六进制或十进制索引。
        let parsed = usize::from_str_radix(id_part, 16)
            .or_else(|_| id_part.parse::<usize>())
            .ok()?;
        if let Some(slot) = parsed.checked_sub(1) {
            if let Some(href) = slot_to_href.get(&slot) {
                return Some((href.clone(), alt));
            }
        }
        if let Some(href) = slot_to_href.get(&parsed) {
            return Some((href.clone(), alt));
        }
    }
    None
}

fn extract_kf8_sections(
    pdb: &PalmDb<'_>,
    base_record: usize,
    header: &MobiHeader,
    text_bytes: &[u8],
    encoding_label: &str,
) -> Vec<HtmlSectionInput> {
    let flow0 = extract_kf8_flow0(pdb, base_record, header, text_bytes);
    if let Some(reconstructed) = reconstruct_kf8_skel_frag(pdb, base_record, header, flow0, encoding_label) {
        if !reconstructed.is_empty() {
            return reconstructed;
        }
    }
    let html = decode_text_bytes(flow0, Some(encoding_label));
    vec![HtmlSectionInput {
        path: "kf8-flow0.html".to_string(),
        html,
        role_hint: None,
        heading_hint: None,
    }]
}

fn extract_kf8_flow0<'a>(
    pdb: &PalmDb<'_>,
    base_record: usize,
    header: &MobiHeader,
    text_bytes: &'a [u8],
) -> &'a [u8] {
    let Some(fdst_idx) = resolve_record_index(pdb, base_record, header.fdst_index, b"FDST") else {
        return text_bytes;
    };
    let rec = pdb.records[fdst_idx];
    if rec.len() < 12 || &rec[0..4] != b"FDST" {
        return text_bytes;
    }
    let offset_start = read_u32_be_opt(rec, 4).unwrap_or(12) as usize;
    let num_flows = read_u32_be_opt(rec, 8).unwrap_or(0) as usize;
    if num_flows == 0 || offset_start + 8 > rec.len() {
        return text_bytes;
    }
    let start = read_u32_be_opt(rec, offset_start).unwrap_or(0) as usize;
    let end = read_u32_be_opt(rec, offset_start + 4)
        .unwrap_or(text_bytes.len() as u32) as usize;
    if start <= end && end <= text_bytes.len() {
        &text_bytes[start..end]
    } else {
        text_bytes
    }
}

fn reconstruct_kf8_skel_frag(
    pdb: &PalmDb<'_>,
    base_record: usize,
    header: &MobiHeader,
    flow0: &[u8],
    encoding_label: &str,
) -> Option<Vec<HtmlSectionInput>> {
    let skel_idx = resolve_record_index(pdb, base_record, header.skel_index, b"INDX")?;
    let frag_idx = resolve_record_index(pdb, base_record, header.frag_index, b"INDX")?;
    let skel_entries = read_indx_entries(pdb, skel_idx);
    let frag_entries = read_indx_entries(pdb, frag_idx);
    if skel_entries.is_empty() {
        return None;
    }

    // 按 SKEL 记录收集各文件骨架切片，并将对应 FRAG 文本块插回骨架或正文中。
    let mut frags_by_file: HashMap<usize, Vec<(usize, usize, usize)>> = HashMap::new();
    for entry in &frag_entries {
        let insert_pos = entry.label.trim().parse::<usize>().unwrap_or(0);
        let file_num = entry.tags.get(&3).and_then(|v| v.first()).copied().unwrap_or(0) as usize;
        let frag_pos = entry.tags.get(&6).and_then(|v| v.first()).copied().unwrap_or(0) as usize;
        let frag_len = entry.tags.get(&6).and_then(|v| v.get(1)).copied().unwrap_or(0) as usize;
        if frag_pos + frag_len <= flow0.len() && frag_len > 0 {
            frags_by_file
                .entry(file_num)
                .or_default()
                .push((insert_pos, frag_pos, frag_len));
        }
    }

    let mut sections = Vec::new();
    for (file_num, skel) in skel_entries.iter().enumerate() {
        let skel_pos = skel.tags.get(&6).and_then(|v| v.first()).copied().unwrap_or(0) as usize;
        let skel_len = skel.tags.get(&6).and_then(|v| v.get(1)).copied().unwrap_or(0) as usize;
        if skel_pos + skel_len > flow0.len() {
            continue;
        }
        let skel_bytes = &flow0[skel_pos..skel_pos + skel_len];
        let mut combined = Vec::with_capacity(skel_len + 1024);
        if let Some(mut frags) = frags_by_file.remove(&file_num) {
            frags.sort_by_key(|(ins, _, _)| *ins);
            let mut cursor = 0usize;
            for (ins_pos, f_pos, f_len) in frags {
                let rel = ins_pos.saturating_sub(skel_pos).min(skel_bytes.len());
                if rel > cursor {
                    combined.extend_from_slice(&skel_bytes[cursor..rel]);
                    cursor = rel;
                }
                combined.extend_from_slice(&flow0[f_pos..f_pos + f_len]);
            }
            if cursor < skel_bytes.len() {
                combined.extend_from_slice(&skel_bytes[cursor..]);
            }
        } else {
            combined.extend_from_slice(skel_bytes);
        }
        let html = decode_text_bytes(&combined, Some(encoding_label));
        let path = if skel.label.is_empty() {
            format!("kf8-part-{}.html", file_num + 1)
        } else {
            skel.label.clone()
        };
        sections.push(HtmlSectionInput {
            path,
            html,
            role_hint: None,
            heading_hint: None,
        });
    }
    Some(sections)
}

fn extract_ncx_titles(
    pdb: &PalmDb<'_>,
    base_record: usize,
    header: &MobiHeader,
    encoding_label: &str,
) -> Option<Vec<String>> {
    let indx_idx = resolve_record_index(pdb, base_record, header.indx_offset, b"INDX")?;
    let entries = read_indx_entries(pdb, indx_idx);
    if entries.is_empty() {
        return None;
    }
    let _ = encoding_label;
    Some(
        entries
            .into_iter()
            .filter_map(|e| {
                let t = e.label.trim().to_string();
                if t.is_empty() {
                    None
                } else {
                    Some(t)
                }
            })
            .collect(),
    )
}

#[derive(Debug)]
struct IndxEntry {
    label: String,
    tags: HashMap<u8, Vec<u32>>,
}

#[derive(Debug, Clone, Copy)]
struct TagxEntry {
    tag: u8,
    num_values: u8,
    bitmask: u8,
}

fn read_indx_entries(pdb: &PalmDb<'_>, master_idx: usize) -> Vec<IndxEntry> {
    let Some(master) = pdb.records.get(master_idx) else {
        return Vec::new();
    };
    if master.len() < 44 || &master[0..4] != b"INDX" {
        return Vec::new();
    }
    let header_len = read_u32_be_opt(master, 4).unwrap_or(0) as usize;
    let index_type = read_u32_be_opt(master, 8).unwrap_or(0);
    let idxt_offset = read_u32_be_opt(master, 20).unwrap_or(0) as usize;
    let entry_count = read_u32_be_opt(master, 24).unwrap_or(0) as usize;
    let encoding = read_u32_be_opt(master, 28).unwrap_or(65001);
    let encoding_label = encoding_label_for_mobi(encoding);
    let total_records_or_entries = read_u32_be_opt(master, 40).unwrap_or(0) as usize;

    let tagx = parse_tagx(master, header_len);

    // 若 master 为目录头（index_type == 0 且包含 TAGX），其后 entry_count 条子 INDX 记录承载实际数据。
    if index_type == 0 && total_records_or_entries > 0 && !tagx.is_empty() {
        let mut out = Vec::new();
        for leaf_offset in 1..=entry_count {
            let Some(leaf) = pdb.records.get(master_idx + leaf_offset) else {
                break;
            };
            if leaf.len() < 32 || &leaf[0..4] != b"INDX" {
                continue;
            }
            let leaf_idxt = read_u32_be_opt(leaf, 20).unwrap_or(0) as usize;
            let leaf_count = read_u32_be_opt(leaf, 24).unwrap_or(0) as usize;
            parse_leaf_indx(leaf, leaf_idxt, leaf_count, &tagx, encoding_label, &mut out);
        }
        if !out.is_empty() {
            return out;
        }
    }

    let mut out = Vec::new();
    parse_leaf_indx(master, idxt_offset, entry_count, &tagx, encoding_label, &mut out);
    out
}

fn parse_tagx(master: &[u8], header_len: usize) -> Vec<TagxEntry> {
    if header_len + 12 > master.len() || &master[header_len..header_len + 4] != b"TAGX" {
        return Vec::new();
    }
    let tagx_len = read_u32_be_opt(master, header_len + 4).unwrap_or(0) as usize;
    let end = (header_len + tagx_len).min(master.len());
    let mut pos = header_len + 12;
    let mut entries = Vec::new();
    while pos + 4 <= end {
        let tag = master[pos];
        let num_values = master[pos + 1];
        let bitmask = master[pos + 2];
        let eof = master[pos + 3];
        pos += 4;
        if eof == 1 {
            break;
        }
        entries.push(TagxEntry {
            tag,
            num_values,
            bitmask,
        });
    }
    entries
}

fn parse_leaf_indx(
    rec: &[u8],
    idxt_offset: usize,
    entry_count: usize,
    tagx: &[TagxEntry],
    encoding_label: &str,
    out: &mut Vec<IndxEntry>,
) {
    if idxt_offset + 4 + entry_count * 2 > rec.len() || &rec[idxt_offset..idxt_offset + 4] != b"IDXT"
    {
        return;
    }
    let mut offsets = Vec::with_capacity(entry_count + 1);
    for i in 0..entry_count {
        let off = read_u16_be(rec, idxt_offset + 4 + i * 2).unwrap_or(0) as usize;
        offsets.push(off);
    }
    offsets.push(idxt_offset);

    for i in 0..entry_count {
        let start = offsets[i];
        let end = offsets[i + 1];
        if start >= end || end > rec.len() {
            continue;
        }
        let entry = &rec[start..end];
        let label_len = entry[0] as usize;
        if 1 + label_len > entry.len() {
            continue;
        }
        let label = decode_text_bytes(&entry[1..1 + label_len], Some(encoding_label));
        let mut tags = HashMap::new();
        let mut pos = 1 + label_len;
        if !tagx.is_empty() && pos < entry.len() {
            let control_bytes = count_control_bytes(tagx);
            if pos + control_bytes <= entry.len() {
                let controls = &entry[pos..pos + control_bytes];
                pos += control_bytes;
                let mut ctrl_idx = 0usize;
                for t in tagx {
                    let ctrl = controls.get(ctrl_idx).copied().unwrap_or(0);
                    let masked = ctrl & t.bitmask;
                    if masked != 0 {
                        let count = if masked == t.bitmask {
                            let (v, consumed) = read_forward_varint(&entry[pos..]);
                            pos += consumed;
                            v / (t.num_values.max(1) as usize)
                        } else {
                            let shift = t.bitmask.trailing_zeros();
                            (masked >> shift) as usize
                        };
                        let total_vals = count * (t.num_values as usize);
                        let mut vals = Vec::with_capacity(total_vals);
                        for _ in 0..total_vals {
                            if pos >= entry.len() {
                                break;
                            }
                            let (v, consumed) = read_forward_varint(&entry[pos..]);
                            pos += consumed;
                            vals.push(v as u32);
                        }
                        tags.insert(t.tag, vals);
                    }
                    // bitmask 达到 MSB 时切到下一个控制字节。
                    if t.bitmask.leading_zeros() == 0 {
                        ctrl_idx += 1;
                    }
                }
            }
        }
        out.push(IndxEntry { label, tags });
    }
}

fn count_control_bytes(tagx: &[TagxEntry]) -> usize {
    if tagx.is_empty() {
        return 0;
    }
    let mut count = 1usize;
    for (idx, t) in tagx.iter().enumerate() {
        if t.bitmask.leading_zeros() == 0 && idx + 1 < tagx.len() {
            count += 1;
        }
    }
    count
}

fn read_forward_varint(slice: &[u8]) -> (usize, usize) {
    let mut val = 0usize;
    let mut consumed = 0usize;
    for &b in slice.iter().take(5) {
        consumed += 1;
        val = (val << 7) | ((b & 0x7F) as usize);
        if (b & 0x80) != 0 {
            break;
        }
    }
    (val, consumed)
}

fn resolve_record_index(
    pdb: &PalmDb<'_>,
    base_record: usize,
    raw_idx: Option<usize>,
    expected_magic: &[u8; 4],
) -> Option<usize> {
    let idx = raw_idx?;
    if let Some(rec) = pdb.records.get(base_record + idx) {
        if rec.starts_with(expected_magic) {
            return Some(base_record + idx);
        }
    }
    if base_record > 0 {
        if let Some(rec) = pdb.records.get(idx) {
            if rec.starts_with(expected_magic) {
                return Some(idx);
            }
        }
    }
    None
}

fn opt_record_index(value: Option<u32>) -> Option<usize> {
    value.filter(|&v| v != 0xFFFF_FFFF).map(|v| v as usize)
}

fn read_u16_be(data: &[u8], offset: usize) -> Result<u16, MobiImportError> {
    data.get(offset..offset + 2)
        .and_then(|s| s.try_into().ok())
        .map(u16::from_be_bytes)
        .ok_or_else(|| MobiImportError::CorruptedRecord("u16 读取越界".to_string()))
}

fn read_u32_be(data: &[u8], offset: usize) -> Result<u32, MobiImportError> {
    read_u32_be_opt(data, offset)
        .ok_or_else(|| MobiImportError::CorruptedRecord("u32 读取越界".to_string()))
}

fn read_u32_be_opt(data: &[u8], offset: usize) -> Option<u32> {
    data.get(offset..offset + 4)
        .and_then(|s| s.try_into().ok())
        .map(u32::from_be_bytes)
}

fn encoding_label_for_mobi(codepage: u32) -> &'static str {
    match codepage {
        65001 => "utf-8",
        1252 => "windows-1252",
        932 => "shift_jis",
        51932 => "euc-jp",
        _ => "utf-8",
    }
}

fn language_from_locale(locale: u32) -> &'static str {
    match locale & 0xFF {
        0x11 => "ja",
        0x09 => "en",
        0x04 => "zh",
        _ => "ja",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::rich_ast::{BookWritingMode, validate_ast_coordinates};
    use crate::reader_markdown::compile_analysis_text;

    fn build_exth(records: &[(u32, &[u8])]) -> Vec<u8> {
        let mut body = Vec::new();
        for (rtype, val) in records {
            body.extend_from_slice(&rtype.to_be_bytes());
            body.extend_from_slice(&((8 + val.len()) as u32).to_be_bytes());
            body.extend_from_slice(val);
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"EXTH");
        out.extend_from_slice(&((12 + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(&(records.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }

    fn build_palmdb(db_name: &str, records: &[Vec<u8>]) -> Vec<u8> {
        let mut header = vec![0u8; 78];
        let name_bytes = db_name.as_bytes();
        let copy_len = name_bytes.len().min(31);
        header[..copy_len].copy_from_slice(&name_bytes[..copy_len]);
        header[60..68].copy_from_slice(b"BOOKMOBI");
        header[76..78].copy_from_slice(&(records.len() as u16).to_be_bytes());

        let mut data_offset = 78 + records.len() * 8;
        let mut table = Vec::with_capacity(records.len() * 8);
        for (idx, rec) in records.iter().enumerate() {
            table.extend_from_slice(&(data_offset as u32).to_be_bytes());
            table.push(0);
            table.extend_from_slice(&(idx as u32).to_be_bytes()[1..4]);
            data_offset += rec.len();
        }
        let mut out = header;
        out.extend_from_slice(&table);
        for rec in records {
            out.extend_from_slice(rec);
        }
        out
    }

    fn build_mobi_record0(
        compression: u16,
        text_records: u16,
        file_version: u32,
        first_image: u32,
        fdst_index: Option<u32>,
        extra_flags: u32,
        exth_records: &[(u32, &[u8])],
    ) -> Vec<u8> {
        let mobi_len = 248u32;
        let mut rec0 = vec![0u8; 16 + mobi_len as usize];
        rec0[0..2].copy_from_slice(&compression.to_be_bytes());
        rec0[8..10].copy_from_slice(&text_records.to_be_bytes());
        rec0[10..12].copy_from_slice(&4096u16.to_be_bytes());
        rec0[16..20].copy_from_slice(b"MOBI");
        rec0[20..24].copy_from_slice(&mobi_len.to_be_bytes());
        rec0[28..32].copy_from_slice(&65001u32.to_be_bytes());
        rec0[36..40].copy_from_slice(&file_version.to_be_bytes());
        rec0[92..96].copy_from_slice(&0x11u32.to_be_bytes());
        rec0[108..112].copy_from_slice(&first_image.to_be_bytes());
        rec0[128..132].copy_from_slice(&0x40u32.to_be_bytes());
        if let Some(fdst) = fdst_index {
            rec0[192..196].copy_from_slice(&fdst.to_be_bytes());
            rec0[196..200].copy_from_slice(&1u32.to_be_bytes());
        } else {
            rec0[192..196].copy_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        }
        rec0[240..244].copy_from_slice(&extra_flags.to_be_bytes());
        rec0[244..248].copy_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        rec0[252..256].copy_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        rec0[256..260].copy_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        rec0.extend_from_slice(&build_exth(exth_records));
        rec0
    }

    fn compress_palmdoc(input: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for &b in input {
            if b == 0 || (0x09..=0x7F).contains(&b) {
                out.push(b);
            } else {
                out.push(1);
                out.push(b);
            }
        }
        out
    }

    #[test]
    fn imports_mobi6_palmdoc_with_exth_ruby_and_cover_image() {
        let html = r#"<html><body><h1>第一章</h1><p>彼は<ruby><rb>吾輩</rb><rt>わがはい</rt></ruby>である。</p><p><img recindex="00001"/></p></body></html>"#.as_bytes();
        let compressed = compress_palmdoc(html);
        // 最小有效 1x1 PNG 字节序列
        let png = vec![
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE,
        ];
        let rec0 = build_mobi_record0(
            2,
            1,
            6,
            2,
            None,
            0,
            &[
                (503, "坊っちゃん".as_bytes()),
                (100, "夏目漱石".as_bytes()),
                (201, &0u32.to_be_bytes()),
                (524, b"ja"),
            ],
        );
        let bytes = build_palmdb("fallback-db", &[rec0, compressed, png]);
        let imported = import_mobi_from_bytes("book.mobi", "fallback", &bytes).unwrap();
        assert_eq!(imported.title, "坊っちゃん");
        assert_eq!(imported.author, "夏目漱石");
        assert_eq!(imported.language, "ja");
        assert_eq!(imported.chapter_titles, vec!["第一章"]);
        assert!(imported.markdown.contains("吾輩《わがはい》"));
        assert!(imported.markdown.contains("![](cover.png)"));
        assert_eq!(imported.resources[0].href, "cover.png");
        assert_eq!((imported.resources[0].width, imported.resources[0].height), (Some(1), Some(1)));
        let analysis = compile_analysis_text(&imported.markdown);
        validate_ast_coordinates(&imported.rich_ast, &analysis).unwrap();
    }

    #[test]
    fn prefers_kf8_section_in_combo_azw3_and_respects_fdst_and_trailing_bytes() {
        let mobi6_html = b"<html><body><p>old mobi6</p></body></html>".to_vec();
        let mobi6_rec0 = build_mobi_record0(1, 1, 6, 3, None, 0, &[(503, b"Combo Title")]);
        let png = vec![
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00,
            0x00, 0, 0, 0, 0,
        ];
        let kf8_html = r#"<html><head><style>body{writing-mode:vertical-rl;}</style></head><body><h1>プロローグ</h1><p>縦書きの<ruby>夜<rt>よる</rt></ruby>。</p><p><img src="kindle:embed:0001?mime=image/png"/></p></body></html>"#.as_bytes();
        let css_flow = b"body { color: #000; }";
        let mut combined_kf8 = kf8_html.to_vec();
        combined_kf8.extend_from_slice(css_flow);
        // 测试 extra_data_flags bit 0（尾部重叠字节标志）：追加 1 个多字节标志位 0x00（表示剥离 1 字节）
        let mut kf8_text_rec = combined_kf8.clone();
        kf8_text_rec.push(0x00);

        let mut fdst = Vec::new();
        fdst.extend_from_slice(b"FDST");
        fdst.extend_from_slice(&12u32.to_be_bytes());
        fdst.extend_from_slice(&2u32.to_be_bytes());
        fdst.extend_from_slice(&0u32.to_be_bytes());
        fdst.extend_from_slice(&(kf8_html.len() as u32).to_be_bytes());
        fdst.extend_from_slice(&(kf8_html.len() as u32).to_be_bytes());
        fdst.extend_from_slice(&(combined_kf8.len() as u32).to_be_bytes());

        // KF8 base_record = 4: [4]=rec0, [5]=kf8_text_rec, [6]=fdst
        let kf8_rec0 = build_mobi_record0(
            1,
            1,
            8,
            u32::MAX,
            Some(2),
            1,
            &[(100, "作家".as_bytes()), (201, &0u32.to_be_bytes())],
        );
        let bytes = build_palmdb(
            "combo",
            &[
                mobi6_rec0,
                mobi6_html,
                png,
                b"BOUNDARY".to_vec(),
                kf8_rec0,
                kf8_text_rec,
                fdst,
            ],
        );
        let imported = import_mobi_from_bytes("combo.azw3", "fallback", &bytes).unwrap();
        assert_eq!(imported.title, "Combo Title");
        assert_eq!(imported.author, "作家");
        assert_eq!(imported.chapter_titles, vec!["プロローグ"]);
        assert!(imported.markdown.contains("夜《よる》"));
        assert!(!imported.markdown.contains("old mobi6"));
        assert!(!imported.markdown.contains("color: #000"));
        assert_eq!(
            imported.rich_ast.publication.default_writing_mode,
            BookWritingMode::VerticalRl
        );
        let analysis = compile_analysis_text(&imported.markdown);
        validate_ast_coordinates(&imported.rich_ast, &analysis).unwrap();
    }

    #[test]
    fn decompresses_huff_cdic_records_with_recursive_phrases() {
        let mut huff = vec![0u8; 16 + 256 * 4 + 64 * 4];
        huff[0..4].copy_from_slice(b"HUFF");
        huff[4..8].copy_from_slice(&16u32.to_be_bytes());
        let off1 = 16usize;
        let off2 = 16 + 256 * 4;
        huff[8..12].copy_from_slice(&(off1 as u32).to_be_bytes());
        huff[12..16].copy_from_slice(&(off2 as u32).to_be_bytes());
        // 1-bit 哈夫曼前缀：bit 1 -> phrase 0，bit 0 -> phrase 1
        for i in 0..128usize {
            let v: u32 = (1 << 8) | 0x80 | 1;
            huff[off1 + i * 4..off1 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        for i in 128..256usize {
            let v: u32 = (1 << 8) | 0x80 | 1;
            huff[off1 + i * 4..off1 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }

        // CDIC：phrase 0 = "<h1>章</h1>"（已解压），phrase 1 = 递归引用 phrase 0（bit 1 -> 0xFF）
        let p0 = "<h1>章</h1>".as_bytes();
        let p1 = &[0xFFu8];
        let mut cdic = vec![0u8; 16 + 4];
        cdic[0..4].copy_from_slice(b"CDIC");
        cdic[4..8].copy_from_slice(&16u32.to_be_bytes());
        cdic[8..12].copy_from_slice(&2u32.to_be_bytes());
        cdic[12..16].copy_from_slice(&2u32.to_be_bytes()); // bits = 2
        let e0_off = 4u16;
        cdic[16..18].copy_from_slice(&e0_off.to_be_bytes());
        cdic.extend_from_slice(&((0x8000 | p0.len() as u16).to_be_bytes()));
        cdic.extend_from_slice(p0);
        let e1_off = (cdic.len() - 16) as u16;
        cdic[18..20].copy_from_slice(&e1_off.to_be_bytes());
        cdic.extend_from_slice(&(1u16.to_be_bytes())); // 未解压标志
        cdic.extend_from_slice(p1);

        // 文本记录：1 字节 0x00（bits: 0 -> phrase 1 -> phrase 0，共 8 次）
        let mut rec0 = build_mobi_record0(17480, 1, 6, u32::MAX, None, 0, &[(503, b"HuffBook")]);
        rec0[112..116].copy_from_slice(&2u32.to_be_bytes());
        rec0[116..120].copy_from_slice(&2u32.to_be_bytes());
        let bytes = build_palmdb("huff", &[rec0, vec![0x00u8], huff, cdic]);
        let imported = import_mobi_from_bytes("huff.mobi", "fallback", &bytes).unwrap();
        assert_eq!(imported.title, "HuffBook");
        assert_eq!(imported.chapter_titles, vec!["章"]);
    }

    #[test]
    fn rejects_drm_protected_mobi_files() {
        let mut rec0 = build_mobi_record0(1, 0, 6, u32::MAX, None, 0, &[]);
        rec0[12..14].copy_from_slice(&2u16.to_be_bytes());
        let bytes = build_palmdb("drm", &[rec0]);
        let err = import_mobi_from_bytes("locked.azw3", "locked", &bytes).unwrap_err();
        assert!(matches!(err, MobiImportError::DrmProtected));
    }
}
