//! 大文件与普通文件使用相同的编码判断，分块校验和解码。

use std::fs::File;
use std::io::{self, Seek, Write};

use winc_backend::fs::Handle;

use super::{
    DETECT_SAMPLE, Encoding, UTF8_BOM, Utf8Counts, codec_and_bom, guess_legacy, region,
    unicode_encoding,
};

/// 解码结果。原文件可直接按 UTF-8（包括有损 UTF-8）读取时无需临时文件。
pub struct DecodedFile {
    /// 用于显示及写回的编码；损坏的输入记为只读。
    pub encoding: Encoding,
    /// UTF-8 副本，含一个供索引跳过的 BOM，关闭后自动删除。
    pub copy: Option<File>,
}

impl DecodedFile {
    fn original(encoding: Encoding) -> Self {
        Self {
            encoding,
            copy: None,
        }
    }
}

/// 自动识别，或按用户指定的字符编码分块解码文件。调用者负责区分二进制文件。
///
/// # Errors
///
/// 取消、原文件读取失败或变短、临时文件无法创建或写入时返回错误。
pub fn decode_file(
    file: &Handle,
    size: u64,
    chosen: Option<Encoding>,
    check: impl Fn() -> io::Result<()>,
) -> io::Result<DecodedFile> {
    let read = |at: u64, buf: &mut [u8]| -> io::Result<usize> {
        check()?;
        let want = (size - at).min(buf.len() as u64) as usize;
        if file.read_full(at, &mut buf[..want])? != want {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(want)
    };
    let mut input = vec![0; DETECT_SAMPLE];
    let head = read(0, &mut input)?;
    let marked = unicode_encoding(&input[..head]);
    let specified = chosen.or(marked);
    let skip = specified
        .map(Encoding::bom)
        .filter(|bom| input[..head].starts_with(bom))
        .unwrap_or_default()
        .len();
    // 明确选择无 BOM 的 UTF-8 时，开头的 U+FEFF 属于内容，不能由原文索引跳过。
    let keep_bom = chosen == Some(Encoding::Utf8) && marked == Some(Encoding::Utf8Bom);
    let encoding = match specified {
        Some(Encoding::UnicodeEscapes { .. }) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unicode escapes are not a character encoding",
            ));
        }
        Some(e @ (Encoding::Utf8 | Encoding::Utf8Bom)) if !keep_bom => {
            detect(size, &mut input, read, Some(e))?
        }
        Some(e) => e,
        None => detect(size, &mut input, read, None)?,
    };
    if !keep_bom
        && matches!(
            encoding,
            Encoding::Utf8 | Encoding::Utf8Bom | Encoding::Lossy | Encoding::Binary
        )
    {
        return Ok(DecodedFile::original(encoding));
    }
    let (codec, _) = codec_and_bom(encoding);
    let mut at = skip as u64;
    let mut copy = winc_backend::local::scratch_file(&std::env::temp_dir())?;
    copy.write_all(&UTF8_BOM)?;
    let mut decoder = codec.new_decoder_without_bom_handling();
    let mut output = vec![0; DETECT_SAMPLE];
    let mut damaged = false;
    loop {
        let n = read(at, &mut input)?;
        at += n as u64;
        let last = at == size;
        let mut rest = &input[..n];
        loop {
            let (result, consumed, written, errors) =
                decoder.decode_to_utf8(rest, &mut output, last);
            if errors && chosen.is_none() && matches!(encoding, Encoding::Legacy(_)) {
                return Ok(DecodedFile::original(Encoding::Lossy));
            }
            damaged |= errors;
            copy.write_all(&output[..written])?;
            rest = &rest[consumed..];
            if result == encoding_rs::CoderResult::InputEmpty {
                break;
            }
        }
        if last {
            copy.rewind()?;
            return Ok(DecodedFile {
                copy: Some(copy),
                encoding: if damaged { Encoding::Lossy } else { encoding },
            });
        }
    }
}

// 与 decode_in 一样先校验整个文件的 UTF-8，再从首个非 ASCII 字节所在的行取样。
fn detect(
    size: u64,
    input: &mut [u8],
    read: impl Fn(u64, &mut [u8]) -> io::Result<usize>,
    utf8: Option<Encoding>,
) -> io::Result<Encoding> {
    let mut counts = Utf8Counts::default();
    let mut at = 0;
    let mut line_start = 0;
    let mut sample_start = None;
    while at < size {
        let n = read(at, input)?;
        let used = counts.feed(&input[..n], at + n as u64 == size);
        if utf8.is_some() && counts.bad > 0 {
            return Ok(Encoding::Lossy);
        }
        if utf8.is_none() && sample_start.is_none() {
            let block = &input[..used];
            let first = block.iter().position(|b| !b.is_ascii());
            if let Some(nl) = memchr::memrchr(b'\n', &block[..first.unwrap_or(used)]) {
                line_start = at + nl as u64 + 1;
            }
            if let Some(first) = first {
                sample_start = Some(super::sample_start(line_start, at + first as u64));
            }
        }
        at += used as u64;
    }
    if counts.bad == 0 {
        return Ok(utf8.unwrap_or(Encoding::Utf8));
    }
    if counts.mostly() {
        return Ok(Encoding::Lossy);
    }
    let start = sample_start.unwrap_or(0);
    let n = read(start, input)?;
    let guess = guess_legacy(&input[..n], start + n as u64 == size, region());
    Ok(if guess == encoding_rs::UTF_8 {
        Encoding::Lossy
    } else {
        Encoding::Legacy(guess)
    })
}
